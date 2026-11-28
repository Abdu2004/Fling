//! Folder sync planning (Stage 4).
//!
//! Sync is deliberately one-way (this device → a peer) and non-destructive:
//! nothing on either side is deleted. A plan is computed first, shown to the
//! user, then executed by the transfer engine — this module only decides
//! *what* to send.
//!
//! Conflict handling:
//! * [`ConflictPolicy::Skip`] leaves the remote file alone (default).
//! * [`ConflictPolicy::Overwrite`] re-sends the local file.
//! * [`ConflictPolicy::Rename`] sends under `name (1).ext`, picking the first
//!   free name in the remote index.
//!
//! Timestamps come from FAT/exFAT devices with two-second resolution, so a
//! size match plus a modification time within [`MTIME_TOLERANCE_SECS`] counts
//! as unchanged.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{FlingError, Result};
use crate::settings::MeteredPolicy;

/// Files whose mtime differs by at most this many seconds are considered equal.
pub const MTIME_TOLERANCE_SECS: u64 = 2;
/// Safety cap so a runaway tree cannot exhaust memory.
pub const MAX_SYNC_ENTRIES: usize = 100_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConflictPolicy {
    #[default]
    Skip,
    Overwrite,
    Rename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncAction {
    /// File is missing remotely, or differs and may be replaced.
    Copy,
    /// Identical name, size and timestamp.
    Same,
    /// Differs remotely but the policy says leave it alone.
    SkipConflict,
}

impl SyncAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Same => "same",
            Self::SkipConflict => "skip",
        }
    }
}

/// Summary stage for the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStatus {
    /// Every local file already exists remotely.
    UpToDate,
    /// There is at least one file to send and no blocker.
    Pending,
    /// A condition (metered link, permissions) prevents syncing right now.
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncBlockReason {
    /// Metered connection and policy forbids/asks for confirmation.
    Metered,
    /// The folder could not be read.
    Unreadable(String),
}

impl std::fmt::Display for SyncBlockReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Metered => f.write_str("sync paused on a metered connection"),
            Self::Unreadable(msg) => write!(f, "folder unreadable: {msg}"),
        }
    }
}

/// A file the remote peer already has (from its folder listing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFile {
    pub relative_path: String,
    pub size: u64,
    pub modified_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncEntry {
    /// Path relative to the sync root, always with `/` separators.
    pub relative_path: String,
    /// Path to send; differs from `relative_path` for rename conflicts.
    pub target_path: String,
    pub size: u64,
    pub modified_unix: u64,
    pub action: SyncAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPlan {
    pub root: PathBuf,
    pub entries: Vec<SyncEntry>,
    pub blocked: Option<SyncBlockReason>,
}

impl SyncPlan {
    pub fn status(&self) -> SyncStatus {
        if self.blocked.is_some() {
            SyncStatus::Blocked
        } else if self.files_to_send().next().is_some() {
            SyncStatus::Pending
        } else {
            SyncStatus::UpToDate
        }
    }

    pub fn files_to_send(&self) -> impl Iterator<Item = &SyncEntry> {
        self.entries.iter().filter(|e| e.action == SyncAction::Copy)
    }

    pub fn bytes_to_send(&self) -> u64 {
        self.files_to_send().map(|e| e.size).sum()
    }

    pub fn skipped_conflicts(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.action == SyncAction::SkipConflict)
            .count()
    }

    /// Prepare a transfer list for the orchestrator, honouring `target_path`.
    pub fn send_files(&self) -> Vec<crate::transfer::SendFile> {
        self.files_to_send()
            .map(|entry| crate::transfer::SendFile {
                path: self.root.join(&entry.relative_path),
                name: entry.target_path.clone(),
            })
            .collect()
    }

    /// Build a plan from an already-scanned local index.
    pub fn build(
        root: impl Into<PathBuf>,
        local: &[RemoteFile],
        remote: &[RemoteFile],
        policy: ConflictPolicy,
    ) -> Self {
        let mut remote_paths: HashSet<String> =
            remote.iter().map(|f| f.relative_path.clone()).collect();
        let remote_by_path: std::collections::HashMap<&str, &RemoteFile> = remote
            .iter()
            .map(|f| (f.relative_path.as_str(), f))
            .collect();
        let mut entries = Vec::with_capacity(local.len());

        for file in local {
            let existing = remote_by_path.get(file.relative_path.as_str());
            let (action, target) = match existing {
                None => (SyncAction::Copy, file.relative_path.clone()),
                Some(remote_file) if same_file(file, remote_file) => {
                    (SyncAction::Same, file.relative_path.clone())
                }
                Some(_) => match policy {
                    ConflictPolicy::Skip => (SyncAction::SkipConflict, file.relative_path.clone()),
                    ConflictPolicy::Overwrite => (SyncAction::Copy, file.relative_path.clone()),
                    ConflictPolicy::Rename => {
                        let target = free_name(&file.relative_path, &remote_paths);
                        remote_paths.insert(target.clone());
                        (SyncAction::Copy, target)
                    }
                },
            };
            entries.push(SyncEntry {
                relative_path: file.relative_path.clone(),
                target_path: target,
                size: file.size,
                modified_unix: file.modified_unix,
                action,
            });
        }
        Self {
            root: root.into(),
            entries,
            blocked: None,
        }
    }

    /// Build a plan, blocking it when the link is metered and policy disallows.
    pub fn build_with_network(
        root: impl Into<PathBuf>,
        local: &[RemoteFile],
        remote: &[RemoteFile],
        policy: ConflictPolicy,
        metered: bool,
        metered_policy: MeteredPolicy,
    ) -> Self {
        let mut plan = Self::build(root, local, remote, policy);
        let allowed = !metered || metered_policy == MeteredPolicy::Always;
        if !allowed {
            plan.blocked = Some(SyncBlockReason::Metered);
        }
        plan
    }
}

fn same_file(local: &RemoteFile, remote: &RemoteFile) -> bool {
    local.size == remote.size
        && local.modified_unix.abs_diff(remote.modified_unix) <= MTIME_TOLERANCE_SECS
}

/// `report.pdf` → `report (1).pdf`, avoiding names already present.
fn free_name(path: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(path) {
        return path.to_string();
    }
    let (dir, name) = match path.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name),
        None => (String::new(), path),
    };
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    for n in 1..10_000 {
        let candidate = format!("{dir}{stem} ({n}){ext}");
        if !taken.contains(&candidate) {
            return candidate;
        }
    }
    format!("{dir}{stem} (copy){ext}")
}

/// Ignore rules applied to every path component.
#[derive(Debug, Clone)]
pub struct IgnoreRules {
    patterns: Vec<String>,
}

impl Default for IgnoreRules {
    fn default() -> Self {
        Self {
            patterns: [
                ".git",
                ".svn",
                "node_modules",
                ".DS_Store",
                "Thumbs.db",
                "desktop.ini",
                "*.tmp",
                "*.part",
                "~$*",
                ".fling",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        }
    }
}

impl IgnoreRules {
    pub fn with_patterns(patterns: impl IntoIterator<Item = String>) -> Self {
        let mut rules = Self::default();
        for pattern in patterns {
            let pattern = pattern.trim();
            if !pattern.is_empty() {
                rules.patterns.push(pattern.to_string());
            }
        }
        rules
    }

    pub fn is_ignored(&self, relative_path: &str) -> bool {
        relative_path
            .split('/')
            .filter(|c| !c.is_empty())
            .any(|component| {
                self.patterns
                    .iter()
                    .any(|p| matches_component(p, component))
            })
    }
}

fn matches_component(pattern: &str, name: &str) -> bool {
    let pattern = pattern.trim_end_matches('/');
    match pattern.split_once('*') {
        Some((prefix, suffix)) => {
            name.len() >= prefix.len() + suffix.len()
                && name.starts_with(prefix)
                && name.ends_with(suffix)
        }
        None => pattern.eq_ignore_ascii_case(name),
    }
}

/// Derive the stable remote folder name for a local sync root.
pub fn sync_root_name(root: &Path) -> Result<String> {
    let name = root
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| FlingError::BadRequest("the folder needs a name to sync into".into()))?;
    crate::util::sanitize_filename(name)
}

/// Scan `root` into a sorted local index. Symlinks are skipped (they can loop
/// or escape the tree) and unreadable entries are skipped with a debug log.
pub fn scan_folder(root: impl AsRef<Path>, rules: &IgnoreRules) -> Result<Vec<RemoteFile>> {
    let root = root.as_ref();
    let meta = fs::metadata(root)?;
    if !meta.is_dir() {
        return Err(FlingError::BadRequest(format!(
            "{} is not a folder",
            root.display()
        )));
    }
    let mut out = Vec::new();
    walk(root, root, rules, &mut out)?;
    out.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(out)
}

fn walk(root: &Path, dir: &Path, rules: &IgnoreRules, out: &mut Vec<RemoteFile>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            tracing::debug!(dir = %dir.display(), "skipping unreadable folder");
            return Ok(());
        }
        Err(err) => return Err(err.into()),
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                tracing::debug!(error = %err, "skipping unreadable dir entry");
                continue;
            }
        };
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let Some(relative) = relative_path(root, &path) else {
            continue;
        };
        if rules.is_ignored(&relative) {
            continue;
        }
        if file_type.is_dir() {
            walk(root, &path, rules, out)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if out.len() >= MAX_SYNC_ENTRIES {
            return Err(FlingError::BadRequest(format!(
                "folder has more than {MAX_SYNC_ENTRIES} files"
            )));
        }
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(RemoteFile {
            relative_path: relative,
            size: meta.len(),
            modified_unix,
        });
    }
    Ok(())
}

fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tempfile::TempDir;

    fn file(path: &str, size: u64, modified: u64) -> RemoteFile {
        RemoteFile {
            relative_path: path.into(),
            size,
            modified_unix: modified,
        }
    }

    #[test]
    fn copies_missing_and_skips_identical() {
        let local = vec![file("a.txt", 10, 100), file("sub/b.txt", 20, 200)];
        let remote = vec![file("a.txt", 10, 101), file("sub/other.txt", 1, 1)];
        let plan = SyncPlan::build("/local", &local, &remote, ConflictPolicy::Skip);
        assert_eq!(plan.entries[0].action, SyncAction::Same);
        assert_eq!(plan.entries[1].action, SyncAction::Copy);
        assert_eq!(plan.bytes_to_send(), 20);
        assert_eq!(plan.status(), SyncStatus::Pending);
        assert_eq!(plan.files_to_send().count(), 1);
    }

    #[test]
    fn mtime_tolerance_and_size_difference() {
        let local = vec![file("a", 10, 100), file("b", 10, 100)];
        let remote = vec![file("a", 10, 102), file("b", 11, 100)];
        let plan = SyncPlan::build("/local", &local, &remote, ConflictPolicy::Skip);
        assert_eq!(plan.entries[0].action, SyncAction::Same);
        assert_eq!(plan.entries[1].action, SyncAction::SkipConflict);
        assert_eq!(plan.status(), SyncStatus::UpToDate);
        assert_eq!(plan.skipped_conflicts(), 1);
    }

    #[test]
    fn conflict_policies() {
        let local = vec![file("docs/report.pdf", 5, 10), file("noext", 1, 10)];
        let remote = vec![file("docs/report.pdf", 9, 10), file("noext", 2, 10)];

        let skip = SyncPlan::build("/l", &local, &remote, ConflictPolicy::Skip);
        assert!(skip.files_to_send().next().is_none());

        let overwrite = SyncPlan::build("/l", &local, &remote, ConflictPolicy::Overwrite);
        assert_eq!(overwrite.files_to_send().count(), 2);
        assert_eq!(overwrite.entries[0].target_path, "docs/report.pdf");

        let rename = SyncPlan::build("/l", &local, &remote, ConflictPolicy::Rename);
        let targets: Vec<_> = rename
            .entries
            .iter()
            .map(|e| e.target_path.clone())
            .collect();
        assert_eq!(targets, ["docs/report (1).pdf", "noext (1)"]);
        // The source path is untouched.
        assert_eq!(rename.entries[0].relative_path, "docs/report.pdf");
    }

    #[test]
    fn rename_skips_names_already_taken() {
        let local = vec![file("a.txt", 1, 1)];
        let remote = vec![file("a.txt", 2, 1), file("a (1).txt", 3, 1)];
        let plan = SyncPlan::build("/l", &local, &remote, ConflictPolicy::Rename);
        assert_eq!(plan.entries[0].target_path, "a (2).txt");
    }

    #[test]
    fn metered_policy_gates_the_plan() {
        let local = vec![file("a", 1, 1)];
        let remote = vec![];
        let blocked = SyncPlan::build_with_network(
            "/l",
            &local,
            &remote,
            ConflictPolicy::Skip,
            true,
            MeteredPolicy::Ask,
        );
        assert_eq!(blocked.status(), SyncStatus::Blocked);
        assert_eq!(blocked.blocked, Some(SyncBlockReason::Metered));
        assert_eq!(blocked.files_to_send().count(), 1);

        let allowed = SyncPlan::build_with_network(
            "/l",
            &local,
            &remote,
            ConflictPolicy::Skip,
            true,
            MeteredPolicy::Always,
        );
        assert_eq!(allowed.status(), SyncStatus::Pending);
        assert!(allowed.blocked.is_none());

        let wifi = SyncPlan::build_with_network(
            "/l",
            &local,
            &remote,
            ConflictPolicy::Skip,
            false,
            MeteredPolicy::Never,
        );
        assert_eq!(wifi.status(), SyncStatus::Pending);
    }

    #[test]
    fn ignore_rules_match_components_and_wildcards() {
        let rules = IgnoreRules::default();
        assert!(rules.is_ignored("node_modules/pkg/index.js"));
        assert!(rules.is_ignored(".git/config"));
        assert!(rules.is_ignored("build/temp.tmp"));
        assert!(rules.is_ignored("~$budget.xlsx"));
        assert!(rules.is_ignored("deep/.fling/session"));
        assert!(!rules.is_ignored("src/main.rs"));
        assert!(!rules.is_ignored("tmp.txt"));

        let custom = IgnoreRules::with_patterns(["*.log".to_string(), "private".to_string()]);
        assert!(custom.is_ignored("logs/app.log"));
        assert!(custom.is_ignored("private/secret.txt"));
    }

    #[test]
    fn scan_collects_files_skips_ignored_and_symlinks() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(root.join("node_modules/x")).unwrap();
        fs::write(root.join("a.txt"), b"hello").unwrap();
        fs::write(root.join("sub/b.bin"), vec![0u8; 1024]).unwrap();
        fs::write(root.join("skip.tmp"), b"x").unwrap();
        fs::write(root.join("node_modules/x/index.js"), b"x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("a.txt"), root.join("link.txt")).unwrap();

        let index = scan_folder(root, &IgnoreRules::default()).unwrap();
        let paths: Vec<_> = index.iter().map(|f| f.relative_path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "sub/b.bin"]);
        assert_eq!(index[0].size, 5);
        assert!(index[1].modified_unix > 0);
    }

    #[test]
    fn scan_orders_plans_and_builds_send_files() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("one.txt"), b"1").unwrap();
        let index = scan_folder(dir.path(), &IgnoreRules::default()).unwrap();
        let plan = SyncPlan::build(dir.path(), &index, &[], ConflictPolicy::Skip);
        assert_eq!(plan.files_to_send().count(), 1);
        let send = plan.send_files();
        assert_eq!(send[0].name, "one.txt");
        assert_eq!(send[0].path, dir.path().join("one.txt"));
    }

    #[test]
    fn scan_rejects_files_and_missing_dirs() {
        let dir = TempDir::new().unwrap();
        let file_path = dir.path().join("file");
        fs::write(&file_path, b"x").unwrap();
        assert!(scan_folder(&file_path, &IgnoreRules::default()).is_err());
        assert!(scan_folder(dir.path().join("missing"), &IgnoreRules::default()).is_err());
    }

    #[test]
    fn empty_plan_is_up_to_date() {
        let plan = SyncPlan::build("/l", &[], &[], ConflictPolicy::Skip);
        assert_eq!(plan.status(), SyncStatus::UpToDate);
        assert_eq!(plan.bytes_to_send(), 0);
        assert!(plan.send_files().is_empty());
    }

    #[test]
    fn mtime_tolerance_boundary() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let local = vec![file("x", 1, now)];
        let remote = vec![file("x", 1, now - MTIME_TOLERANCE_SECS)];
        let plan = SyncPlan::build("/l", &local, &remote, ConflictPolicy::Skip);
        assert_eq!(plan.entries[0].action, SyncAction::Same);
    }
}

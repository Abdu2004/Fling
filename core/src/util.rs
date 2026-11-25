//! Small, security-sensitive helpers shared by the server and client.

use std::path::{Path, PathBuf};

use crate::error::{FlingError, Result};

/// Reduce a peer-supplied `fileName` to a safe basename.
///
/// Rejects path separators, traversal, NUL/control characters, Windows
/// reserved names, and empty input. This is the only place filenames from the
/// network become filesystem paths.
pub fn sanitize_filename(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FlingError::BadRequest("empty file name".into()));
    }
    if trimmed.chars().any(|c| c.is_control() || c == '\0') {
        return Err(FlingError::BadRequest(
            "file name contains control characters".into(),
        ));
    }
    // Treat both separators as hostile regardless of host OS.
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(FlingError::BadRequest(
            "file name must not contain path separators".into(),
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(FlingError::BadRequest("invalid file name".into()));
    }
    if trimmed.len() > 255 {
        return Err(FlingError::BadRequest("file name too long".into()));
    }
    let stem = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.contains(&stem.as_str()) {
        return Ok(format!("_{trimmed}"));
    }
    Ok(trimmed.to_string())
}

/// Pick a collision-free path inside `dir` using the `name (n).ext` convention.
pub fn unique_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str());
    for n in 1..10_000 {
        let name = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{stem}-{}", uuid::Uuid::new_v4()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_names() {
        assert_eq!(sanitize_filename("photo.png").unwrap(), "photo.png");
        assert_eq!(sanitize_filename("  notes.txt ").unwrap(), "notes.txt");
        assert_eq!(
            sanitize_filename("invoice 2024.pdf").unwrap(),
            "invoice 2024.pdf"
        );
    }

    #[test]
    fn rejects_traversal_and_separators() {
        for bad in ["../etc/passwd", "a/b", "a\\b", "..", ".", "", "   "] {
            assert!(sanitize_filename(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn rejects_control_characters_and_nul() {
        assert!(sanitize_filename("a\0b").is_err());
        assert!(sanitize_filename("a\nb").is_err());
    }

    #[test]
    fn neutralises_windows_reserved_names() {
        assert_eq!(sanitize_filename("CON").unwrap(), "_CON");
        assert_eq!(sanitize_filename("lpt1.txt").unwrap(), "_lpt1.txt");
    }

    #[test]
    fn unique_path_avoids_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
        let p = unique_path(dir.path(), "a.txt");
        assert_eq!(p.file_name().unwrap(), "a (1).txt");
    }
}

//! Where received files land.
//!
//! LocalSend throws everything into one download folder. On a phone that is
//! invisible to the user (the app sandbox) unless the folder is on shared
//! storage, and photos/videos are still missing from the gallery until Android
//! indexes them. Fling therefore writes to a public root and sorts files into
//! `Images/`, `Videos/`, `Audio/` and `Documents/` so a normal file manager and
//! the gallery both show a transfer immediately.
//!
//! The public root is only used when the shell enables [`NodeConfig::categorize_downloads`].
//! Desktop and test nodes keep the old flat download folder.

use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::util::{sanitize_filename, unique_path};

/// `Download/Fling` on the primary shared volume.
pub const PUBLIC_DOWNLOAD_DIR: &str = "/storage/emulated/0/Download/Fling";

/// Folder a received file belongs in, by extension.
pub fn received_category(file_name: &str) -> &'static str {
    let ext = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "bmp" | "svg" | "avif" => {
            "Images"
        }
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "3gp" | "m4v" | "ts" => "Videos",
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "aac" | "amr" => "Audio",
        _ => "Documents",
    }
}

/// Create the category folder under `root` and return a collision-free path.
///
/// The file name is sanitised again here because this is the last place before
/// bytes hit the filesystem, whichever upload endpoint produced the name.
pub fn received_path(root: &Path, file_name: &str, categorize: bool) -> Result<PathBuf> {
    let name = sanitize_filename(file_name)?;
    let dir = if categorize {
        root.join(received_category(&name))
    } else {
        root.to_path_buf()
    };
    std::fs::create_dir_all(&dir)?;
    Ok(unique_path(&dir, &name))
}

/// Public download root on Android, if the platform exposes it.
pub fn android_public_root() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        let path = PathBuf::from(PUBLIC_DOWNLOAD_DIR);
        Some(path)
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_cover_media_and_documents() {
        assert_eq!(received_category("IMG_0001.JPG"), "Images");
        assert_eq!(received_category("clip.mov"), "Videos");
        assert_eq!(received_category("song.flac"), "Audio");
        assert_eq!(received_category("invoice.pdf"), "Documents");
        assert_eq!(received_category("no-extension"), "Documents");
        assert_eq!(received_category(".hidden"), "Documents");
    }

    #[test]
    fn paths_are_created_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let first = received_path(dir.path(), "photo.png", true).unwrap();
        assert!(first.ends_with("Images/photo.png"));
        std::fs::write(&first, b"x").unwrap();
        let second = received_path(dir.path(), "photo.png", true).unwrap();
        assert_ne!(first, second);
        assert!(!second.exists());
        assert_eq!(
            second.file_name().and_then(|n| n.to_str()),
            Some("photo (1).png")
        );
    }

    #[test]
    fn flat_layout_is_preserved_when_not_categorised() {
        let dir = tempfile::tempdir().unwrap();
        let path = received_path(dir.path(), "photo.png", false).unwrap();
        assert_eq!(path, dir.path().join("photo.png"));
    }

    #[test]
    fn traversal_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        assert!(received_path(dir.path(), "../escape.txt", true).is_err());
    }
}

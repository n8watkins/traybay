//! Removing a file or folder so the user can get it back: the Recycle Bin on
//! Windows. Traybay ships for Windows only (D46); elsewhere, where only the
//! tests run, it is deleted.

use std::io;
use std::path::Path;

/// Moves `path` (absolute) to the Recycle Bin on Windows; deletes it
/// elsewhere.
pub fn to_recycle_bin(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        crate::win::recycle::to_recycle_bin(path)
    }
    #[cfg(not(windows))]
    {
        if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs only in CI (`CI` set): on Windows it really fills the Recycle
    /// Bin, which a developer's own machine should not get from a test.
    #[test]
    fn a_folder_goes_whole() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Old");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::write(folder.join("sub/a.txt"), b"a").unwrap();
        std::fs::write(folder.join("b.txt"), b"b").unwrap();
        to_recycle_bin(&folder).unwrap();
        assert!(!folder.exists());
        assert!(dir.path().is_dir(), "only the folder goes");
    }
}

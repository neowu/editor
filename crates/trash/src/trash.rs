//! Vendored from trash-rs (MIT, see `LICENSE-MIT`) merged with Zed's fork for returning and restoring
//! trashed items, trimmed to macOS.

use std::path;
use std::path::Path;
use std::path::PathBuf;

use exception::Exception;
use exception::exception;

mod macos;
mod restore;

pub use restore::RestoreException;
pub use restore::TrashItem;

/// Moves `path` to the trash. Symlinks are trashed themselves, not their
/// targets.
pub fn delete_with_info(path: impl AsRef<Path>) -> Result<TrashItem, Exception> {
    macos::delete(&canonicalize_parent(path.as_ref())?)
}

/// Moves `item` back to its original path, failing with [`RestoreException::Collision`] if something
/// exists there.
pub fn restore(item: &TrashItem) -> Result<(), RestoreException> {
    macos::restore(item)
}

/// Makes `path` absolute and resolves symlinks in its parent only.
fn canonicalize_parent(path: &Path) -> Result<PathBuf, Exception> {
    let path = path::absolute(path)
        .map_err(|error| exception!(source = error, "could not make {} absolute", path.display()))?;
    let parent = path.parent().ok_or_else(|| exception!("cannot trash a filesystem root"))?;
    let name = path.file_name().ok_or_else(|| exception!("could not canonicalize {}", path.display()))?;
    let parent = parent
        .canonicalize()
        .map_err(|error| exception!(source = error, "could not canonicalize {}", parent.display()))?;
    Ok(parent.join(name))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix;
    use std::path::PathBuf;

    use exception::Exception;

    use crate::RestoreException;
    use crate::delete_with_info;
    use crate::restore;

    /// Fresh canonical scratch dir, unique per test name; tests remove it on success.
    pub(crate) fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("trash-test-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    // Uses the real system trash.
    #[test]
    fn trash_and_restore_roundtrip() {
        let dir = test_dir("trash_and_restore_roundtrip");
        let file = dir.join("trash-roundtrip.txt");
        fs::write(&file, "content").unwrap();
        let folder = dir.join("trash-roundtrip-dir");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("nested"), "nested").unwrap();
        let link = dir.join("trash-roundtrip-link");
        unix::fs::symlink(&file, &link).unwrap();

        let file_item = delete_with_info(&file).unwrap();
        let folder_item = delete_with_info(&folder).unwrap();
        let link_item = delete_with_info(&link).unwrap();
        assert!(!file.exists() && !folder.exists() && link.symlink_metadata().is_err());

        restore(&link_item).unwrap();
        restore(&folder_item).unwrap();
        assert_eq!(fs::read_link(&link).unwrap(), file);
        assert_eq!(fs::read_to_string(folder.join("nested")).unwrap(), "nested");

        fs::write(&file, "replacement").unwrap();
        let error = restore(&file_item).unwrap_err();
        assert!(matches!(error, RestoreException::Collision(_)), "{error:?}");
        assert_eq!(Exception::from(error).message, format!("{} already exists", file.display()));
        assert_eq!(fs::read_to_string(&file).unwrap(), "replacement");

        fs::remove_file(&file).unwrap();
        restore(&file_item).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "content");
        let error = restore(&file_item).unwrap_err();
        assert!(matches!(error, RestoreException::Other(_)), "{error:?}");
        assert!(Exception::from(error).message.ends_with("is no longer in the trash"));
        fs::remove_dir_all(dir).unwrap();
    }
}

//! Replacing a file as a whole, so nobody ever reads half of it.

use std::path::Path;

use anyhow::Result;

use super::private_file::write_private;

/// Writes the file, creating its folder. The new text is ready beside it before taking its place,
/// under a name of its own: two windows may be saving the same file.
pub fn replace_file(path: &Path, text: &str) -> Result<()> {
    replace(path, |tmp| Ok(std::fs::write(tmp, text)?))
}

/// Like `replace_file`, for a file only this user can read.
pub fn replace_private_file(path: &Path, text: &str) -> Result<()> {
    replace(path, |tmp| write_private(tmp, text))
}

fn replace(path: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let done = write(&tmp).and_then(|_| Ok(std::fs::rename(&tmp, path)?));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_can_save_the_same_file_at_once() {
        let dir = std::env::temp_dir().join(format!("sonda-replace-{}", uuid::Uuid::new_v4()));
        let file = dir.join("a.sql");
        std::thread::scope(|s| {
            for i in 0..8 {
                let file = &file;
                s.spawn(move || {
                    for _ in 0..50 {
                        replace_file(file, &format!("select {i};")).unwrap();
                    }
                });
            }
        });
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("select ") && text.len() == 9, "{text}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_only_for_its_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sonda-replace-{}", uuid::Uuid::new_v4()));
        let file = dir.join("a.json");
        replace_file(&file, "old").unwrap();
        replace_private_file(&file, "new").unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

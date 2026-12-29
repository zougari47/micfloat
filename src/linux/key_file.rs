//! The user's key for the online service, in a file of its own that only the
//! user can read. It is not in the settings file, which people show to
//! others and keep copies of. `src/macos/` uses this file as well.

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

/// The user may read and write, and nobody else may do anything.
const ONLY_THE_USER: u32 = 0o600;

pub struct KeyFile {
    path: PathBuf,
}

impl KeyFile {
    /// The file of this user. Nothing without a config directory.
    pub fn of_user() -> Option<Self> {
        let path = super::config_dir()?.join("micfloat/speechmatics-key");
        Some(Self { path })
    }

    #[cfg(test)]
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The key, if there is one. What goes wrong is told without the key.
    pub fn read(&self) -> Option<String> {
        let key = match fs::read_to_string(&self.path) {
            Ok(key) => key,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    let path = self.path.display();
                    eprintln!("micfloat: could not read {path}: {error}");
                }
                return None;
            }
        };
        // A file that someone made by hand may be open to others.
        let _ = fs::set_permissions(&self.path, Permissions::from_mode(ONLY_THE_USER));
        let key = key.trim();
        (!key.is_empty()).then(|| key.to_owned())
    }

    /// Writes a new file, closed to others from its first moment, and
    /// renames it, so that there is never half a key and never an open one.
    pub fn save(&self, key: &str) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut temporary = self.path.clone().into_os_string();
        temporary.push(format!(".{}.tmp", std::process::id()));
        // What a crash left behind. A new file is wanted for its mode.
        let _ = fs::remove_file(&temporary);
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(ONLY_THE_USER)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(key.as_bytes())?;
                file.write_all(b"\n")?;
                file.sync_all()
            });
        let saved = written.and_then(|()| fs::rename(&temporary, &self.path));
        if saved.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        saved
    }

    /// Takes the key off the disk. Fine if there was none.
    pub fn delete(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory of its own for each test.
    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("micfloat-key-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn mode(path: &std::path::Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_saved_key_is_read_again_and_closed_to_others() {
        let dir = dir("save");
        // The directory does not exist yet.
        let file = KeyFile::at(dir.join("micfloat/speechmatics-key"));
        assert_eq!(file.read(), None);
        file.save("first-key").unwrap();
        assert_eq!(file.read().as_deref(), Some("first-key"));
        assert_eq!(mode(&file.path), 0o600);
        file.save("second-key").unwrap();
        assert_eq!(file.read().as_deref(), Some("second-key"));
        assert_eq!(mode(&file.path), 0o600);
        // No temporary file is left behind.
        let names: Vec<_> = fs::read_dir(dir.join("micfloat"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["speechmatics-key"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_takes_the_key_away_and_may_be_asked_twice() {
        let dir = dir("delete");
        let file = KeyFile::at(dir.join("speechmatics-key"));
        file.save("a-key").unwrap();
        file.delete().unwrap();
        assert_eq!(file.read(), None);
        assert!(!file.path.exists());
        file.delete().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_made_by_hand_is_tidied_and_closed() {
        let dir = dir("by-hand");
        let file = KeyFile::at(dir.join("speechmatics-key"));
        fs::write(&file.path, "  typed-key \n\n").unwrap();
        fs::set_permissions(&file.path, Permissions::from_mode(0o644)).unwrap();
        assert_eq!(file.read().as_deref(), Some("typed-key"));
        assert_eq!(mode(&file.path), 0o600);
        fs::write(&file.path, " \n").unwrap();
        assert_eq!(file.read(), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}

//! The user's key for the online service, in a file of its own. It is not in
//! the settings file, which people show to others and keep copies of.
//!
//! Windows closes the user's profile to other users, and a new file has the
//! rules of its folder. So the file needs no rules of its own.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

pub struct KeyFile {
    path: PathBuf,
}

impl KeyFile {
    /// The file of this user. Nothing without a config directory.
    pub fn of_user() -> Option<Self> {
        let path = super::config_dir()?.join("micfloat\\speechmatics-key");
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
        let key = key.trim();
        (!key.is_empty()).then(|| key.to_owned())
    }

    /// Writes a new file and renames it, so that there is never half a key.
    pub fn save(&self, key: &str) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut temporary = self.path.clone().into_os_string();
        temporary.push(format!(".{}.tmp", std::process::id()));
        let written = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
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

    #[test]
    fn a_saved_key_is_read_again() {
        let dir = dir("save");
        // The directory does not exist yet.
        let file = KeyFile::at(dir.join("micfloat/speechmatics-key"));
        assert_eq!(file.read(), None);
        file.save("first-key").unwrap();
        assert_eq!(file.read().as_deref(), Some("first-key"));
        file.save("second-key").unwrap();
        assert_eq!(file.read().as_deref(), Some("second-key"));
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
    fn a_file_made_by_hand_is_tidied() {
        let dir = dir("by-hand");
        let file = KeyFile::at(dir.join("speechmatics-key"));
        fs::write(&file.path, "  typed-key \n\n").unwrap();
        assert_eq!(file.read().as_deref(), Some("typed-key"));
        fs::write(&file.path, " \n").unwrap();
        assert_eq!(file.read(), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}

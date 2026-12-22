//! What the Models page knows about each model, and what its buttons do.

use std::path::PathBuf;

use iced::futures::channel::mpsc::UnboundedSender;

use super::Message;
use crate::download::{Download, Event, Failure};
use crate::linux;
use crate::models::{self, Model};
use crate::settings::Settings;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Not on the disk, or only the part that an earlier download brought.
    Missing {
        downloaded: u64,
        /// Why the last download failed, in words for the user.
        problem: Option<String>,
    },
    Downloading {
        done: u64,
    },
    Installed,
}

/// A click on a button of a model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Download,
    Cancel,
    Use,
    /// The first click on Delete. `Delete` is the second.
    AskToDelete,
    Delete,
    Keep,
    OpenSource,
}

pub struct Library {
    /// Where the models are. Nothing without a home directory.
    dir: Option<PathBuf>,
    /// One for each model of the catalogue, in its order.
    entries: Vec<Entry>,
    /// The model that the user is asked about before it is deleted.
    asking: Option<usize>,
    disk_use: u64,
    messages: UnboundedSender<Message>,
}

struct Entry {
    status: Status,
    /// The last download, which may still be stopping.
    download: Option<Download>,
    /// Counts the downloads, to tell a late word of an old one.
    run: u32,
}

impl Library {
    /// Looks at the disk. `messages` takes what the downloads report.
    pub fn new(dir: Option<PathBuf>, messages: UnboundedSender<Message>) -> Self {
        let mut library = Self {
            dir,
            entries: Vec::new(),
            asking: None,
            disk_use: 0,
            messages,
        };
        for index in 0..models::ALL.len() {
            let status = library.status_on_disk(index, None);
            library.entries.push(Entry {
                status,
                download: None,
                run: 0,
            });
        }
        library.measure();
        library
    }

    pub fn status(&self, index: usize) -> &Status {
        &self.entries[index].status
    }

    pub fn is_asking(&self, index: usize) -> bool {
        self.asking == Some(index)
    }

    /// The bytes of all models on the disk, whole or not.
    pub fn disk_use(&self) -> u64 {
        self.disk_use
    }

    /// The place in the catalogue of the model that dictation uses, if it is
    /// installed.
    pub fn in_use(&self, settings: &Settings) -> Option<usize> {
        let index = models::ALL
            .iter()
            .position(|model| model.id == settings.model)?;
        (self.entries[index].status == Status::Installed).then_some(index)
    }

    /// Does what a button says. Returns true if the settings changed.
    pub fn act(&mut self, index: usize, action: Action, settings: &mut Settings) -> bool {
        let model = &models::ALL[index];
        // Any other click answers the question with "keep".
        let asked = self.asking.take() == Some(index);
        match (action, &self.entries[index].status) {
            (Action::OpenSource, _) => linux::open_link(model.source),
            (Action::Download, Status::Missing { downloaded, .. }) => {
                let done = *downloaded;
                self.start(index, model, done);
            }
            (Action::Cancel, Status::Downloading { done }) => {
                let downloaded = *done;
                if let Some(download) = &self.entries[index].download {
                    download.cancel();
                }
                self.entries[index].status = Status::Missing {
                    downloaded,
                    problem: None,
                };
            }
            (Action::Use, Status::Installed) => {
                settings.model = model.id.into();
                return true;
            }
            (Action::AskToDelete, Status::Missing { .. } | Status::Installed) => {
                self.asking = Some(index);
            }
            (Action::Delete, Status::Missing { .. } | Status::Installed) if asked => {
                self.delete(index, model);
            }
            // A button that was pressed after its moment had passed.
            _ => {}
        }
        false
    }

    /// Takes in what a download reports. Returns true if the settings changed.
    pub fn hear(&mut self, index: usize, run: u32, event: Event, settings: &mut Settings) -> bool {
        let entry = &mut self.entries[index];
        if run != entry.run || !matches!(entry.status, Status::Downloading { .. }) {
            // A cancelled download saying its last words.
            return false;
        }
        match event {
            Event::Progress(done) => entry.status = Status::Downloading { done },
            Event::Done(result) => {
                entry.download = None;
                let problem = match result {
                    Ok(()) | Err(Failure::Cancelled) => None,
                    Err(failure) => Some(failure.words()),
                };
                self.entries[index].status = self.status_on_disk(index, problem);
                self.measure();
                // The first model is used at once: there is nothing to choose.
                if self.entries[index].status == Status::Installed
                    && self.in_use(settings).is_none()
                {
                    settings.model = models::ALL[index].id.into();
                    return true;
                }
            }
        }
        false
    }

    fn start(&mut self, index: usize, model: &'static Model, done: u64) {
        let Some(dir) = self.dir.clone() else {
            self.entries[index].status = Status::Missing {
                downloaded: 0,
                problem: Some("There is no home directory to keep models in.".into()),
            };
            return;
        };
        let entry = &mut self.entries[index];
        entry.run += 1;
        let run = entry.run;
        let messages = self.messages.clone();
        let report = move |event| {
            // Fails only when the window is gone.
            let _ = messages.unbounded_send(Message::Download(index, run, event));
        };
        entry.download = Some(Download::start(model, dir, entry.download.take(), report));
        entry.status = Status::Downloading { done };
    }

    fn delete(&mut self, index: usize, model: &Model) {
        let Some(dir) = &self.dir else { return };
        if let Some(download) = &self.entries[index].download {
            download.cancel();
        }
        let problem = model.delete(dir).err().map(|error| {
            eprintln!("micfloat-native: could not delete {}: {error}", model.id);
            "The model could not be deleted.".to_owned()
        });
        self.entries[index].status = self.status_on_disk(index, problem);
        self.measure();
    }

    fn status_on_disk(&self, index: usize, problem: Option<String>) -> Status {
        let model = &models::ALL[index];
        match &self.dir {
            Some(dir) if model.is_installed(dir) => Status::Installed,
            Some(dir) => Status::Missing {
                downloaded: model.downloaded(dir),
                problem,
            },
            None => Status::Missing {
                downloaded: 0,
                problem,
            },
        }
    }

    fn measure(&mut self) {
        self.disk_use = self.dir.as_deref().map_or(0, models::disk_use);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::channel::mpsc::unbounded;
    use std::fs;

    /// A directory of models, with the first one installed if asked.
    fn library(name: &str, installed: bool) -> (Library, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "micfloat-library-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        if installed {
            fake_install(&dir, 0);
        }
        let (sender, _) = unbounded();
        (Library::new(Some(dir.clone()), sender), dir)
    }

    /// Files of the right names and sizes, which hold nothing.
    fn fake_install(dir: &std::path::Path, index: usize) {
        let model = &models::ALL[index];
        fs::create_dir_all(model.dir(dir)).unwrap();
        for file in model.files {
            let file_on_disk = fs::File::create(model.dir(dir).join(file.name)).unwrap();
            file_on_disk.set_len(file.size).unwrap();
        }
    }

    const NOTHING: Status = Status::Missing {
        downloaded: 0,
        problem: None,
    };

    #[test]
    fn the_disk_tells_what_is_installed_and_in_use() {
        let (library, dir) = library("disk", true);
        let settings = Settings::default();
        assert_eq!(*library.status(0), Status::Installed);
        assert_eq!(*library.status(1), NOTHING);
        assert_eq!(library.in_use(&settings), Some(0));
        assert_eq!(library.disk_use(), models::ALL[0].size());
        fs::remove_dir_all(&dir).unwrap();

        let (library, dir) = self::library("disk-empty", false);
        assert_eq!(*library.status(0), NOTHING);
        assert_eq!(library.in_use(&settings), None);
        assert_eq!(library.disk_use(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_asks_once_and_any_other_click_keeps_the_model() {
        let (mut library, dir) = library("delete", true);
        let mut settings = Settings::default();
        // Delete without the question does nothing.
        assert!(!library.act(0, Action::Delete, &mut settings));
        assert_eq!(*library.status(0), Status::Installed);

        library.act(0, Action::AskToDelete, &mut settings);
        assert!(library.is_asking(0));
        library.act(0, Action::Keep, &mut settings);
        assert!(!library.is_asking(0));
        library.act(0, Action::Delete, &mut settings);
        assert_eq!(*library.status(0), Status::Installed);

        library.act(0, Action::AskToDelete, &mut settings);
        assert!(!library.act(0, Action::Delete, &mut settings));
        assert_eq!(*library.status(0), NOTHING);
        assert!(!models::ALL[0].dir(&dir).exists());
        assert_eq!(library.disk_use(), 0);
        // The choice stays, but no model is in use now.
        assert_eq!(settings, Settings::default());
        assert_eq!(library.in_use(&settings), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_download_shows_its_progress_and_its_end() {
        let (mut library, dir) = library("download", true);
        let mut settings = Settings::default();
        // As `start` leaves it, without the thread.
        library.entries[1].run = 1;
        library.entries[1].status = Status::Downloading { done: 0 };

        assert!(!library.hear(1, 1, Event::Progress(5), &mut settings));
        assert_eq!(*library.status(1), Status::Downloading { done: 5 });
        // Deleting waits until the download is stopped.
        library.act(1, Action::AskToDelete, &mut settings);
        assert!(!library.is_asking(1));

        let failed = Event::Done(Err(Failure::Network("details".into())));
        assert!(!library.hear(1, 1, failed, &mut settings));
        let Status::Missing { problem, .. } = library.status(1) else {
            panic!("the download still runs");
        };
        assert!(
            problem
                .as_deref()
                .is_some_and(|words| !words.contains("details"))
        );

        library.entries[1].run = 2;
        library.entries[1].status = Status::Downloading { done: 0 };
        fake_install(&dir, 1);
        // An older download has nothing to say any more.
        assert!(!library.hear(1, 1, Event::Done(Ok(())), &mut settings));
        assert_eq!(*library.status(1), Status::Downloading { done: 0 });
        // Another model is in use, so this one waits for "Use".
        assert!(!library.hear(1, 2, Event::Done(Ok(())), &mut settings));
        assert_eq!(*library.status(1), Status::Installed);
        assert_eq!(library.in_use(&settings), Some(0));
        assert!(library.act(1, Action::Use, &mut settings));
        assert_eq!(library.in_use(&settings), Some(1));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cancel_stops_at_once_and_ignores_the_last_words() {
        let (mut library, dir) = library("cancel", false);
        let mut settings = Settings::default();
        library.entries[0].run = 1;
        library.entries[0].status = Status::Downloading { done: 7 };
        library.act(0, Action::Cancel, &mut settings);
        let stopped = Status::Missing {
            downloaded: 7,
            problem: None,
        };
        assert_eq!(*library.status(0), stopped);
        library.hear(0, 1, Event::Progress(9), &mut settings);
        library.hear(0, 1, Event::Done(Err(Failure::Cancelled)), &mut settings);
        assert_eq!(*library.status(0), stopped);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_first_model_is_used_as_soon_as_it_is_there() {
        let (mut library, dir) = library("first", false);
        let mut settings = Settings::default();
        library.entries[1].run = 1;
        library.entries[1].status = Status::Downloading { done: 0 };
        fake_install(&dir, 1);
        assert!(library.hear(1, 1, Event::Done(Ok(())), &mut settings));
        assert_eq!(settings.model, models::ALL[1].id);
        assert_eq!(library.in_use(&settings), Some(1));
        fs::remove_dir_all(&dir).unwrap();
    }
}

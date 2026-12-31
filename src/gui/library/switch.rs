//! Which library is open, which can change while the app runs.

use std::{path::{self, Path, PathBuf}, sync::{Arc, Mutex}};

use dioxus::{core::spawn_forever, prelude::*};

use super::{LibrarySettings, SharedLibrary, lock};
use crate::{
    app_data::{KnownLibrary, Libraries, Settings},
    artwork::Thumbnails,
    gui::{
        Remote,
        components::notices::NoticeList,
        navigation::Tab,
        pages::sorting::SavedSorts,
        playlists::PlaylistFilter,
    },
    history::History,
    library::{Library, ProblemGroup},
    player::Command,
    playlist::PlaylistFile,
    query::QueryFile,
    scanned_library::ScannedLibrary,
    storage,
};

/// The library that is open, as the interface has it. Cheap to clone.
#[derive(Clone)]
pub(crate) struct LibrarySession {
    pub(crate) library: SharedLibrary,
    pub(crate) root: Arc<Path>,
    /// Libraries are only renamed while closed, so it doesn't change.
    pub(crate) name: Arc<str>,
    /// The directory of the library's playlists, which also has their images.
    pub(crate) playlists: Arc<Path>,
    /// The directory of the library's queries, which also has their images.
    pub(crate) queries: Arc<Path>,
    /// The thumbnails of the library's images, in its data directory.
    pub(crate) thumbnails: Thumbnails,
    /// The library's own settings, rather than those shared between libraries.
    pub(crate) settings: LibrarySettings,
    /// The tab that was open last, which the library opens on.
    pub(crate) tab: Tab,
    pub(crate) sorts: SavedSorts,
    /// The filter last chosen in the Playlists tab.
    pub(crate) playlist_filter: PlaylistFilter,
}

impl LibrarySession {
    /// The library, with the interface's own connection to its history, which should be attached,
    /// and its name, if the app knows it. Its settings are read, so this never runs in a UI task.
    pub(crate) fn open(
        library: Library,
        history: History,
        known: Option<KnownLibrary>,
    ) -> Result<Self, storage::Error> {
        let root: Arc<Path> = library.root().into();
        let name = match known {
            Some(known) => known.name().into(),
            None => KnownLibrary::default_name(&root).into(),
        };
        let playlists = PlaylistFile::dir(library.data_dir()).into();
        let queries = QueryFile::dir(library.data_dir()).into();
        let thumbnails = library.thumbnails().clone();
        let mut settings = Settings::open_library(library.data_dir())?;
        let (tab, sorts) = (Tab::load(&mut settings), SavedSorts::load(&mut settings));
        let playlist_filter = PlaylistFilter::load(&mut settings);
        Ok(LibrarySession {
            library: SharedLibrary::new(library, history),
            root,
            name,
            playlists,
            queries,
            thumbnails,
            settings: LibrarySettings::new(settings),
            tab,
            sorts,
            playlist_filter,
        })
    }
}

/// The same session, rather than another of the same library, which has connections of its own.
impl PartialEq for LibrarySession {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
    }
}

/// Which library is open, if any, and the libraries that the app knows. Opening or closing one
/// changes it for the player core too. Its tasks belong to the whole app, rather than whatever
/// started them, which opening or closing a library can remove. Cheap to copy.
#[derive(Clone, Copy)]
pub(crate) struct LibrarySwitch {
    open: Signal<Option<LibrarySession>>,
    /// The root of a library that is being opened and scanned.
    opening: Signal<Option<PathBuf>>,
    /// Only used on blocking threads.
    libraries: CopyValue<Arc<Mutex<Libraries>>>,
    /// Increases whenever a library is added, renamed or forgotten, so that what lists them reads
    /// them again.
    revision: Signal<u64>,
    /// Whether the library that is open is being rescanned.
    rescanning: Signal<bool>,
    /// Increases whenever a library has been scanned, which is when it's opened or rescanned, so
    /// that what shows it reads it again, and its images aren't mistaken for older ones or another
    /// library's.
    scans: Signal<u64>,
    remote: Remote,
    notices: NoticeList,
}

impl LibrarySwitch {
    /// Starts with `open`, which the player core must have open too.
    pub(crate) fn new(
        open: Option<LibrarySession>,
        libraries: Arc<Mutex<Libraries>>,
        remote: Remote,
        notices: NoticeList,
    ) -> Self {
        LibrarySwitch {
            open: Signal::new(open),
            opening: Signal::new(None),
            libraries: CopyValue::new(libraries),
            revision: Signal::new(0),
            rescanning: Signal::new(false),
            scans: Signal::new(0),
            remote,
            notices,
        }
    }

    /// Whether the library that is open is being rescanned.
    pub(crate) fn rescanning(self) -> bool {
        (self.rescanning)()
    }

    /// How many times libraries have been scanned since the app started, which changes whenever one
    /// is opened or rescanned.
    pub(crate) fn scans(self) -> u64 {
        (self.scans)()
    }

    /// Rebuilds the database of the library that is open from its files, in the background, as
    /// opening it does, and tells the user of any problems. The player core is unaffected, as the
    /// queue holds what it read.
    pub(crate) fn rescan(mut self) {
        let Some(session) = self.open.peek().clone() else { return };
        if *self.rescanning.peek() {
            return;
        }
        self.rescanning.set(true);
        let mut notices = self.notices;
        // Not in the caller's scope, in case the library is closed meanwhile.
        spawn_forever(async move {
            let rescanned = session.library.query(Library::rescan).await;
            self.rescanning.set(false);
            match rescanned {
                Ok(report) => {
                    print!("{report}");
                    notices.info("library rescanned".to_owned());
                    notices.scan_problems(&ProblemGroup::group(&report.problems));
                    self.scans += 1;
                },
                Err(error) => notices.error(format!("can't rescan the library: {error}")),
            }
        });
    }

    /// Reads whether libraries have been added, renamed or forgotten, so that the caller, such as a
    /// resource's closure, runs again when they are.
    pub(crate) fn track(self) {
        (self.revision)();
    }

    /// The libraries that the app knows, by path.
    pub(crate) async fn known(self) -> Result<Vec<KnownLibrary>, String> {
        let libraries = Arc::clone(&self.libraries.read());
        let known = tokio::task::spawn_blocking(move || lock(&libraries).all()).await;
        match known {
            Ok(Ok(known)) => Ok(known),
            Ok(Err(error)) => Err(format!("can't read the libraries: {error}")),
            Err(_) => Err("reading the libraries stopped unexpectedly".to_owned()),
        }
    }

    /// Names the library at `root`, which isn't open, or without a name, calls it by its directory's
    /// name again.
    pub(crate) async fn rename(mut self, root: PathBuf, name: String) -> Result<(), String> {
        let libraries = Arc::clone(&self.libraries.read());
        let renamed = tokio::task::spawn_blocking(move || lock(&libraries).rename(&root, Some(&name))).await;
        match renamed {
            Ok(Ok(())) => {
                self.revision += 1;
                Ok(())
            },
            Ok(Err(error)) => Err(format!("can't rename the library: {error}")),
            Err(_) => Err("renaming the library stopped unexpectedly".to_owned()),
        }
    }

    /// Opens the library at `dir`, adding it if it's new. Only an absolute path is kept, so that it
    /// can be reopened from anywhere, but it isn't canonicalised.
    pub(crate) fn add(self, dir: &Path) {
        match path::absolute(dir) {
            Ok(root) => self.open(root),
            Err(error) => {
                let mut notices = self.notices;
                notices.error(format!("can't add the library at {}: {error}", dir.display()));
            },
        }
    }

    /// Forgets the library at `root`, which isn't open, in the background. If `delete`, its files
    /// are deleted too, which are its `.music-player` directory, but nothing else in it.
    pub(crate) fn forget(mut self, root: PathBuf, delete: bool) {
        let libraries = Arc::clone(&self.libraries.read());
        let mut notices = self.notices;
        // Not in the caller's scope, such as a popup's, which can go before this finishes.
        spawn_forever(async move {
            let shown = root.display().to_string();
            let forgotten = tokio::task::spawn_blocking(move || -> Result<(), storage::Error> {
                // Deleted first, so that a library whose files can't be deleted is still listed.
                if delete {
                    Library::delete_data(&root)?;
                }
                Ok(lock(&libraries).remove(&root)?)
            }).await;
            let verb = if delete { "delete" } else { "remove" };
            match forgotten {
                Ok(Ok(())) => {},
                Ok(Err(error)) => notices.error(format!("can't {verb} the library at {shown}: {error}")),
                Err(_) => notices.error(format!("trying to {verb} the library at {shown} stopped unexpectedly")),
            }
            self.revision += 1;
        });
    }

    /// The library that is open, if any.
    pub(crate) fn current(self) -> Option<LibrarySession> {
        (self.open)()
    }

    /// The root of a library that is being opened, if any.
    pub(crate) fn opening(self) -> Option<PathBuf> {
        (self.opening)()
    }

    /// Opens and scans the library at `root`, which must be absolute, in the background, and records
    /// it as open. Any library that is open is closed first.
    pub(crate) fn open(mut self, root: PathBuf) {
        let was_open = self.close_now();
        self.opening.set(Some(root.clone()));
        let libraries = Arc::clone(&self.libraries.read());
        let mut notices = self.notices;
        // Not in the caller's scope, such as the library's row, which can go before this finishes.
        spawn_forever(async move {
            let shown = root.display().to_string();
            let opened = tokio::task::spawn_blocking(move || -> Result<_, storage::Error> {
                // Cleared first, so that a library that can't be opened isn't reopened at startup.
                if was_open {
                    lock(&libraries).clear_open()?;
                }
                // Not locked while scanning, so that the libraries can still be read.
                let ScannedLibrary { library, history, player, report } = ScannedLibrary::open(&root)?;
                let known = {
                    let mut libraries = lock(&libraries);
                    libraries.set_open(&root)?;
                    libraries.get(&root)?
                };
                Ok((LibrarySession::open(library, history, known)?, player, report))
            }).await;
            self.opening.set(None);
            match opened {
                Ok(Ok((session, player, report))) => {
                    print!("{report}");
                    notices.scan_problems(&ProblemGroup::group(&report.problems));
                    self.remote.send(Command::OpenLibrary(Box::new(player)));
                    self.scans += 1;
                    self.open.set(Some(session));
                    // It may have been added.
                    self.revision += 1;
                },
                Ok(Err(error)) => notices.error(format!("can't open the library at {shown}: {error}")),
                Err(_) => notices.error(format!("opening the library at {shown} stopped unexpectedly")),
            }
        });
    }

    /// Closes the library that is open, if any, saving its queue and stopping playback, and records
    /// that none is open.
    pub(crate) fn close(mut self) {
        if !self.close_now() {
            return;
        }
        let libraries = Arc::clone(&self.libraries.read());
        let mut notices = self.notices;
        // Not in the caller's scope, such as the settings row, which goes with the library.
        spawn_forever(async move {
            let cleared = tokio::task::spawn_blocking(move || lock(&libraries).clear_open()).await;
            match cleared {
                Ok(Ok(())) => {},
                Ok(Err(error)) => notices.error(format!("can't save that no library is open: {error}")),
                Err(_) => notices.error("saving that no library is open stopped unexpectedly".to_owned()),
            }
        });
    }

    /// Closes the library that is open, if any, in the interface and the player core, but not in the
    /// libraries that the app knows. The interface goes without one first, so that what showed it is
    /// gone before another's replaces it. Returns whether one was open.
    fn close_now(&mut self) -> bool {
        if self.open.peek().is_none() {
            return false;
        }
        self.remote.send(Command::CloseLibrary);
        self.open.set(None);
        true
    }
}

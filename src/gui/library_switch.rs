//! Which library is open, which can change while the app runs.

use std::{path::{Path, PathBuf}, sync::{Arc, Mutex}};

use dioxus::prelude::*;

use super::{Remote, library::{SharedLibrary, lock}, notices::NoticeList};
use crate::{app_data::Libraries, history::History, library::Library, player::Command, playlist::PlaylistFile, query::QueryFile, scanned_library::ScannedLibrary, storage};

/// The library that is open, as the interface has it. Cheap to clone.
#[derive(Clone)]
pub(super) struct LibrarySession {
    pub(super) library: SharedLibrary,
    pub(super) root: Arc<Path>,
    /// The directory of the library's playlists, which also has their images.
    pub(super) playlists: Arc<Path>,
    /// The directory of the library's queries, which also has their images.
    pub(super) queries: Arc<Path>,
}

impl LibrarySession {
    /// The library, with the interface's own connection to its history, which should be attached.
    pub(super) fn new(library: Library, history: History) -> Self {
        let root = library.root().into();
        let playlists = PlaylistFile::dir(library.data_dir()).into();
        let queries = QueryFile::dir(library.data_dir()).into();
        LibrarySession { library: SharedLibrary::new(library, history), root, playlists, queries }
    }
}

/// The same session, rather than another of the same library, which has connections of its own.
impl PartialEq for LibrarySession {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
    }
}

/// Which library is open, if any, and the libraries that the app knows. Opening or closing one
/// changes it for the player core too. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct LibrarySwitch {
    open: Signal<Option<LibrarySession>>,
    /// The root of a library that is being opened and scanned.
    opening: Signal<Option<PathBuf>>,
    /// Only used on blocking threads.
    libraries: CopyValue<Arc<Mutex<Libraries>>>,
    remote: Remote,
    notices: NoticeList,
}

impl LibrarySwitch {
    /// Starts with `open`, which the player core must have open too.
    pub(super) fn new(
        open: Option<LibrarySession>,
        libraries: Arc<Mutex<Libraries>>,
        remote: Remote,
        notices: NoticeList,
    ) -> Self {
        LibrarySwitch {
            open: Signal::new(open),
            opening: Signal::new(None),
            libraries: CopyValue::new(libraries),
            remote,
            notices,
        }
    }

    /// The library that is open, if any.
    pub(super) fn current(self) -> Option<LibrarySession> {
        (self.open)()
    }

    /// The root of a library that is being opened, if any.
    pub(super) fn opening(self) -> Option<PathBuf> {
        (self.opening)()
    }

    /// Opens and scans the library at `root`, which must be absolute, in the background, and records
    /// it as open. Any library that is open is closed first.
    #[expect(dead_code, reason = "the library selection screen will open libraries")]
    pub(super) fn open(mut self, root: PathBuf) {
        let was_open = self.close_now();
        self.opening.set(Some(root.clone()));
        let libraries = Arc::clone(&self.libraries.read());
        let mut notices = self.notices;
        spawn(async move {
            let shown = root.display().to_string();
            let opened = tokio::task::spawn_blocking(move || -> Result<_, storage::Error> {
                let mut libraries = lock(&libraries);
                // Cleared first, so that a library that can't be opened isn't reopened at startup.
                if was_open {
                    libraries.clear_open()?;
                }
                let scanned = ScannedLibrary::open(&root)?;
                libraries.set_open(&root)?;
                Ok(scanned)
            }).await;
            self.opening.set(None);
            match opened {
                Ok(Ok(ScannedLibrary { library, history, player, report })) => {
                    print!("{report}");
                    self.remote.send(Command::OpenLibrary(Box::new(player)));
                    self.open.set(Some(LibrarySession::new(library, history)));
                },
                Ok(Err(error)) => notices.error(format!("can't open the library at {shown}: {error}")),
                Err(_) => notices.error(format!("opening the library at {shown} stopped unexpectedly")),
            }
        });
    }

    /// Closes the library that is open, if any, saving its queue and stopping playback, and records
    /// that none is open.
    #[expect(dead_code, reason = "Close Library will close libraries")]
    pub(super) fn close(mut self) {
        if !self.close_now() {
            return;
        }
        let libraries = Arc::clone(&self.libraries.read());
        let mut notices = self.notices;
        spawn(async move {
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

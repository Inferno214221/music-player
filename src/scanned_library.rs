//! A library opened and scanned, with what the player core and the interface each need of it.

use std::path::Path;

use crate::{history::History, library::{Library, ScanReport}, player::OpenLibrary, state::State, storage::Error};

/// A library that has been opened and scanned, to be split between the player core and the
/// interface.
pub struct ScannedLibrary {
    /// For the interface, with the history attached, so that it can sort by recent plays.
    pub library: Library,
    /// The interface's own connection to the history, as the core writes through another.
    pub history: History,
    /// For the player core, with the library's saved queue.
    pub player: OpenLibrary,
    pub report: ScanReport,
}

impl ScannedLibrary {
    /// Opens the library at `root`, which must be absolute, and scans it. This is slow, so it never
    /// runs in a UI task.
    pub fn open(root: &Path) -> Result<Self, Error> {
        let mut library = Library::open(root)?;
        let report = library.rescan()?;
        let mut state = State::open(library.data_dir())?;
        let saved = state.load(&mut library)?;
        let player_history = History::open(library.data_dir())?;
        let player = OpenLibrary { root: root.into(), history: player_history, state, saved };
        let history = History::open(library.data_dir())?;
        library.attach_history()?;
        Ok(ScannedLibrary { library, history, player, report })
    }
}

#[cfg(test)]
mod tests {
    use super::ScannedLibrary;
    use crate::fixture::Fixture;

    #[test]
    fn opens_and_scans_the_library_for_both() {
        let fixture = Fixture::new();
        fixture.track("A/X/1.flac", &[]).write("A/X/X.m3u", "1.flac");
        let mut scanned = ScannedLibrary::open(fixture.music.path()).unwrap();
        assert!(scanned.report.problems.is_empty());
        assert_eq!(&*scanned.player.root, fixture.music.path());
        assert!(scanned.player.saved.queue.entries().is_empty());
        assert_eq!(scanned.library.artists().unwrap().len(), 1);
        assert!(scanned.library.attach_history().is_err(), "it's already attached");
    }

    #[test]
    fn a_missing_library_is_an_error() {
        let fixture = Fixture::new();
        assert!(ScannedLibrary::open(&fixture.data.path().join("missing")).is_err());
    }
}

//! A playlist opened in the sidebar in place of the queue, so that it can be built and edited there.
//! While one is open, the player's queue is its tracks, and the real queue is aside. Each change is
//! written to the playlist's file, then the player's queue is rebuilt from it.

use std::{collections::HashMap, sync::Arc};

use dioxus::{core::spawn_forever, prelude::*};

use crate::gui::{Remote, components::notices::NoticeList, library::SharedLibrary};
use crate::{
    library::Library,
    player::Command,
    playlist::{EntryRef, PlaylistFile, PlaylistKind, PlaylistName, Removal},
    queue::{Enqueue, Entry, EntryId, Play},
    storage,
};

/// The open playlist, and what the queue's entries stand for in it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Opened {
    pub(crate) file: PlaylistFile,
    pub(crate) name: PlaylistName,
    pub(crate) kind: PlaylistKind,
    /// The playlist's entry for each track of each of the queue's entries.
    entries: HashMap<EntryId, Vec<EntryRef>>,
}

impl Opened {
    /// The playlist's entry for a track of one of the queue's entries.
    pub(crate) fn entry(&self, id: EntryId, track: usize) -> Option<&EntryRef> {
        self.entries.get(&id)?.get(track)
    }

    /// What removing one of the queue's entries removes from the playlist: a List's track, or a
    /// Set's album.
    pub(crate) fn removal(&self, entry: &Entry) -> Option<Removal> {
        match self.kind {
            PlaylistKind::List => self.entry(entry.id(), 0).cloned().map(Removal::Entry),
            PlaylistKind::Set => Some(Removal::Album(entry.tracks()[0].album_dir().clone())),
        }
    }
}

/// Opens, rebuilds and closes the sidebar's playlist. Cheap to copy.
#[derive(Clone, Copy)]
pub(crate) struct SidebarPlaylist {
    opened: Signal<Option<Opened>>,
    library: CopyValue<SharedLibrary>,
    remote: Remote,
    notices: NoticeList,
}

impl SidebarPlaylist {
    pub(crate) fn new(library: SharedLibrary, remote: Remote, notices: NoticeList) -> Self {
        SidebarPlaylist {
            opened: Signal::new(None),
            library: CopyValue::new(library),
            remote,
            notices,
        }
    }

    pub(crate) fn opened(self) -> Option<Opened> {
        self.opened.read().clone()
    }

    /// The open playlist's file, without following it.
    pub(crate) fn file(self) -> Option<PlaylistFile> {
        self.opened.peek().as_ref().map(|opened| opened.file.clone())
    }

    /// The open playlist's entry that the start of one of the queue's entries stands for, without
    /// following it.
    pub(crate) fn entry(self, id: EntryId) -> Option<EntryRef> {
        self.opened.peek().as_ref()?.entry(id, 0).cloned()
    }

    /// Opens a playlist, putting the queue aside, or else closing the playlist that was open.
    pub(crate) fn open(self, file: PlaylistFile) {
        self.rebuild(file, Command::SetAside);
    }

    /// Reads the open playlist again, after a change to it or another, keeping the current track
    /// playing if it is still there. If it can't be read, such as once it is deleted, it is
    /// closed.
    pub(crate) fn refresh(self) {
        let Some(file) = self.file() else { return };
        self.rebuild(file, Command::Replace);
    }

    /// Follows the open playlist to its new file, once it is renamed.
    pub(crate) fn renamed(mut self, from: &PlaylistFile, to: PlaylistFile) {
        if let Some(opened) = self.opened.write().as_mut().filter(|opened| opened.file == *from) {
            opened.file = to;
        }
    }

    /// Brings the queue back.
    pub(crate) fn close(mut self) {
        if self.opened.peek().is_some() {
            self.remote.send(Command::BringBack);
            self.opened.set(None);
        }
    }

    /// Reads a playlist, then gives its tracks to the player with `command`. This continues even
    /// if what asked closes.
    fn rebuild(self, file: PlaylistFile, command: fn(Vec<Entry>) -> Command) {
        let library = self.library.read().clone();
        let SidebarPlaylist { mut opened, remote, mut notices, .. } = self;
        spawn_forever(async move {
            let read = file.clone();
            match library.query(move |library| build(&read, library)).await {
                Ok(Built { name, kind, entries, refs }) => {
                    remote.send(command(entries));
                    opened.set(Some(Opened { file, name, kind, entries: refs }));
                },
                Err(error) => {
                    notices.error(format!("can't open the playlist in the sidebar: {error}"));
                    self.close();
                },
            }
        });
    }
}

/// The player's entries for a playlist, and the playlist's entries that they stand for.
struct Built {
    name: PlaylistName,
    kind: PlaylistKind,
    entries: Vec<Entry>,
    refs: HashMap<EntryId, Vec<EntryRef>>,
}

/// Reads a playlist's tracks, leaving out those that aren't in the library. A List has an entry
/// for each track. A Set has one for each album, like a queued album, but with only its own tracks.
fn build(file: &PlaylistFile, library: &mut Library) -> Result<Built, storage::Error> {
    let (playlist, _) = file.read(library)?;
    let kind = playlist.kind();
    let tracks: Vec<(EntryRef, Arc<Play>)> = playlist.entries().iter()
        .zip(playlist.entry_tracks(library)?)
        .enumerate()
        .filter_map(|(index, (path, track))| Some((EntryRef { index, path: path.clone() }, track?)))
        .collect();

    let groups: Vec<&[(EntryRef, Arc<Play>)]> = match kind {
        PlaylistKind::List => tracks.chunks(1).collect(),
        PlaylistKind::Set => tracks.chunk_by(|(_, a), (_, b)| a.album_dir() == b.album_dir()).collect(),
    };
    let mut entries = Vec::new();
    let mut refs = HashMap::new();
    for group in groups {
        let first = &group[0].1;
        let item = match kind {
            PlaylistKind::List => Enqueue::Track(first.path().clone()),
            PlaylistKind::Set => Enqueue::Album(first.album_dir().clone()),
        };
        let plays = group.iter().map(|(_, track)| Arc::clone(track)).collect();
        if let Some(entry) = Entry::new(item, plays) {
            refs.insert(entry.id(), group.iter().map(|(entry, _)| entry.clone()).collect());
            entries.push(entry);
        }
    }
    Ok(Built { name: playlist.name().clone(), kind, entries, refs })
}

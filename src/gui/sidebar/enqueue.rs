use dioxus::{core::spawn_forever, prelude::*};

use super::playlist::SidebarPlaylist;
use crate::gui::{
    Remote,
    components::{item_menu::{Target, added_text}, notices::NoticeList},
    library::SharedLibrary,
    playlists::PlaylistChanges,
};
use crate::{
    player::Command,
    playlist::{Added, EntryRef, PlaylistError, PlaylistFile, PlaylistKind},
    queue::{Enqueue, Entry, EntryId},
};

/// Adds items from the library to the queue, or to the playlist open in its place. Cheap to copy.
#[derive(Clone, Copy)]
pub(crate) struct Enqueuer {
    library: CopyValue<SharedLibrary>,
    remote: Remote,
    notices: NoticeList,
    sidebar_playlist: SidebarPlaylist,
    changes: PlaylistChanges,
}

impl Enqueuer {
    pub(crate) fn new(
        library: SharedLibrary,
        remote: Remote,
        notices: NoticeList,
        sidebar_playlist: SidebarPlaylist,
        changes: PlaylistChanges,
    ) -> Self {
        Enqueuer { library: CopyValue::new(library), remote, notices, sidebar_playlist, changes }
    }

    /// What Enqueue is called: "Add to …" while a playlist is open. The caller follows the open
    /// playlist.
    pub(crate) fn enqueue_label(self) -> String {
        match self.sidebar_playlist.opened() {
            Some(opened) => format!("Add to \"{}\"", opened.name),
            None => "Enqueue".to_owned(),
        }
    }

    /// The title of a row that adds its item when clicked. The caller follows the open playlist.
    pub(crate) fn add_title(self) -> String {
        match self.sidebar_playlist.opened() {
            Some(opened) => format!("Add to \"{}\"", opened.name),
            None => "Add to Queue".to_owned(),
        }
    }

    /// What Shuffle is called: "Shuffle into …" while a List is open. `None` while a Set is open,
    /// as its order is its own. The caller follows the open playlist.
    pub(crate) fn shuffle_label(self) -> Option<String> {
        match self.sidebar_playlist.opened() {
            Some(opened) if opened.kind == PlaylistKind::Set => None,
            Some(opened) => Some(format!("Shuffle into \"{}\"", opened.name)),
            None => Some("Shuffle".to_owned()),
        }
    }

    /// Adds an item to the end of the queue, or of the open playlist. Its tracks are read in the
    /// background, which continues even if the page that asked is closed.
    pub(crate) fn push(self, item: Enqueue) {
        self.insert(item, None);
    }

    /// Adds an item before one of the queue's entries, or to the end, as dropping it on the queue
    /// does. While a playlist is open, it goes before the playlist's entry that the queue's entry
    /// stands for.
    pub(crate) fn insert(self, item: Enqueue, next: Option<EntryId>) {
        match self.sidebar_playlist.file() {
            Some(file) => {
                let next = next.and_then(|id| self.sidebar_playlist.entry(id));
                self.add_to(file, item, next);
            },
            None => self.enqueue(item, next),
        }
    }

    fn enqueue(self, item: Enqueue, next: Option<EntryId>) {
        let library = self.library.read().clone();
        let Enqueuer { remote, mut notices, .. } = self;
        spawn_forever(async move {
            match library.query(move |library| Entry::resolve(item, library)).await {
                Ok((entry, warnings)) => {
                    for warning in warnings {
                        notices.warn(warning.to_string());
                    }
                    match entry {
                        Some(entry) => remote.send(Command::Enqueue(entry, next)),
                        None => notices.warn("nothing was queued, because it has no tracks".to_owned()),
                    }
                },
                Err(error) => notices.error(error.to_string()),
            }
        });
    }

    /// Adds the item's tracks to the playlist's file, before an entry or at the end, which the
    /// sidebar then follows. A notice is only shown if some weren't added.
    fn add_to(self, file: PlaylistFile, item: Enqueue, next: Option<EntryRef>) {
        let library = self.library.read().clone();
        let Enqueuer { changes, mut notices, .. } = self;
        spawn_forever(async move {
            let added = library.query(move |library| -> Result<_, PlaylistError> {
                let tracks = Target::Item(item).into_tracks(library)?;
                if tracks.is_empty() {
                    return Ok(None);
                }
                let given = tracks.len();
                let added = match &next {
                    Some(next) => file.insert(tracks, next, library)?,
                    None => file.add(tracks, library)?,
                };
                Ok(Some((added, given)))
            }).await;
            match added {
                Ok(added) => {
                    changes.changed();
                    if !matches!(added, Some((Added { count, .. }, given)) if count == given) {
                        notices.info(added_text(added));
                    }
                },
                Err(error) => notices.error(format!("can't add to the playlist: {error}")),
            }
        });
    }
}

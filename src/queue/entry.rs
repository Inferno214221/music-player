use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

use super::{Enqueue, Play, Resolved, Warning};
use crate::{library::Library, storage::Error};

/// Identifies an entry while the app is running, wherever it moves within the queue.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct EntryId(u64);

impl EntryId {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        EntryId(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    pub fn number(self) -> u64 {
        self.0
    }
}

/// An item with the tracks it yielded when it was queued, and a cursor over them. Never empty.
#[derive(Debug, Clone)]
pub struct Entry {
    id: EntryId,
    item: Arc<Enqueue>,
    tracks: Arc<[Arc<Play>]>,
    cursor: usize,
}

impl Entry {
    /// The entry, which is `None` if the item has no tracks, and any problems that didn't stop it
    /// being queued.
    pub fn resolve(
        item: Enqueue,
        library: &mut Library,
    ) -> Result<(Option<Self>, Vec<Warning>), Error> {
        let Resolved { tracks, warnings } = item.resolve(library)?;
        Ok((Self::new(item, tracks), warnings))
    }

    /// An entry with tracks that were already resolved. Returns `None` if there aren't any.
    pub fn new(item: Enqueue, tracks: Vec<Arc<Play>>) -> Option<Self> {
        (!tracks.is_empty()).then(|| Entry {
            id: EntryId::new(),
            item: Arc::new(item),
            tracks: tracks.into(),
            cursor: 0,
        })
    }

    pub fn id(&self) -> EntryId {
        self.id
    }

    pub fn item(&self) -> &Enqueue {
        &self.item
    }

    pub fn tracks(&self) -> &[Arc<Play>] {
        &self.tracks
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The track at the cursor.
    pub fn current(&self) -> &Arc<Play> {
        &self.tracks[self.cursor]
    }

    /// The track that `advance` would move to.
    pub fn peek(&self) -> Option<&Arc<Play>> {
        self.tracks.get(self.cursor + 1)
    }

    /// Moves the cursor forward, returning whether there was a track to move to.
    pub fn advance(&mut self) -> bool {
        self.select(self.cursor + 1)
    }

    /// Moves the cursor back, returning whether there was a track to move to.
    pub fn back(&mut self) -> bool {
        self.cursor.checked_sub(1).is_some_and(|index| self.select(index))
    }

    /// Moves the cursor to a track, returning whether it exists.
    pub fn select(&mut self, index: usize) -> bool {
        let exists = index < self.tracks.len();
        if exists {
            self.cursor = index;
        }
        exists
    }

    pub(super) fn select_last(&mut self) {
        self.cursor = self.tracks.len() - 1;
    }

    /// Removes a track, which mustn't be its only one, so that it's never empty. The cursor stays
    /// on the same track, or if that was removed, the one after, or else the new last. Returns
    /// whether the track was at the cursor.
    pub(super) fn remove_track(&mut self, index: usize) -> bool {
        debug_assert!(self.tracks.len() > 1, "an entry is never empty");
        let mut tracks = self.tracks.to_vec();
        tracks.remove(index);
        self.tracks = tracks.into();
        let at_cursor = index == self.cursor;
        if index < self.cursor {
            self.cursor -= 1;
        }
        self.cursor = self.cursor.min(self.tracks.len() - 1);
        at_cursor
    }

    /// An entry for each track, in this order.
    pub(super) fn decompose(&self) -> impl Iterator<Item = Entry> {
        self.tracks.iter().map(|track| Entry {
            id: EntryId::new(),
            item: Arc::new(Enqueue::Track(track.path().clone())),
            tracks: [Arc::clone(track)].into(),
            cursor: 0,
        })
    }
}

mod enqueue;
mod entry;
mod play;

#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use enqueue::{Enqueue, Modifier, Resolved, Warning};
pub use entry::{Entry, EntryId};
pub use play::{Play, PlayReader};

/// The place of a track in the queue. Only valid until the queue is next edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub entry: usize,
    pub track: usize,
}

/// The items to play, including those that already have.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    entries: Vec<Entry>,
    /// The index of the current entry. At the end, this is the number of entries, so that the next
    /// one to be added becomes current.
    current: usize,
}

impl Queue {
    /// A queue that was saved. Without a current entry, it is at the end.
    pub fn restore(entries: Vec<Entry>, current: Option<usize>) -> Self {
        let current = current.unwrap_or(entries.len()).min(entries.len());
        Queue { entries, current }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The index of the current entry, or `None` at the end.
    pub fn current_index(&self) -> Option<usize> {
        (self.current < self.entries.len()).then_some(self.current)
    }

    pub fn current_entry(&self) -> Option<&Entry> {
        self.entries.get(self.current)
    }

    pub fn current_track(&self) -> Option<&Arc<Play>> {
        self.current_entry().map(Entry::current)
    }

    pub fn current_slot(&self) -> Option<Slot> {
        self.current_entry().map(|entry| Slot { entry: self.current, track: entry.cursor() })
    }

    pub fn track(&self, slot: Slot) -> Option<&Arc<Play>> {
        self.entries.get(slot.entry)?.tracks().get(slot.track)
    }

    /// The slot after another, which might be in a later entry.
    pub fn slot_after(&self, slot: Slot) -> Option<Slot> {
        [Slot { track: slot.track + 1, ..slot }, Slot { entry: slot.entry + 1, track: 0 }]
            .into_iter()
            .find(|&slot| self.track(slot).is_some())
    }

    /// The track that `advance` would move to.
    pub fn peek(&self) -> Option<&Arc<Play>> {
        self.track(self.slot_after(self.current_slot()?)?)
    }

    /// Moves to the next track, or to the end.
    pub fn advance(&mut self) {
        match self.current_slot().and_then(|slot| self.slot_after(slot)) {
            Some(slot) => self.select(slot),
            None => self.select_end(),
        }
    }

    /// Moves past the last track.
    pub fn select_end(&mut self) {
        self.current = self.entries.len();
    }

    /// Moves to the previous track, or stays at the first.
    pub fn back(&mut self) {
        if self.entries.get_mut(self.current).is_some_and(Entry::back) {
            return;
        }
        if let Some(index) = self.current.checked_sub(1) {
            self.current = index;
            self.entries[index].select_last();
        }
    }

    pub fn select(&mut self, slot: Slot) {
        if self.entries.get_mut(slot.entry).is_some_and(|entry| entry.select(slot.track)) {
            self.current = slot.entry;
        }
    }

    pub fn index_of(&self, id: EntryId) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id() == id)
    }

    pub fn push(&mut self, entry: Entry) {
        self.insert(self.entries.len(), entry);
    }

    /// Inserts an entry before the one at `index`, without changing which is current. At the end
    /// of the queue, an entry added after all others becomes current.
    pub fn insert(&mut self, index: usize, entry: Entry) {
        let index = index.min(self.entries.len());
        let becomes_current = self.current == self.entries.len() && index == self.current;
        self.entries.insert(index, entry);
        if index <= self.current && !becomes_current {
            self.current += 1;
        }
    }

    /// Removes an entry, returning whether it was current. If so, the one after becomes current,
    /// from its start.
    pub fn remove(&mut self, id: EntryId) -> bool {
        let Some(index) = self.index_of(id) else { return false };
        self.entries.remove(index);
        if index < self.current {
            self.current -= 1;
            return false;
        }
        let was_current = index == self.current;
        if was_current && let Some(entry) = self.entries.get_mut(index) {
            entry.select(0);
        }
        was_current
    }

    /// Moves an entry to `index`, without changing which is current.
    pub fn move_to(&mut self, id: EntryId, index: usize) {
        let Some(from) = self.index_of(id) else { return };
        let current = self.current_entry().map(Entry::id);
        let entry = self.entries.remove(from);
        self.entries.insert(index.min(self.entries.len()), entry);
        if let Some(current) = current.and_then(|id| self.index_of(id)) {
            self.current = current;
        }
    }

    /// Replaces an entry with its tracks, without changing which track is current.
    pub fn decompose(&mut self, id: EntryId) {
        let Some(index) = self.index_of(id) else { return };
        let entry = self.entries[index].clone();
        self.entries.splice(index..=index, entry.decompose());
        if index < self.current {
            self.current += entry.tracks().len() - 1;
        } else if index == self.current {
            self.current += entry.cursor();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.current = 0;
    }
}

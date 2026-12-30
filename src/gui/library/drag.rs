//! Artists, albums, tracks and playlists being dragged from the content area onto the queue.

use dioxus::prelude::*;

use crate::queue::{Enqueue, Entry, EntryId, Queue};

/// Where a dragged item would be added to the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropTarget {
    /// Before the first entry, from the queue's header.
    Start,
    /// After the entry that it was dropped on.
    After(EntryId),
    End,
}

impl DropTarget {
    /// The entry that the item would go before, if any.
    pub(crate) fn next(self, queue: &Queue) -> Option<EntryId> {
        match self {
            DropTarget::Start => queue.entries().first().map(Entry::id),
            DropTarget::After(id) => {
                let index = queue.index_of(id)?;
                queue.entries().get(index + 1).map(Entry::id)
            },
            DropTarget::End => None,
        }
    }
}

/// The item being dragged from the content area, if any, and where it would be dropped. Cheap to
/// copy.
#[derive(Clone, Copy)]
pub(crate) struct LibraryDrag {
    item: Signal<Option<Enqueue>>,
    target: Signal<Option<DropTarget>>,
}

impl LibraryDrag {
    /// The `draggable` attribute of items that can only be dropped on the queue. On phones, it's on
    /// the other pane, out of reach, so only what dragging reorders can be dragged.
    pub(crate) const DRAGGABLE: &str = if cfg!(desktop) { "true" } else { "false" };

    pub(crate) fn new() -> Self {
        LibraryDrag { item: Signal::new(None), target: Signal::new(None) }
    }

    /// A `dragstart` handler, which starts dragging an item.
    pub(crate) fn starter(mut self, item: Enqueue) -> impl FnMut(DragEvent) {
        move |_| self.item.set(Some(item.clone()))
    }

    /// A `dragend` handler, which happens whether or not the item was dropped.
    pub(crate) fn ender(mut self) -> impl FnMut(DragEvent) {
        move |_| {
            self.item.set(None);
            self.target.set(None);
        }
    }

    /// Whether an item is being dragged, without following it.
    pub(crate) fn active(self) -> bool {
        self.item.peek().is_some()
    }

    /// Where the item would be dropped.
    pub(crate) fn target(self) -> Option<DropTarget> {
        (self.target)()
    }

    /// Moves the item over a place in the queue. Returns whether an item is being dragged, so that
    /// the caller can allow the drop.
    pub(crate) fn over(mut self, target: DropTarget) -> bool {
        if !self.active() {
            return false;
        }
        if *self.target.peek() != Some(target) {
            self.target.set(Some(target));
        }
        true
    }

    /// Moves the item away from the queue.
    pub(crate) fn leave(mut self) {
        if self.target.peek().is_some() {
            self.target.set(None);
        }
    }

    /// Drops the item, returning it and where it goes.
    pub(crate) fn dropped(mut self) -> Option<(Enqueue, DropTarget)> {
        let target = self.target.take();
        Some((self.item.take()?, target.unwrap_or(DropTarget::End)))
    }
}

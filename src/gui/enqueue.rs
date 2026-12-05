use dioxus::{core::spawn_forever, prelude::*};

use super::{Remote, library::SharedLibrary, notices::NoticeList};
use crate::{player::Command, queue::{Enqueue, Entry}};

/// Adds items from the library to the queue. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct Enqueuer {
    library: CopyValue<SharedLibrary>,
    remote: Remote,
    notices: NoticeList,
}

impl Enqueuer {
    pub(super) fn new(library: SharedLibrary, remote: Remote, notices: NoticeList) -> Self {
        Enqueuer { library: CopyValue::new(library), remote, notices }
    }

    /// Adds an item to the end of the queue. Its tracks are read in the background, which continues
    /// even if the page that asked is closed.
    pub(super) fn push(self, item: Enqueue) {
        let library = self.library.read().clone();
        let Enqueuer { remote, mut notices, .. } = self;
        spawn_forever(async move {
            match library.query(move |library| Entry::resolve(item, library)).await {
                Ok((entry, missing)) => {
                    for track in missing {
                        notices.push(format!("{track} wasn't queued, because it isn't in the library"));
                    }
                    match entry {
                        Some(entry) => remote.send(Command::Enqueue(entry, None)),
                        None => notices.push("nothing was queued, because it has no tracks".to_owned()),
                    }
                },
                Err(error) => notices.push(error.to_string()),
            }
        });
    }
}

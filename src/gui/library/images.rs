//! Making the generated images of playlists and queries, which the library's queries ask for, once
//! the library is free.

use std::{mem, path::Path, sync::{Arc, Mutex}};

use tokio::sync::watch;

use super::lock;
use crate::playlist::ImageRequests;

/// Makes the generated images that queries of the library ask for, on a blocking thread of its own,
/// so that queries never wait for them. Requests that arrive meanwhile wait their turn, replacing
/// any earlier ones for the same image, so each is made in the order it was asked for. Cheap to
/// clone.
#[derive(Clone)]
pub(super) struct ImageMaker(Arc<Maker>);

struct Maker {
    root: Arc<Path>,
    pending: Mutex<Pending>,
    /// Counts the times that images changed, so that whatever shows them can read them again.
    changed: watch::Sender<u64>,
}

#[derive(Default)]
struct Pending {
    requests: ImageRequests,
    /// Whether a thread is making them, which takes any that arrive before it finishes.
    making: bool,
}

impl ImageMaker {
    /// Makes images within the library at `root`.
    pub(super) fn new(root: Arc<Path>) -> Self {
        ImageMaker(Arc::new(Maker {
            root,
            pending: Mutex::new(Pending::default()),
            changed: watch::Sender::new(0),
        }))
    }

    /// Changes whenever images have changed.
    pub(super) fn subscribe(&self) -> watch::Receiver<u64> {
        self.0.changed.subscribe()
    }

    /// Makes the images in the background, after any that were asked for before.
    pub(super) fn make(&self, requests: ImageRequests) {
        if requests.is_empty() {
            return;
        }
        let mut pending = lock(&self.0.pending);
        pending.requests.extend(requests);
        if !pending.making {
            pending.making = true;
            let maker = self.clone();
            tokio::task::spawn_blocking(move || maker.make_pending());
        }
    }

    /// Makes what's pending until nothing is.
    fn make_pending(&self) {
        loop {
            let requests = {
                let mut pending = lock(&self.0.pending);
                if pending.requests.is_empty() {
                    pending.making = false;
                    return;
                }
                mem::take(&mut pending.requests)
            };
            if requests.make(&self.0.root) {
                self.0.changed.send_modify(|count| *count += 1);
            }
        }
    }
}

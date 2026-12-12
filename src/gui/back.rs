//! Android's Back, as a button or a gesture, which the app handles rather than closing. Whatever
//! handles it registers itself for as long as it exists, and the latest to do so handles each
//! press, so that an open popup closes before anything else happens. With nothing registered, Back
//! does nothing.

use dioxus::prelude::*;

use crate::platform::back_presses;

/// What handles Back, latest last. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct BackStack {
    handlers: Signal<Vec<(u64, Callback)>>,
    next_id: CopyValue<u64>,
}

impl BackStack {
    /// Receives presses of Back for as long as the calling component exists.
    pub(super) fn use_new() -> Self {
        let stack = use_hook(|| BackStack { handlers: Signal::new(Vec::new()), next_id: CopyValue::new(0) });
        use_hook(move || {
            spawn(async move {
                let mut presses = back_presses();
                while presses.recv().await.is_some() {
                    let latest = stack.handlers.peek().last().map(|&(_, handler)| handler);
                    if let Some(handler) = latest {
                        handler.call(());
                    }
                }
            });
        });
        stack
    }

    /// Handles Back for as long as the calling component exists, before whatever registered
    /// earlier.
    pub(super) fn use_handler(handler: impl FnMut(()) + 'static) {
        let mut stack = use_context::<BackStack>();
        let handler = use_callback(handler);
        let id = use_hook(move || {
            let id = stack.next_id.cloned();
            stack.next_id.set(id + 1);
            stack.handlers.write().push((id, handler));
            id
        });
        use_drop(move || stack.handlers.write().retain(|&(each, _)| each != id));
    }
}

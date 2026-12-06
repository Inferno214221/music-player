//! The tray icon, which lets the window be hidden while the player carries on.

use std::{rc::Rc, sync::Arc};

use dioxus::{
    desktop::{WindowCloseBehaviour, tao::event::{Event, WindowEvent}, use_wry_event_handler, window},
    prelude::*,
};
use tokio::sync::{mpsc, watch};

use crate::tray::{TrayIcon, TrayRequest};

use super::{Session, library::SharedLibrary, notices::NoticeList, quit, window_geometry::WindowTracker};

/// Shows the tray icon, for as long as the component exists, and acts on what it asks. Closing the
/// window only hides it once the icon is shown, so that it can always be brought back. The window's
/// geometry is saved whenever it is hidden, and restored whenever it is shown again.
pub(super) fn use_tray_icon(mut notices: NoticeList) {
    let shown = use_hook(|| Rc::new(watch::Sender::new(true)));
    let tracker = use_context::<WindowTracker>();
    let library = use_context::<SharedLibrary>();
    let session = use_context::<Session>();
    use_hook({
        let (mut shown, tracker) = (shown.subscribe(), tracker.clone());
        move || {
            spawn(async move {
                while shown.changed().await.is_ok() {
                    if !*shown.borrow_and_update() {
                        tracker.save(library.clone(), notices);
                    }
                }
            });
        }
    });
    use_wry_event_handler({
        let shown = Rc::clone(&shown);
        move |event, _| {
            if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
                shown.send_replace(false);
            }
        }
    });
    use_hook(move || {
        spawn(async move {
            let (requests, mut received) = mpsc::unbounded_channel();
            let icon = match TrayIcon::spawn(&session.player, Arc::clone(&session.root), shown.subscribe(), requests).await {
                Ok(icon) => icon,
                Err(error) => {
                    notices.error(format!("can't show the tray icon: {error}"));
                    return;
                },
            };
            window().set_close_behavior(WindowCloseBehaviour::WindowHides);
            spawn(icon.run());
            while let Some(request) = received.recv().await {
                match request {
                    TrayRequest::ToggleWindow => {
                        let window = window();
                        let show = !window.is_visible();
                        if show {
                            tracker.show(&window.window);
                            window.set_focus();
                        } else {
                            window.set_visible(false);
                        }
                        shown.send_replace(show);
                    },
                    TrayRequest::Quit => quit(),
                }
            }
        });
    });
}

//! The tray icon, which lets the window be hidden while the player carries on.

use std::rc::Rc;

use dioxus::{
    desktop::{WindowCloseBehaviour, tao::event::{Event, WindowEvent}, use_wry_event_handler, window},
    prelude::*,
};
use tokio::sync::{mpsc, watch};

use crate::tray::{TrayIcon, TrayRequest};

use super::{notices::NoticeList, quit};

/// Shows the tray icon, for as long as the component exists, and acts on what it asks. Closing the
/// window only hides it once the icon is shown, so that it can always be brought back.
pub(super) fn use_tray_icon(mut notices: NoticeList) {
    let shown = use_hook(|| Rc::new(watch::Sender::new(true)));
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
            let icon = match TrayIcon::spawn(shown.subscribe(), requests).await {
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
                        window.set_visible(show);
                        if show {
                            window.set_focus();
                        }
                        shown.send_replace(show);
                    },
                    TrayRequest::Quit => quit(),
                }
            }
        });
    });
}

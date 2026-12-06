//! The tray icon and media controls, and what they ask of the app. The tray icon lets the window be
//! hidden while the player carries on.

use std::{rc::Rc, sync::Arc};

use dioxus::{
    desktop::{WindowCloseBehaviour, tao::event::{Event, WindowEvent}, use_wry_event_handler, window},
    prelude::*,
};
use tokio::sync::{mpsc, watch};

use crate::{app_request::AppRequest, media_controls::MediaControls, tray::TrayIcon};

use super::{Session, cover_choice::CoverChoice, library::SharedLibrary, notices::NoticeList, quit, window_geometry::WindowTracker};

/// Connects the media controls and shows the tray icon, for as long as the component exists, and
/// acts on what they ask. Closing the window only hides it once the icon is shown, so that it can
/// always be brought back. The window's geometry is saved whenever it is hidden, and restored
/// whenever it is shown again.
pub(super) fn use_desktop_controls(mut notices: NoticeList) {
    let shown = use_hook(|| Rc::new(watch::Sender::new(true)));
    let tracker = use_context::<WindowTracker>();
    let library = use_context::<SharedLibrary>();
    let session = use_context::<Session>();
    let cover_choice = use_context::<CoverChoice>();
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
        let (requests, mut received) = mpsc::unbounded_channel();
        spawn({
            let (session, requests) = (session.clone(), requests.clone());
            let cover_source = cover_choice.subscribe();
            async move {
                let (player, root, covers) = (&session.player, &session.root, session.covers.clone());
                match MediaControls::connect(player, root, cover_source, covers, requests).await {
                    Ok(controls) => if let Err(error) = controls.run().await {
                        notices.error(format!("media controls: {error}"));
                    },
                    Err(error) => notices.error(format!("can't connect media controls: {error}")),
                }
            }
        });
        spawn({
            let (shown, cover_source) = (shown.subscribe(), cover_choice.subscribe());
            async move {
                let root = Arc::clone(&session.root);
                match TrayIcon::spawn(&session.player, root, cover_source, shown, requests).await {
                    Ok(icon) => {
                        window().set_close_behavior(WindowCloseBehaviour::WindowHides);
                        icon.run().await;
                    },
                    Err(error) => notices.error(format!("can't show the tray icon: {error}")),
                }
            }
        });
        spawn(async move {
            while let Some(request) = received.recv().await {
                match request {
                    AppRequest::ToggleWindow if window().is_visible() => {
                        window().set_visible(false);
                        shown.send_replace(false);
                    },
                    AppRequest::ToggleWindow | AppRequest::RaiseWindow => raise(&tracker, &shown),
                    AppRequest::Quit => quit(),
                }
            }
        });
    });
}

/// Shows the window, with the geometry it was last seen with, if it's hidden, and focuses it.
fn raise(tracker: &WindowTracker, shown: &watch::Sender<bool>) {
    let window = window();
    if !window.is_visible() {
        tracker.show(&window.window);
        shown.send_replace(true);
    }
    window.set_focus();
}

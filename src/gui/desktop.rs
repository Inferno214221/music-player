//! The system's controls, which are the media controls and, on desktops, the tray icon, and what
//! they ask of the app. The tray icon lets the window be hidden while the player carries on.

#[cfg(desktop)]
use std::rc::Rc;

use dioxus::prelude::*;
use tokio::sync::mpsc;
#[cfg(desktop)]
use tokio::sync::watch;

use super::{Session, cover_choice::CoverChoice, notices::NoticeList};
#[cfg(not(desktop))]
use super::{
    Remote,
    webview::{tao::event::Event, use_wry_event_handler},
};
#[cfg(not(desktop))]
use crate::player::Command;
#[cfg(desktop)]
use super::{
    library::SharedSettings,
    quit,
    webview::{WindowCloseBehaviour, tao::event::{Event, WindowEvent}, use_wry_event_handler, window},
    window_geometry::WindowTracker,
};
use crate::platform::{AppRequest, MediaControls, SystemMediaControls};
#[cfg(desktop)]
use crate::platform::{SystemTray, Tray};

/// Connects the media controls, which send what they ask of the app to `requests`.
fn spawn_media_controls(
    session: &Session,
    cover_choice: &CoverChoice,
    mut notices: NoticeList,
    requests: mpsc::UnboundedSender<AppRequest>,
) {
    let (session, cover_source) = (session.clone(), cover_choice.subscribe());
    spawn(async move {
        let (player, covers) = (&session.player, session.covers.clone());
        match SystemMediaControls::connect(player, cover_source, covers, requests).await {
            Ok(controls) => if let Err(error) = controls.run().await {
                notices.error(format!("media controls: {error}"));
            },
            Err(error) => notices.error(format!("can't connect media controls: {error}")),
        }
    });
}

/// Connects the media controls, for as long as the component exists. What they ask of the app is
/// ignored, as there's no window to raise, and Android ends the app itself. The position is saved
/// whenever the app is suspended, as Android may end it at any time afterwards.
#[cfg(not(desktop))]
pub(super) fn use_system_controls(notices: NoticeList) {
    let session = use_context::<Session>();
    let cover_choice = use_context::<CoverChoice>();
    let remote = use_context::<Remote>();
    use_hook(move || {
        let (requests, _) = mpsc::unbounded_channel();
        spawn_media_controls(&session, &cover_choice, notices, requests);
    });
    use_wry_event_handler(move |event, _| {
        if let Event::Suspended = event {
            remote.send(Command::SaveProgress);
        }
    });
}

/// Connects the media controls and shows the tray icon, for as long as the component exists, and
/// acts on what they ask. Closing the window only hides it once the icon is shown, so that it can
/// always be brought back. The window's geometry is saved whenever it is hidden, and restored
/// whenever it is shown again.
#[cfg(desktop)]
pub(super) fn use_system_controls(mut notices: NoticeList) {
    let shown = use_hook(|| Rc::new(watch::Sender::new(true)));
    let tracker = use_context::<WindowTracker>();
    let settings = use_context::<SharedSettings>();
    let session = use_context::<Session>();
    let cover_choice = use_context::<CoverChoice>();
    use_hook({
        let (mut shown, tracker) = (shown.subscribe(), tracker.clone());
        move || {
            spawn(async move {
                while shown.changed().await.is_ok() {
                    if !*shown.borrow_and_update() {
                        tracker.save(settings.clone(), notices);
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
        spawn_media_controls(&session, &cover_choice, notices, requests.clone());
        spawn({
            let (shown, cover_source) = (shown.subscribe(), cover_choice.subscribe());
            async move {
                match SystemTray::spawn(&session.player, cover_source, shown, requests).await {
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
                    // A minimised window is restored instead, where that can be known.
                    AppRequest::ToggleWindow if window().is_visible() && !window().is_minimized() => {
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

/// Shows the window, with the geometry it was last seen with, if it's hidden, un-minimises it, and
/// focuses it.
#[cfg(desktop)]
fn raise(tracker: &WindowTracker, shown: &watch::Sender<bool>) {
    let window = window();
    if !window.is_visible() {
        tracker.show(&window.window);
        shown.send_replace(true);
    }
    window.set_minimized(false);
    window.set_focus();
}

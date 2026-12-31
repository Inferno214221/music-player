//! The system's controls, which are the media controls and, on desktops, the tray icon, and what
//! they ask of the app. The tray icon lets the window be hidden while the player carries on.

#[cfg(desktop)]
use std::rc::Rc;

use dioxus::prelude::*;
#[cfg(not(desktop))]
use tokio::sync::oneshot;
use tokio::sync::mpsc;
#[cfg(desktop)]
use tokio::sync::watch;

use crate::gui::{Session, components::notices::NoticeList};
#[cfg(not(desktop))]
use crate::gui::{Remote, webview::{tao::event::Event, use_wry_event_handler}};
#[cfg(not(desktop))]
use crate::player::Command;
#[cfg(desktop)]
use super::geometry::WindowTracker;
#[cfg(desktop)]
use crate::gui::{
    library::SharedSettings,
    quit,
    webview::{
        WindowCloseBehaviour,
        tao::event::{Event, WindowEvent},
        use_wry_event_handler,
        window,
    },
};
use crate::{
    artwork::CoverCache,
    platform::{AppRequest, MediaControls, SystemMediaControls},
    player::Player,
};
#[cfg(desktop)]
use crate::platform::{SystemTray, Tray};

/// Connects the media controls, which send what they ask of the app to `requests`, and runs them
/// until the player stops. Returns why they failed, if they did.
async fn run_media_controls(
    player: &Player,
    covers: CoverCache,
    requests: mpsc::UnboundedSender<AppRequest>,
) -> Result<(), String> {
    let controls = SystemMediaControls::connect(player, covers, requests)
        .await
        .map_err(|error| format!("can't connect media controls: {error}"))?;
    controls.run().await.map_err(|error| format!("media controls: {error}"))
}

/// Connects the media controls, on Dioxus's runtime, which `hidden_frames.js` keeps running while
/// the window is hidden.
#[cfg(desktop)]
fn spawn_media_controls(
    session: &Session,
    mut notices: NoticeList,
    requests: mpsc::UnboundedSender<AppRequest>,
) {
    let session = session.clone();
    spawn(async move {
        let covers = session.covers.clone();
        if let Err(error) = run_media_controls(&session.player, covers, requests).await {
            notices.error(error);
        }
    });
}

/// Connects the media controls, on a thread with a runtime of its own. Dioxus runs no tasks while
/// the WebView hasn't applied its last edits, which it may not for minutes while the screen is off,
/// and the notification would fall behind meanwhile. Only a failure is passed back to Dioxus.
#[cfg(not(desktop))]
fn spawn_media_controls(
    session: &Session,
    mut notices: NoticeList,
    requests: mpsc::UnboundedSender<AppRequest>,
) {
    let (player, covers) = (session.player.clone(), session.covers.clone());
    let (failed, failure) = oneshot::channel();
    let spawned = std::thread::Builder::new().name("media-controls".to_owned()).spawn(move || {
        let result = match tokio::runtime::Builder::new_current_thread().build() {
            Ok(runtime) => runtime.block_on(run_media_controls(&player, covers, requests)),
            Err(error) => Err(format!("can't start the media controls: {error}")),
        };
        if let Err(error) = result {
            // Nothing is told if the app has gone.
            let _ = failed.send(error);
        }
    });
    if let Err(error) = spawned {
        notices.error(format!("can't start the media controls: {error}"));
        return;
    }
    spawn(async move {
        if let Ok(error) = failure.await {
            notices.error(error);
        }
    });
}

/// Connects the media controls, which run until the player stops. What they ask of the app is
/// ignored, as there's no window to raise, and Android ends the app itself. The position is saved
/// whenever the app is suspended, as Android may end it at any time afterwards.
#[cfg(not(desktop))]
pub(crate) fn use_system_controls(notices: NoticeList) {
    let session = use_context::<Session>();
    let remote = use_context::<Remote>();
    use_hook(move || {
        let (requests, _) = mpsc::unbounded_channel();
        spawn_media_controls(&session, notices, requests);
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
pub(crate) fn use_system_controls(mut notices: NoticeList) {
    let shown = use_hook(|| Rc::new(watch::Sender::new(true)));
    let tracker = use_context::<WindowTracker>();
    let settings = use_context::<SharedSettings>();
    let session = use_context::<Session>();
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
        spawn_media_controls(&session, notices, requests.clone());
        spawn({
            let shown = shown.subscribe();
            async move {
                match SystemTray::spawn(&session.player, shown, requests).await {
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

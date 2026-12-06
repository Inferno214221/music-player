//! The desktop interface, which sends commands to the player core and shows its state.

mod artwork;
mod content;
mod enqueue;
mod grids;
mod history_tab;
mod item_menu;
mod layout;
mod library;
mod library_drag;
mod navigation;
mod notices;
mod now_playing;
mod pages;
mod playlists;
mod popup;
mod queries;
mod queue_list;
mod sidebar_playlist;
mod sorting;
mod tray;
mod window_geometry;

use std::{fmt, path::Path, sync::Arc, time::Duration};

use dioxus::{
    desktop::{Config, WindowBuilder, WindowCloseBehaviour, tao::event::Event, window},
    prelude::*,
};
use tokio::sync::{Notify, watch};

use crate::{
    history::History,
    library::Library,
    media_controls::MediaControls,
    player::{Command, Commands, Player, PlayerState},
    playlist::PlaylistFile,
    query::QueryFile,
    state::Settings,
    storage,
};

use self::{artwork::{Artwork, Source}, content::Content, enqueue::Enqueuer, item_menu::{ItemMenu, ItemMenus}, layout::{SavedLayout, SidebarWidth, WindowFit}, library::SharedLibrary, library_drag::LibraryDrag, navigation::Navigator, playlists::PlaylistChanges, sidebar_playlist::SidebarPlaylist, notices::{Level, Notices, NoticeList}, now_playing::NowPlaying, queue_list::QueueList, sorting::{SavedSorts, Sorts}, window_geometry::{WindowGeometry, WindowTracker}};

const STYLE: &str = include_str!("style.css");

/// Added to the page's head, before anything else runs. The webview's own menu is never shown, as
/// the app's menu replaces it.
const HEAD: &str = concat!(
    "<script>",
    include_str!("hidden_frames.js"),
    include_str!("drag.js"),
    "document.addEventListener('contextmenu', event => event.preventDefault());",
    "</script>",
);

/// Tells the app whenever Ctrl+Shift+I is pressed, and keeps running so that it can.
const DEVTOOLS_SHORTCUT: &str = r#"
    document.addEventListener('keydown', event => {
        if (event.ctrlKey && event.shiftKey && event.code === 'KeyI') {
            event.preventDefault();
            dioxus.send(null);
        }
    });
    await new Promise(() => {});
"#;

/// Tells the app whenever the window regains focus, and keeps running so that it can.
const WINDOW_FOCUS: &str = r"
    window.addEventListener('focus', () => dioxus.send(null));
    await new Promise(() => {});
";

/// Counts the times that the window has regained focus, such as after a file was edited in another
/// application, so that what shows it can read it again. Cheap to copy.
#[derive(Clone, Copy)]
struct WindowFocus(Signal<u64>);

impl WindowFocus {
    /// Starts counting, for as long as the component exists.
    fn use_new() -> Self {
        use_hook(|| {
            let mut count = Signal::new(0);
            spawn(async move {
                let mut focus = document::eval(WINDOW_FOCUS);
                while focus.recv::<()>().await.is_ok() {
                    count += 1;
                }
            });
            WindowFocus(count)
        })
    }

    /// Reads the count, so that the caller, such as a query's `make`, runs again when it changes.
    fn track(self) {
        self.0.read();
    }
}

/// What the interface is started with.
#[derive(Clone)]
struct Session {
    player: Arc<Player>,
    /// The library's root.
    root: Arc<Path>,
    /// The directory of the library's playlists, which also has their images.
    playlists: Arc<Path>,
    /// The directory of the library's queries, which also has their images.
    queries: Arc<Path>,
}

/// Opens the window, which runs until it is closed. The player is shut down as the app exits.
///
/// The interface reads the history and its settings through connections other than the player's.
/// The history is also attached to the library, to sort by recent plays.
pub fn launch(player: Player, mut library: Library) -> Result<(), storage::Error> {
    let history = History::open(library.data_dir())?;
    let mut settings = Settings::open(library.data_dir())?;
    library.attach_history()?;
    // Read before the window opens, so that the grids start in the right order, and the window in
    // the right layout.
    let sorts = SavedSorts::load(&mut settings);
    let layout = SavedLayout::load(&mut settings);
    let geometry = WindowGeometry::load(&mut settings);
    let root = library.root().into();
    let playlists = PlaylistFile::dir(library.data_dir()).into();
    let queries = QueryFile::dir(library.data_dir()).into();
    let library = SharedLibrary::new(library, history, settings);
    let player = Arc::new(player);
    let tracker = WindowTracker::new(geometry);
    let (on_exit, tracker_on_exit, library_on_exit) =
        (Arc::clone(&player), tracker.clone(), library.clone());
    let window = geometry.build(WindowBuilder::new()
        .with_title("Music Player")
        .with_min_inner_size(WindowFit::MIN_SIZE));
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_custom_head(HEAD.to_owned())
        // Disabling the menu through Dioxus would also disable the developer tools, and does by
        // default in release builds. HEAD disables the menu instead.
        .with_disable_context_menu(false)
        // The app exits without dropping anything, so the core must be stopped here to save its
        // position, and the window's geometry saved.
        .with_custom_event_handler(move |event, _| {
            if let Event::LoopDestroyed = event {
                on_exit.shutdown();
                tracker_on_exit.save_now(&library_on_exit);
            }
        });
    LaunchBuilder::desktop()
        .with_cfg(config)
        .with_context(Session { player, root, playlists, queries })
        .with_context(library)
        .with_context(tracker)
        .with_context(sorts)
        .with_context(layout)
        .launch(App);
    Ok(())
}

/// Sends commands to the player core. Cheap to copy.
#[derive(Clone, Copy)]
struct Remote(CopyValue<Commands>);

impl Remote {
    /// The core only stops as the app exits, so a failure is only printed.
    fn send(self, command: Command) {
        if let Err(error) = self.0.read().send(command) {
            eprintln!("{error}");
        }
    }
}

/// The player's state, kept up to date.
#[derive(Clone, Copy)]
struct Live {
    state: ReadSignal<PlayerState>,
    position: ReadSignal<Duration>,
}

/// Opens the webview's developer tools whenever Ctrl+Shift+I is pressed, for as long as the
/// component exists.
fn use_devtools_shortcut() {
    use_hook(|| {
        spawn(async {
            let mut shortcut = document::eval(DEVTOOLS_SHORTCUT);
            while shortcut.recv::<()>().await.is_ok() {
                window().webview.open_devtools();
            }
        });
    });
}

/// Exits the app, even once closing the window would only hide it.
fn quit() {
    let window = window();
    window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
    window.close();
}

/// A signal that follows a watch channel, for as long as the component exists.
fn use_watch<T: Clone + 'static>(receiver: impl FnOnce() -> watch::Receiver<T>) -> ReadSignal<T> {
    use_hook(|| {
        let mut receiver = receiver();
        let mut signal = Signal::new(receiver.borrow_and_update().clone());
        spawn(async move {
            while receiver.changed().await.is_ok() {
                signal.set(receiver.borrow_and_update().clone());
            }
        });
        signal.into()
    })
}

#[component]
fn App() -> Element {
    let session = use_context::<Session>();
    Artwork::use_handler(Source::Library, Arc::clone(&session.root));
    Artwork::use_handler(Source::Playlists, Arc::clone(&session.playlists));
    Artwork::use_handler(Source::Queries, Arc::clone(&session.queries));
    use_devtools_shortcut();
    use_context::<WindowTracker>().use_following();
    let focus = WindowFocus::use_new();
    use_context_provider(|| focus);
    let remote = use_context_provider(|| Remote(CopyValue::new(session.player.commands().clone())));
    let state = use_watch(|| session.player.state());
    let position = use_watch(|| session.player.position());
    use_context_provider(|| Live { state, position });
    let mut notices = use_context_provider(NoticeList::default);
    let library = use_context::<SharedLibrary>();
    use_context_provider(ItemMenu::new);
    let changes = use_context_provider(PlaylistChanges::new);
    let sidebar_playlist =
        use_context_provider(|| SidebarPlaylist::new(library.clone(), remote, notices));
    use_context_provider(|| Enqueuer::new(library.clone(), remote, notices, sidebar_playlist, changes));
    let library_drag = use_context_provider(LibraryDrag::new);
    // The playlist open in the sidebar follows changes to it, wherever they were made.
    use_effect(move || {
        changes.track();
        sidebar_playlist.refresh();
    });
    let saved = use_context::<SavedSorts>();
    use_context_provider(|| Sorts::new(saved));
    let layout = use_context::<SavedLayout>();
    // Provided here rather than in the content area, so that the menu can open and leave pages.
    use_context_provider(|| Navigator::new(layout.tab));
    // Whether the user chose to expand the queue, taking space from the now-playing panel. Its toggle
    // is in the queue's header. A short window can override the choice without changing it.
    let queue_chosen = use_signal(|| layout.queue_expanded);
    let sidebar_width = SidebarWidth::use_new(layout.sidebar_width);
    let fit = WindowFit::use_current(sidebar_width.chosen.into());
    let queue_expanded = fit().queue_expanded(queue_chosen());
    let sidebar_class = if queue_expanded { "sidebar queue-expanded" } else { "sidebar" };
    // Saves the width when the button is released, even if that was outside the window.
    let finish_resize = move |library: &SharedLibrary| {
        sidebar_width.finish(fit(), library.clone(), notices);
    };

    use_hook(|| {
        let player = Arc::clone(&session.player);
        spawn(async move {
            while let Some(notice) = player.next_notice().await {
                notices.push(Level::from(&notice), notice.to_string());
            }
        });
    });
    use_hook(|| {
        let session = session.clone();
        spawn(async move {
            let quit = Arc::new(Notify::new());
            match MediaControls::connect(&session.player, &session.root, Arc::clone(&quit)).await {
                Ok(controls) => {
                    spawn(async move {
                        if let Err(error) = controls.run().await {
                            notices.error(format!("media controls: {error}"));
                        }
                    });
                    quit.notified().await;
                    self::quit();
                },
                Err(error) => notices.error(format!("can't connect media controls: {error}")),
            }
        });
    });
    tray::use_tray_icon(notices);

    rsx! {
        style { {STYLE} }
        div {
            class: "{fit().class()}",
            class: if sidebar_width.dragging() { "resizing" },
            style: "--sidebar-width: {fit().sidebar}px",
            onmousemove: {
                let library = library.clone();
                move |event: MouseEvent| {
                    if !sidebar_width.dragging() {
                        return;
                    }
                    if event.held_buttons().is_empty() {
                        finish_resize(&library);
                    } else {
                        sidebar_width.drag_to(event.client_coordinates().x);
                    }
                }
            },
            onmouseup: move |_| {
                if sidebar_width.dragging() {
                    finish_resize(&library);
                }
            },
            // The queue stops these, so they only arrive from elsewhere.
            ondragover: move |_| library_drag.leave(),
            aside { class: sidebar_class,
                div {
                    class: "sidebar-edge",
                    title: "Resize",
                    onmousedown: move |_| sidebar_width.start(),
                }
                NowPlaying { queue_expanded }
                QueueList { expanded: queue_chosen }
            }
            Content {}
            Notices {}
            ItemMenus {}
        }
    }
}

/// Shows a time as `m:ss`, or `h:mm:ss` from an hour.
fn format_time(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// How many tracks a list has, and how long they last together, shown as `12 tracks, 45:12`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TrackSummary {
    count: usize,
    duration: Duration,
}

impl TrackSummary {
    /// The summary of tracks with these durations.
    fn of(durations: impl IntoIterator<Item = Duration>) -> Self {
        durations.into_iter().fold(Self::default(), |summary, duration| TrackSummary {
            count: summary.count + 1,
            duration: summary.duration + duration,
        })
    }
}

impl fmt::Display for TrackSummary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, {}", playlists::count(self.count, "track"), format_time(self.duration))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{TrackSummary, format_time};

    #[test]
    fn track_summaries_count_and_add_up() {
        assert_eq!(TrackSummary::of([]).to_string(), "0 tracks, 0:00");
        assert_eq!(TrackSummary::of([Duration::from_millis(61_500)]).to_string(), "1 track, 1:01");
        let durations = [Duration::from_millis(1_800_600), Duration::from_millis(1_800_600)];
        assert_eq!(TrackSummary::of(durations).to_string(), "2 tracks, 1:00:01");
    }

    #[test]
    fn times_are_formatted() {
        for (seconds, expected) in [
            (0, "0:00"),
            (59, "0:59"),
            (61, "1:01"),
            (3599, "59:59"),
            (3600, "1:00:00"),
            (36_061, "10:01:01"),
        ] {
            assert_eq!(format_time(Duration::from_secs(seconds)), expected);
        }
        assert_eq!(format_time(Duration::from_millis(1999)), "0:01");
    }
}

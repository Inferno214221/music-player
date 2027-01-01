//! The desktop interface, which sends commands to the player core and shows its state.

mod components;
mod content;
mod library;
mod navigation;
mod pages;
mod playlists;
mod sidebar;
mod window;

use std::{fmt, sync::{Arc, Mutex}, time::Duration};

use dioxus::prelude::*;
use tokio::sync::watch;

/// Dioxus's webview platform, which is the same crate on desktops and on Android, under other names.
#[cfg(desktop)]
use dioxus::desktop as webview;
#[cfg(not(desktop))]
use dioxus::mobile as webview;

use webview::{Config, WindowBuilder, tao::event::Event, window};
#[cfg(desktop)]
use webview::WindowCloseBehaviour;

use crate::{
    app_data::{AppDir, Libraries, Settings},
    artwork::CoverCache,
    history::History,
    library::{Library, Problem, ProblemGroup},
    player::{Command, Commands, Player, PlayerState},
    storage,
};

use self::{
    components::{
        artwork::{Artwork, Source},
        icons::Icon,
        item_menu::{ItemMenu, ItemMenus},
        notices::{Level, NoticeList},
    },
    content::Content,
    library::{LibraryDrag, LibrarySelection, LibrarySession, LibrarySwitch, SharedSettings},
    navigation::Navigator,
    pages::sorting::Sorts,
    playlists::{PlaylistChanges, PlaylistsTab},
    sidebar::{
        enqueue::Enqueuer,
        now_playing::NowPlaying,
        playlist::SidebarPlaylist,
        queue_list::QueueList,
        video_artwork::VideoArtwork,
    },
    window::{desktop, layout::{QueueMode, SavedLayout, SidebarWidth, WindowFit}},
};
#[cfg(desktop)]
use self::window::geometry::{WindowGeometry, WindowTracker};
#[cfg(not(desktop))]
use self::window::{back, panes};

/// The stylesheet, whose parts are in order, as later rules override earlier ones. Those for smaller
/// windows, touch screens and phones come last, to override the rest.
const STYLE: &str = concat!(
    include_str!("styles/base.css"),
    include_str!("styles/queue.css"),
    include_str!("styles/now_playing.css"),
    include_str!("styles/tabs.css"),
    include_str!("styles/grids.css"),
    include_str!("styles/artist_album.css"),
    include_str!("styles/playlists.css"),
    include_str!("styles/queries.css"),
    include_str!("styles/history.css"),
    include_str!("styles/lyrics.css"),
    include_str!("styles/popups.css"),
    include_str!("styles/library_selection.css"),
    include_str!("styles/small_windows.css"),
    include_str!("styles/touch.css"),
    include_str!("styles/phone.css"),
);

/// Added to the page's head, before anything else runs. The webview's own menu is never shown, as
/// the app's menu replaces it.
const HEAD: &str = concat!(
    "<script>",
    include_str!("window/hidden_frames.js"),
    include_str!("window/drag.js"),
    "document.addEventListener('contextmenu', event => event.preventDefault());",
    "</script>",
);

/// Tells the app whenever Ctrl+Shift+I is pressed, and keeps running so that it can.
#[cfg(desktop)]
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

/// What the interface starts with, besides the player.
pub struct Startup {
    /// The library open in the player, if any, with the interface's own connection to its history,
    /// which should be attached to the library, to sort by recent plays.
    pub library: Option<(Library, History)>,
    /// What the library's scan found, if one was opened.
    pub problems: Vec<Problem>,
    /// Why the last library open couldn't be reopened, if it couldn't.
    pub error: Option<String>,
    /// The libraries that the app knows.
    pub libraries: Libraries,
}

/// What the interface is started with.
#[derive(Clone)]
struct Session {
    player: Arc<Player>,
    /// Where the media controls' covers are kept, in the app's directory.
    covers: CoverCache,
    /// The libraries that the app knows. Only used on blocking threads.
    libraries: Arc<Mutex<Libraries>>,
    /// The library open at startup, if any.
    library: Option<LibrarySession>,
    /// What the scan of the library open at startup found.
    problems: Arc<[ProblemGroup]>,
    /// Why the last library open couldn't be reopened, if it couldn't.
    error: Option<String>,
}

/// Opens the window, which runs until it is closed. The player is shut down as the app exits.
///
/// The interface reads the settings through a connection other than the player's.
pub fn launch(player: Player, startup: Startup, app_dir: &AppDir) -> Result<(), storage::Error> {
    let Startup { library, problems, error, mut libraries } = startup;
    let problems = ProblemGroup::group(&problems).into();
    let mut settings = Settings::open(app_dir)?;
    let library = match library {
        Some((library, history)) => {
            let known = libraries.get(library.root())?;
            Some(LibrarySession::open(library, history, known)?)
        },
        None => None,
    };
    let libraries = Arc::new(Mutex::new(libraries));
    // Read before the window opens, so that the window starts in the right layout. The library's own,
    // such as how its grids are sorted, are read as it opens.
    let layout = SavedLayout::load(&mut settings);
    #[cfg(desktop)]
    let geometry = WindowGeometry::load(&mut settings);
    #[cfg(not(desktop))]
    let pane = panes::Pane::load(&mut settings);
    let video_artwork = VideoArtwork::load(&mut settings);
    let covers = CoverCache::new(app_dir);
    let settings = SharedSettings::new(settings);
    let player = Arc::new(player);
    #[cfg(desktop)]
    let tracker = WindowTracker::new(geometry);
    #[cfg(desktop)]
    let (tracker_on_exit, settings_on_exit) = (tracker.clone(), settings.clone());
    let on_exit = Arc::clone(&player);
    let window = WindowBuilder::new()
        .with_title(window_title(library.as_ref()))
        .with_min_inner_size(WindowFit::MIN_SIZE);
    #[cfg(desktop)]
    let window = geometry.build(window);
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
                #[cfg(desktop)]
                tracker_on_exit.save_now(&settings_on_exit);
            }
        });
    // Chooses the platform whose feature is enabled.
    let builder = LaunchBuilder::new()
        .with_cfg(config)
        .with_context(Session { player, covers, libraries, library, problems, error })
        .with_context(settings)
        .with_context(video_artwork)
        .with_context(layout);
    #[cfg(desktop)]
    let builder = builder.with_context(tracker);
    #[cfg(not(desktop))]
    let builder = builder.with_context(pane);
    builder.launch(App);
    Ok(())
}

/// The window's title, which names the library that is open, if any.
fn window_title(library: Option<&LibrarySession>) -> String {
    match library {
        Some(library) => format!("Music Player – {}", library.name),
        None => "Music Player".to_owned(),
    }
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
#[cfg(desktop)]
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
#[cfg(desktop)]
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

/// What is shared between libraries, and the library that is open, if any.
#[component]
fn App() -> Element {
    let session = use_context::<Session>();
    Icon::use_handler();
    #[cfg(desktop)]
    {
        use_devtools_shortcut();
        use_context::<WindowTracker>().use_following();
    }
    let focus = WindowFocus::use_new();
    use_context_provider(|| focus);
    let remote = use_context_provider(|| Remote(CopyValue::new(session.player.commands().clone())));
    let state = use_watch(|| session.player.state());
    let position = use_watch(|| session.player.position());
    use_context_provider(|| Live { state, position });
    let mut notices = NoticeList::use_new();
    use_context_provider(|| notices);
    let switch = use_context_provider(|| {
        let libraries = Arc::clone(&session.libraries);
        LibrarySwitch::new(session.library.clone(), libraries, remote, notices)
    });
    use_effect(move || window().set_title(&window_title(switch.current().as_ref())));
    // Kept here so that it stays as it was chosen when another library is opened.
    let video_artwork = use_context::<VideoArtwork>();
    use_context_provider(|| Signal::new(video_artwork));
    let library_drag = use_context_provider(LibraryDrag::new);
    let layout = use_context::<SavedLayout>();
    // How much of the sidebar the user chose for the queue, such as expanding it to take space from
    // the now-playing panel. Its toggle is in the queue's header. A short window can override the
    // choice without changing it.
    let queue_chosen = use_signal(|| layout.queue_mode);
    let sidebar_width = SidebarWidth::use_new(layout.sidebar_width);
    let fit = WindowFit::use_current(sidebar_width.chosen.into());
    // On phones, each pane fills the screen, so the queue follows the choice alone, and the panes
    // are scrolled between. Only phones hide the queue.
    #[cfg(desktop)]
    let (class, queue_mode) = (
        fit().class(),
        if fit().queue_expanded(queue_chosen().expanded()) { QueueMode::Expanded } else { QueueMode::Collapsed },
    );
    #[cfg(desktop)]
    let onscrollend = |_: ScrollEvent| {};
    #[cfg(not(desktop))]
    let (class, queue_mode) = ("app phone", queue_chosen());
    #[cfg(not(desktop))]
    let onscrollend = {
        let panes = panes::Panes::use_new();
        use_context_provider(|| panes);
        let back = back::BackStack::use_new();
        use_context_provider(|| back);
        move |event: ScrollEvent| panes.scrolled(&event)
    };
    // Saves the width when the button is released, even if that was outside the window.
    let settings = use_context::<SharedSettings>();
    let finish_resize = move |settings: &SharedSettings| {
        sidebar_width.finish(fit(), settings.clone(), notices);
    };

    use_hook(|| {
        notices.scan_problems(&session.problems);
        if let Some(error) = session.error.clone() {
            notices.error(error);
        }
        let player = Arc::clone(&session.player);
        spawn(async move {
            while let Some(notice) = player.next_notice().await {
                notices.push(Level::from(&notice), notice.to_string());
            }
        });
    });
    desktop::use_system_controls(notices);

    rsx! {
        style { {STYLE} }
        div {
            class: "{class}",
            class: if sidebar_width.dragging() { "resizing" },
            style: "--sidebar-width: {fit().sidebar}px",
            onmousemove: {
                let settings = settings.clone();
                move |event: MouseEvent| {
                    if !sidebar_width.dragging() {
                        return;
                    }
                    if event.held_buttons().is_empty() {
                        finish_resize(&settings);
                    } else {
                        sidebar_width.drag_to(event.client_coordinates().x);
                    }
                }
            },
            onmouseup: move |_| {
                if sidebar_width.dragging() {
                    finish_resize(&settings);
                }
            },
            // The queue stops these, so they only arrive from elsewhere.
            ondragover: move |_| library_drag.leave(),
            onscrollend,
            match switch.current() {
                Some(library) => rsx! {
                    LibraryView { library, queue_mode, queue_chosen, sidebar_width }
                },
                None => rsx! { LibrarySelection {} },
            }
        }
    }
}

/// The sidebar and the content area, for the library that is open. Everything here belongs to the
/// library, so it starts again whenever another is opened.
#[component]
fn LibraryView(
    library: LibrarySession,
    queue_mode: QueueMode,
    queue_chosen: Signal<QueueMode>,
    sidebar_width: SidebarWidth,
) -> Element {
    Artwork::use_handler(Source::Library, Arc::clone(&library.root), Some(library.thumbnails.clone()));
    Artwork::use_handler(Source::Playlists, Arc::clone(&library.playlists), Some(library.thumbnails.clone()));
    Artwork::use_handler(Source::Queries, Arc::clone(&library.queries), Some(library.thumbnails.clone()));
    Artwork::use_handler(Source::Embedded, Arc::clone(&library.root), None);
    let shared = use_context_provider(|| library.library.clone());
    let remote = use_context::<Remote>();
    let notices = use_context::<NoticeList>();
    use_context_provider(ItemMenu::new);
    let changes = use_context_provider(PlaylistChanges::new);
    changes.use_following(shared.images_changed());
    let sidebar_playlist =
        use_context_provider(|| SidebarPlaylist::new(shared.clone(), remote, notices));
    use_context_provider(|| Enqueuer::new(shared.clone(), remote, notices, sidebar_playlist, changes));
    let switch = use_context::<LibrarySwitch>();
    // The playlist open in the sidebar follows changes to it, wherever they were made, and rescans,
    // which can change which of its tracks are in the library.
    use_effect(move || {
        changes.track();
        switch.scans();
        sidebar_playlist.refresh();
    });
    use_context_provider(|| library.settings.clone());
    use_context_provider(|| Sorts::new(library.sorts));
    use_context_provider(|| PlaylistsTab::new(library.playlist_filter));
    // Provided here rather than in the content area, so that the menu can open and leave pages.
    use_context_provider(|| Navigator::new(library.tab));
    #[cfg(not(desktop))]
    panes::use_library_back(queue_chosen);
    let queue_expanded = queue_mode.expanded();
    // On phones, swiping the panel steps the queue's mode.
    #[cfg(desktop)]
    let now_playing = rsx! { NowPlaying { queue_expanded } };
    #[cfg(not(desktop))]
    let now_playing = rsx! {
        panes::QueueSwipe { mode: queue_chosen, NowPlaying { queue_expanded } }
    };

    rsx! {
        aside { class: queue_mode.sidebar_class(),
            div {
                class: "sidebar-edge",
                title: "Resize",
                onmousedown: move |_| sidebar_width.start(),
            }
            {now_playing}
            QueueList { mode: queue_chosen }
        }
        // Made again after a rescan, so that every page reads the library again. The pages that led
        // to the current one are kept, by the navigator. It's a list of one, as only a list's keys
        // replace what they key.
        for scans in [switch.scans()] {
            Content { key: "{scans}" }
        }
        ItemMenus {}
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

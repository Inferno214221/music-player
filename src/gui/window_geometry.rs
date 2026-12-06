//! The window's size, position and whether it's maximised, saved when it is hidden and as the app
//! exits, and restored when it is shown and at startup.

use std::sync::{Arc, Mutex};

use diesel::QueryResult;
use dioxus::{
    desktop::{
        LogicalSize,
        WindowBuilder,
        tao::{
            dpi::{PhysicalPosition, PhysicalSize},
            event::{Event, WindowEvent},
            monitor::MonitorHandle,
            window::Window,
        },
        use_wry_event_handler,
        window,
    },
    prelude::*,
};

use crate::state::Settings;

use super::{library::SharedLibrary, notices::NoticeList};

/// Where the window is and how big it is when it isn't maximised, and whether it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WindowGeometry {
    /// The outer position, in physical pixels. Without one, the window manager places the window.
    position: Option<PhysicalPosition<i32>>,
    /// The inner size, in logical pixels.
    size: LogicalSize<f64>,
    maximised: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        WindowGeometry { position: None, size: LogicalSize::new(1200.0, 800.0), maximised: false }
    }
}

impl WindowGeometry {
    const X: &str = "window.x";
    const Y: &str = "window.y";
    const WIDTH: &str = "window.width";
    const HEIGHT: &str = "window.height";
    const MAXIMISED: &str = "window.maximised";

    /// Reads the geometry that was saved, using the default for any part that wasn't or can't be
    /// read. The position and size are each only used whole.
    pub(super) fn load(settings: &mut Settings) -> Self {
        let mut read = |name| settings.get(name).ok().flatten();
        let default = WindowGeometry::default();
        let position = read(Self::X).and_then(|x| x.parse().ok())
            .zip(read(Self::Y).and_then(|y| y.parse().ok()))
            .map(|(x, y)| PhysicalPosition::new(x, y));
        let length = |value: Option<String>| value
            .and_then(|value| value.parse().ok())
            .filter(|length: &f64| length.is_finite() && *length > 0.0);
        let size = length(read(Self::WIDTH))
            .zip(length(read(Self::HEIGHT)))
            .map_or(default.size, |(width, height)| LogicalSize::new(width, height));
        let maximised = read(Self::MAXIMISED).and_then(|value| value.parse().ok()).unwrap_or_default();
        WindowGeometry { position, size, maximised }
    }

    /// Saves the geometry, leaving any saved position if it has none.
    fn save(self, settings: &mut Settings) -> QueryResult<()> {
        if let Some(position) = self.position {
            settings.set(Self::X, &position.x.to_string())?;
            settings.set(Self::Y, &position.y.to_string())?;
        }
        settings.set(Self::WIDTH, &self.size.width.to_string())?;
        settings.set(Self::HEIGHT, &self.size.height.to_string())?;
        settings.set(Self::MAXIMISED, &self.maximised.to_string())
    }

    /// The window as it starts. Its position is only checked once it exists.
    pub(super) fn build(self, window: WindowBuilder) -> WindowBuilder {
        let window = window.with_inner_size(self.size).with_maximized(self.maximised);
        match self.position {
            Some(position) => window.with_position(position),
            None => window,
        }
    }

    /// Shows the hidden window with this geometry. A position off every screen is left to the window
    /// manager.
    ///
    /// The window manager forgets a hidden window, so a maximised one would have nothing to return to
    /// when it is un-maximised. It is shown un-maximised first, then maximised.
    fn show(self, window: &Window) {
        window.set_maximized(false);
        window.set_inner_size(self.size);
        if let Some(position) = self.position.filter(|&position| self.fits(window, position)) {
            window.set_outer_position(position);
        }
        window.set_visible(true);
        if self.maximised {
            window.set_maximized(true);
        }
    }

    /// Whether the window would overlap a screen at `position`.
    fn fits(self, window: &Window, position: PhysicalPosition<i32>) -> bool {
        let size: PhysicalSize<i32> = self.size.to_physical(window.scale_factor());
        window.available_monitors().any(|monitor| {
            let (start, end) = (monitor.position(), monitor.size());
            position.x < start.x + end.width as i32
                && position.y < start.y + end.height as i32
                && position.x + size.width > start.x
                && position.y + size.height > start.y
        })
    }

    /// Moves the window to the centre of the primary screen if it started off every screen. It can't
    /// be checked before it exists.
    fn keep_on_screen(self, window: &Window) {
        let Some(position) = self.position else {
            return;
        };
        if self.fits(window, position) {
            return;
        }
        let monitor: Option<MonitorHandle> =
            window.primary_monitor().or_else(|| window.available_monitors().next());
        if let Some(monitor) = monitor {
            let (start, screen, outer) = (monitor.position(), monitor.size(), window.outer_size());
            let centre = |start: i32, screen: u32, outer: u32| start + (screen as i32 - outer as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(
                centre(start.x, screen.width, outer.width),
                centre(start.y, screen.height, outer.height),
            ));
        }
    }
}

/// The window's geometry as it was last seen, along with the one before it.
#[derive(Debug)]
struct Seen {
    current: WindowGeometry,
    previous: WindowGeometry,
}

impl Seen {
    /// Takes in the window's position and size, and whether it's maximised. Only a window that
    /// isn't maximised changes the position and size kept.
    fn observe(&mut self, position: PhysicalPosition<i32>, size: LogicalSize<f64>, maximised: bool) {
        if maximised {
            // The maximised size can be seen before the window says that it's maximised. If it was,
            // the geometry from before it is kept instead.
            if !self.current.maximised && self.current.size == size {
                self.current = self.previous;
            }
            self.current.maximised = true;
        } else {
            let seen = WindowGeometry { position: Some(position), size, maximised: false };
            if seen != self.current {
                self.previous = self.current;
                self.current = seen;
            }
        }
    }
}

/// Follows the window's geometry, so that it can be saved even as the app exits. Cheap to clone.
#[derive(Clone)]
pub(super) struct WindowTracker(Arc<Mutex<Seen>>);

impl WindowTracker {
    /// Starts with the geometry that the window was built with.
    pub(super) fn new(saved: WindowGeometry) -> Self {
        WindowTracker(Arc::new(Mutex::new(Seen { current: saved, previous: saved })))
    }

    fn current(&self) -> WindowGeometry {
        self.lock().current
    }

    /// Nothing panics while holding the lock, so it is never poisoned.
    fn lock(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.0.lock().expect("the window's geometry is never poisoned")
    }

    /// Follows the window as it is moved and resized, for as long as the component exists. A window
    /// that started off every screen is moved onto one first.
    pub(super) fn use_following(&self) {
        use_hook(|| self.current().keep_on_screen(&window().window));
        let tracker = self.clone();
        use_wry_event_handler(move |event, _| {
            if let Event::WindowEvent { event: WindowEvent::Moved(_) | WindowEvent::Resized(_), .. } = event {
                let window = window();
                // A hidden window is reported as un-maximised, at its maximised size, so what's seen
                // while it's hidden is ignored.
                if window.is_visible() && let Ok(position) = window.outer_position() {
                    let size = window.inner_size().to_logical(window.scale_factor());
                    tracker.lock().observe(position, size, window.is_maximized());
                }
            }
        });
    }

    /// Shows the hidden window with the geometry it was last seen with.
    pub(super) fn show(&self, window: &Window) {
        self.current().show(window);
    }

    /// Saves the geometry in the background.
    pub(super) fn save(&self, library: SharedLibrary, mut notices: NoticeList) {
        let geometry = self.current();
        spawn(async move {
            if let Err(error) = library.with_settings(move |settings| geometry.save(settings)).await {
                notices.error(format!("can't save the window's size and position: {error}"));
            }
        });
    }

    /// Saves the geometry on this thread, as the app exits.
    pub(super) fn save_now(&self, library: &SharedLibrary) {
        let geometry = self.current();
        if let Err(error) = library.with_settings_now(|settings| geometry.save(settings)) {
            eprintln!("can't save the window's size and position: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use dioxus::desktop::{LogicalSize, tao::dpi::PhysicalPosition};

    use super::{Seen, WindowGeometry};
    use crate::{fixture::Fixture, state::Settings};

    fn geometry(x: i32, y: i32, width: f64, height: f64, maximised: bool) -> WindowGeometry {
        WindowGeometry {
            position: Some(PhysicalPosition::new(x, y)),
            size: LogicalSize::new(width, height),
            maximised,
        }
    }

    fn seen(start: WindowGeometry) -> Seen {
        Seen { current: start, previous: start }
    }

    fn observe(seen: &mut Seen, x: i32, y: i32, width: f64, height: f64, maximised: bool) {
        seen.observe(PhysicalPosition::new(x, y), LogicalSize::new(width, height), maximised);
    }

    #[test]
    fn follows_a_window_that_is_not_maximised() {
        let mut seen = seen(WindowGeometry::default());
        observe(&mut seen, 10, 20, 900.0, 700.0, false);
        observe(&mut seen, 30, 40, 900.0, 700.0, false);
        assert_eq!(seen.current, geometry(30, 40, 900.0, 700.0, false));
    }

    #[test]
    fn maximising_keeps_the_size_and_position_from_before() {
        let mut seen = seen(geometry(10, 20, 900.0, 700.0, false));
        observe(&mut seen, 0, 0, 1920.0, 1080.0, true);
        assert_eq!(seen.current, geometry(10, 20, 900.0, 700.0, true));
        observe(&mut seen, 10, 20, 900.0, 700.0, false);
        assert_eq!(seen.current, geometry(10, 20, 900.0, 700.0, false));
    }

    #[test]
    fn a_maximised_size_seen_too_early_is_undone() {
        let mut seen = seen(geometry(10, 20, 900.0, 700.0, false));
        observe(&mut seen, 0, 0, 1920.0, 1080.0, false);
        observe(&mut seen, 0, 0, 1920.0, 1080.0, true);
        assert_eq!(seen.current, geometry(10, 20, 900.0, 700.0, true));
    }

    fn load(values: &[(&str, &str)]) -> WindowGeometry {
        let fixture = Fixture::new();
        let library = fixture.open();
        let mut settings = Settings::open(library.data_dir()).unwrap();
        for (name, value) in values {
            settings.set(name, value).unwrap();
        }
        WindowGeometry::load(&mut settings)
    }

    #[test]
    fn defaults_when_nothing_is_saved() {
        assert_eq!(load(&[]), WindowGeometry::default());
    }

    #[test]
    fn restores_what_was_saved() {
        let fixture = Fixture::new();
        let library = fixture.open();
        let mut settings = Settings::open(library.data_dir()).unwrap();
        let saved = geometry(-30, 40, 900.5, 700.0, true);
        saved.save(&mut settings).unwrap();
        assert_eq!(WindowGeometry::load(&mut settings), saved);
    }

    #[test]
    fn parts_that_can_not_be_read_are_left_out_whole() {
        let loaded = load(&[
            (WindowGeometry::X, "10"),
            (WindowGeometry::WIDTH, "900"),
            (WindowGeometry::HEIGHT, "-1"),
            (WindowGeometry::MAXIMISED, "yes"),
        ]);
        assert_eq!(loaded, WindowGeometry::default());
    }
}

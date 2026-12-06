//! What the desktop's controls, such as the tray icon and media controls, ask the app to do.

/// Something asked of the app or its window. Playback is controlled without the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRequest {
    /// Shows the window if it's hidden, or hides it.
    ToggleWindow,
    /// Shows the window if it's hidden, and focuses it.
    RaiseWindow,
    Quit,
}

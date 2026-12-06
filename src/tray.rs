//! The tray icon, through the StatusNotifierItem D-Bus protocol.

use ksni::{Handle, MenuItem, TrayMethods, menu::StandardItem};
use tokio::sync::{mpsc, watch};

/// What the tray icon asks the app to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayRequest {
    /// Shows the window if it's hidden, or hides it.
    ToggleWindow,
    Quit,
}

/// The tray icon, which follows whether the window is shown.
pub struct TrayIcon {
    handle: Handle<Item>,
    window_shown: watch::Receiver<bool>,
}

/// What the tray icon shows, which ksni reads.
struct Item {
    requests: mpsc::UnboundedSender<TrayRequest>,
    window_shown: bool,
}

impl TrayIcon {
    /// Shows the tray icon, which sends what it's asked to do to `requests`.
    pub async fn spawn(
        window_shown: watch::Receiver<bool>,
        requests: mpsc::UnboundedSender<TrayRequest>,
    ) -> Result<Self, ksni::Error> {
        let item = Item { requests, window_shown: *window_shown.borrow() };
        let handle = item.spawn().await?;
        Ok(TrayIcon { handle, window_shown })
    }

    /// Publishes changes until whatever sends whether the window is shown stops.
    pub async fn run(mut self) {
        while self.window_shown.changed().await.is_ok() {
            let shown = *self.window_shown.borrow_and_update();
            self.handle.update(|item| item.window_shown = shown).await;
        }
    }
}

impl Item {
    /// The receiver is only dropped as the app exits, so a failure is ignored.
    fn request(&self, request: TrayRequest) {
        let _ = self.requests.send(request);
    }

    /// A menu item that sends `request` when activated.
    fn action(label: &str, request: TrayRequest) -> MenuItem<Self> {
        StandardItem {
            label: label.to_owned(),
            activate: Box::new(move |item: &mut Self| item.request(request)),
            ..StandardItem::default()
        }.into()
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").to_owned()
    }

    fn title(&self) -> String {
        "Music Player".to_owned()
    }

    /// A placeholder from the icon theme.
    fn icon_name(&self) -> String {
        "multimedia-audio-player".to_owned()
    }

    /// Usually a left click.
    fn activate(&mut self, _x: i32, _y: i32) {
        self.request(TrayRequest::ToggleWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let toggle = if self.window_shown { "Hide Window" } else { "Show Window" };
        vec![
            Self::action(toggle, TrayRequest::ToggleWindow),
            MenuItem::Separator,
            Self::action("Quit", TrayRequest::Quit),
        ]
    }
}

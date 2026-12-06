//! Which cover is shown for the current track, chosen in the settings and saved in `state.sqlite`.

use dioxus::prelude::*;
use tokio::sync::watch;

use super::{library::SharedLibrary, notices::NoticeList, use_watch};
use crate::{cover::CoverSource, state::Settings};

/// The choice of cover, which whatever shows the current track's cover follows. Cheap to clone.
#[derive(Clone)]
pub(super) struct CoverChoice(watch::Sender<CoverSource>);

impl CoverChoice {
    const SETTING: &str = "cover.source";

    /// Reads the choice that was saved, or the default if it wasn't or can't be read.
    pub(super) fn load(settings: &mut Settings) -> Self {
        let source = settings.get(Self::SETTING).ok().flatten()
            .and_then(|name| CoverSource::from_name(&name))
            .unwrap_or_default();
        CoverChoice(watch::Sender::new(source))
    }

    /// Follows the choice, such as for the tray icon.
    pub(super) fn subscribe(&self) -> watch::Receiver<CoverSource> {
        self.0.subscribe()
    }

    /// The choice, kept up to date, for as long as the component exists.
    pub(super) fn use_current(&self) -> ReadSignal<CoverSource> {
        use_watch(|| self.subscribe())
    }

    /// Switches to the other cover, and saves the choice in the background.
    pub(super) fn toggle(&self, library: SharedLibrary, mut notices: NoticeList) {
        self.0.send_modify(|source| *source = source.toggled());
        let name = self.0.borrow().name().to_owned();
        spawn(async move {
            if let Err(error) = library.save_setting(Self::SETTING.to_owned(), name).await {
                notices.error(format!("can't save which cover is shown: {error}"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::CoverChoice;
    use crate::{cover::CoverSource, fixture::Fixture, state::Settings};

    fn load(value: Option<&str>) -> CoverSource {
        let fixture = Fixture::new();
        let library = fixture.open();
        let mut settings = Settings::open(library.data_dir()).unwrap();
        if let Some(value) = value {
            settings.set(CoverChoice::SETTING, value).unwrap();
        }
        *CoverChoice::load(&mut settings).0.borrow()
    }

    #[test]
    fn restores_what_was_saved_or_defaults() {
        assert_eq!(load(None), CoverSource::Directory);
        assert_eq!(load(Some("embedded")), CoverSource::Embedded);
        assert_eq!(load(Some("directory")), CoverSource::Directory);
        assert_eq!(load(Some("disc")), CoverSource::Directory);
    }
}

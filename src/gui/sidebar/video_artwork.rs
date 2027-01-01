//! The current album's video cover, shown in place of its still one while the setting for it is on,
//! which is saved in `app.sqlite`.

use dioxus::prelude::*;

use crate::gui::{
    components::{artwork::{Artwork, Source}, notices::NoticeList},
    library::{LibrarySwitch, SharedSettings},
};
use crate::{app_data::Settings, model::ArcPath};

/// Loads and plays the video, in the webview.
const PLAY: &str = include_str!("video_artwork.js");

/// Whether the now-playing panel shows albums' video covers. Off unless it was saved as on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VideoArtwork(bool);

impl VideoArtwork {
    const SETTING: &str = "cover.video";

    /// Reads the choice that was saved, or the default if it wasn't or can't be read.
    pub(crate) fn load(settings: &mut Settings) -> Self {
        let saved = settings.get(Self::SETTING).ok().flatten();
        VideoArtwork(saved.and_then(|value| value.parse().ok()).unwrap_or(false))
    }

    pub(super) fn is_on(self) -> bool {
        self.0
    }

    /// Turns it on or off, saving the choice in the background.
    pub(super) fn toggle(mut chosen: Signal<Self>, settings: &SharedSettings, notices: NoticeList) {
        let toggled = !chosen.peek().0;
        chosen.set(VideoArtwork(toggled));
        settings.save_later(notices, Self::SETTING, toggled.to_string(), "whether video artwork is shown");
    }
}

/// The video cover at `path`, relative to the library's root, over the still cover, which pauses while
/// the music is `paused`. It's only seen once its first frame has loaded, even if it's paused, so the
/// still cover is left until then, or if there is no video, or it can't be played.
#[component]
pub(super) fn VideoCover(path: ArcPath, paused: bool) -> Element {
    let scans = use_context::<LibrarySwitch>().scans();
    let url = Artwork::versioned_url(&Artwork::url(Source::Library, &path), scans, None);

    rsx! {
        // Made again for each video. It's a list of one, as only a list's keys replace what they key.
        for url in [url] {
            video {
                key: "{url}",
                class: "cover video-cover",
                // Read by video_artwork.js.
                "data-url": "{url}",
                "data-paused": paused.then_some("true"),
                onmounted: |_| {
                    document::eval(PLAY);
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VideoArtwork;
    use crate::{app_data::Settings, fixture::Fixture};

    fn load(value: Option<&str>) -> bool {
        let fixture = Fixture::new();
        let mut settings = Settings::open(&fixture.app_dir()).unwrap();
        if let Some(value) = value {
            settings.set(VideoArtwork::SETTING, value).unwrap();
        }
        VideoArtwork::load(&mut settings).is_on()
    }

    #[test]
    fn restores_what_was_saved_or_is_off() {
        assert!(!load(None));
        assert!(load(Some("true")));
        assert!(!load(Some("false")));
        assert!(!load(Some("sometimes")));
    }
}

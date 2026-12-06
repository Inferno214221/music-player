//! Serves images from the library, and playlists' and queries' images, to the webview.

use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use dioxus::{
    desktop::{
        RequestAsyncResponder,
        use_asset_handler,
        wry::http::{Response, StatusCode},
    },
    prelude::*,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use super::icons::{Icon, ThemeIcon};
use crate::cover::EmbeddedCover;

/// A directory that images are served from, each by its own asset handler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Source {
    /// The library's root.
    #[default]
    Library,
    /// The library's playlists, in its data directory.
    Playlists,
    /// The library's queries, in its data directory.
    Queries,
    /// The covers embedded in the library's tracks, each by the track's path.
    Embedded,
}

impl Source {
    /// The name of the source's asset handler, which is the first part of each of its URLs.
    const fn handler(self) -> &'static str {
        match self {
            Source::Library => "artwork",
            Source::Playlists => "playlist-image",
            Source::Queries => "query-image",
            Source::Embedded => "embedded-cover",
        }
    }

    /// Whether it serves the file at `path`: an image, or a track for embedded covers.
    fn serves(self, path: &Path) -> bool {
        match self {
            Source::Embedded => {
                path.extension().and_then(|extension| extension.to_str())
                    .is_some_and(|extension| matches!(extension, "flac" | "mp3"))
            },
            _ => Artwork::mime(path).is_some(),
        }
    }

    /// Reads the image for the file at `path`, with its MIME type if it's known.
    fn read(self, path: &Path) -> Option<(Vec<u8>, Option<String>)> {
        match self {
            Source::Embedded => EmbeddedCover::read(path).map(|cover| (cover.data, cover.mime)),
            _ => Some((fs::read(path).ok()?, Some(Artwork::mime(path)?.to_owned()))),
        }
    }
}

/// Answers requests for images within a source's directory.
#[derive(Clone)]
pub(super) struct Artwork {
    source: Source,
    root: Arc<Path>,
}

impl Artwork {
    /// Everything except the characters that never need escaping.
    const ESCAPED: &AsciiSet =
        &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

    /// Serves images from within `root`, for as long as the calling component exists.
    pub(super) fn use_handler(source: Source, root: Arc<Path>) {
        let artwork = Artwork { source, root };
        use_asset_handler(source.handler(), move |request, responder| {
            artwork.respond(request.uri().path(), responder);
        });
    }

    /// The URL of an image, from its path relative to its source's directory.
    pub(super) fn url(source: Source, path: &Path) -> String {
        let mut url = format!("/{}", source.handler());
        for part in path {
            url.push('/');
            // Paths are used as seen, so names that aren't UTF-8 can't be served.
            url.extend(utf8_percent_encode(&part.to_string_lossy(), Self::ESCAPED));
        }
        url
    }

    fn mime(path: &Path) -> Option<&'static str> {
        match path.extension()?.to_str()? {
            "jpg" | "jpeg" => Some("image/jpeg"),
            "png" => Some("image/png"),
            "webp" => Some("image/webp"),
            "svg" => Some("image/svg+xml"),
            _ => None,
        }
    }

    /// The file that a URL refers to, provided that it is within the source's directory and is one
    /// that the source serves.
    ///
    /// This is decided from the path alone. Canonicalising would break libraries that contain
    /// symlinks, because their targets can be elsewhere.
    fn resolve(&self, url_path: &str) -> Option<PathBuf> {
        let encoded = url_path.strip_prefix('/')?
            .strip_prefix(self.source.handler())?
            .strip_prefix('/')?;
        let decoded = percent_decode_str(encoded).decode_utf8().ok()?;
        let path = Path::new(decoded.as_ref());
        let is_inside = path.components().all(|part| matches!(part, Component::Normal(_)));
        (is_inside && self.source.serves(path)).then(|| self.root.join(path))
    }

    fn respond(&self, url_path: &str, responder: RequestAsyncResponder) {
        let (resolved, source) = (self.resolve(url_path), self.source);
        // Handlers run on the UI thread, so reading the file must not.
        tokio::task::spawn_blocking(move || {
            let response = match resolved.and_then(|path| source.read(&path)) {
                Some((bytes, Some(mime))) => Response::builder().header("Content-Type", mime).body(bytes),
                // The webview works out the type itself.
                Some((bytes, None)) => Response::builder().body(bytes),
                None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
            };
            responder.respond(response.expect("the response is always valid"));
        });
    }
}

/// An image, from its path relative to its source's directory, which is the library unless given.
/// Without one, or if it can't be loaded, this is the fallback, or else a placeholder.
///
/// An image that can be replaced should have a `version` that changes with it, such as when it was
/// modified, as the webview would otherwise show the old image from its cache.
#[component]
pub(super) fn ArtworkImage(
    path: Option<PathBuf>,
    class: &'static str,
    fallback: Option<Element>,
    #[props(default)] source: Source,
    version: Option<u64>,
) -> Element {
    // The URL that failed, so that another one is tried.
    let mut failed = use_signal(|| None::<String>);
    let url = path.map(|path| {
        let url = Artwork::url(source, &path);
        match version {
            // Only the path is used to find the file.
            Some(version) => format!("{url}?v={version}"),
            None => url,
        }
    });
    match (url.filter(|url| failed.read().as_ref() != Some(url)), fallback) {
        (Some(url), _) => rsx! {
            img {
                class,
                src: url.clone(),
                onerror: move |_| failed.set(Some(url.clone())),
            }
        },
        (None, Some(fallback)) => fallback,
        (None, None) => rsx! {
            div { class: "{class} placeholder", ThemeIcon { icon: Icon::Music } }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Artwork, Source};

    fn artwork() -> Artwork {
        Artwork { source: Source::Library, root: Path::new("/library").into() }
    }

    fn playlists() -> Artwork {
        Artwork { source: Source::Playlists, root: Path::new("/data/playlists").into() }
    }

    #[test]
    fn urls_round_trip() {
        for path in ["A & B/x.jpg", "100%/a#b?c.png", "Sigur Rós/'(“x”)_ +.jpg", "a%2Fb/x.jpg"] {
            let path = Path::new(path);
            let resolved = artwork().resolve(&Artwork::url(Source::Library, path));
            assert_eq!(resolved, Some(Path::new("/library").join(path)));
        }
    }

    #[test]
    fn each_source_serves_only_its_own_urls() {
        let url = Artwork::url(Source::Playlists, Path::new("Road_ Trip.svg"));
        assert_eq!(playlists().resolve(&url), Some(Path::new("/data/playlists/Road_ Trip.svg").to_path_buf()));
        assert_eq!(artwork().resolve(&url), None);
        assert_eq!(playlists().resolve(&Artwork::url(Source::Library, Path::new("x.jpg"))), None);
        assert_eq!(playlists().resolve("/playlist-image/../x.jpg"), None);
    }

    #[test]
    fn embedded_covers_are_served_by_their_tracks() {
        let embedded = Artwork { source: Source::Embedded, root: Path::new("/library").into() };
        let track = Path::new("A/X/1 - Song.flac");
        assert_eq!(embedded.resolve(&Artwork::url(Source::Embedded, track)), Some(Path::new("/library").join(track)));
        assert_eq!(embedded.resolve(&Artwork::url(Source::Embedded, Path::new("A/X/cover.jpg"))), None);
        assert_eq!(artwork().resolve(&Artwork::url(Source::Library, track)), None);
        assert_eq!(embedded.resolve("/embedded-cover/../x.flac"), None);
    }

    #[test]
    fn stays_inside_the_library() {
        for url in [
            "/artwork/../x.jpg",
            "/artwork/..%2Fx.jpg",
            "/artwork/a/%2E%2E/%2E%2E/x.jpg",
            "/artwork//etc/x.jpg",
            "/artwork/%2Fetc/x.jpg",
            "/artwork/new.html",
            "/other/x.jpg",
        ] {
            assert_eq!(artwork().resolve(url), None, "{url}");
        }
    }
}

//! Serves images from the library to the webview.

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

/// Answers requests for images within a library's root.
#[derive(Clone)]
pub(super) struct Artwork {
    root: Arc<Path>,
}

impl Artwork {
    /// The name of the asset handler, which is the first part of every artwork URL.
    const HANDLER: &str = "artwork";

    /// Everything except the characters that never need escaping.
    const ESCAPED: &AsciiSet =
        &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

    /// Serves images from within `root`, for as long as the calling component exists.
    pub(super) fn use_handler(root: Arc<Path>) {
        let artwork = Artwork { root };
        use_asset_handler(Self::HANDLER, move |request, responder| {
            artwork.respond(request.uri().path(), responder);
        });
    }

    /// The URL of an image, from its path relative to the library.
    pub(super) fn url(path: &Path) -> String {
        let mut url = format!("/{}", Self::HANDLER);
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
            _ => None,
        }
    }

    /// The file that a URL refers to, provided that it is an image within the library.
    ///
    /// This is decided from the path alone. Canonicalising would break libraries that contain
    /// symlinks, because their targets can be elsewhere.
    fn resolve(&self, url_path: &str) -> Option<(PathBuf, &'static str)> {
        let encoded = url_path.strip_prefix('/')?.strip_prefix(Self::HANDLER)?.strip_prefix('/')?;
        let decoded = percent_decode_str(encoded).decode_utf8().ok()?;
        let path = Path::new(decoded.as_ref());
        let is_inside = path.components().all(|part| matches!(part, Component::Normal(_)));
        if !is_inside {
            return None;
        }
        Some((self.root.join(path), Self::mime(path)?))
    }

    fn respond(&self, url_path: &str, responder: RequestAsyncResponder) {
        let resolved = self.resolve(url_path);
        // Handlers run on the UI thread, so reading the file must not.
        tokio::task::spawn_blocking(move || {
            let image = resolved.and_then(|(path, mime)| Some((fs::read(path).ok()?, mime)));
            let response = match image {
                Some((bytes, mime)) => Response::builder().header("Content-Type", mime).body(bytes),
                None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
            };
            responder.respond(response.expect("the response is always valid"));
        });
    }
}

/// An image from the library, from its path relative to the library. Without one, or if it can't
/// be loaded, this is the fallback, or else a placeholder.
#[component]
pub(super) fn ArtworkImage(
    path: Option<PathBuf>,
    class: &'static str,
    fallback: Option<Element>,
) -> Element {
    // The URL that failed, so that another one is tried.
    let mut failed = use_signal(|| None::<String>);
    let url = path.map(|path| Artwork::url(&path));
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
            div { class: "{class} placeholder", "♪" }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Artwork;

    fn artwork() -> Artwork {
        Artwork { root: Path::new("/library").into() }
    }

    #[test]
    fn urls_round_trip() {
        for path in ["A & B/x.jpg", "100%/a#b?c.png", "Sigur Rós/'(“x”)_ +.jpg", "a%2Fb/x.jpg"] {
            let path = Path::new(path);
            let resolved = artwork().resolve(&Artwork::url(path)).map(|(path, _)| path);
            assert_eq!(resolved, Some(Path::new("/library").join(path)));
        }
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

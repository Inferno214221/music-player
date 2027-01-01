//! Serves images from the library, and playlists' and queries' images, to the webview.

use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use dioxus::prelude::*;

use crate::gui::webview::{
    RequestAsyncResponder,
    use_asset_handler,
    window,
    wry::http::{Response, StatusCode, Uri},
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use super::icons::{Icon, ThemeIcon};
use crate::gui::library::LibrarySwitch;
use crate::artwork::{EmbeddedCover, ThumbnailError, ThumbnailSize, Thumbnails};
use crate::model::ArcPath;

/// A directory that images are served from, each by its own asset handler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Source {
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

    /// Whether its images have thumbnails, which all but embedded covers do. Android has none for
    /// now, as making them there holds up the UI.
    const fn has_thumbnails(self) -> bool {
        !matches!(self, Source::Embedded) && !cfg!(target_os = "android")
    }

    /// Whether it serves the file at `path`: an image, or a track for embedded covers.
    fn serves(self, path: &Path) -> bool {
        match self {
            Source::Embedded => {
                path.extension().and_then(|extension| extension.to_str())
                    .is_some_and(|extension| matches!(extension, "flac" | "mp3" | "wav"))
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
pub(crate) struct Artwork {
    source: Source,
    root: Arc<Path>,
    /// Thumbnails of the source's images, if it has them.
    thumbnails: Option<SourceThumbnails>,
}

/// The library's thumbnails, for a source whose directory is within the library.
#[derive(Clone)]
struct SourceThumbnails {
    thumbnails: Thumbnails,
    /// The source's directory, relative to the library's root, which thumbnails are found by.
    within: Arc<Path>,
}

impl SourceThumbnails {
    /// The library's thumbnails, for the source whose directory is `root`, or none if `root` isn't
    /// within the library.
    fn new(thumbnails: Thumbnails, root: &Path) -> Option<Self> {
        let within = root.strip_prefix(thumbnails.root()).ok()?.into();
        Some(SourceThumbnails { thumbnails, within })
    }

    /// The file to serve for the image at `path`, relative to the source's directory, at `size`.
    fn serve(&self, path: &Path, size: ThumbnailSize) -> Result<PathBuf, ThumbnailError> {
        self.thumbnails.serve(&self.within.join(path), size)
    }
}

impl Artwork {
    /// Everything except the characters that never need escaping.
    const ESCAPED: &AsciiSet =
        &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

    /// Serves images from within `root`, for as long as the calling component exists. With the
    /// library's `thumbnails`, and `root` within the library, a URL that asks for a size, such as
    /// `?size=192`, gets the image's thumbnail.
    pub(crate) fn use_handler(source: Source, root: Arc<Path>, thumbnails: Option<Thumbnails>) {
        let thumbnails = thumbnails.and_then(|thumbnails| SourceThumbnails::new(thumbnails, &root));
        let artwork = Artwork { source, root, thumbnails };
        use_asset_handler(source.handler(), move |request, responder| {
            artwork.respond(request.uri(), responder);
        });
    }

    /// The URL of an image, from its path relative to its source's directory.
    pub(crate) fn url(source: Source, path: &Path) -> String {
        let mut url = format!("/{}", source.handler());
        for part in path {
            url.push('/');
            // Paths are used as seen, so names that aren't UTF-8 can't be served.
            url.extend(utf8_percent_encode(&part.to_string_lossy(), Self::ESCAPED));
        }
        url
    }

    /// The URL of an image as it was after the library's latest scan, the `scans`th, and at its own
    /// `version`, if it has one, from the image's URL. Neither is used to find the file, but the
    /// webview would otherwise show the image that it has cached.
    pub(crate) fn versioned_url(url: &str, scans: u64, version: Option<u64>) -> String {
        match version {
            Some(version) => format!("{url}?scan={scans}&v={version}"),
            None => format!("{url}?scan={scans}"),
        }
    }

    /// The URL of an image's thumbnail at `size`, from the image's URL.
    fn sized_url(url: &str, size: ThumbnailSize) -> String {
        let separator = if url.contains('?') { '&' } else { '?' };
        format!("{url}{separator}size={}", size.pixels())
    }

    fn mime(path: &Path) -> Option<&'static str> {
        match path.extension()?.to_str()? {
            "jpg" | "jpeg" => Some("image/jpeg"),
            "png" => Some("image/png"),
            "webp" => Some("image/webp"),
            "svg" => Some("image/svg+xml"),
            // Albums' video covers.
            "mp4" => Some("video/mp4"),
            _ => None,
        }
    }

    /// The file that a URL refers to, provided that it is within the source's directory and is one
    /// that the source serves.
    ///
    /// This is decided from the path alone. Canonicalising would break libraries that contain
    /// symlinks, because their targets can be elsewhere.
    #[cfg(test)]
    fn resolve(&self, url_path: &str) -> Option<PathBuf> {
        self.relative(url_path).map(|path| self.root.join(path))
    }

    /// The same as [`Artwork::resolve`], but relative to the source's directory.
    fn relative(&self, url_path: &str) -> Option<PathBuf> {
        let encoded = url_path.strip_prefix('/')?
            .strip_prefix(self.source.handler())?
            .strip_prefix('/')?;
        let decoded = percent_decode_str(encoded).decode_utf8().ok()?;
        let path = Path::new(decoded.as_ref());
        let is_inside = path.components().all(|part| matches!(part, Component::Normal(_)));
        (is_inside && self.source.serves(path)).then(|| path.to_path_buf())
    }

    /// The size that a URL's query asks for. Any other size is ignored, and gets the original.
    fn size(query: Option<&str>) -> Option<ThumbnailSize> {
        let pixels = query?.split('&').find_map(|pair| pair.strip_prefix("size="))?;
        ThumbnailSize::from_pixels(pixels.parse().ok()?)
    }

    /// The file to serve for the image at `path`, relative to the source's directory: its
    /// thumbnail at `size`, if the source has them, or else the image itself.
    ///
    /// This can make a thumbnail, so it never runs on the UI thread.
    fn file(&self, path: &Path, size: Option<ThumbnailSize>) -> PathBuf {
        if let (Some(thumbnails), Some(size)) = (&self.thumbnails, size) {
            match thumbnails.serve(path, size) {
                Ok(file) => return file,
                Err(error) => eprintln!("can't make a thumbnail of {}: {error}", path.display()),
            }
        }
        self.root.join(path)
    }

    fn respond(&self, uri: &Uri, responder: RequestAsyncResponder) {
        let (relative, size) = (self.relative(uri.path()), Self::size(uri.query()));
        let artwork = self.clone();
        // Handlers run on the UI thread, so reading the file must not.
        tokio::task::spawn_blocking(move || {
            let file = relative.map(|path| artwork.file(&path, size));
            let response = match file.and_then(|path| artwork.source.read(&path)) {
                Some((bytes, Some(mime))) => Response::builder().header("Content-Type", mime).body(bytes),
                // The webview works out the type itself.
                Some((bytes, None)) => Response::builder().body(bytes),
                None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
            };
            responder.respond(response.expect("the response is always valid"));
        });
    }
}

/// What an image with thumbnails is served at, once it has measured itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Thumbnail(ThumbnailSize),
    /// Shown larger than every thumbnail.
    Original,
}

impl Fit {
    /// The fit for an image shown `pixels` wide or tall, along its longer side, in CSS pixels.
    fn of(pixels: f64) -> Self {
        ThumbnailSize::fitting(pixels * window().scale_factor()).map_or(Fit::Original, Fit::Thumbnail)
    }

    fn url(self, original: &str) -> String {
        match self {
            Fit::Thumbnail(size) => Artwork::sized_url(original, size),
            Fit::Original => original.to_owned(),
        }
    }
}

/// An image, from its path relative to its source's directory, which is the library unless given.
/// Without one, or if it can't be loaded, this is the fallback, or else a placeholder.
///
/// If its source has thumbnails, and it's an image that is resized, the image measures itself, and
/// gets its thumbnail at that size.
/// Its box is sized by CSS, so it's measured before anything is loaded, and the first image asked
/// for is the thumbnail. An image whose box is `sized_by_image` can't be measured until it has
/// loaded, so it shows the original first. Once the image has loaded, one of another size, such as
/// after the window is resized, is loaded out of sight and replaces it once loaded. `full_size`
/// turns thumbnails off, for images that are shown so large that a thumbnail wouldn't be smaller.
///
/// Every image is read again after the library is rescanned. One that the app itself can replace
/// should also have a `version` that changes with it, such as when it was modified, as the webview
/// would otherwise show the old image from its cache until then.
#[component]
pub(crate) fn ArtworkImage(
    path: Option<ArcPath>,
    class: &'static str,
    fallback: Option<Element>,
    #[props(default)] source: Source,
    version: Option<u64>,
    #[props(default)] full_size: bool,
    #[props(default)] sized_by_image: bool,
) -> Element {
    let scans = use_context::<LibrarySwitch>().scans();
    // The URL that failed, so that another one is tried.
    let mut failed = use_signal(|| None::<String>);
    // What the image is served at, once it has been measured.
    let mut fit = use_signal(|| None::<Fit>);
    // The original's URL, and that of the image shown for it once it has loaded.
    let mut loaded = use_signal(|| None::<(String, String)>);
    let has_thumbnails = source.has_thumbnails() && !full_size
        && path.as_deref().is_some_and(Thumbnails::resizes);
    let url = path.map(|path| Artwork::versioned_url(&Artwork::url(source, &path), scans, version));
    match (url.filter(|url| failed.read().as_ref() != Some(url)), fallback) {
        (Some(url), _) => {
            // Nothing is asked for until the image has been measured, unless it can't be before
            // it has loaded.
            let wanted = match fit() {
                _ if !has_thumbnails => Some(url.clone()),
                Some(fit) => Some(fit.url(&url)),
                None => sized_by_image.then(|| url.clone()),
            };
            // Once one has loaded, it stays until another size has.
            let shown = match &*loaded.read() {
                Some((original, loaded)) if *original == url => Some(loaded.clone()),
                _ => wanted.clone(),
            };
            let loading = wanted.filter(|wanted| Some(wanted) != shown.as_ref())
                .map(|wanted| (url.clone(), wanted));
            rsx! {
                img {
                    class,
                    src: shown.clone(),
                    onresize: move |event: Event<ResizeData>| {
                        let Ok(shown_size) = event.get_border_box_size() else { return };
                        // It has no size before it is laid out.
                        let longer = shown_size.width.max(shown_size.height);
                        if has_thumbnails && longer > 0.0 {
                            let measured = Some(Fit::of(longer));
                            if *fit.peek() != measured {
                                fit.set(measured);
                            }
                        }
                    },
                    onload: {
                        let (url, shown) = (url.clone(), shown.clone());
                        move |_| {
                            let Some(shown) = shown.clone() else { return };
                            let now = Some((url.clone(), shown));
                            if *loaded.peek() != now {
                                loaded.set(now);
                            }
                        }
                    },
                    onerror: {
                        let url = url.clone();
                        move |_| failed.set(Some(url.clone()))
                    },
                }
                if let Some((original, wanted)) = loading {
                    img {
                        hidden: true,
                        src: wanted.clone(),
                        // If it fails, the one shown stays.
                        onload: move |_| loaded.set(Some((original.clone(), wanted.clone()))),
                    }
                }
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
    use std::{fs, path::Path};

    use image::{Rgb, RgbImage};
    use tempfile::TempDir;

    use super::{Artwork, Source, SourceThumbnails};
    use crate::artwork::{ThumbnailSize, Thumbnails};

    fn artwork() -> Artwork {
        Artwork { source: Source::Library, root: Path::new("/library").into(), thumbnails: None }
    }

    fn playlists() -> Artwork {
        Artwork { source: Source::Playlists, root: Path::new("/data/playlists").into(), thumbnails: None }
    }

    #[test]
    fn sized_urls_keep_their_version() {
        assert_eq!(Artwork::sized_url("/artwork/A/mug.jpg", ThumbnailSize::Small), "/artwork/A/mug.jpg?size=192");
        let url = Artwork::sized_url("/artwork/A/mug.jpg?v=5", ThumbnailSize::Tiny);
        assert_eq!(url, "/artwork/A/mug.jpg?v=5&size=64");
        assert_eq!(Artwork::size(url.split_once('?').map(|(_, query)| query)), Some(ThumbnailSize::Tiny));
    }

    #[test]
    fn urls_change_with_each_scan_and_version() {
        let versioned = |scans, version| Artwork::versioned_url("/artwork/A/mug.jpg", scans, version);
        assert_eq!(versioned(2, None), "/artwork/A/mug.jpg?scan=2");
        assert_eq!(versioned(2, Some(5)), "/artwork/A/mug.jpg?scan=2&v=5");
        let url = Artwork::sized_url(&versioned(2, Some(5)), ThumbnailSize::Tiny);
        assert_eq!(url, "/artwork/A/mug.jpg?scan=2&v=5&size=64");
        assert_eq!(Artwork::size(url.split_once('?').map(|(_, query)| query)), Some(ThumbnailSize::Tiny));
    }

    #[test]
    fn only_known_sizes_are_asked_for() {
        assert_eq!(Artwork::size(Some("size=192")), Some(ThumbnailSize::Small));
        assert_eq!(Artwork::size(Some("v=5&size=64")), Some(ThumbnailSize::Tiny));
        assert_eq!(Artwork::size(Some("size=100")), None);
        assert_eq!(Artwork::size(Some("v=5")), None);
        assert_eq!(Artwork::size(None), None);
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
    fn playlists_images_are_thumbnailed_by_their_path_within_the_library() {
        let library = TempDir::new().unwrap();
        let data_dir = library.path().join(".music-player");
        let thumbnails = Thumbnails::new(library.path().into(), &data_dir);
        let playlists = data_dir.join("playlists");
        fs::create_dir_all(&playlists).unwrap();
        RgbImage::from_pixel(500, 500, Rgb([200, 100, 50])).save(playlists.join("Road Trip.jpg")).unwrap();

        let source = SourceThumbnails::new(thumbnails.clone(), &playlists).unwrap();
        let served = source.serve(Path::new("Road Trip.jpg"), ThumbnailSize::Small).unwrap();
        assert_eq!(served, data_dir.join("thumbnails/192/.music-player/playlists/Road Trip.jpg"));
        assert!(SourceThumbnails::new(thumbnails, Path::new("/elsewhere")).is_none());
    }

    #[test]
    fn embedded_covers_are_served_by_their_tracks() {
        let embedded = Artwork { source: Source::Embedded, root: Path::new("/library").into(), thumbnails: None };
        let track = Path::new("A/X/1 - Song.flac");
        assert_eq!(embedded.resolve(&Artwork::url(Source::Embedded, track)), Some(Path::new("/library").join(track)));
        assert_eq!(embedded.resolve(&Artwork::url(Source::Embedded, Path::new("A/X/cover.jpg"))), None);
        assert_eq!(artwork().resolve(&Artwork::url(Source::Library, track)), None);
        assert_eq!(embedded.resolve("/embedded-cover/../x.flac"), None);
    }

    #[test]
    fn video_covers_are_served_from_the_library() {
        let video = Path::new("A/X/cover.mp4");
        let resolved = artwork().resolve(&Artwork::url(Source::Library, video));
        assert_eq!(resolved, Some(Path::new("/library").join(video)));
        assert_eq!(Artwork::mime(video), Some("video/mp4"));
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

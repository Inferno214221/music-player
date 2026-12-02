//! Grids of the library's artists and albums.

use dioxus::prelude::*;

use super::{artwork::ArtworkImage, library::{QueryError, SharedLibrary}};
use crate::{library::Library, model::{Album, Artist}};

/// Reads from the library once, and again only if the component is recreated.
fn use_query<T: Send + 'static>(
    query: fn(&mut Library) -> diesel::QueryResult<T>,
) -> Resource<Result<T, QueryError>> {
    let library = use_context::<SharedLibrary>();
    use_resource(move || {
        let library = library.clone();
        async move { library.query(query).await }
    })
}

/// Shows rows once they have been read, or why they couldn't be.
fn loaded<T>(rows: &Option<Result<T, QueryError>>, show: impl FnOnce(&T) -> Element) -> Element {
    match rows {
        None => rsx! { div { class: "status", "Loading…" } },
        Some(Err(error)) => rsx! { div { class: "status", "{error}" } },
        Some(Ok(rows)) => show(rows),
    }
}

/// Every album artist, in library order.
#[component]
pub(super) fn ArtistGrid() -> Element {
    let artists = use_query(|library| library.artists());
    loaded(&artists.read(), |artists: &Vec<Artist>| rsx! {
        div { class: "grid",
            for artist in artists {
                div { key: "{artist.dir()}", class: "tile",
                    ArtworkImage {
                        path: artist.mug().map(|mug| mug.to_path_buf()),
                        class: "tile-image",
                    }
                    div { class: "tile-title", "{artist.name()}" }
                }
            }
        }
    })
}

/// Every album, in library order.
#[component]
pub(super) fn AlbumGrid() -> Element {
    let albums = use_query(|library| library.all_albums());
    loaded(&albums.read(), |albums: &Vec<(Album, Artist)>| rsx! {
        div { class: "grid",
            for (album, artist) in albums {
                div { key: "{album.dir()}", class: "tile",
                    ArtworkImage {
                        path: album.cover().map(|cover| cover.to_path_buf()),
                        class: "tile-image",
                    }
                    div { class: "tile-title", "{album.title()}" }
                    div { class: "tile-detail", "{artist.name()}" }
                }
            }
        }
    })
}

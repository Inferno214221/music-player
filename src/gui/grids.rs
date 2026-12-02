//! Grids of the library's artists and albums.

use dioxus::prelude::*;

use super::{
    artwork::ArtworkImage,
    library::{loaded, use_query},
    navigation::{Navigator, View},
};
use crate::model::{Album, ArcStr, Artist};

/// Every album artist, in library order.
#[component]
pub(super) fn ArtistGrid() -> Element {
    let navigator = use_context::<Navigator>();
    let artists = use_query(|library| library.artists());

    rsx! {
        div { class: "page",
            {loaded(&artists.read(), |artists: &Vec<Artist>| rsx! {
                div { class: "grid",
                    for artist in artists {
                        button {
                            key: "{artist.dir()}",
                            class: "tile",
                            onclick: {
                                let view = View::Artist(artist.dir().clone());
                                move |_| navigator.open(view.clone())
                            },
                            ArtworkImage {
                                path: artist.mug().map(|mug| mug.to_path_buf()),
                                class: "tile-image",
                            }
                            div { class: "tile-title", "{artist.name()}" }
                        }
                    }
                }
            })}
        }
    }
}

/// Every album, in library order.
#[component]
pub(super) fn AlbumGrid() -> Element {
    let albums = use_query(|library| library.all_albums());

    rsx! {
        div { class: "page",
            {loaded(&albums.read(), |albums: &Vec<(Album, Artist)>| rsx! {
                div { class: "grid",
                    for (album, artist) in albums {
                        AlbumTile {
                            key: "{album.dir()}",
                            album: album.clone(),
                            detail: artist.name().clone(),
                        }
                    }
                }
            })}
        }
    }
}

/// An album in a grid, which opens its page.
#[component]
pub(super) fn AlbumTile(album: Album, detail: ArcStr) -> Element {
    let navigator = use_context::<Navigator>();
    let view = View::Album(album.dir().clone());
    rsx! {
        button {
            class: "tile",
            onclick: move |_| navigator.open(view.clone()),
            ArtworkImage {
                path: album.cover().map(|cover| cover.to_path_buf()),
                class: "tile-image",
            }
            div { class: "tile-title", "{album.title()}" }
            div { class: "tile-detail", "{detail}" }
        }
    }
}

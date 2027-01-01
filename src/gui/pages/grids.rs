//! Grids of the library's artists and albums.

use std::sync::Arc;

use dioxus::prelude::*;

use super::sorting::Sorts;
use crate::gui::{
    components::{artwork::ArtworkImage, item_menu::ItemMenu},
    library::{LibraryDrag, loaded, use_query},
    navigation::{Navigator, Page, View},
};
use crate::{library::Library, model::{Album, Artist}, queue::Enqueue};

/// Every album artist whose name matches the search, sorted as chosen.
#[component]
pub(crate) fn ArtistGrid() -> Element {
    let search = use_context::<Navigator>().search();
    let sorting = use_context::<Sorts>().artists;
    let artists = use_query(move || {
        let sorting = sorting();
        move |library: &mut Library| library.sorted_artists(sorting)
    });

    rsx! {
        Page {
            {loaded(&artists.read(), |artists: &Vec<Artist>| {
                let search = search.read();
                let shown: Vec<&Artist> =
                    artists.iter().filter(|artist| search.matches(artist.name())).collect();
                rsx! {
                    if shown.is_empty() && search.is_active() {
                        div { class: "status", {search.empty("artists")} }
                    }
                    div { class: "grid",
                        for artist in shown {
                            ArtistTile { key: "{artist.dir()}", artist: artist.clone() }
                        }
                    }
                }
            })}
        }
    }
}

/// An artist in a grid, which opens their page.
#[component]
pub(crate) fn ArtistTile(artist: Artist) -> Element {
    let navigator = use_context::<Navigator>();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let view = View::Artist(artist.dir().clone());
    rsx! {
        button {
            class: "tile",
            onclick: move |_| navigator.open(view.clone()),
            oncontextmenu: item_menu.opener(Enqueue::Artist(artist.dir().clone())),
            draggable: LibraryDrag::DRAGGABLE,
            ondragstart: library_drag.starter(Enqueue::Artist(artist.dir().clone())),
            ondragend: library_drag.ender(),
            ArtworkImage {
                path: artist.mug().map(|mug| mug.to_path_buf()),
                class: "tile-image",
            }
            div { class: "tile-title", "{artist.name()}" }
        }
    }
}

/// Every album whose title matches the search, sorted as chosen.
#[component]
pub(crate) fn AlbumGrid() -> Element {
    let search = use_context::<Navigator>().search();
    let sorting = use_context::<Sorts>().albums;
    let albums = use_query(move || {
        let sorting = sorting();
        move |library: &mut Library| library.sorted_albums(sorting)
    });

    rsx! {
        Page {
            {loaded(&albums.read(), |albums: &Vec<(Album, Artist)>| {
                let search = search.read();
                let shown: Vec<&(Album, Artist)> =
                    albums.iter().filter(|(album, _)| search.matches(album.title())).collect();
                rsx! {
                    if shown.is_empty() && search.is_active() {
                        div { class: "status", {search.empty("albums")} }
                    }
                    div { class: "grid",
                        for (album, artist) in shown {
                            AlbumTile {
                                key: "{album.dir()}",
                                album: album.clone(),
                                detail: artist.name().clone(),
                            }
                        }
                    }
                }
            })}
        }
    }
}

/// An album in a grid, which opens its page.
#[component]
pub(crate) fn AlbumTile(album: Album, detail: Arc<str>) -> Element {
    let navigator = use_context::<Navigator>();
    let item_menu = use_context::<ItemMenu>();
    let library_drag = use_context::<LibraryDrag>();
    let view = View::Album(album.dir().clone());
    rsx! {
        button {
            class: "tile",
            onclick: move |_| navigator.open(view.clone()),
            oncontextmenu: item_menu.opener(Enqueue::Album(album.dir().clone())),
            draggable: LibraryDrag::DRAGGABLE,
            ondragstart: library_drag.starter(Enqueue::Album(album.dir().clone())),
            ondragend: library_drag.ender(),
            ArtworkImage {
                path: album.cover().map(|cover| cover.to_path_buf()),
                class: "tile-image",
            }
            div { class: "tile-title", "{album.title()}" }
            div { class: "tile-detail", "{detail}" }
        }
    }
}

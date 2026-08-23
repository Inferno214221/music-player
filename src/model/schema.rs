// @generated automatically by Diesel CLI.

diesel::table! {
    album_artist (name) {
        name -> Text,
        sort_name -> Nullable<Text>,
        dir -> Nullable<Text>,
        mb_id -> Nullable<Text>,
    }
}

diesel::table! {
    artist (name) {
        name -> Text,
        sort_name -> Nullable<Text>,
        mb_id -> Nullable<Text>,
    }
}

diesel::table! {
    release (title, artist) {
        title -> Text,
        artist -> Text,
        dir -> Text,
        og_date -> Nullable<Date>,
        date -> Nullable<Date>,
        rel_type -> Nullable<Text>,
        media -> Nullable<Text>,
        track_count -> Nullable<Integer>,
        disc_count -> Nullable<Integer>,
        mb_id -> Nullable<Text>,
    }
}

diesel::table! {
    track (file) {
        file -> Text,
        duration -> Integer,
        title -> Text,
        album -> Text,
        album_artist -> Text,
        artists_joined -> Nullable<Text>,
        track_num -> Nullable<Integer>,
        disc_num -> Nullable<Integer>,
        mb_id -> Nullable<Text>,
    }
}

diesel::table! {
    track_artists (track, artist) {
        track -> Text,
        artist -> Text,
    }
}

diesel::table! {
    tracklist (file) {
        file -> Text,
        release -> Text,
    }
}

diesel::table! {
    tracklist_tracks (list, track) {
        list -> Text,
        track -> Nullable<Text>,
    }
}

diesel::joinable!(release -> album_artist (artist));
diesel::joinable!(track -> album_artist (album_artist));
diesel::joinable!(track_artists -> artist (artist));
diesel::joinable!(track_artists -> track (track));
diesel::joinable!(tracklist_tracks -> track (track));
diesel::joinable!(tracklist_tracks -> tracklist (list));

diesel::allow_tables_to_appear_in_same_query!(
    album_artist,
    artist,
    release,
    track,
    track_artists,
    tracklist,
    tracklist_tracks,
);

// @generated automatically by Diesel CLI.

diesel::table! {
    album (album_dir) {
        album_dir -> Text,
        artist_dir -> Text,
        title -> Text,
        original_date -> Nullable<Text>,
        date -> Nullable<Text>,
        media -> Nullable<Text>,
        cover -> Nullable<Text>,
        background -> Nullable<Text>,
        track_count -> Integer,
    }
}

diesel::table! {
    album_type (album_dir, release_type) {
        album_dir -> Text,
        release_type -> Text,
    }
}

diesel::table! {
    artist (artist_dir) {
        artist_dir -> Text,
        name -> Text,
        sort_name -> Text,
        mug -> Nullable<Text>,
        background -> Nullable<Text>,
        stylised_name -> Nullable<Text>,
        icon -> Nullable<Text>,
    }
}

diesel::table! {
    playlist_track (playlist, position) {
        playlist -> Text,
        position -> Integer,
        track_path -> Text,
    }
}

diesel::table! {
    track (track_path) {
        track_path -> Text,
        album_dir -> Text,
        artist_dir -> Text,
        title -> Text,
        artist_text -> Text,
        disc_number -> Nullable<Integer>,
        track_number -> Nullable<Integer>,
        duration_ms -> BigInt,
    }
}

diesel::table! {
    track_artist (track_path, name) {
        track_path -> Text,
        name -> Text,
    }
}

diesel::table! {
    track_performer (track_path, name) {
        track_path -> Text,
        name -> Text,
    }
}

diesel::table! {
    tracklist (tracklist_path) {
        tracklist_path -> Text,
        album_dir -> Text,
        name -> Text,
        is_default -> Bool,
        same_as -> Nullable<Text>,
    }
}

diesel::table! {
    tracklist_track (tracklist_path, position) {
        tracklist_path -> Text,
        position -> Integer,
        track_path -> Text,
    }
}

diesel::joinable!(album -> artist (artist_dir));
diesel::joinable!(album_type -> album (album_dir));
diesel::joinable!(playlist_track -> track (track_path));
diesel::joinable!(track -> album (album_dir));
diesel::joinable!(track -> artist (artist_dir));
diesel::joinable!(track_artist -> track (track_path));
diesel::joinable!(track_performer -> track (track_path));
diesel::joinable!(tracklist -> album (album_dir));
diesel::joinable!(tracklist_track -> track (track_path));
diesel::joinable!(tracklist_track -> tracklist (tracklist_path));

diesel::allow_tables_to_appear_in_same_query!(
    album,
    album_type,
    artist,
    playlist_track,
    track,
    track_artist,
    track_performer,
    tracklist,
    tracklist_track,
);

// @generated automatically by Diesel CLI.

diesel::table! {
    playback (id) {
        id -> Integer,
        entry -> Nullable<Integer>,
        position_ms -> BigInt,
        recorded -> Bool,
        volume -> Double,
    }
}

diesel::table! {
    queue_entry (entry) {
        entry -> Integer,
        kind -> Text,
        path -> Text,
        cursor -> Integer,
        name -> Nullable<Text>,
    }
}

diesel::table! {
    queue_modifier (entry, depth) {
        entry -> Integer,
        depth -> Integer,
        modifier -> Text,
    }
}

diesel::table! {
    queue_track (entry, position) {
        entry -> Integer,
        position -> Integer,
        track_path -> Text,
    }
}

diesel::table! {
    setting (name) {
        name -> Text,
        value -> Text,
    }
}

diesel::joinable!(queue_modifier -> queue_entry (entry));
diesel::joinable!(queue_track -> queue_entry (entry));

diesel::allow_tables_to_appear_in_same_query!(
    playback,
    queue_entry,
    queue_modifier,
    queue_track,
    setting,
);

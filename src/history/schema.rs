// @generated automatically by Diesel CLI.

diesel::table! {
    history (history_id) {
        history_id -> BigInt,
        track_path -> Text,
        played_at -> Text,
    }
}

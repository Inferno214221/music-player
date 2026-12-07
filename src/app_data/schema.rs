// @generated automatically by Diesel CLI.

diesel::table! {
    library (root) {
        root -> Text,
        is_open -> Bool,
        name -> Nullable<Text>,
    }
}

diesel::table! {
    setting (name) {
        name -> Text,
        value -> Text,
    }
}

diesel::allow_tables_to_appear_in_same_query!(library, setting,);

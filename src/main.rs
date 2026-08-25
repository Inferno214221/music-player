use std::{env, fs::{self, File}};

use diesel::{Connection, Insertable, RunQueryDsl, SqliteConnection};
use metaflac::Tag;
use music_player::model::{parse_metadata::{FromFlacMeta, calculate_duration}, schema::track::dsl::track, track::{Track, TrackMetadata}};

fn main() {
    let args: Vec<_> = env::args().collect();
    let db_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let dir = &args[1];
    let query = &args[2];

    let mut conn = SqliteConnection::establish(&db_url)
        .unwrap_or_else(|_| panic!("Error connecting to {}", db_url));

    // Need to enable foreign key checks for the session every time.
    diesel::sql_query("PRAGMA foreign_keys = ON")
        .execute(&mut conn)
        .expect("Unable to enable foreign keys for database session");

    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let entry_path = entry.path();
        if entry_path.extension().is_some_and(|s| s.eq_ignore_ascii_case("flac")) {
            let mut file = File::open(entry.path()).unwrap();
            let tag = Tag::read_from(&mut file).unwrap();
            let metadata = TrackMetadata::from_vorbis_comment(
                tag.vorbis_comments().unwrap()
            ).unwrap();
            dbg!(&metadata);
            let new_track = Track {
                file: entry_path.into(),
                duration: calculate_duration(&tag).unwrap(),
                meta: metadata,
            };
            new_track.insert_into(track).execute(&mut conn).unwrap();
        }
    }

    let tracks: Vec<Track> = diesel::sql_query(query)
        .load(&mut conn)
        .unwrap();

    println!("{:#?}", tracks);
}

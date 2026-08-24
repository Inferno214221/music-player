use std::env;

use diesel::{Connection, RunQueryDsl, SqliteConnection};
use music_player::model::track::Track;

fn main() {
    let args: Vec<_> = env::args().collect();
    let db_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let query = &args[1];

    let mut conn = SqliteConnection::establish(&db_url)
        .unwrap_or_else(|_| panic!("Error connecting to {}", db_url));

    let tracks: Vec<Track> = diesel::sql_query(query)
        .load(&mut conn)
        .unwrap();

    println!("{:?}", tracks);
}

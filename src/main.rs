use std::{path::Path, time::Instant};

use music_player::{library::Library, storage::Error};

fn main() -> Result<(), Error> {
    let mut library = Library::open("./music", Path::new("./data"))?;
    let start = Instant::now();
    let report = library.rescan()?;
    print!("Scanned in {:?}: {report}", start.elapsed());
    Ok(())
}

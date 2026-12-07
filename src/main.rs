//! The music player's window.
//!
//! `music-player [--library <dir>] [--volume <percent>] [--clear] [--shuffle] [path]...` opens the
//! library at `dir`, or else the last one open, and adds each path to the queue, where a path is an
//! artist, album, track or tracklist, relative to the library. The arguments other than `--library`
//! come from before there was a GUI, and might not stay.

use std::{env, error::Error, path::{self, PathBuf}};

use music_player::{app_data::{AppDir, Libraries, Settings}, audio::{RodioOutput, Volume}, gui, library::Library, player::{Command, Config, Player}, queue::{Enqueue, Entry}, scanned_library::ScannedLibrary};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct Args {
    library: Option<PathBuf>,
    volume: Option<Volume>,
    clear: bool,
    shuffle: bool,
    items: Vec<Enqueue>,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut parsed = Args::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--library" => {
                    parsed.library = Some(args.next().ok_or("--library needs a directory")?.into());
                },
                "--volume" => {
                    parsed.volume = Some(args.next()
                        .and_then(|percent| percent.parse().ok())
                        .and_then(Volume::from_percent)
                        .ok_or("--volume needs a percentage, from 0 to 100")?);
                },
                "--clear" => parsed.clear = true,
                "--shuffle" => parsed.shuffle = true,
                flag if flag.starts_with("--") => return Err(format!("unknown: {flag}").into()),
                path => parsed.items.push(Self::item(path)?),
            }
        }
        Ok(parsed)
    }

    fn item(path: &str) -> Result<Enqueue> {
        let path = path.trim_end_matches('/');
        match path.split('/').count() {
            1 => Ok(Enqueue::Artist(path.into())),
            2 => Ok(Enqueue::Album(path.into())),
            3 if path.ends_with(".m3u") => Ok(Enqueue::Tracklist(path.into())),
            3 => Ok(Enqueue::Track(path.into())),
            _ => Err(format!("not an artist, album, track or tracklist: {path}").into()),
        }
    }

    /// Opens and scans the library given with `--library`, adding it if it's new, or else the last
    /// one open, and records it as open.
    fn open_library(&self, libraries: &mut Libraries) -> Result<ScannedLibrary> {
        let root = match &self.library {
            // Absolute, so that it can be reopened from anywhere, but not canonicalised.
            Some(dir) => path::absolute(dir)?,
            None => libraries.last_open()?
                .ok_or("no library to open: give one with --library <dir>")?,
        };
        let scanned = ScannedLibrary::open(&root)
            .map_err(|error| format!("can't open the library at {}: {error}", root.display()))?;
        libraries.set_open(&root)?;
        Ok(scanned)
    }

    /// Changes the queue as the arguments describe.
    fn apply(self, player: &Player, library: &mut Library) -> Result<()> {
        if self.clear {
            player.commands().send(Command::Clear)?;
        }
        for item in self.items {
            let item = if self.shuffle { item.shuffled() } else { item };
            let (entry, warnings) = Entry::resolve(item.clone(), library)?;
            for warning in warnings {
                eprintln!("{warning}");
            }
            match entry {
                Some(entry) => player.commands().send(Command::Enqueue(entry, None))?,
                None => eprintln!("no tracks: {item:?}"),
            }
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    let args = Args::parse(env::args().skip(1))?;
    let app_dir = AppDir::locate()?;
    let scanned = args.open_library(&mut Libraries::open(&app_dir)?)?;
    let ScannedLibrary { mut library, history, player: open, report } = scanned;
    print!("{report}");

    let config = Config { volume: args.volume, ..Config::default() };
    let player = Player::spawn(config, Settings::open(&app_dir)?, RodioOutput::open)?;
    player.commands().send(Command::OpenLibrary(Box::new(open)))?;
    args.apply(&player, &mut library)?;
    Ok(gui::launch(player, Some((library, history)), &app_dir)?)
}

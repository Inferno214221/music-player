//! The music player's window.
//!
//! `music-player [--library <dir>] [--volume <percent>] [--clear] [--shuffle] [path]...` opens the
//! library at `dir`, or else the last one open, and adds each path to the queue, where a path is an
//! artist, album, track or tracklist, relative to the library. Without a library, the library
//! selection screen is shown. The arguments other than `--library` come from before there was a
//! GUI, and might not stay.

#[cfg(desktop)]
use std::env;
use std::{error::Error, path::{self, Path, PathBuf}};

use music_player::{app_data::{AppDir, Libraries, Settings}, audio::{RodioOutput, Volume}, gui::{self, Startup}, library::Library, player::{Command, Config, Player}, queue::{Enqueue, Entry}, scanned_library::ScannedLibrary};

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
    #[cfg(desktop)]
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

    #[cfg(desktop)]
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

    /// Opens and scans the library given with `--library`, adding it if it's new and recording it as
    /// open, or else the last one open, if any. If the last one can't be reopened, the app starts
    /// without a library, with the error to show. It stays the last one open, so that it's tried
    /// again at the next startup.
    fn open_library(&self, libraries: &mut Libraries) -> Result<(Option<ScannedLibrary>, Option<String>)> {
        if let Some(dir) = &self.library {
            // Absolute, so that it can be reopened from anywhere, but not canonicalised.
            let root = path::absolute(dir)?;
            let scanned = Self::scan(&root)?;
            libraries.set_open(&root)?;
            return Ok((Some(scanned), None));
        }
        let Some(root) = libraries.last_open()? else { return Ok((None, None)) };
        match Self::scan(&root) {
            Ok(scanned) => Ok((Some(scanned), None)),
            Err(error) => Ok((None, Some(error))),
        }
    }

    fn scan(root: &Path) -> std::result::Result<ScannedLibrary, String> {
        ScannedLibrary::open(root)
            .map_err(|error| format!("can't open the library at {}: {error}", root.display()))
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
    #[cfg(not(desktop))]
    music_player::platform::install_logging();
    // Android loads the app as a library, without a command line, so reading one crashes.
    #[cfg(desktop)]
    let args = Args::parse(env::args().skip(1))?;
    #[cfg(not(desktop))]
    let args = Args::default();
    let app_dir = AppDir::locate()?;
    let mut libraries = Libraries::open(&app_dir)?;
    let (scanned, error) = args.open_library(&mut libraries)?;
    if scanned.is_none() && !args.items.is_empty() {
        let none = || "no library to add the paths to: give one with --library <dir>".to_owned();
        return Err(error.unwrap_or_else(none).into());
    }

    let config = Config { volume: args.volume, ..Config::default() };
    let player = Player::spawn(config, Settings::open(&app_dir)?, RodioOutput::open)?;
    let (library, problems) = match scanned {
        Some(ScannedLibrary { mut library, history, player: open, report }) => {
            print!("{report}");
            player.commands().send(Command::OpenLibrary(Box::new(open)))?;
            args.apply(&player, &mut library)?;
            (Some((library, history)), report.problems)
        },
        None => (None, Vec::new()),
    };
    Ok(gui::launch(player, Startup { library, problems, error, libraries }, &app_dir)?)
}

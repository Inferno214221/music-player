//! A headless player, controlled by media keys, until there is a GUI.
//!
//! `music-player [--volume <percent>] [--clear] [--shuffle] [path]...` adds each path to the queue,
//! where a path is an artist, album, track or tracklist, relative to the library.

use std::{env, error::Error, path::Path, sync::Arc};

use music_player::{audio::{RodioOutput, Volume}, history::History, library::Library, media_controls::MediaControls, player::{Command, Config, Player}, queue::{Enqueue, Entry}, state::State};
use tokio::{signal, sync::Notify};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct Args {
    volume: Volume,
    clear: bool,
    shuffle: bool,
    items: Vec<Enqueue>,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut parsed = Args::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--volume" => {
                    parsed.volume = args.next()
                        .and_then(|percent| percent.parse().ok())
                        .and_then(Volume::from_percent)
                        .ok_or("--volume needs a percentage, from 0 to 100")?;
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

    /// Changes the queue as the arguments describe.
    fn apply(self, player: &Player, library: &mut Library) -> Result<()> {
        if self.clear {
            player.commands().send(Command::Clear)?;
        }
        for item in self.items {
            let item = if self.shuffle { item.shuffled() } else { item };
            match Entry::resolve(item.clone(), library)? {
                Some(entry) => player.commands().send(Command::Enqueue(entry, None))?,
                None => eprintln!("no tracks: {item:?}"),
            }
        }
        Ok(())
    }
}

/// Prints what the player does until it is asked to quit.
async fn run(mut player: Player, root: &Path) -> Result<()> {
    let quit = Arc::new(Notify::new());
    let controls = MediaControls::connect(&player, root, Arc::clone(&quit)).await?;
    let controls = tokio::spawn(controls.run());

    let mut state = player.state();
    state.mark_changed();
    let mut shown = None;
    loop {
        tokio::select! {
            _ = quit.notified() => break,
            result = signal::ctrl_c() => {
                result?;
                break;
            },
            Some(notice) = player.next_notice() => println!("{notice}"),
            Ok(()) = state.changed() => {
                let current = {
                    let state = state.borrow_and_update();
                    let track = state.current_track().map(|track| {
                        format!("{} - {}", track.artist_text(), track.title())
                    });
                    (track.unwrap_or_else(|| "end of queue".to_owned()), state.paused)
                };
                if shown.as_ref() != Some(&current) {
                    println!("{} {}", if current.1 { "paused: " } else { "playing:" }, current.0);
                    shown = Some(current);
                }
            },
        }
    }
    // Saves the position, and ends the controls' task by closing the state's channel.
    drop(player);
    controls.await??;
    Ok(())
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    let args = Args::parse(env::args().skip(1))?;
    let mut library = Library::open("./music", Path::new("./data"))?;
    print!("{}", library.rescan()?);

    let mut state = State::open(library.data_dir())?;
    let saved = state.load(&mut library)?;
    let history = History::open(library.data_dir())?;
    let root = library.root().to_owned();
    let config = Config { volume: args.volume, ..Config::default() };
    let player = Player::spawn(root, config, history, state, saved, RodioOutput::open)?;
    args.apply(&player, &mut library)?;
    run(player, library.root()).await
}

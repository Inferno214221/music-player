use std::{collections::{BTreeSet, HashMap, HashSet, hash_map::Entry}, fs, io, path::{Path, PathBuf}};

use super::{m3u::M3u, report::{Problem, ScanReport}, tags::{AlbumArtistTags, AlbumTags, TrackTags}};
use crate::model::{Album, AlbumDir, ArcStr, Artist, ArtistDir, Track, TrackPath, Tracklist, TracklistPath};

/// The kinds of file that the scanner reads, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Flac,
    Mp3,
    Wav,
    Tracklist,
}

impl FileKind {
    const EXTENSIONS: [(&str, FileKind); 4] = [
        ("flac", FileKind::Flac),
        ("mp3", FileKind::Mp3),
        ("wav", FileKind::Wav),
        ("m3u", FileKind::Tracklist),
    ];

    fn of(name: &str) -> Option<Self> {
        let extension = Path::new(name).extension()?.to_str()?;
        Self::EXTENSIONS
            .into_iter()
            .find_map(|(known, kind)| extension.eq_ignore_ascii_case(known).then_some(kind))
    }
}

/// The contents of a directory, by name and sorted, with symlinks followed.
#[derive(Debug, Default)]
struct Listing {
    dirs: BTreeSet<String>,
    files: BTreeSet<String>,
}

/// The names an image can have, in order of preference. Photos may be PNGs as well as JPEGs, but
/// images that need transparency are only PNGs.
struct ArtworkNames;

impl ArtworkNames {
    const COVER: &[&str] = &["cover.jpg", "cover.png"];
    const MUG: &[&str] = &["mug.jpg", "mug.png"];
    const BACKGROUND: &[&str] = &["bg.jpg", "bg.png"];
    const STYLISED_NAME: &[&str] = &["text.png"];
    const ICON: &[&str] = &["icon.png"];
}

impl Listing {
    /// The path of the first of `names` that is in the directory, if any.
    fn artwork(&self, dir: &str, names: &[&str]) -> Option<crate::model::PathBuf> {
        let name = names.iter().find(|name| self.files.contains(**name))?;
        Some(PathBuf::from(format!("{dir}/{name}")).into())
    }
}

#[derive(Debug)]
pub struct ScannedTrack {
    pub track: Track,
    pub artists: BTreeSet<ArcStr>,
    pub performers: BTreeSet<ArcStr>,
}

#[derive(Debug)]
pub struct ScannedAlbum {
    pub album: Album,
    pub release_types: BTreeSet<ArcStr>,
}

#[derive(Debug)]
pub struct ScannedTracklist {
    pub tracklist: Tracklist,
    pub tracks: Vec<TrackPath>,
}

impl ScannedTracklist {
    /// Links an album's default, if any, to the first other tracklist by name with the same tracks
    /// in the same order.
    fn link_default(album: &mut [ScannedTracklist]) {
        let Some(index) = album.iter().position(|scanned| scanned.tracklist.is_default) else {
            return;
        };
        let default = &album[index];
        let same_as = album.iter()
            .filter(|other| !other.tracklist.is_default && other.tracks == default.tracks)
            .min_by(|a, b| a.tracklist.name.cmp(&b.tracklist.name))
            .map(|other| other.tracklist.tracklist_path.clone());
        album[index].tracklist.same_as = same_as;
    }
}

/// Everything found in a library's directory.
#[derive(Debug, Default)]
pub struct Scan {
    pub artists: Vec<Artist>,
    pub albums: Vec<ScannedAlbum>,
    pub tracks: Vec<ScannedTrack>,
    pub tracklists: Vec<ScannedTracklist>,
    problems: Vec<Problem>,
}

impl Scan {
    /// Fails only if the root itself can't be read, such as when its drive isn't mounted.
    pub fn run(root: &Path) -> io::Result<Self> {
        Scanner { root, scan: Scan::default() }.run()
    }

    pub fn into_report(self) -> ScanReport {
        ScanReport {
            artists: self.artists.len(),
            albums: self.albums.len(),
            tracks: self.tracks.len(),
            tracklists: self.tracklists.len(),
            problems: self.problems,
        }
    }
}

struct Scanner<'a> {
    root: &'a Path,
    scan: Scan,
}

impl Scanner<'_> {
    fn run(mut self) -> io::Result<Scan> {
        let listing = self.list(self.root)?;
        self.report_misplaced("", &listing.files);
        for name in &listing.dirs {
            self.scan_artist(name.as_str().into());
        }
        self.report_same_albums();
        Ok(self.scan)
    }

    fn scan_artist(&mut self, artist_dir: ArtistDir) {
        let Some(listing) = self.list_or_report(artist_dir.as_path()) else { return };
        self.report_misplaced(&format!("{artist_dir}/"), &listing.files);

        let mut artist_tags = None;
        for name in &listing.dirs {
            self.scan_album(&artist_dir, name, &mut artist_tags);
        }

        // Without any tracks, there is no name to use.
        let Some(AlbumArtistTags { name, sort_name }) = artist_tags else { return };
        let artwork = |name| listing.artwork(artist_dir.as_str(), name);
        self.scan.artists.push(Artist {
            name,
            sort_name,
            mug: artwork(ArtworkNames::MUG),
            background: artwork(ArtworkNames::BACKGROUND),
            stylised_name: artwork(ArtworkNames::STYLISED_NAME),
            icon: artwork(ArtworkNames::ICON),
            artist_dir,
        });
    }

    fn scan_album(
        &mut self,
        artist_dir: &ArtistDir,
        dir_name: &str,
        artist_tags: &mut Option<AlbumArtistTags>,
    ) {
        let album_dir = artist_dir.album(dir_name);
        let Some(listing) = self.list_or_report(album_dir.as_path()) else { return };
        for name in &listing.dirs {
            self.scan.problems.push(Problem::Misplaced { path: format!("{album_dir}/{name}") });
        }

        let mut album_tags = None;
        let mut track_paths = HashSet::new();
        for name in &listing.files {
            let path = album_dir.track(name);
            let full_path = self.root.join(path.as_path());
            let tags = match FileKind::of(name) {
                Some(FileKind::Flac) => TrackTags::read_flac(&full_path),
                Some(FileKind::Mp3) => TrackTags::read_mp3(&full_path),
                Some(FileKind::Wav) => TrackTags::read_wav(&full_path),
                Some(FileKind::Tracklist) | None => continue,
            };
            match tags {
                Ok(tags) => {
                    track_paths.insert(path.clone());
                    self.add_track(path, artist_dir, &album_dir, tags, &mut album_tags, artist_tags);
                },
                Err(error) => self.scan.problems.push(Problem::Tags { track: path, error }),
            }
        }

        let Some(AlbumTags { title, original_date, date, media, release_types }) = album_tags else {
            self.scan.problems.push(Problem::NoTracks { album: album_dir });
            return;
        };
        let default_count = self.scan_tracklists(&album_dir, dir_name, &listing, &track_paths);
        let track_count = default_count.unwrap_or(track_paths.len());
        let artwork = |names| listing.artwork(album_dir.as_str(), names);
        self.scan.albums.push(ScannedAlbum {
            album: Album {
                cover: artwork(ArtworkNames::COVER),
                background: artwork(ArtworkNames::BACKGROUND),
                album_dir,
                artist_dir: artist_dir.clone(),
                title,
                original_date,
                date,
                media,
                track_count: track_count.try_into().unwrap_or(i32::MAX),
            },
            release_types,
        });
    }

    /// Adds a track, taking its album and artist's details if it is the first of them.
    fn add_track(
        &mut self,
        path: TrackPath,
        artist_dir: &ArtistDir,
        album_dir: &AlbumDir,
        tags: TrackTags,
        album_tags: &mut Option<AlbumTags>,
        artist_tags: &mut Option<AlbumArtistTags>,
    ) {
        match album_tags {
            Some(used) => self.report_album_differences(album_dir, &path, used, &tags.album),
            None => *album_tags = Some(tags.album),
        }
        match artist_tags {
            Some(used) => self.report_artist_differences(artist_dir, &path, used, &tags.album_artist),
            None => *artist_tags = Some(tags.album_artist),
        }
        self.scan.problems.extend(
            tags.ignored.into_iter().map(|tag| Problem::Ignored { track: path.clone(), tag }),
        );
        self.scan.tracks.push(ScannedTrack {
            track: Track {
                track_path: path,
                album_dir: album_dir.clone(),
                artist_dir: artist_dir.clone(),
                title: tags.title,
                artist_text: tags.artist,
                disc_number: tags.disc_number,
                track_number: tags.track_number,
                duration_ms: tags.duration,
            },
            artists: tags.artists,
            performers: tags.performers,
        });
    }

    /// Returns the number of tracks in the default tracklist, if there is one.
    fn scan_tracklists(
        &mut self,
        album_dir: &AlbumDir,
        dir_name: &str,
        listing: &Listing,
        track_paths: &HashSet<TrackPath>,
    ) -> Option<usize> {
        let default_name = format!("{dir_name}.m3u");
        let mut default_count = None;
        let first = self.scan.tracklists.len();
        for file_name in &listing.files {
            if FileKind::of(file_name) != Some(FileKind::Tracklist) {
                continue;
            }
            let path = album_dir.tracklist(file_name);
            let m3u = match M3u::read(&self.root.join(path.as_path())) {
                Ok(m3u) => m3u,
                Err(error) => {
                    let path = path.as_path().to_owned();
                    self.scan.problems.push(Problem::Unreadable { path, error });
                    continue;
                },
            };
            let is_default = *file_name == default_name;
            let tracks = self.resolve_entries(album_dir, &path, &m3u, track_paths);
            if is_default {
                default_count = Some(tracks.len());
            }
            // The extension is known to be four bytes long, with the dot.
            let name = &file_name[..file_name.len() - ".m3u".len()];
            self.scan.tracklists.push(ScannedTracklist {
                tracklist: Tracklist {
                    tracklist_path: path,
                    album_dir: album_dir.clone(),
                    name: name.into(),
                    is_default,
                    same_as: None,
                },
                tracks,
            });
        }
        ScannedTracklist::link_default(&mut self.scan.tracklists[first..]);
        if default_count.is_none() {
            self.scan.problems.push(Problem::NoDefaultTracklist { album: album_dir.clone() });
        }
        default_count
    }

    fn resolve_entries(
        &mut self,
        album_dir: &AlbumDir,
        tracklist: &TracklistPath,
        m3u: &M3u,
        track_paths: &HashSet<TrackPath>,
    ) -> Vec<TrackPath> {
        let mut tracks = Vec::new();
        for entry in m3u.entries() {
            let path = album_dir.track(entry);
            if track_paths.contains(&path) {
                tracks.push(path);
            } else {
                self.scan.problems.push(Problem::UnresolvedEntry {
                    tracklist: tracklist.clone(),
                    entry: entry.to_owned(),
                });
            }
        }
        tracks
    }

    fn report_album_differences(
        &mut self,
        album: &AlbumDir,
        track: &TrackPath,
        used: &AlbumTags,
        found: &AlbumTags,
    ) {
        if used == found {
            return;
        }
        for ((what, used), (_, found)) in used.described().into_iter().zip(found.described()) {
            if used != found {
                self.scan.problems.push(Problem::AlbumDisagrees {
                    album: album.clone(),
                    track: track.clone(),
                    what,
                    used,
                    found,
                });
            }
        }
    }

    fn report_artist_differences(
        &mut self,
        artist: &ArtistDir,
        track: &TrackPath,
        used: &AlbumArtistTags,
        found: &AlbumArtistTags,
    ) {
        let fields = [
            ("name", &used.name, &found.name),
            ("sort name", &used.sort_name, &found.sort_name),
        ];
        for (what, used, found) in fields {
            if used != found {
                self.scan.problems.push(Problem::ArtistDisagrees {
                    artist: artist.clone(),
                    track: track.clone(),
                    what,
                    used: used.clone(),
                    found: found.clone(),
                });
            }
        }
    }

    fn report_same_albums(&mut self) {
        let names: HashMap<_, _> = self.scan.artists.iter()
            .map(|artist| (&artist.artist_dir, &artist.name))
            .collect();
        let mut seen = HashMap::new();
        for ScannedAlbum { album, .. } in &self.scan.albums {
            let artist = names[&album.artist_dir];
            match seen.entry((artist, &album.title)) {
                Entry::Vacant(entry) => {
                    entry.insert(&album.album_dir);
                },
                Entry::Occupied(entry) => self.scan.problems.push(Problem::SameAlbum {
                    first: (*entry.get()).clone(),
                    second: album.album_dir.clone(),
                    title: album.title.clone(),
                    artist: artist.clone(),
                }),
            }
        }
    }

    fn report_misplaced(&mut self, prefix: &str, files: &BTreeSet<String>) {
        self.scan.problems.extend(
            files.iter()
                .filter(|name| FileKind::of(name).is_some())
                .map(|name| Problem::Misplaced { path: format!("{prefix}{name}") }),
        );
    }

    fn list_or_report(&mut self, dir: &Path) -> Option<Listing> {
        match self.list(&self.root.join(dir)) {
            Ok(listing) => Some(listing),
            Err(error) => {
                self.scan.problems.push(Problem::Unreadable { path: dir.to_owned(), error });
                None
            },
        }
    }

    fn list(&mut self, dir: &Path) -> io::Result<Listing> {
        let mut listing = Listing::default();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let relative = path.strip_prefix(self.root).unwrap_or(&path).to_owned();
            let Ok(name) = entry.file_name().into_string() else {
                self.scan.problems.push(Problem::NotUtf8 { path: relative });
                continue;
            };
            // Unlike DirEntry::metadata, this follows symlinks, which the app has no knowledge of.
            match fs::metadata(&path) {
                // Hidden directories, such as the library's own `.music-player`, aren't scanned.
                Ok(metadata) if metadata.is_dir() && name.starts_with('.') => continue,
                Ok(metadata) if metadata.is_dir() => listing.dirs.insert(name),
                Ok(_) => listing.files.insert(name),
                Err(error) => {
                    self.scan.problems.push(Problem::Unreadable { path: relative, error });
                    continue;
                },
            };
        }
        Ok(listing)
    }
}

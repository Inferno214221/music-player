use std::{collections::BTreeSet, fs::File, io::BufReader, path::Path, str::FromStr, sync::Arc};

use derive_more::{Display, Error, From};
use lofty::{config::{GlobalOptions, ParseOptions}, error::{AllocationError, FileParseError}, file::{AudioFile, TaggedFile, TaggedFileExt}, flac::FlacFile, iff::wav::WavFile, mpeg::MpegFile, ogg::tag::VorbisComments, tag::{ItemKey, Tag}};

use crate::{model::{Date, Duration, OptionU16}, util};

/// A field that is read from tags.
#[derive(Debug, Display, Clone, Copy, PartialEq, Eq)]
#[display("{}", self.vorbis_key())]
pub enum Field {
    Title,
    Album,
    AlbumArtist,
    AlbumArtistSort,
    Artist,
    Artists,
    Performer,
    ReleaseType,
    OriginalDate,
    Date,
    Media,
    DiscNumber,
    TrackNumber,
}

impl Field {
    const fn vorbis_key(self) -> &'static str {
        match self {
            Field::Title => "TITLE",
            Field::Album => "ALBUM",
            Field::AlbumArtist => "ALBUMARTIST",
            Field::AlbumArtistSort => "ALBUMARTISTSORT",
            Field::Artist => "ARTIST",
            Field::Artists => "ARTISTS",
            Field::Performer => "PERFORMER",
            Field::ReleaseType => "RELEASETYPE",
            Field::OriginalDate => "ORIGINALDATE",
            Field::Date => "DATE",
            Field::Media => "MEDIA",
            Field::DiscNumber => "DISCNUMBER",
            Field::TrackNumber => "TRACKNUMBER",
        }
    }

    const fn item_key(self) -> ItemKey {
        match self {
            Field::Title => ItemKey::TrackTitle,
            Field::Album => ItemKey::AlbumTitle,
            Field::AlbumArtist => ItemKey::AlbumArtist,
            Field::AlbumArtistSort => ItemKey::AlbumArtistSortOrder,
            Field::Artist => ItemKey::TrackArtist,
            Field::Artists => ItemKey::TrackArtists,
            Field::Performer => ItemKey::Performer,
            Field::ReleaseType => ItemKey::MusicBrainzReleaseType,
            Field::OriginalDate => ItemKey::OriginalReleaseDate,
            Field::Date => ItemKey::RecordingDate,
            Field::Media => ItemKey::OriginalMediaType,
            Field::DiscNumber => ItemKey::DiscNumber,
            Field::TrackNumber => ItemKey::TrackNumber,
        }
    }
}

#[derive(Debug, Display, Error, From)]
pub enum TagError {
    /// Lofty's own text only names the format, so the causes are added.
    #[display("{}", util::with_sources(_0))]
    #[from(ignore)]
    File(FileParseError),
    #[display(
        "they are larger than the {} MiB that can be read, probably because of a large embedded \
         image",
        GlobalOptions::DEFAULT_ALLOCATION_LIMIT / (1024 * 1024),
    )]
    TooLarge,
    #[display("there are no tags")]
    NoTags,
    #[display("the {field} tag is missing")]
    #[from(ignore)]
    Missing { field: Field },
    #[display("the {field} tag has more than one value")]
    #[from(ignore)]
    Repeated { field: Field },
}

impl From<FileParseError> for TagError {
    /// Lofty refuses allocations over its limit, which only very large tags need.
    fn from(error: FileParseError) -> Self {
        let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&error);
        while let Some(cause) = source {
            if matches!(cause.downcast_ref(), Some(AllocationError::LimitExceeded)) {
                return TagError::TooLarge;
            }
            source = cause.source();
        }
        TagError::File(error)
    }
}

/// An optional tag that was left empty, because its value can't be used.
#[derive(Debug, Display, Clone, PartialEq, Eq)]
#[display("ignored the {field} tag, with {}", self.values.join("; "))]
pub struct IgnoredTag {
    pub field: Field,
    pub values: Vec<String>,
}

trait TagSource {
    fn values(&self, field: Field) -> impl Iterator<Item = &str>;
}

impl TagSource for VorbisComments {
    fn values(&self, field: Field) -> impl Iterator<Item = &str> {
        self.get_all(field.vorbis_key())
    }
}

impl TagSource for Tag {
    fn values(&self, field: Field) -> impl Iterator<Item = &str> {
        self.get_strings(field.item_key())
    }
}

/// Reads fields from a source, ignoring empty values and recording those that can't be used.
struct TagReader<'a, S> {
    source: &'a S,
    ignored: Vec<IgnoredTag>,
}

impl<'a, S: TagSource> TagReader<'a, S> {
    fn new(source: &'a S) -> Self {
        TagReader { source, ignored: Vec::new() }
    }

    fn values(&self, field: Field) -> Vec<&'a str> {
        self.source.values(field)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect()
    }

    fn set(&self, field: Field) -> BTreeSet<Arc<str>> {
        self.values(field).into_iter().map(Arc::from).collect()
    }

    fn required(&self, field: Field) -> Result<Arc<str>, TagError> {
        let values = self.values(field);
        match util::slice_as_one(&values) {
            Some(&value) => Ok(value.into()),
            None if values.is_empty() => Err(TagError::Missing { field }),
            None => Err(TagError::Repeated { field }),
        }
    }

    fn optional<T>(&mut self, field: Field, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        let values = self.values(field);
        let parsed = util::slice_as_one(&values).and_then(|value| parse(value));
        if parsed.is_none() && !values.is_empty() {
            self.ignored.push(IgnoredTag {
                field,
                values: values.into_iter().map(str::to_owned).collect(),
            });
        }
        parsed
    }

    fn parsed<T: FromStr>(&mut self, field: Field) -> Option<T> {
        self.optional(field, |value| value.parse().ok())
    }

    fn text(&mut self, field: Field) -> Option<Arc<str>> {
        self.optional(field, |value| Some(value.into()))
    }
}

/// Everything that is read from a single audio file.
#[derive(Debug)]
pub struct TrackTags {
    pub title: Arc<str>,
    pub artist: Arc<str>,
    pub artists: BTreeSet<Arc<str>>,
    pub performers: BTreeSet<Arc<str>>,
    pub disc_number: OptionU16,
    pub track_number: OptionU16,
    pub duration: Duration,
    pub album: AlbumTags,
    pub album_artist: AlbumArtistTags,
    pub ignored: Vec<IgnoredTag>,
}

/// The part of the tags that should be the same throughout an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumTags {
    pub title: Arc<str>,
    pub original_date: Option<Date>,
    pub date: Option<Date>,
    pub media: Option<Arc<str>>,
    pub release_types: BTreeSet<Arc<str>>,
}

impl AlbumTags {
    /// Each field, as text for comparing in a report.
    pub fn described(&self) -> [(&'static str, String); 5] {
        fn or_none(value: &Option<impl ToString>) -> String {
            value.as_ref().map_or_else(|| "none".to_owned(), ToString::to_string)
        }

        let release_types: Vec<_> = self.release_types.iter().map(|value| value.as_ref()).collect();
        [
            ("title", self.title.to_string()),
            ("original date", or_none(&self.original_date)),
            ("date", or_none(&self.date)),
            ("media", or_none(&self.media)),
            ("release types", release_types.join(", ")),
        ]
    }
}

/// The part of the tags that should be the same throughout an artist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumArtistTags {
    pub name: Arc<str>,
    pub sort_name: Arc<str>,
}

impl TrackTags {
    /// FLACs are read as Vorbis comments, because a generic `Tag` merges ORIGINALDATE and
    /// ORIGINALYEAR.
    pub fn read_flac(path: &Path) -> Result<Self, TagError> {
        let file = FlacFile::read_from(&mut Self::open(path)?, Self::options())?;
        let comments = file.vorbis_comments().ok_or(TagError::NoTags)?;
        Self::from_source(comments, file.properties().duration().into())
    }

    pub fn read_mp3(path: &Path) -> Result<Self, TagError> {
        Self::read_id3v2::<MpegFile>(path)
    }

    /// Only the ID3v2 chunk is read, as RIFF INFO has no Album Artist.
    pub fn read_wav(path: &Path) -> Result<Self, TagError> {
        Self::read_id3v2::<WavFile>(path)
    }

    /// Reads a file whose primary tag is ID3v2, through the generic `Tag`.
    fn read_id3v2<F: AudioFile + Into<TaggedFile>>(path: &Path) -> Result<Self, TagError> {
        let file: TaggedFile = F::read_from(&mut Self::open(path)?, Self::options())?.into();
        let duration = file.properties().duration().into();
        let tag = file.primary_tag().ok_or(TagError::NoTags)?;
        Self::from_source(tag, duration)
    }

    fn open(path: &Path) -> Result<BufReader<File>, TagError> {
        let file = File::open(path).map_err(FileParseError::from)?;
        Ok(BufReader::new(file))
    }

    fn options() -> ParseOptions {
        let mut options = ParseOptions::new();
        options.read_cover_art(false);
        options
    }

    fn from_source(source: &impl TagSource, duration: Duration) -> Result<Self, TagError> {
        let mut reader = TagReader::new(source);
        let album_artist = reader.required(Field::AlbumArtist)?;
        // Only a missing artist falls back. Several are still refused.
        let artist = match reader.required(Field::Artist) {
            Err(TagError::Missing { .. }) => album_artist.clone(),
            artist => artist?,
        };

        Ok(TrackTags {
            title: reader.required(Field::Title)?,
            artist,
            artists: reader.set(Field::Artists),
            performers: reader.values(Field::Performer)
                .into_iter()
                .flat_map(Self::performer_names)
                .map(Arc::from)
                .collect(),
            disc_number: reader.parsed(Field::DiscNumber).into(),
            track_number: reader.parsed(Field::TrackNumber).into(),
            duration,
            album: AlbumTags {
                title: reader.required(Field::Album)?,
                original_date: reader.parsed(Field::OriginalDate),
                date: reader.parsed(Field::Date),
                media: reader.text(Field::Media),
                release_types: reader.set(Field::ReleaseType),
            },
            album_artist: AlbumArtistTags {
                sort_name: reader.text(Field::AlbumArtistSort)
                    .unwrap_or_else(|| album_artist.clone()),
                name: album_artist,
            },
            ignored: reader.ignored,
        })
    }

    /// Splits a PERFORMER on semicolons, and removes the role from each name.
    fn performer_names(value: &str) -> impl Iterator<Item = &str> {
        value.split(';')
            .map(|performer| Self::without_role(performer.trim()))
            .filter(|name| !name.is_empty())
    }

    /// Removes the final bracketed group, which can contain others.
    fn without_role(performer: &str) -> &str {
        if !performer.ends_with(')') {
            return performer;
        }
        let mut depth = 0_usize;
        for (index, char) in performer.char_indices().rev() {
            match char {
                ')' => depth += 1,
                '(' => depth -= 1,
                _ => (),
            }
            if depth == 0 {
                return performer[..index].trim_end();
            }
        }
        // The brackets aren't balanced.
        performer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn performers(value: &str) -> Vec<&str> {
        TrackTags::performer_names(value).collect()
    }

    fn comments(tags: &[(&str, &str)]) -> VorbisComments {
        let mut comments = VorbisComments::default();
        for &(key, value) in tags {
            comments.push(key.to_owned(), value.to_owned());
        }
        comments
    }

    const REQUIRED: [(&str, &str); 4] = [
        ("TITLE", "Title"), ("ALBUM", "Album"), ("ALBUMARTIST", "Name"), ("ARTIST", "Text"),
    ];

    fn read(extra: &[(&str, &str)]) -> Result<TrackTags, TagError> {
        let tags = [&REQUIRED, extra].concat();
        TrackTags::from_source(&comments(&tags), std::time::Duration::ZERO.into())
    }

    #[test]
    fn removes_performer_roles() {
        assert_eq!(performers("Name"), ["Name"]);
        assert_eq!(performers("Name (guitar)"), ["Name"]);
        assert_eq!(performers("Jon Coghill (drums (drum set))"), ["Jon Coghill"]);
        assert_eq!(
            performers("Erwan Castex (Rone) (electronic instruments)"),
            ["Erwan Castex (Rone)"],
        );
        assert_eq!(performers("A (bass); B ; C (vocals)"), ["A", "B", "C"]);
        assert_eq!(performers("Name) (x))"), ["Name) (x))"]);
        assert_eq!(performers(" ;(guitar);"), [] as [&str; 0]);
    }

    #[test]
    fn keeps_several_values() {
        let tags = read(&[
            ("RELEASETYPE", "album"), ("RELEASETYPE", "compilation"),
            ("ARTISTS", "A"), ("artists", "B"), ("ARTISTS", "A"),
        ]).unwrap();
        assert_eq!(tags.album.release_types.len(), 2);
        assert_eq!(tags.artists.len(), 2);
    }

    #[test]
    fn sort_name_falls_back_to_name() {
        assert_eq!(read(&[]).unwrap().album_artist.sort_name, "Name".into());
        let tags = read(&[("ALBUMARTISTSORT", "Sort")]).unwrap();
        assert_eq!(tags.album_artist.sort_name, "Sort".into());
    }

    #[test]
    fn artist_falls_back_to_album_artist() {
        let tags = TrackTags::from_source(
            &comments(&[("TITLE", "Title"), ("ALBUM", "Album"), ("ALBUMARTIST", "Name")]),
            std::time::Duration::ZERO.into(),
        ).unwrap();
        assert_eq!(tags.artist, "Name".into());
        assert!(matches!(
            read(&[("ARTIST", "Another")]),
            Err(TagError::Repeated { field: Field::Artist }),
        ));
    }

    #[test]
    fn file_errors_give_their_causes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("1.wav");
        // A LIST chunk too short to have a type.
        std::fs::write(&path, b"RIFF\x10\0\0\0WAVELIST\x02\0\0\0\0\0").unwrap();
        let error = TrackTags::read_wav(&path).unwrap_err().to_string();
        assert!(error.starts_with("failed to parse Wav file: "), "{error}");
        assert!(error.contains("invalid item size"), "{error}");
    }

    #[test]
    fn tags_over_the_limit_are_too_large() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("1.wav");
        // An ID3 chunk that says it's 32 MiB, followed by that much, so its size is plausible.
        let size = 32 * 1024 * 1024_u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend((size + 12).to_le_bytes());
        wav.extend(b"WAVEid3 ");
        wav.extend(size.to_le_bytes());
        wav.resize(wav.len() + size as usize, 0);
        std::fs::write(&path, wav).unwrap();
        assert!(matches!(TrackTags::read_wav(&path), Err(TagError::TooLarge)));
    }

    #[test]
    fn original_year_is_not_a_date() {
        let tags = read(&[("ORIGINALYEAR", "1967")]).unwrap();
        assert_eq!((tags.album.original_date, tags.album.date), (None, None));
    }

    #[test]
    fn track_zero_is_valid() {
        assert_eq!(*read(&[("TRACKNUMBER", "0")]).unwrap().track_number, Some(0));
    }

    #[test]
    fn unusable_optional_tags_are_ignored() {
        let tags = read(&[("DATE", "May"), ("MEDIA", "CD"), ("MEDIA", "Tape")]).unwrap();
        assert_eq!(tags.album.date, None);
        assert_eq!(tags.album.media, None);
        let fields: Vec<_> = tags.ignored.iter().map(|ignored| ignored.field).collect();
        assert_eq!(fields, [Field::Date, Field::Media]);
    }

    #[test]
    fn required_tags_need_one_value() {
        let missing = TrackTags::from_source(
            &comments(&[("TITLE", " ")]),
            std::time::Duration::ZERO.into(),
        );
        assert!(matches!(missing, Err(TagError::Missing { .. })));
        assert!(matches!(
            read(&[("TITLE", "Another")]),
            Err(TagError::Repeated { field: Field::Title }),
        ));
    }
}

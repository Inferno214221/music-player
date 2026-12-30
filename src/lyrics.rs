//! A song's lyrics, read from the LRC or text file beside it.

use std::{borrow::Cow, fs, io, path::{Path, PathBuf}, time::Duration};

use crate::model::TrackPath;

/// Parses the text of a file, giving `None` if it has no lines.
type Parse = fn(&str) -> Option<Lyrics>;

/// The file that a song's lyrics are in.
#[derive(Debug)]
pub struct LyricsFile {
    pub path: PathBuf,
    /// What was read from it, which is `None` if it has no lines.
    pub lyrics: io::Result<Option<Lyrics>>,
}

impl LyricsFile {
    /// Each kind of file, by its extension, and how it's parsed. The first with any lines is used.
    const KINDS: [(&str, Parse); 2] = [("lrc", Lyrics::parse_lrc), ("txt", Lyrics::parse_text)];

    /// Finds and reads the lyrics of a track in the library at `root`, from the LRC file with the
    /// track's name, or else the text file. If neither has any lines, it's the first that exists.
    pub fn find(root: &Path, track: &TrackPath) -> Option<Self> {
        let track = root.join(track.as_path());
        let mut empty = None;
        for (extension, parse) in Self::KINDS {
            let path = track.with_extension(extension);
            let lyrics = match fs::read_to_string(&path) {
                // Without any byte order mark.
                Ok(text) => Ok(parse(text.strip_prefix('\u{feff}').unwrap_or(&text))),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => Err(error),
            };
            let file = LyricsFile { path, lyrics };
            if !matches!(file.lyrics, Ok(None)) {
                return Some(file);
            }
            empty = empty.or(Some(file));
        }
        empty
    }
}

/// A line of synchronised lyrics, which is current until the next one starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TimedLine {
    start: Duration,
    /// Empty for a gap in the singing.
    text: String,
}

/// A song's lyrics, which always have at least one line.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Lyrics {
    /// Ordered by when each line starts.
    Synced(Vec<TimedLine>),
    /// Without any times, so no line is ever current.
    Plain(Vec<String>),
}

impl Lyrics {
    /// Parses a text file, whose lines are all lyrics.
    fn parse_text(text: &str) -> Option<Self> {
        Self::plain(text.lines().map(|line| line.trim().to_owned()).collect())
    }

    /// Lyrics without times. Blank lines separate verses, but those at either end are left out.
    fn plain(mut lines: Vec<String>) -> Option<Self> {
        let first = lines.iter().position(|line| !line.is_empty())?;
        let last = lines.iter().rposition(|line| !line.is_empty())?;
        lines.truncate(last + 1);
        lines.drain(..first);
        Some(Lyrics::Plain(lines))
    }

    /// Parses an LRC file. If any line has a time, those without one are left out.
    fn parse_lrc(text: &str) -> Option<Self> {
        let mut offset = Offset::default();
        let mut timed = Vec::new();
        let mut plain = Vec::new();

        for line in text.lines().map(str::trim) {
            if let Some(tag) = HeaderTag::parse(line) {
                offset = tag.offset().unwrap_or(offset);
                continue;
            }
            let (starts, rest) = Timestamp::take_all(line);
            let text = Timestamp::without_words(rest);
            if starts.is_empty() {
                plain.push(text.into_owned());
            } else {
                timed.extend(starts.into_iter().map(|start| TimedLine { start, text: text.to_string() }));
            }
        }

        if timed.is_empty() {
            return Self::plain(plain);
        }
        // The offset applies to the whole file, wherever its tag is.
        for line in &mut timed {
            line.start = offset.apply(line.start);
        }
        // Stable, so lines that start together stay in the file's order.
        timed.sort_by_key(|line| line.start);
        Some(Lyrics::Synced(timed))
    }

    /// The text of each line, in order.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        let (timed, plain): (&[TimedLine], &[String]) = match self {
            Lyrics::Synced(lines) => (lines, &[]),
            Lyrics::Plain(lines) => (&[], lines),
        };
        timed.iter().map(|line| line.text.as_str()).chain(plain.iter().map(String::as_str))
    }

    /// The index of the line being sung at a position in the song. There is none before the first.
    /// Of lines that start together, it's the last.
    pub fn current(&self, position: Duration) -> Option<usize> {
        match self {
            Lyrics::Synced(lines) => lines.partition_point(|line| line.start <= position).checked_sub(1),
            Lyrics::Plain(_) => None,
        }
    }
}

/// How much earlier each line starts than its timestamp says, in milliseconds.
#[derive(Debug, Clone, Copy, Default)]
struct Offset(i64);

impl Offset {
    fn apply(self, start: Duration) -> Duration {
        let amount = Duration::from_millis(self.0.unsigned_abs());
        if self.0 >= 0 { start.saturating_sub(amount) } else { start.saturating_add(amount) }
    }
}

/// A line that describes the file, such as `[ar:Artist]`, rather than being sung.
struct HeaderTag<'a> {
    name: &'a str,
    value: &'a str,
}

impl<'a> HeaderTag<'a> {
    const OFFSET: &'static str = "offset";

    /// Only these are header tags, as plain lyrics may have headings such as `[Chorus: Both]`.
    const NAMES: [&'static str; 13] = [
        "ti", "ar", "al", "au", "lr", "by", "re", "tool", "ve", "la", "length", "#", Self::OFFSET,
    ];

    fn parse(line: &'a str) -> Option<Self> {
        let (name, value) = line.strip_prefix('[')?.strip_suffix(']')?.split_once(':')?;
        Self::NAMES.iter()
            .any(|known| name.eq_ignore_ascii_case(known))
            .then_some(HeaderTag { name, value: value.trim() })
    }

    fn offset(&self) -> Option<Offset> {
        if self.name.eq_ignore_ascii_case(Self::OFFSET) {
            self.value.parse().ok().map(Offset)
        } else {
            None
        }
    }
}

/// Parses times of the form `mm:ss`, with up to three decimal places.
struct Timestamp;

impl Timestamp {
    fn parse(text: &str) -> Option<Duration> {
        let (minutes, rest) = text.split_once(':')?;
        let (seconds, fraction) = match rest.split_once('.') {
            Some((seconds, fraction)) => (seconds, Some(fraction)),
            None => (rest, None),
        };
        let millis = match fraction {
            Some(fraction) if fraction.len() <= 3 => {
                Self::digits(fraction)? * 10_u64.pow(3 - fraction.len() as u32)
            },
            Some(_) => return None,
            None => 0,
        };
        let seconds = Self::digits(seconds).filter(|&seconds| seconds < 60)?;
        let seconds = Self::digits(minutes)?.checked_mul(60)?.checked_add(seconds)?;
        Some(Duration::from_secs(seconds) + Duration::from_millis(millis))
    }

    /// Parses only digits, unlike `u64`'s own parsing, which accepts a sign.
    fn digits(text: &str) -> Option<u64> {
        text.bytes().all(|byte| byte.is_ascii_digit()).then(|| text.parse().ok())?
    }

    /// Takes every timestamp in square brackets from the start of a line, as a repeated line has
    /// several, leaving its text.
    fn take_all(line: &str) -> (Vec<Duration>, &str) {
        let mut starts = Vec::new();
        let mut rest = line;
        while let Some((start, after)) = rest.strip_prefix('[')
            .and_then(|inner| inner.split_once(']'))
            .and_then(|(time, after)| Some((Self::parse(time)?, after)))
        {
            starts.push(start);
            rest = after.trim_start();
        }
        (starts, rest)
    }

    /// Removes the timestamps in angle brackets that give each word's time. Any other angle
    /// brackets are part of the text.
    fn without_words(text: &str) -> Cow<'_, str> {
        let mut kept = String::new();
        // Up to where the text has been copied, and up to where it has been searched.
        let (mut copied, mut searched) = (0, 0);
        while let Some(open) = text[searched..].find('<').map(|index| searched + index) {
            searched = open + 1;
            let Some(close) = text[searched..].find('>').map(|index| searched + index) else { break };
            if Self::parse(&text[searched..close]).is_some() {
                kept.push_str(&text[copied..open]);
                searched = close + 1;
                copied = searched;
            }
        }

        if copied == 0 {
            return Cow::Borrowed(text);
        }
        kept.push_str(&text[copied..]);
        // There may be spaces on both sides of each timestamp.
        Cow::Owned(kept.split_whitespace().collect::<Vec<_>>().join(" "))
    }
}

#[cfg(test)]
mod tests {
    use std::{io, time::Duration};

    use super::{Lyrics, LyricsFile, Timestamp};
    use crate::fixture::Fixture;

    /// Each line's start, in milliseconds, and text.
    fn synced(text: &str) -> Vec<(u128, String)> {
        match Lyrics::parse_lrc(text) {
            Some(Lyrics::Synced(lines)) => {
                lines.into_iter().map(|line| (line.start.as_millis(), line.text)).collect()
            },
            other => panic!("not synced: {other:?}"),
        }
    }

    fn line(start: u128, text: &str) -> (u128, String) {
        (start, text.to_owned())
    }

    #[test]
    fn parses_timestamps() {
        for (text, millis) in [
            ("00:00.00", 0), ("01:02.34", 62_340), ("01:02.345", 62_345), ("01:02.3", 62_300),
            ("01:02", 62_000), ("100:00.00", 6_000_000),
        ] {
            assert_eq!(Timestamp::parse(text), Some(Duration::from_millis(millis)), "{text}");
        }
        for text in ["", ":", "01", "01:", ":02", "01:60.00", "01:02.", "01:02.3456", "+1:02", "1:-2", "a:02"] {
            assert_eq!(Timestamp::parse(text), None, "{text}");
        }
    }

    #[test]
    fn reads_synced_lines() {
        let text = "[ar:Artist]\r\n[00:01.00] One\r\n[00:02.50]\r\n\r\n[00:04.00]Two [live]\r\n";
        assert_eq!(synced(text), [line(1000, "One"), line(2500, ""), line(4000, "Two [live]")]);
    }

    #[test]
    fn repeats_and_orders_lines() {
        let text = "[00:01.00][00:05.00] Chorus\n[00:03.00] Verse\n[00:03.00] Echo\nUntimed";
        let expected = [line(1000, "Chorus"), line(3000, "Verse"), line(3000, "Echo"), line(5000, "Chorus")];
        assert_eq!(synced(text), expected);
    }

    #[test]
    fn applies_the_offset() {
        assert_eq!(synced("[offset:+500]\n[00:00.20]A\n[00:01.00]B"), [line(0, "A"), line(500, "B")]);
        assert_eq!(synced("[00:01.00]A\n[Offset: -500]"), [line(1500, "A")]);
        assert_eq!(synced("[offset:soon]\n[00:01.00]A"), [line(1000, "A")]);
    }

    #[test]
    fn removes_word_timings() {
        let text = "[00:01.00] <00:01.00> I <00:01.20> <3 <00:01.40> you <00:02.00>\n[00:03.00] a < b > c";
        assert_eq!(synced(text), [line(1000, "I <3 you"), line(3000, "a < b > c")]);
    }

    #[test]
    fn reads_plain_lines() {
        let lyrics = Lyrics::parse_lrc("[ti:Title]\n\n[Chorus: Both]\nOne\n\nTwo\n\n").unwrap();
        assert_eq!(lyrics.lines().collect::<Vec<_>>(), ["[Chorus: Both]", "One", "", "Two"]);
        assert_eq!(lyrics.current(Duration::MAX), None);
    }

    #[test]
    fn reads_every_line_of_a_text_file() {
        let lyrics = Lyrics::parse_text("\r\n[by: the river]\r\n \r\n[00:01.00] <3 \r\n\r\n").unwrap();
        assert_eq!(lyrics, Lyrics::Plain(["[by: the river]", "", "[00:01.00] <3"].map(String::from).to_vec()));
        assert_eq!(Lyrics::parse_text(" \n\n"), None);
    }

    #[test]
    fn has_no_lyrics_without_lines() {
        for text in ["", "\n \n", "[ar:Artist]\n[#:comment]\n"] {
            assert_eq!(Lyrics::parse_lrc(text), None, "{text:?}");
        }
    }

    #[test]
    fn finds_the_current_line() {
        let lyrics = Lyrics::parse_lrc("[00:01.00]A\n[00:02.00]B\n[00:02.00]C").unwrap();
        for (millis, current) in [(0, None), (999, None), (1000, Some(0)), (1999, Some(0)), (2000, Some(2)), (9000, Some(2))] {
            assert_eq!(lyrics.current(Duration::from_millis(millis)), current, "{millis}");
        }
    }

    #[test]
    fn reads_the_file_beside_the_track() {
        let fixture = Fixture::new();
        fixture.write("Artist/Album/01. A.flac", "")
            .write("Artist/Album/01. A.lrc", "\u{feff}[00:01.00]One")
            .write("Artist/Album/01. A.txt", "Not used")
            .write("Artist/Album/03 - C.lrc", b"[00:01.00]\xff")
            .write("Artist/Album/04 - D.txt", "\u{feff}Four")
            .write("Artist/Album/05 - E.lrc", "[ti:E]")
            .write("Artist/Album/05 - E.txt", "Five")
            .write("Artist/Album/06 - F.lrc", "[ti:F]")
            .write("Artist/Album/06 - F.txt", "\n");
        let root = fixture.music.path();
        assert!(LyricsFile::find(root, &"Artist/Album/02 - B.flac".into()).is_none());

        // Finds the lyrics of a track, checking which file they are from.
        let read = |track: &str, file: &str| {
            let found = LyricsFile::find(root, &format!("Artist/Album/{track}").as_str().into()).unwrap();
            assert_eq!(found.path, root.join("Artist/Album").join(file));
            found.lyrics
        };
        let plain = |line: &str| Lyrics::Plain(vec![line.to_owned()]);

        let lyrics = read("01. A.flac", "01. A.lrc").unwrap().unwrap();
        assert!(matches!(lyrics, Lyrics::Synced(_)));
        assert_eq!(lyrics.lines().collect::<Vec<_>>(), ["One"]);
        assert_eq!(read("03 - C.flac", "03 - C.lrc").unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(read("04 - D.flac", "04 - D.txt").unwrap(), Some(plain("Four")));
        assert_eq!(read("05 - E.flac", "05 - E.txt").unwrap(), Some(plain("Five")));
        // Neither has any lines.
        assert_eq!(read("06 - F.flac", "06 - F.lrc").unwrap(), None);
    }
}

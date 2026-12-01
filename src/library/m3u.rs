use std::{fs, io, path::Path};

/// The contents of an `.m3u` file.
#[derive(Debug)]
pub struct M3u(String);

impl M3u {
    pub fn read(path: &Path) -> io::Result<Self> {
        fs::read_to_string(path).map(M3u)
    }

    /// The paths in the file, relative to whatever it belongs to.
    pub fn entries(&self) -> impl Iterator<Item = &str> {
        self.0.strip_prefix('\u{feff}')
            .unwrap_or(&self.0)
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    }
}

#[cfg(test)]
mod tests {
    use super::M3u;

    #[test]
    fn skips_comments_and_blank_lines() {
        let text = "\u{feff}#EXTM3U\r\n#EXTINF:1,A\r\n01 - A.flac\r\n\r\n  \n02 - B #2.flac";
        let m3u = M3u(text.to_owned());
        assert_eq!(m3u.entries().collect::<Vec<_>>(), ["01 - A.flac", "02 - B #2.flac"]);
    }
}

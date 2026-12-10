use std::{error::Error, fmt::Write, os::unix::ffi::OsStrExt, path::Path};

pub fn into_boxed_error(err: impl Error + Send + Sync + 'static) -> Box<dyn Error + Send + Sync> {
    Box::new(err) as Box<dyn Error + Send + Sync>
}

/// An error with each of its sources, joined by colons, for errors whose own text leaves out the
/// cause.
pub fn with_sources(error: &(dyn Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        write!(text, ": {cause}").expect("writing to a string doesn't fail");
        source = cause.source();
    }
    text
}

/// The URL of a file, from its absolute path.
pub fn file_url(path: &Path) -> String {
    let mut url = "file://".to_owned();
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                url.push(byte.into());
            },
            _ => write!(url, "%{byte:02X}").expect("writing to a string doesn't fail"),
        }
    }
    url
}

/// Escapes text for the subset of HTML that a tray icon's tooltip or a notification's body can
/// contain.
pub fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn slice_as_one<T>(slice: &[T]) -> Option<&T> {
    match slice {
        [t] => Some(t),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{escape_markup, file_url};

    #[test]
    fn markup_is_escaped() {
        assert_eq!(escape_markup("Simon & Garfunkel <live>"), "Simon &amp; Garfunkel &lt;live&gt;");
    }

    #[test]
    fn file_urls_are_escaped() {
        assert_eq!(
            file_url(Path::new("/a-b/Boy & Bear/100%? #1 é.jpg")),
            "file:///a-b/Boy%20%26%20Bear/100%25%3F%20%231%20%C3%A9.jpg",
        );
    }
}

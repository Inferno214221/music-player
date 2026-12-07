use std::path::{Path, PathBuf};

use diesel::prelude::*;

use super::{AppDir, schema::library};
use crate::{model, storage::Error};

/// The libraries that the app knows, by their roots, saved in `app.sqlite`. Roots should be
/// absolute, but not canonicalised, as the app has no knowledge of symlinks.
pub struct Libraries(SqliteConnection);

impl Libraries {
    pub fn open(app_dir: &AppDir) -> Result<Self, Error> {
        app_dir.connect().map(Libraries)
    }

    /// Every known library's root, by path.
    pub fn all(&mut self) -> QueryResult<Vec<PathBuf>> {
        let roots: Vec<model::PathBuf> = library::table
            .select(library::root)
            .order(library::root)
            .load(&mut self.0)?;
        Ok(roots.into_iter().map(PathBuf::from).collect())
    }

    /// The library that is open, or was when the app last closed, if any.
    pub fn last_open(&mut self) -> QueryResult<Option<PathBuf>> {
        let root: Option<model::PathBuf> = library::table
            .filter(library::is_open)
            .select(library::root)
            .first(&mut self.0)
            .optional()?;
        Ok(root.map(PathBuf::from))
    }

    /// Forgets the library at `root`, leaving its files.
    pub fn remove(&mut self, root: &Path) -> QueryResult<()> {
        let root = model::PathBuf::from(root.to_owned());
        diesel::delete(library::table.find(&root)).execute(&mut self.0)?;
        Ok(())
    }

    /// Records that no library is open, so that none is reopened at startup.
    pub fn clear_open(&mut self) -> QueryResult<()> {
        diesel::update(library::table).set(library::is_open.eq(false)).execute(&mut self.0)?;
        Ok(())
    }

    /// Records the library at `root` as the one open, adding it if it's new.
    pub fn set_open(&mut self, root: &Path) -> QueryResult<()> {
        let root = model::PathBuf::from(root.to_owned());
        self.0.transaction(|conn| {
            diesel::update(library::table).set(library::is_open.eq(false)).execute(conn)?;
            diesel::replace_into(library::table)
                .values((library::root.eq(&root), library::is_open.eq(true)))
                .execute(conn)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::Libraries;
    use crate::fixture::Fixture;

    #[test]
    fn opening_a_library_adds_it_once_and_reopens_it() {
        let fixture = Fixture::new();
        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        assert_eq!(libraries.last_open().unwrap(), None);

        for root in ["/b", "/a", "/b"] {
            libraries.set_open(Path::new(root)).unwrap();
        }
        drop(libraries);

        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        assert_eq!(libraries.all().unwrap(), [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert_eq!(libraries.last_open().unwrap(), Some(PathBuf::from("/b")));
    }

    #[test]
    fn removing_forgets_only_that_library() {
        let fixture = Fixture::new();
        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        libraries.set_open(Path::new("/a")).unwrap();
        libraries.set_open(Path::new("/b")).unwrap();
        libraries.remove(Path::new("/b")).unwrap();
        libraries.remove(Path::new("/c")).unwrap();
        assert_eq!(libraries.all().unwrap(), [PathBuf::from("/a")]);
        assert_eq!(libraries.last_open().unwrap(), None);
    }

    #[test]
    fn closing_leaves_no_library_to_reopen_but_keeps_it() {
        let fixture = Fixture::new();
        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        libraries.set_open(Path::new("/a")).unwrap();
        libraries.clear_open().unwrap();
        assert_eq!(libraries.last_open().unwrap(), None);
        assert_eq!(libraries.all().unwrap(), [PathBuf::from("/a")]);
    }
}

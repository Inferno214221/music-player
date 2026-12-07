use std::{borrow::Cow, path::{Path, PathBuf}};

use diesel::prelude::*;

use super::{AppDir, schema::library};
use crate::{model, storage::Error};

/// A library that the app knows, by its root, with the name that the user chose, if any.
#[derive(Debug, Clone, PartialEq, Eq, HasQuery)]
#[diesel(table_name = library)]
pub struct KnownLibrary {
    root: model::PathBuf,
    name: Option<String>,
}

impl KnownLibrary {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The name that the user chose, or else its directory's.
    pub fn name(&self) -> Cow<'_, str> {
        match &self.name {
            Some(name) => Cow::Borrowed(name),
            None => Self::default_name(&self.root),
        }
    }

    /// The name of a library at `root` that the user hasn't named: its directory's, or its whole
    /// path if it has none.
    pub fn default_name(root: &Path) -> Cow<'_, str> {
        root.file_name().unwrap_or(root.as_os_str()).to_string_lossy()
    }
}

/// The libraries that the app knows, by their roots, saved in `app.sqlite`. Roots should be
/// absolute, but not canonicalised, as the app has no knowledge of symlinks.
pub struct Libraries(SqliteConnection);

impl Libraries {
    pub fn open(app_dir: &AppDir) -> Result<Self, Error> {
        app_dir.connect().map(Libraries)
    }

    /// Every known library, by path.
    pub fn all(&mut self) -> QueryResult<Vec<KnownLibrary>> {
        KnownLibrary::query().order(library::root).load(&mut self.0)
    }

    /// The library at `root`, if the app knows it.
    pub fn get(&mut self, root: &Path) -> QueryResult<Option<KnownLibrary>> {
        let root = model::PathBuf::from(root.to_owned());
        KnownLibrary::query().filter(library::root.eq(&root)).first(&mut self.0).optional()
    }

    /// Names the library at `root`, or without a name, calls it by its directory's name again. An
    /// empty name counts as none.
    pub fn rename(&mut self, root: &Path, name: Option<&str>) -> QueryResult<()> {
        let root = model::PathBuf::from(root.to_owned());
        let name = name.map(str::trim).filter(|name| !name.is_empty());
        diesel::update(library::table.find(&root)).set(library::name.eq(name)).execute(&mut self.0)?;
        Ok(())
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

    /// Records the library at `root` as the one open, adding it if it's new, and keeping its name
    /// if it isn't.
    pub fn set_open(&mut self, root: &Path) -> QueryResult<()> {
        let root = model::PathBuf::from(root.to_owned());
        self.0.transaction(|conn| {
            diesel::update(library::table).set(library::is_open.eq(false)).execute(conn)?;
            diesel::insert_into(library::table)
                .values((library::root.eq(&root), library::is_open.eq(true)))
                .on_conflict(library::root)
                .do_update()
                .set(library::is_open.eq(true))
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

    fn roots(libraries: &mut Libraries) -> Vec<PathBuf> {
        libraries.all().unwrap().iter().map(|known| known.root().to_owned()).collect()
    }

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
        assert_eq!(roots(&mut libraries), [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert_eq!(libraries.last_open().unwrap(), Some(PathBuf::from("/b")));
    }

    #[test]
    fn names_are_kept_until_cleared() {
        let fixture = Fixture::new();
        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        let root = Path::new("/home/me/music");
        libraries.set_open(root).unwrap();
        let name = |libraries: &mut Libraries| libraries.get(root).unwrap().unwrap().name().into_owned();
        assert_eq!(name(&mut libraries), "music");

        libraries.rename(root, Some(" Albums ")).unwrap();
        // Reopening keeps it.
        libraries.set_open(root).unwrap();
        assert_eq!(name(&mut libraries), "Albums");

        libraries.rename(root, Some("  ")).unwrap();
        assert_eq!(name(&mut libraries), "music");
        assert_eq!(libraries.get(Path::new("/other")).unwrap(), None);
    }

    #[test]
    fn removing_forgets_only_that_library() {
        let fixture = Fixture::new();
        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        libraries.set_open(Path::new("/a")).unwrap();
        libraries.set_open(Path::new("/b")).unwrap();
        libraries.remove(Path::new("/b")).unwrap();
        libraries.remove(Path::new("/c")).unwrap();
        assert_eq!(roots(&mut libraries), [PathBuf::from("/a")]);
        assert_eq!(libraries.last_open().unwrap(), None);
    }

    #[test]
    fn closing_leaves_no_library_to_reopen_but_keeps_it() {
        let fixture = Fixture::new();
        let mut libraries = Libraries::open(&fixture.app_dir()).unwrap();
        libraries.set_open(Path::new("/a")).unwrap();
        libraries.clear_open().unwrap();
        assert_eq!(libraries.last_open().unwrap(), None);
        assert_eq!(roots(&mut libraries), [PathBuf::from("/a")]);
    }
}

use std::path::Path;

use diesel::prelude::*;

use super::{AppDir, schema::setting};
use crate::{state::State, storage::Error};

/// Choices that are saved, such as those made in the interface, through a connection of their own.
/// Those shared between libraries are in `app.sqlite`, and those that belong to a library are in its
/// `state.sqlite`. Both have a `setting` table of the same name and columns, so either is read
/// through `app.sqlite`'s table definition.
pub struct Settings(SqliteConnection);

impl Settings {
    /// The settings shared between libraries.
    pub fn open(app_dir: &AppDir) -> Result<Self, Error> {
        app_dir.connect().map(Settings)
    }

    /// The settings of the library whose data directory is `data_dir`.
    pub fn open_library(data_dir: &Path) -> Result<Self, Error> {
        State::connect(data_dir).map(Settings)
    }

    /// The value saved with a name, if there is one.
    pub fn get(&mut self, name: &str) -> QueryResult<Option<String>> {
        setting::table
            .filter(setting::name.eq(name))
            .select(setting::value)
            .first(&mut self.0)
            .optional()
    }

    /// Saves a value with a name, replacing any already saved.
    pub fn set(&mut self, name: &str, value: &str) -> QueryResult<()> {
        diesel::replace_into(setting::table)
            .values((setting::name.eq(name), setting::value.eq(value)))
            .execute(&mut self.0)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;
    use crate::fixture::Fixture;

    #[test]
    fn values_are_replaced_and_kept() {
        let fixture = Fixture::new();
        let mut settings = Settings::open(&fixture.app_dir()).unwrap();
        assert_eq!(settings.get("a").unwrap(), None);
        settings.set("a", "1").unwrap();
        settings.set("a", "2").unwrap();
        settings.set("b", "3").unwrap();
        drop(settings);

        let mut settings = Settings::open(&fixture.app_dir()).unwrap();
        assert_eq!(settings.get("a").unwrap().as_deref(), Some("2"));
        assert_eq!(settings.get("b").unwrap().as_deref(), Some("3"));
    }

    #[test]
    fn a_library_has_its_own() {
        let fixture = Fixture::new();
        let library = fixture.open();
        let mut shared = Settings::open(&fixture.app_dir()).unwrap();
        let mut own = Settings::open_library(library.data_dir()).unwrap();
        shared.set("a", "shared").unwrap();
        own.set("a", "own").unwrap();
        assert_eq!(shared.get("a").unwrap().as_deref(), Some("shared"));
        assert_eq!(own.get("a").unwrap().as_deref(), Some("own"));
    }
}

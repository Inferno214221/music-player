use std::path::Path;

use diesel::prelude::*;

use super::{State, schema::setting};
use crate::storage::{self, Error};

/// Choices made in the interface, saved in `state.sqlite` through a connection of their own.
pub struct Settings(SqliteConnection);

impl Settings {
    pub fn open(data_dir: &Path) -> Result<Self, Error> {
        storage::connect_migrated(&State::path(data_dir), State::MIGRATIONS).map(Settings)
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
        let (library, _) = fixture.scan();
        let mut settings = Settings::open(library.data_dir()).unwrap();
        assert_eq!(settings.get("a").unwrap(), None);
        settings.set("a", "1").unwrap();
        settings.set("a", "2").unwrap();
        settings.set("b", "3").unwrap();
        drop(settings);

        let mut settings = Settings::open(library.data_dir()).unwrap();
        assert_eq!(settings.get("a").unwrap().as_deref(), Some("2"));
        assert_eq!(settings.get("b").unwrap().as_deref(), Some("3"));
    }
}

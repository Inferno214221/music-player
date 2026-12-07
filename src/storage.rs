use std::{error, io, path::Path};

use derive_more::{Display, Error, From};
use diesel::{connection::SimpleConnection, prelude::*};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness};

use crate::{model::PathToStrError, query::QueryError};

/// An error from a database, or from the files beside it.
#[derive(Debug, Display, Error, From)]
pub enum Error {
    #[display("{_0}")]
    Io(io::Error),
    #[display("{_0}")]
    Connection(diesel::ConnectionError),
    #[display("{_0}")]
    Database(diesel::result::Error),
    #[display("{_0}")]
    Path(PathToStrError),
    #[display("can't migrate a database: {_0}")]
    Migration(Box<dyn error::Error + Send + Sync>),
    #[display("the saved queue has an unknown {what}, {value}")]
    Unknown { what: &'static str, value: String },
    #[display("the library's directory has no name")]
    NoName,
    #[display("neither XDG_DATA_HOME nor the home directory is set")]
    NoDataHome,
    #[display("{_0}")]
    Query(QueryError),
}

/// Connects to the database at `path`, creating it if required.
pub(crate) fn connect(path: &Path) -> Result<SqliteConnection, Error> {
    let mut conn = SqliteConnection::establish(path.to_str().ok_or(PathToStrError)?)?;
    // Foreign keys need to be enabled for each connection.
    conn.batch_execute("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

/// Connects to the database at `path`, running any of its migrations that haven't been yet.
pub(crate) fn connect_migrated(
    path: &Path,
    migrations: EmbeddedMigrations,
) -> Result<SqliteConnection, Error> {
    let mut conn = connect(path)?;
    conn.run_pending_migrations(migrations).map_err(Error::Migration)?;
    Ok(conn)
}

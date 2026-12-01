use std::{error, io, path::Path};

use derive_more::{Display, Error, From};
use diesel::{connection::SimpleConnection, prelude::*};

use crate::model::PathToStrError;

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
    #[display("the library's directory has no name")]
    NoName,
}

/// Connects to the database at `path`, creating it if required.
pub(crate) fn connect(path: &Path) -> Result<SqliteConnection, Error> {
    let mut conn = SqliteConnection::establish(path.to_str().ok_or(PathToStrError)?)?;
    // Foreign keys need to be enabled for each connection.
    conn.batch_execute("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

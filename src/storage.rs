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
    #[display("the system has no directory for the app's data, such as XDG_DATA_HOME")]
    NoDataHome,
    #[display("{_0}")]
    Query(QueryError),
}

/// Connects to the database at `path`, creating it if required.
pub(crate) fn connect(path: &Path) -> Result<SqliteConnection, Error> {
    let mut conn = SqliteConnection::establish(path.to_str().ok_or(PathToStrError)?)?;
    // Several connections write to some databases, such as the player core's and the interface's to
    // app.sqlite. SQLite allows one writer at a time, so the others wait rather than fail. Set first,
    // as changing the journal mode can need to wait too. Foreign keys need to be enabled for each
    // connection.
    conn.batch_execute("PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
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

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use diesel::connection::SimpleConnection;

    use super::connect;

    #[test]
    fn a_writer_waits_for_another_connection_to_finish() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.sqlite");
        let mut first = connect(&path).unwrap();
        first.batch_execute("CREATE TABLE t (x INTEGER)").unwrap();
        let mut second = connect(&path).unwrap();

        first.batch_execute("BEGIN IMMEDIATE; INSERT INTO t VALUES (1);").unwrap();
        let writer = thread::spawn(move || second.batch_execute("INSERT INTO t VALUES (2)"));
        thread::sleep(Duration::from_millis(200));
        first.batch_execute("COMMIT").unwrap();
        writer.join().unwrap().unwrap();
    }
}

use std::{io, path::{self as std_path, Path}};

use diesel::{
    deserialize::{self, FromSql, QueryableByName},
    prelude::*,
    row::{Field, NamedRow, Row},
    sql_types::Text,
    sqlite::{AuthorizerContext, AuthorizerDecision, Sqlite},
};

use super::{QueryError, Rows};
use crate::{storage, util};

/// A connection that only runs queries, which can read the library and its history but change
/// nothing. `mode=ro` alone isn't enough, because a query could attach and write another file, so
/// an authorizer allows only reading.
pub(crate) struct QueryConnection(SqliteConnection);

impl QueryConnection {
    /// Opens the library's database, with its history attached as `history`.
    pub(crate) fn open(library: &Path, history: &Path) -> Result<Self, storage::Error> {
        let mut conn = SqliteConnection::establish(&read_only_url(library)?)?;
        diesel::sql_query("ATTACH DATABASE ? AS history")
            .bind::<Text, _>(read_only_url(history)?)
            .execute(&mut conn)?;
        // Only after attaching, which it denies.
        conn.on_authorize(Self::authorize);
        Ok(QueryConnection(conn))
    }

    fn authorize(context: AuthorizerContext<'_>) -> AuthorizerDecision {
        match context {
            AuthorizerContext::Select(_)
            | AuthorizerContext::Read(_)
            | AuthorizerContext::Function(_)
            | AuthorizerContext::Recursive(_) => AuthorizerDecision::Allow,
            _ => AuthorizerDecision::Deny,
        }
    }

    /// Runs the first statement of `sql`. The rest is ignored.
    pub(crate) fn run(&mut self, sql: &str) -> Result<Rows, QueryError> {
        let rows = diesel::sql_query(sql).load::<IdentifierRow>(&mut self.0).map_err(QueryError::Sql)?;
        Rows::from_identifiers(rows)
    }
}

/// A `file:` URL that opens a database read-only. Unlike canonicalising, this doesn't follow
/// symlinks.
fn read_only_url(path: &Path) -> io::Result<String> {
    Ok(format!("{}?mode=ro", util::file_url(&std_path::absolute(path)?)))
}

/// A column of a row that may identify it.
#[derive(Debug)]
enum Identifier {
    /// The query has no such column.
    Absent,
    Null,
    Value(String),
}

/// The identifying columns of a row, in the order of `Rows::IDENTIFIERS`. Every other column is
/// ignored.
#[derive(Debug)]
struct IdentifierRow([Identifier; 3]);

impl QueryableByName<Sqlite> for IdentifierRow {
    fn build<'a>(row: &impl NamedRow<'a, Sqlite>) -> deserialize::Result<Self> {
        let identifier = |name: &str| -> deserialize::Result<Identifier> {
            let Some(field) = Row::get(row, name) else { return Ok(Identifier::Absent) };
            match field.value() {
                None => Ok(Identifier::Null),
                Some(value) => Ok(Identifier::Value(<String as FromSql<Text, Sqlite>>::from_sql(value)?)),
            }
        };
        let [track, album, artist] = Rows::IDENTIFIERS;
        Ok(IdentifierRow([identifier(track)?, identifier(album)?, identifier(artist)?]))
    }
}

impl Rows {
    /// Rows of the type of the smallest identifier that the query has.
    fn from_identifiers(rows: Vec<IdentifierRow>) -> Result<Self, QueryError> {
        let Some(first) = rows.first() else { return Ok(Rows::Empty) };
        // Every row has the same columns.
        let kind = first.0.iter()
            .position(|identifier| !matches!(identifier, Identifier::Absent))
            .ok_or(QueryError::NoIdentifier)?;
        let values = rows.into_iter()
            .enumerate()
            .map(|(index, IdentifierRow(mut identifiers))| {
                match std::mem::replace(&mut identifiers[kind], Identifier::Absent) {
                    Identifier::Value(value) => Ok(value),
                    _ => Err(QueryError::NullIdentifier { column: Self::IDENTIFIERS[kind], row: index + 1 }),
                }
            })
            .collect::<Result<Vec<String>, _>>()?;
        Ok(match kind {
            0 => Rows::Tracks(values.into_iter().map(Into::into).collect()),
            1 => Rows::Albums(values.into_iter().map(Into::into).collect()),
            _ => Rows::Artists(values.into_iter().map(Into::into).collect()),
        })
    }
}

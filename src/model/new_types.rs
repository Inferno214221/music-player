use std::{error::Error, path::{Path, PathBuf}, sync::Arc, time};

use derive_more::{Deref, Display, Error, From, Into};
use diesel::{backend::Backend, deserialize::{self, FromSql, FromSqlRow}, expression::AsExpression, serialize::{self, IsNull, Output, ToSql}, sql_types::{BigInt, Integer, Nullable, Text}, sqlite::Sqlite};

pub(super) fn into_boxed_error(err: impl Error + Send + Sync + 'static) -> Box<dyn Error + Send + Sync> {
    Box::new(err) as Box<dyn Error + Send + Sync>
}

/// A path that doesn't identify a row, such as artwork. Cheap to clone.
#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, FromSqlRow, AsExpression)]
#[diesel(sql_type = Text)]
pub struct ArcPath(#[deref(forward)] Arc<Path>);

impl From<PathBuf> for ArcPath {
    fn from(value: PathBuf) -> Self {
        ArcPath(value.into())
    }
}

impl From<&Path> for ArcPath {
    fn from(value: &Path) -> Self {
        ArcPath(value.into())
    }
}

impl FromSql<Text, Sqlite> for ArcPath {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ptr = <*const str as FromSql<_, _>>::from_sql(bytes)?;
        // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
        let slice = unsafe { ptr.as_ref_unchecked() };
        Ok(Path::new(slice).into())
    }
}

#[derive(Debug, Display, Error)]
#[display("path is not UTF-8")]
pub struct PathToStrError;

impl ToSql<Text, Sqlite> for ArcPath {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        let slice = self.0.to_str().ok_or_else(|| into_boxed_error(PathToStrError))?;
        <str as ToSql<Text, _>>::to_sql(slice, out)
    }
}

#[derive(Debug, Clone, Copy, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, From, Into, FromSqlRow, AsExpression)]
#[diesel(sql_type = BigInt)]
pub struct Duration(time::Duration);

impl FromSql<BigInt, Sqlite> for Duration {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ms = <i64 as FromSql<_, _>>::from_sql(bytes)?
            .try_into()
            .map_err(into_boxed_error)?;
        Ok(Duration(time::Duration::from_millis(ms)))
    }
}

impl ToSql<BigInt, Sqlite> for Duration {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        let ms: i64 = self.as_millis().try_into().map_err(into_boxed_error)?;
        out.set_value(ms);
        Ok(IsNull::No)
    }
}

#[derive(Debug, Clone, Copy, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, From, Into, FromSqlRow, AsExpression)]
#[diesel(sql_type = Nullable<Integer>)]
pub struct OptionU16(Option<u16>);

impl FromSql<Nullable<Integer>, Sqlite> for OptionU16 {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        Self::from_nullable_sql(Some(bytes))
    }

    // Without this, the default implementation rejects nulls before they reach from_sql.
    fn from_nullable_sql(
        bytes: Option<<Sqlite as Backend>::RawValue<'_>>,
    ) -> deserialize::Result<Self> {
        bytes.map(<i32 as FromSql<Integer, Sqlite>>::from_sql)
            .transpose()?
            .map(u16::try_from)
            .transpose()
            .map(OptionU16)
            .map_err(into_boxed_error)
    }
}

impl ToSql<Nullable<Integer>, Sqlite> for OptionU16 {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        match self.0 {
            Some(num) => {
                out.set_value(i32::from(num));
                Ok(IsNull::No)
            },
            None => Ok(IsNull::Yes),
        }
    }
}

#[cfg(test)]
mod tests {
    use diesel::{Connection, IntoSql, RunQueryDsl, SqliteConnection, sql_types::{Integer, Nullable}};

    use super::OptionU16;

    #[test]
    fn option_u16_round_trips() {
        let mut conn = SqliteConnection::establish(":memory:").unwrap();
        for value in [None, Some(0), Some(u16::MAX)].map(OptionU16) {
            let result = diesel::select(value.into_sql::<Nullable<Integer>>())
                .get_result::<OptionU16>(&mut conn);
            assert_eq!(result, Ok(value));
        }
    }
}

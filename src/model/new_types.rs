use std::{path, time};

use derive_more::{Deref, Display, Error, From, Into};
use diesel::{backend::Backend, deserialize::{self, FromSql, FromSqlRow}, expression::AsExpression, serialize::{self, IsNull, Output, ToSql}, sql_types::{BigInt, Integer, Nullable, Text}, sqlite::Sqlite};

use crate::util;

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, From, Into, FromSqlRow, AsExpression)]
#[diesel(sql_type = Text)]
pub struct ArcStr(arcstr::ArcStr);

impl FromSql<Text, Sqlite> for ArcStr {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ptr = <*const str as FromSql<_, _>>::from_sql(bytes)?;
        // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
        let slice = unsafe { ptr.as_ref_unchecked() };
        Ok(ArcStr(slice.into()))
    }
}

impl ToSql<Text, Sqlite> for ArcStr {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        <str as ToSql<Text, _>>::to_sql(self, out)
    }
}

impl From<String> for ArcStr {
    fn from(value: String) -> Self {
        ArcStr(value.into())
    }
}

impl From<&String> for ArcStr {
    fn from(value: &String) -> Self {
        ArcStr(value.into())
    }
}

impl From<&str> for ArcStr {
    fn from(value: &str) -> Self {
        ArcStr(value.into())
    }
}

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, From, Into, FromSqlRow, AsExpression)]
#[diesel(sql_type = Text)]
pub struct PathBuf(path::PathBuf);

impl FromSql<Text, Sqlite> for PathBuf {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ptr = <*const str as FromSql<_, _>>::from_sql(bytes)?;
        // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
        let slice = unsafe { ptr.as_ref_unchecked() };
        Ok(PathBuf(slice.into()))
    }
}

#[derive(Debug, Display, Error)]
pub struct PathToStrError;

impl ToSql<Text, Sqlite> for PathBuf {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        let slice = self.0.to_str().ok_or_else(|| util::into_boxed_error(PathToStrError))?;
        <str as ToSql<Text, _>>::to_sql(slice, out)
    }
}

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, From, Into, FromSqlRow, AsExpression)]
#[diesel(sql_type = BigInt)]
pub struct Duration(time::Duration);

impl FromSql<BigInt, Sqlite> for Duration {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ms = <i64 as FromSql<_, _>>::from_sql(bytes)?
            .try_into()
            .map_err(util::into_boxed_error)?;
        Ok(Duration(time::Duration::from_millis(ms)))
    }
}

impl ToSql<BigInt, Sqlite> for Duration {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        let ms: i64 = dbg!(self.as_millis()).try_into().map_err(util::into_boxed_error)?;
        out.set_value(ms);
        Ok(IsNull::No)
    }
}

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, PartialOrd, Ord, From, Into, FromSqlRow, AsExpression)]
#[diesel(sql_type = Nullable<Integer>)]
pub struct OptionU16(Option<u16>);

impl FromSql<Nullable<Integer>, Sqlite> for OptionU16 {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        match <Option<i32> as FromSql<_, _>>::from_sql(bytes)? {
            Some(num) => Ok(OptionU16(Some(
                u16::try_from(num)
                    .map_err(util::into_boxed_error)?
            ))),
            None => Ok(OptionU16(None)),
        }
    }
}

impl ToSql<Nullable<Integer>, Sqlite> for OptionU16 {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        let num: Option<i32> = self.0.map(i32::from);
        out.set_value(num);
        Ok(IsNull::No)
    }
}
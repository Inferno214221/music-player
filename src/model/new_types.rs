use std::{error::Error, path, time};

use derive_more::{Deref, From, Into};
use diesel::{backend::Backend, deserialize::{self, FromSql, FromSqlRow}, sql_types::{Integer, Nullable, Text}, sqlite::Sqlite};

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, From, Into, FromSqlRow)]
pub struct ArcStr(arcstr::ArcStr);

impl FromSql<Text, Sqlite> for ArcStr {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ptr = <*const str as FromSql<_, _>>::from_sql(bytes)?;
        // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
        let slice = unsafe { ptr.as_ref_unchecked() };
        Ok(ArcStr(slice.into()))
    }
}

// #[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, From, Into, FromSqlRow)]
// pub struct OptionArcStr(Option<ArcStr>);

// impl FromSql<Nullable<Text>, Sqlite> for OptionArcStr {
//     fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
//         let Some(ptr) = <Option<*const str> as FromSql<_, _>>::from_sql(bytes)? else {
//             return Ok(OptionArcStr(None));
//         };
//         // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
//         let slice = unsafe { ptr.as_ref().unwrap() };
//         Ok(OptionArcStr(Some(slice.into())))
//     }
// }

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, From, Into, FromSqlRow)]
pub struct PathBuf(path::PathBuf);

impl FromSql<Text, Sqlite> for PathBuf {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ptr = <*const str as FromSql<_, _>>::from_sql(bytes)?;
        // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
        let slice = unsafe { ptr.as_ref_unchecked() };
        Ok(PathBuf(slice.into()))
    }
}

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, From, Into, FromSqlRow)]
pub struct Duration(time::Duration);

impl FromSql<Integer, Sqlite> for Duration {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let ms = <i32 as FromSql<_, _>>::from_sql(bytes)?
            .try_into()
            .map_err(|e| Box::new(e) as Box<dyn Error + Send + Sync>)?;
        Ok(Duration(time::Duration::from_millis(ms)))
    }
}

#[derive(Debug, Clone, Deref, Hash, PartialEq, Eq, From, Into, FromSqlRow)]
pub struct OptionU16Wrapper(Option<u16>);

impl FromSql<Nullable<Integer>, Sqlite> for OptionU16Wrapper {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        match <Option<i32> as FromSql<_, _>>::from_sql(bytes)? {
            Some(num) => match u16::try_from(num) {
                Ok(num) => Ok(OptionU16Wrapper(Some(num))),
                Err(e) => Err(Box::new(e) as Box<dyn Error + Send + Sync>),
            },
            None => Ok(OptionU16Wrapper(None)),
        }
    }
}
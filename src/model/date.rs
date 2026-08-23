use std::{error::Error, num::NonZero, str::FromStr};

use ct_regex::{AnonRegex, regex};
use derive_more::{Display, Error};
use diesel::{backend::Backend, deserialize::{self, FromSql}, sql_types::{self, Text}, sqlite::Sqlite};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonthAndDay {
    month: NonZero<u8>,
    day: NonZero<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    year: u16,
    rest: Option<MonthAndDay>,
}

impl Date {
    pub fn from_date(value: &str) -> Option<Date> {
        let caps = regex!(r"(?<year>\d{4})-(?<month>\d{1,2})-(?<day>\d{1,2})")
            .do_capture(value)?;

        Some(Date {
            year: caps.year().parse().ok()?,
            rest: Some(MonthAndDay {
                month: caps.month().parse().ok()?,
                day: caps.day().parse().ok()?,
            }),
        })
    }

    pub fn from_year(value: &str) -> Option<Date> {
        Some(Date {
            year: value.parse().ok()?,
            rest: None,
        })
    }
}

#[derive(Debug, Display, Error, Clone)]
pub struct DateParseError;

impl FromStr for Date {
    type Err = DateParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Date::from_date(s)
            .or_else(|| Date::from_year(s))
            .ok_or(DateParseError)
    }
}

impl FromSql<sql_types::Date, Sqlite> for Date {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        // SAFETY: The pointer is non-null and valid for the lifetime of bytes.
        let slice = unsafe {
            <*const str as FromSql<Text, Sqlite>>::from_sql(bytes)?
                .as_ref_unchecked()
        };
        slice.parse()
            .map_err(|e| Box::new(e) as Box<dyn Error + Send + Sync>)
    }
}
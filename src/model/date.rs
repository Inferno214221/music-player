use std::{fmt::{self, Display, Formatter}, num::NonZero, str::FromStr};

use ct_regex::{AnonRegex, regex};
use derive_more::{Display, Error};
use diesel::{backend::Backend, deserialize::{self, FromSql, FromSqlRow}, expression::AsExpression, serialize::{self, IsNull, Output, ToSql}, sql_types::Text, sqlite::Sqlite};

use super::ArcStr;
use crate::util;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
struct MonthAndDay {
    month: NonZero<u8>,
    day: Option<NonZero<u8>>,
}

impl MonthAndDay {
    fn new(month: &str, day: Option<&str>) -> Option<Self> {
        let in_range = |value: &str, max| value.parse()
            .ok()
            .filter(|num: &NonZero<u8>| num.get() <= max);

        Some(MonthAndDay {
            month: in_range(month, 12)?,
            day: match day {
                Some(day) => Some(in_range(day, 31)?),
                None => None,
            },
        })
    }
}

/// A date with at least a year: `YYYY`, `YYYY-MM` or `YYYY-MM-DD`. Less precise dates come first.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord, FromSqlRow, AsExpression)]
#[diesel(sql_type = Text)]
pub struct Date {
    year: u16,
    rest: Option<MonthAndDay>,
}

impl Date {
    pub fn year(&self) -> u16 {
        self.year
    }

    fn from_day(value: &str) -> Option<Date> {
        let caps = regex!(r"(?<year>\d{4})-(?<month>\d{2})-(?<day>\d{2})").do_capture(value)?;

        Some(Date {
            year: caps.year().parse().ok()?,
            rest: Some(MonthAndDay::new(caps.month(), Some(caps.day()))?),
        })
    }

    fn from_month(value: &str) -> Option<Date> {
        let caps = regex!(r"(?<year>\d{4})-(?<month>\d{2})").do_capture(value)?;

        Some(Date {
            year: caps.year().parse().ok()?,
            rest: Some(MonthAndDay::new(caps.month(), None)?),
        })
    }

    fn from_year(value: &str) -> Option<Date> {
        let caps = regex!(r"(?<year>\d{4})").do_capture(value)?;

        Some(Date {
            year: caps.year().parse().ok()?,
            rest: None,
        })
    }
}

impl Display for Date {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}", self.year)?;
        if let Some(MonthAndDay { month, day }) = self.rest {
            write!(f, "-{month:02}")?;
            if let Some(day) = day {
                write!(f, "-{day:02}")?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Display, Error, Clone)]
#[display("not a date of the form YYYY, YYYY-MM or YYYY-MM-DD")]
pub struct DateParseError;

impl FromStr for Date {
    type Err = DateParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Date::from_day(s)
            .or_else(|| Date::from_month(s))
            .or_else(|| Date::from_year(s))
            .ok_or(DateParseError)
    }
}

impl FromSql<Text, Sqlite> for Date {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        ArcStr::from_sql(bytes)?
            .parse()
            .map_err(util::into_boxed_error)
    }
}

impl ToSql<Text, Sqlite> for Date {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        out.set_value(self.to_string());
        Ok(IsNull::No)
    }
}

#[cfg(test)]
mod tests {
    use super::Date;

    #[test]
    fn round_trips() {
        for text in ["1967", "1967-08", "1967-08-04"] {
            assert_eq!(text.parse::<Date>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn rejects_other_forms() {
        for text in [
            "", "67", "19670", "1967-", "1967-8", "1967-8-4", "1967-13", "1967-00", "1967-08-32",
            "1967-08-00", "1967-08-04T00", "x1967", "1967 ",
        ] {
            assert!(text.parse::<Date>().is_err(), "accepted: {text}");
        }
    }

    #[test]
    fn orders_like_its_text() {
        let texts = ["1966-12-31", "1967", "1967-08", "1967-08-04", "1967-09", "1968"];
        assert!(texts.is_sorted());
        assert!(texts.map(|text| text.parse::<Date>().unwrap()).is_sorted());
    }
}

use std::num::NonZero;

use ct_regex::{AnonRegex, regex};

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

#[allow(clippy::ptr_arg)]
pub fn vec_as_one<T>(vec: &Vec<T>) -> Option<&T> {
    slice_as_one(vec)
}

pub fn slice_as_one<T>(slice: &[T]) -> Option<&T> {
    match slice {
        [t] => Some(t),
        _ => None,
    }
}
// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Proleptic Julian (Old Style) → Gregorian conversion at the EDTF input
//! boundary.
//!
//! EDTF is proleptic-Gregorian by spec and stays that way — but pre-1918
//! Russian/Imperial sources, Orthodox liturgical dates, and most primary
//! material before a country's adoption date are written Julian (Old
//! Style). This crate converts proleptic Julian calendar dates to proleptic
//! Gregorian and hands the result to [`edtf_core`]'s model, so the
//! conversion is done once, deterministically, instead of hand-rolled per
//! ingest layer. Deterministic integer arithmetic (Julian Day Number
//! route), `#![no_std]`, no dependency but `edtf-core` unless you turn on the
//! optional `serde` feature.
//!
//! The traps this crate exists to get right, each pinned by tests:
//!
//! - The Julian–Gregorian offset is not constant: 10 days at the 1582 reform,
//!   11 from Gregorian 1700-03-01, 12 from 1800, 13 from 1900 — 1 March 1917
//!   O.S. is 14 March 1917 N.S.
//! - The Julian leap rule is every-4-years with no century exception: Julian
//!   1900-02-29 exists and converts (to Gregorian 1900-03-13), while Gregorian
//!   1900-02-29 stays invalid.
//! - Proleptic in both directions: defined before 1582 too. The offset shrinks
//!   going back, the calendars coincide across the 3rd century, and the Julian
//!   calendar is *ahead* before that (Julian 0001-01-01 is Gregorian
//!   0000-12-30).
//! - Year boundaries shift: Julian late-December dates land in the next
//!   Gregorian year — 25 December 1917 O.S. is 7 January 1918 N.S., the classic
//!   Orthodox-Christmas off-by-one-year error.
//! - Astronomical year numbering throughout (year 0 exists), consistent with
//!   `edtf-core`.
//! - **Precision honesty**: a Julian year or month does not convert to a single
//!   Gregorian year or month (Julian 1917 spans Gregorian
//!   1917-01-14..1918-01-13). [`convert`] returns sub-day-precision inputs as
//!   an EDTF interval from the first to the last Gregorian day — never a
//!   silently "converted" year.
//! - **Every value is EDTF**: [`convert`] builds its result through
//!   `edtf-core`'s constructors and refuses one EDTF cannot spell (a
//!   Gregorian day outside the years −9999 to 9999) with
//!   [`CalendarError::OutOfRange`]. [`parse_julian`] reads the text forms
//!   `Y`, `Y-MM` and `Y-MM-DD`.
//! - **Every [`JulianDate`] is a real day**: [`JulianDate::new`] is the one way
//!   to build one, and refuses a day the Julian calendar does not have (decision
//!   D31). Under the optional `serde` feature it is read and written as its
//!   text, `1700-02-29`, and a text that names no day is refused.
//!
//! ```
//! use edtf_calendars::{JulianDate, convert, julian_to_gregorian, parse_julian};
//!
//! // The October Revolution: 25 October 1917 O.S. = 7 November 1917 N.S.
//! let julian = JulianDate::new(1917, 10, 25).unwrap();
//! let gregorian = julian_to_gregorian(julian).unwrap();
//! assert_eq!(gregorian.to_string(), "1917-11-07");
//!
//! // A Julian *year* is honestly a Gregorian range:
//! let (year, month, day) = parse_julian("1917").unwrap();
//! let value = convert(year, month, day).unwrap();
//! assert_eq!(value.to_string(), "1917-01-14/1918-01-13");
//! ```
//!
//! **Non-goals** (recorded in issue #21): other calendars (Islamic, Hebrew,
//! French Republican) until a real source demands them; England's 25-March
//! year start and dual-dating ("11 February 1731/32") — a known ingest
//! hazard the caller must resolve to an astronomical year *before* calling
//! this crate; and guessing which calendar a source used, which is the
//! application's vocabulary-backed qualifier, not arithmetic.
//!
//! What a function returns for an input an earlier release accepted is
//! public API: changing one is a major version ([Stability]).
//!
//! [Stability]: https://github.com/monumental-archive/edtf#stability
#![no_std]

#[cfg(feature = "serde")]
extern crate alloc;

#[cfg(feature = "serde")]
use alloc::borrow::Cow;
use core::{error::Error, fmt};

use edtf_core::{BoundDate, Date, DateField, Edtf, Interval, IntervalEndpoint, Year};
#[cfg(feature = "serde")]
use serde::de::Error as _;

/// Error returned for malformed text, invalid calendar dates or
/// unrepresentable results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CalendarError {
    /// The text is not a Julian date in one of the three forms
    /// [`parse_julian`] reads: `Y`, `Y-MM` or `Y-MM-DD`.
    Malformed,
    /// The input is not a real calendar day (month outside 1–12, day
    /// beyond the month's length under the calendar's own leap rule, or a
    /// day given without a month), or a text read as a [`JulianDate`] under
    /// the `serde` feature gives no month or no day.
    InvalidDate,
    /// The result has no EDTF spelling, or does not fit the numeric range
    /// this library computes with: [`convert`] refuses a Gregorian day
    /// outside the years −9999 to 9999, because a year past them needs
    /// EDTF's `Y` form, which carries no month or day (ISO 8601-2
    /// §4.7.2); [`parse_julian`] refuses a year too large for `i64`; and
    /// the day arithmetic refuses a converted year past `i64`.
    OutOfRange,
}

impl fmt::Display for CalendarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "expected a Julian date as Y, Y-MM or Y-MM-DD",
            Self::InvalidDate => "not a valid calendar date",
            Self::OutOfRange => "converted year out of range",
        })
    }
}

impl Error for CalendarError {}

/// A proleptic Julian (Old Style) calendar day.
///
/// Every `JulianDate` is a real day of that calendar. Year is astronomical
/// numbering: 0 exists (and is a Julian leap year), -1 precedes it.
/// Ordering is calendrical.
///
/// Under the `serde` feature it serialises as the text it prints
/// (`1700-02-29`, `-0044-03-15`) and deserialises by reading that text as
/// [`parse_julian`] does. A text without a month or a day, or one that
/// [`JulianDate::new`] refuses, is an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct JulianDate {
    /// Astronomical year number.
    year: i64,
    /// Calendar month 1–12.
    month: u8,
    /// Calendar day of month 1–31.
    day: u8,
}

impl JulianDate {
    /// The proleptic Julian day `year`-`month`-`day`.
    ///
    /// Julian February 29 exists in *every* fourth year, 1900 among them.
    ///
    /// ```
    /// use edtf_calendars::{CalendarError, JulianDate};
    ///
    /// let leap_day = JulianDate::new(1900, 2, 29).unwrap();
    /// assert_eq!(leap_day.to_string(), "1900-02-29");
    /// assert_eq!(JulianDate::new(1901, 2, 29), Err(CalendarError::InvalidDate));
    /// assert_eq!(JulianDate::new(1700, 13, 1), Err(CalendarError::InvalidDate));
    /// ```
    ///
    /// # Errors
    ///
    /// [`CalendarError::InvalidDate`] when the month is outside 1–12 or the
    /// day outside the month's length under the Julian leap rule.
    pub fn new(year: i64, month: u8, day: u8) -> Result<Self, CalendarError> {
        if last_day(month, is_julian_leap(year)).is_some_and(|last| (1..=last).contains(&day)) {
            Ok(Self { year, month, day })
        } else {
            Err(CalendarError::InvalidDate)
        }
    }

    /// Astronomical year number.
    #[must_use = "this only reads the year, and has no other effect"]
    pub const fn year(self) -> i64 {
        self.year
    }

    /// Calendar month 1–12.
    #[must_use = "this only reads the month, and has no other effect"]
    pub const fn month(self) -> u8 {
        self.month
    }

    /// Calendar day of month 1–31.
    #[must_use = "this only reads the day, and has no other effect"]
    pub const fn day(self) -> u8 {
        self.day
    }
}

impl fmt::Display for JulianDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.year < 0 {
            write!(
                f,
                "-{:04}-{:02}-{:02}",
                self.year.unsigned_abs(),
                self.month,
                self.day
            )
        } else {
            write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
        }
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for JulianDate {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for JulianDate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = <Cow<'de, str>>::deserialize(deserializer)?;
        match parse_julian(&text) {
            Ok((year, Some(month), Some(day))) => Self::new(year, month, day),
            Ok(_) => Err(CalendarError::InvalidDate),
            Err(refusal) => Err(refusal),
        }
        .map_err(D::Error::custom)
    }
}

/// Proleptic Julian leap rule: every fourth year, no century exception,
/// astronomical numbering (year 0 is a leap year, so are -4, -8, …).
#[must_use = "this only applies the leap rule to a number, and has no other effect"]
pub const fn is_julian_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0
}

/// Days in `month` under the given leap rule's answer for its year; `None`
/// for a month outside 1–12.
const fn last_day(month: u8, leap: bool) -> Option<u8> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 if leap => Some(29),
        2 => Some(28),
        _ => None,
    }
}

// Julian Day Number arithmetic: the civil-from-days algorithm (Fliegel–Van
// Flandern / Richards) with floor division, valid for all proleptic dates
// in both calendars. Years and months are counted from March, which puts
// the leap day last in its year. It computes in i128, where no i64 year
// comes near the limits.

/// The Julian Day Number of 1 March of year 0 in the Julian calendar.
const JULIAN_MARCH_FIRST: i128 = 1_721_118;

/// The Julian Day Number of 1 March of year 0 in the Gregorian calendar.
const GREGORIAN_MARCH_FIRST: i128 = 1_721_120;

/// Julian Day Number of a proleptic Julian date; `None` past `i128`.
fn julian_to_jdn(date: JulianDate) -> Option<i128> {
    let months = i128::from(date.year)
        .checked_mul(12)?
        .checked_add(i128::from(date.month))?
        .checked_sub(3)?;
    let days_before_year = months.div_euclid(12).checked_mul(1461)?.div_euclid(4);
    let days_before_month = months
        .rem_euclid(12)
        .checked_mul(153)?
        .checked_add(2)?
        .div_euclid(5);
    JULIAN_MARCH_FIRST
        .checked_add(days_before_year)?
        .checked_add(days_before_month)?
        .checked_add(i128::from(date.day))?
        .checked_sub(1)
}

/// The (year, month, day) `days` after 1 March of year 0, in a calendar
/// whose every fourth year is leap: the shared tail of both JDN inversions.
fn from_march_first(days: i128) -> Option<(i128, u8, u8)> {
    let march_year = days.checked_mul(4)?.checked_add(3)?.div_euclid(1461);
    let days_before_year = march_year.checked_mul(1461)?.div_euclid(4);
    let day_of_year = days.checked_sub(days_before_year)?;
    let march_month = day_of_year.checked_mul(5)?.checked_add(2)?.div_euclid(153);
    let days_before_month = march_month.checked_mul(153)?.checked_add(2)?.div_euclid(5);
    let day = day_of_year.checked_sub(days_before_month)?.checked_add(1)?;
    let months = march_year
        .checked_mul(12)?
        .checked_add(march_month)?
        .checked_add(2)?;
    let month = months.rem_euclid(12).checked_add(1)?;
    Some((
        months.div_euclid(12),
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
    ))
}

/// The proleptic Gregorian day a Julian Day Number denotes; `None` when its
/// year does not fit `i64`.
fn jdn_to_gregorian(jdn: i128) -> Option<BoundDate> {
    let days = jdn.checked_sub(GREGORIAN_MARCH_FIRST)?;
    let century = days.checked_mul(4)?.checked_add(3)?.div_euclid(146_097);
    let days_before_century = century.checked_mul(146_097)?.div_euclid(4);
    let (year_of_century, month, day) = from_march_first(days.checked_sub(days_before_century)?)?;
    let year = century.checked_mul(100)?.checked_add(year_of_century)?;
    BoundDate::new(i64::try_from(year).ok()?, month, day).ok()
}

/// The proleptic Julian date a Julian Day Number denotes; `None` when its
/// year does not fit `i64`.
fn jdn_to_julian(jdn: i128) -> Option<JulianDate> {
    let (year, month, day) = from_march_first(jdn.checked_sub(JULIAN_MARCH_FIRST)?)?;
    JulianDate::new(i64::try_from(year).ok()?, month, day).ok()
}

/// Convert a complete proleptic Julian date to its proleptic Gregorian day.
///
/// Every [`JulianDate`] is a real Julian calendar day, checked at
/// construction, so the day needs no check here. Julian `1900-02-29` is
/// one, and converts to Gregorian `1900-03-13`.
///
/// # Errors
///
/// [`CalendarError::OutOfRange`] when the converted year exceeds the
/// numeric range this library computes with.
pub fn julian_to_gregorian(date: JulianDate) -> Result<BoundDate, CalendarError> {
    julian_to_jdn(date)
        .and_then(jdn_to_gregorian)
        .ok_or(CalendarError::OutOfRange)
}

/// Convert a complete proleptic Gregorian date to its proleptic Julian
/// (Old Style) date — the round-trip partner of [`julian_to_gregorian`].
///
/// Every [`BoundDate`] is a real Gregorian calendar day (`edtf-core` checks
/// it at construction), so Gregorian `1900-02-29` cannot reach here.
///
/// # Errors
///
/// [`CalendarError::OutOfRange`] when the converted year exceeds the
/// numeric range this library computes with.
pub fn gregorian_to_julian(date: BoundDate) -> Result<JulianDate, CalendarError> {
    jdn_to_julian(date.julian_day_number()).ok_or(CalendarError::OutOfRange)
}

/// The value of exactly two ASCII digits.
fn two_digits(text: &str) -> Option<u8> {
    matches!(text.as_bytes(), [b'0'..=b'9', b'0'..=b'9'])
        .then(|| text.parse().ok())
        .flatten()
}

/// Read a Julian date written `Y`, `Y-MM` or `Y-MM-DD` into the parts
/// [`convert`] takes.
///
/// The year is astronomical: ASCII digits, any number of them, after an
/// optional `-` (no `+`). The month and day are two ASCII digits each.
/// Only the shape is read here; whether the parts name a real Julian day
/// is [`JulianDate::new`]'s question, which [`convert`] asks.
///
/// ```
/// use edtf_calendars::{CalendarError, parse_julian};
///
/// assert_eq!(parse_julian("-0044-03-15"), Ok((-44, Some(3), Some(15))));
/// assert_eq!(parse_julian("1917-2"), Err(CalendarError::Malformed));
/// ```
///
/// # Errors
///
/// [`CalendarError::Malformed`] for any other text;
/// [`CalendarError::OutOfRange`] for a year of the right shape too large
/// for `i64`.
pub fn parse_julian(input: &str) -> Result<(i64, Option<u8>, Option<u8>), CalendarError> {
    let (negative, rest) = input
        .strip_prefix('-')
        .map_or((false, input), |rest| (true, rest));
    let mut parts = rest.split('-');
    let year_digits = parts.next().unwrap_or_default();
    if year_digits.is_empty() || !year_digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CalendarError::Malformed);
    }
    let field = |part: Option<&str>| {
        part.map(|text| two_digits(text).ok_or(CalendarError::Malformed))
            .transpose()
    };
    let month = field(parts.next())?;
    let day = field(parts.next())?;
    if parts.next().is_some() {
        return Err(CalendarError::Malformed);
    }
    // The shape is right, so a year that will not fit is a range error.
    let year = year_digits
        .parse::<u64>()
        .ok()
        .and_then(|magnitude| {
            if negative {
                0_i64.checked_sub_unsigned(magnitude)
            } else {
                i64::try_from(magnitude).ok()
            }
        })
        .ok_or(CalendarError::OutOfRange)?;
    Ok((year, month, day))
}

/// The EDTF date naming the Gregorian day `day`, or `None` when EDTF has no
/// spelling for it.
///
/// Built through `edtf-core`'s constructors. A year past ±9999 takes the
/// `Y` form, and [`Date::new`] refuses it a month. That refusal (or the
/// year range, D30) is the only one a real Gregorian day can meet.
fn edtf_date(day: BoundDate) -> Option<Date> {
    Date::new(
        Year::from_value(day.year()).ok()?,
        Some(DateField::from_value(day.month()).ok()?),
        Some(DateField::from_value(day.day()).ok()?),
    )
    .ok()
}

/// Convert a complete Julian date to the EDTF date of its Gregorian day.
///
/// # Errors
///
/// As [`convert`].
fn convert_day(year: i64, month: u8, day: u8) -> Result<Date, CalendarError> {
    let gregorian = julian_to_gregorian(JulianDate::new(year, month, day)?)?;
    edtf_date(gregorian).ok_or(CalendarError::OutOfRange)
}

/// Convert a possibly partial Julian date to the EDTF value it is.
///
/// - year + month + day → an [`Edtf::Date`], the exact Gregorian day;
/// - year + month → an [`Edtf::Interval`] over the Julian month;
/// - year only → an [`Edtf::Interval`] over the Julian year;
/// - a day without a month is [`CalendarError::InvalidDate`].
///
/// The interval is the whole point: Julian 1917 covers Gregorian
/// `1917-01-14/1918-01-13`, and Julian February 1900 covers Gregorian
/// `1900-02-13/1900-03-13` (the offset changes *inside* the month). This
/// function never pretends a Julian year or month is a Gregorian one.
///
/// The value is built through `edtf-core`'s constructors, so it is valid
/// EDTF by construction. [`julian_to_gregorian`] is the day arithmetic
/// alone, for any `i64` year.
///
/// ```
/// use edtf_calendars::{CalendarError, convert};
///
/// assert_eq!(convert(1917, Some(10), Some(25)).unwrap().to_string(), "1917-11-07");
/// // Julian 31 December 9999 is Gregorian 13 March 10000: no EDTF spelling.
/// assert_eq!(convert(9999, Some(12), Some(31)), Err(CalendarError::OutOfRange));
/// ```
///
/// # Errors
///
/// [`CalendarError::InvalidDate`] when the parts are not a real Julian
/// calendar day, month or year; [`CalendarError::OutOfRange`] when a
/// Gregorian day of the result falls outside the years −9999 to 9999,
/// which EDTF cannot spell with a month and day.
pub fn convert(year: i64, month: Option<u8>, day: Option<u8>) -> Result<Edtf, CalendarError> {
    let (first, last) = match (month, day) {
        (Some(of_month), Some(of_day)) => {
            return convert_day(year, of_month, of_day).map(Edtf::Date);
        }
        (Some(of_month), None) => {
            let last =
                last_day(of_month, is_julian_leap(year)).ok_or(CalendarError::InvalidDate)?;
            (
                convert_day(year, of_month, 1)?,
                convert_day(year, of_month, last)?,
            )
        }
        (None, None) => (convert_day(year, 1, 1)?, convert_day(year, 12, 31)?),
        (None, Some(_)) => return Err(CalendarError::InvalidDate),
    };
    Interval::new(IntervalEndpoint::Date(first), IntervalEndpoint::Date(last))
        .map(Edtf::Interval)
        .or(Err(CalendarError::OutOfRange))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A month no calendar has gets no length, rather than some
    // plausible-looking day count: one test for each side of 1–12.

    #[test]
    fn last_day_below_range_is_none() {
        assert_eq!(last_day(0, false), None);
    }

    #[test]
    fn last_day_above_range_is_none() {
        assert_eq!(last_day(13, true), None);
    }

    /// The month-length table itself, direct: February is the only month the
    /// `leap` flag moves, and the flag is the *caller's* leap rule — this
    /// function takes the caller's leap rule and must not have an opinion
    /// of its own.
    #[test]
    fn last_day_table() {
        for month in [1, 3, 5, 7, 8, 10, 12] {
            assert_eq!(last_day(month, false), Some(31));
            assert_eq!(last_day(month, true), Some(31));
        }
        for month in [4, 6, 9, 11] {
            assert_eq!(last_day(month, false), Some(30));
            assert_eq!(last_day(month, true), Some(30));
        }
        assert_eq!(last_day(2, false), Some(28));
        assert_eq!(last_day(2, true), Some(29));
    }
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The calendar of ISO 8601-1:2019: what the grammar's conditions ask of the
//! value of a text.
//!
//! Each function takes a text a rule of the grammar has read, so its form is
//! known, and reads only its digits.

use alloc::{borrow::ToOwned as _, format, string::String};

/// A day: its year, month and day of month, which order as days do.
type Day = (i64, i64, i64);

/// A year as written: whether it is negative, and its digits, with an `X`
/// for each that the text leaves open.
struct Year {
    /// Whether a minus sign stands before the digits.
    negative: bool,
    /// The digits of its value, those of `E` and its exponent among them.
    digits: String,
    /// How many of them are significant, where the text says.
    significant: Option<usize>,
}

/// The year `text` writes: `[YYYY]`, or `["Y"][negi]["E"][i]` (4.7.3), and
/// `["S"][i]` after either (4.7.4).
fn year(text: &str) -> Year {
    let signed = text.trim_start_matches('Y');
    let unsigned = signed.trim_start_matches('-');
    let (value, count) = unsigned.split_once('S').unwrap_or((unsigned, ""));
    let (significand, exponent) = value.split_once('E').unwrap_or((value, ""));
    let zeros = "0".repeat(exponent.parse().unwrap_or_default());
    Year {
        negative: signed != unsigned,
        digits: format!("{significand}{zeros}"),
        significant: count.parse().ok(),
    }
}

/// Whether the year has more than four digits (D1).
pub(crate) fn is_beyond_four_digits(text: &str) -> bool {
    year(text).digits.len() > 4
}

/// Whether the year has at most 18 digits (D30).
pub(crate) fn is_in_range(text: &str) -> bool {
    year(text).digits.len() <= 18
}

/// Whether no more digits are significant than the year has (D7).
pub(crate) fn has_its_significant_digits(text: &str) -> bool {
    let written = year(text);
    written
        .significant
        .is_some_and(|count| count <= written.digits.len())
}

/// The years the text admits, as magnitudes in order from either end: each
/// `X` is any digit, and so is each digit that is not significant, counted
/// from the left (4.4.3, D19). An `X` after a sign never makes `-0000`, which
/// is no year (D2).
fn magnitudes(written: &Year) -> Option<impl DoubleEndedIterator<Item = i64> + Clone> {
    let kept = written.significant.unwrap_or(written.digits.len());
    let pattern: String = (0..)
        .zip(written.digits.chars())
        .map(|(place, digit)| if place < kept { digit } else { 'X' })
        .collect();
    let first = pattern.replace('X', "0").parse().ok()?;
    let last = pattern.replace('X', "9").parse().ok()?;
    let no_zero = written.negative && written.digits.contains('X');
    Some((first..=last).filter(move |value| fits(&pattern, *value) && !(no_zero && *value == 0)))
}

/// Whether the digits of `value` are those of `pattern`, whose `X` is any.
fn fits(pattern: &str, value: i64) -> bool {
    let digits = format!("{value:0width$}", width = pattern.len());
    pattern
        .chars()
        .zip(digits.chars())
        .all(|(wanted, digit)| wanted == 'X' || wanted == digit)
}

/// Whether the year has 366 days (ISO 8601-1 3.1.1.21 and 3.1.1.22).
const fn is_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

/// The days of a month (ISO 8601-1 4.2.1, Table 1).
const fn length(month: i64, leap: bool) -> i64 {
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The first and last month of a sub-year grouping, and whether the last is
/// in the next year (D12). `None` is a calendar month.
const fn grouping(code: i64) -> Option<(i64, i64, bool)> {
    Some(match code {
        21 | 25 | 31 => (3, 5, false),
        22 | 26 | 32 => (6, 8, false),
        23 | 27 | 29 => (9, 11, false),
        24 | 28 | 30 => (12, 2, true),
        33 => (1, 3, false),
        34 => (4, 6, false),
        35 => (7, 9, false),
        36 => (10, 12, false),
        37 => (1, 4, false),
        38 => (5, 8, false),
        39 => (9, 12, false),
        40 => (1, 6, false),
        41 => (7, 12, false),
        _ => return None,
    })
}

/// A date's components as written, without its qualifiers.
fn components(text: &str) -> (Year, Option<String>, Option<String>) {
    let plain = text.replace(['?', '~', '%'], "");
    if plain.starts_with('Y') {
        return (year(&plain), None, None);
    }
    // The first character is a digit, an `X` or the sign of the year.
    let (sign, unsigned) = plain.split_at(plain.len().min(1));
    let mut parts = unsigned.split('-').map(str::to_owned);
    let first = parts.next().unwrap_or_default();
    (year(&format!("{sign}{first}")), parts.next(), parts.next())
}

/// The first and last day within one year that the month and day admit.
fn within(year: i64, month: Option<&str>, day: Option<&str>) -> Option<(Day, Day)> {
    let Some(written) = month else {
        return Some(((year, 1, 1), (year, 12, 31)));
    };
    if let Some((first, last, wraps)) = written.parse().ok().and_then(grouping) {
        let end = year.saturating_add(i64::from(wraps));
        return Some(((year, first, 1), (end, last, length(last, is_leap(end)))));
    }
    let mut days = (1..=12)
        .filter(|number| fits(written, *number))
        .flat_map(|number| {
            (1..=length(number, is_leap(year))).map(move |of_month| (year, number, of_month))
        })
        .filter(|(_, _, of_month)| day.is_none_or(|pattern| fits(pattern, *of_month)));
    let first = days.next()?;
    Some((first, days.next_back().unwrap_or(first)))
}

/// The first and last day the date `text` can be; `None` where no completion
/// of its unspecified digits is a day.
fn span(text: &str) -> Option<(Day, Day)> {
    let (written, month, day) = components(text);
    let sign = if written.negative { -1 } else { 1 };
    let days = |magnitude: i64| {
        within(
            magnitude.saturating_mul(sign),
            month.as_deref(),
            day.as_deref(),
        )
    };
    let mut years = magnitudes(&written)?;
    let least = years.clone().find_map(days)?;
    let greatest = years.by_ref().rev().find_map(days)?;
    Some((least.0.min(greatest.0), least.1.max(greatest.1)))
}

/// The day `text` writes, where it writes one with no unspecified digit.
fn written_day(text: &str) -> Option<Day> {
    let (written, month, day) = components(text);
    Some((
        written.digits.parse().ok()?,
        month?.parse().ok()?,
        day?.parse().ok()?,
    ))
}

/// Whether the month has the day, in its longest year (Table 1).
pub(crate) fn is_in_month(text: &str) -> bool {
    written_day(text).is_none_or(|(_, month, day)| day <= length(month, true))
}

/// Whether the day is no 29 February of a common year (3.1.1.21). A year and
/// its negative are both leap years or neither.
pub(crate) fn is_in_year(text: &str) -> bool {
    written_day(text).is_none_or(|(year, month, day)| (month, day) != (2, 29) || is_leap(year))
}

/// Whether some completion of its unspecified digits is a day (D11).
pub(crate) fn has_a_completion(text: &str) -> bool {
    !text.contains('X') || span(text).is_some()
}

/// Whether the end can be as late as the start (D18). `text` is two dates
/// with a solidus or a double dot between them.
pub(crate) fn is_in_order(text: &str) -> bool {
    text.split_once('/')
        .or_else(|| text.split_once(".."))
        .and_then(|(start, end)| Some(span(start)?.0 <= span(end)?.1))
        .unwrap_or_default()
}

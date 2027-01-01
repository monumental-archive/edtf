// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Earliest/latest calendar-day bounds for EDTF expressions.
//!
//! Every EDTF expression denotes a region of the time axis. `bounds()`
//! reports the earliest and latest proleptic-Gregorian calendar day that
//! region touches — the primitive that range queries (`edtf_min`/`edtf_max`
//! in SQL, filtering in an application) are built from.
//!
//! Conventions (documented, spec-derived where the spec speaks):
//! - Bounds are day-granular; time-of-day refines within a day and does not
//!   change them.
//! - Qualification (`?~%`) does not move bounds: `1985~` still bounds to the
//!   calendar year 1985 (ISO 8601-2 §8.4.2 NOTE — approximation widens
//!   confidence, not the written value).
//! - Unspecified digits bound to the full set of matching completions; `XXXX`
//!   is "a four-digit year" (ISO 8601-2 §9.2.1.2 c 4), so it bounds to
//!   0000-01-01..9999-12-31, and `-XXXX` to -9999-01-01..-0001-12-31.
//! - Season/sub-year boundaries use the fixed month table in
//!   `docs/spec-notes.md` D12 (ISO leaves seasons location-dependent).
//! - Open interval ends (`..`) are infinite; unknown ends (empty) are
//!   [`Bound::Unknown`].

use core::{fmt, ops::RangeInclusive};

use crate::types::{
    Date, DateField, Edtf, Interval, IntervalEndpoint, RangeItem, Set, SetElement, ValueError,
    Year, YearKind,
};

/// The rule a [`BoundDate`] keeps: it names a real proleptic-Gregorian day.
const BOUND_DAY: &str = "not a proleptic-Gregorian calendar day";

/// A concrete proleptic-Gregorian calendar day used as a bound.
///
/// Ordering is calendrical (year, then month, then day), and it agrees with
/// [`BoundDate::julian_day_number`]: every `BoundDate` is a real day. Year is
/// astronomical numbering: 0 is a leap year, -1 precedes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct BoundDate {
    /// Astronomical year number.
    year: i64,
    /// Calendar month 1–12.
    month: u8,
    /// Calendar day of month 1–31.
    day: u8,
}

impl BoundDate {
    /// The proleptic-Gregorian day `year`-`month`-`day`.
    ///
    /// ```
    /// use edtf_core::BoundDate;
    ///
    /// assert!(BoundDate::new(2000, 2, 29).is_ok());
    /// assert!(BoundDate::new(1900, 2, 29).is_err());
    /// ```
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the month is outside 1–12 or the day outside the
    /// month's length under the Gregorian leap rule.
    pub fn new(year: i64, month: u8, day: u8) -> Result<Self, ValueError> {
        if last_day(month, is_leap(year)).is_some_and(|last| (1..=last).contains(&day)) {
            Ok(Self { year, month, day })
        } else {
            Err(ValueError::new(BOUND_DAY))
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

    /// The Julian Day Number of this proleptic-Gregorian day: the count of
    /// days since noon, 1 January 4713 BC in the proleptic Julian calendar
    /// (astronomical year -4712), so `2000-01-01` is 2451545 and `-4713-11-24`
    /// is 0. Days before that origin are negative.
    ///
    /// This is the property any consumer mapping a bound into another date
    /// system needs (a Postgres `date` is a day count from 2000-01-01), and
    /// it is how `edtf-calendars` crosses into the Julian calendar.
    ///
    /// The function is total: it computes in `i128` with floor division
    /// (Fliegel–Van Flandern / Richards), so every `i64` year is safe.
    #[must_use = "this only counts the days, and has no other effect"]
    #[expect(
        clippy::as_conversions,
        reason = "each cast widens an i64 or a u8 to i128, so none can lose a value, and `From` is not const, so a const fn cannot call it"
    )]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "each operand is widened to i128 from an i64 or a u8 in this function, and the largest term is 365 times the year, so no step can leave i128"
    )]
    pub const fn julian_day_number(self) -> i128 {
        let month = self.month as i128;
        // The published form counts years from 1 March 4801 BC, so that a
        // leap day ends its year: January and February are months 10 and 11
        // of the year before.
        let borrow = (14 - month).div_euclid(12);
        let y = self.year as i128 + 4800 - borrow;
        let m = month + 12 * borrow - 3;
        self.day as i128 + (153 * m + 2).div_euclid(5) + 365 * y + y.div_euclid(4)
            - y.div_euclid(100)
            + y.div_euclid(400)
            - 32045
    }

    /// The proleptic-Gregorian day after this one, or `None` past the last
    /// day of year `i64::MAX`.
    ///
    /// ```
    /// use edtf_core::BoundDate;
    ///
    /// let leap = BoundDate::new(2000, 2, 28).unwrap();
    /// assert_eq!(leap.next_day(), BoundDate::new(2000, 2, 29).ok());
    /// ```
    #[must_use = "this day stays as it is: the next, or that there is none, is in the answer alone"]
    pub fn next_day(self) -> Option<Self> {
        if last_day(self.month, is_leap(self.year)).is_some_and(|last| self.day < last) {
            Some(Self {
                day: self.day.checked_add(1)?,
                ..self
            })
        } else if self.month < 12 {
            Some(Self {
                year: self.year,
                month: self.month.checked_add(1)?,
                day: 1,
            })
        } else {
            Some(Self {
                year: self.year.checked_add(1)?,
                month: 1,
                day: 1,
            })
        }
    }

    /// The proleptic-Gregorian day before this one, or `None` before the
    /// first day of year `i64::MIN`. The mirror of [`BoundDate::next_day`].
    ///
    /// ```
    /// use edtf_core::BoundDate;
    ///
    /// let march = BoundDate::new(1900, 3, 1).unwrap();
    /// assert_eq!(march.previous_day(), BoundDate::new(1900, 2, 28).ok());
    /// ```
    #[must_use = "this day stays as it is: the day before, or that it has none, is in the answer"]
    pub fn previous_day(self) -> Option<Self> {
        if self.day > 1 {
            Some(Self {
                day: self.day.checked_sub(1)?,
                ..self
            })
        } else if self.month > 1 {
            let month = self.month.checked_sub(1)?;
            Some(Self {
                year: self.year,
                month,
                day: last_day(month, is_leap(self.year))?,
            })
        } else {
            Some(Self {
                year: self.year.checked_sub(1)?,
                month: 12,
                day: 31,
            })
        }
    }

    /// The first day of year `year`.
    const fn first_of_year(year: i64) -> Self {
        Self {
            year,
            month: 1,
            day: 1,
        }
    }

    /// The last day of year `year`.
    const fn last_of_year(year: i64) -> Self {
        Self {
            year,
            month: 12,
            day: 31,
        }
    }
}

impl fmt::Display for BoundDate {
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

/// One side of a [`Bounds`] result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "ISO 8601-2:2019 10.2 gives an interval end three forms, a date, open and unknown, and an open end is one infinity at the start and the other at the end"
)]
pub enum Bound {
    /// Unbounded in the past (open interval start, `..date` endpoints).
    NegativeInfinity,
    /// A concrete calendar day.
    Date(BoundDate),
    /// Unbounded in the future (open interval end, `date..` endpoints).
    PositiveInfinity,
    /// Not determinable: an unknown interval end (an empty endpoint), of an
    /// interval or of a set that holds one, and nothing else. Every date has
    /// computable bounds (decision D30).
    Unknown,
}

/// The earliest and latest calendar day an expression touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Bounds {
    /// Earliest calendar day (inclusive).
    pub earliest: Bound,
    /// Latest calendar day (inclusive).
    pub latest: Bound,
}

impl Edtf {
    /// Compute the earliest/latest calendar-day bounds of this expression.
    #[must_use = "this only computes the two days, and has no other effect"]
    pub fn bounds(&self) -> Bounds {
        match self {
            Self::Date(d) => date_bounds(d),
            Self::DateTime(dt) => date_bounds(&dt.date()),
            Self::Interval(iv) => interval_bounds(iv),
            Self::Set(s) => set_bounds(s),
            Self::Range(r) => widest(r.items().iter().map(item_bounds)),
        }
    }
}

/// The earliest and latest calendar day a single date expression touches.
const fn date_bounds(d: &Date) -> Bounds {
    let (earliest, latest) = d.span();
    Bounds {
        earliest: Bound::Date(earliest),
        latest: Bound::Date(latest),
    }
}

/// The earliest and latest calendar day among a date's completions, or
/// `None` when no completion is a real day. [`Date::new`] asks once, and
/// refuses a date that has none (D11).
pub(crate) fn completion_span(
    year: &Year,
    month: Option<DateField>,
    day: Option<DateField>,
) -> Option<(BoundDate, BoundDate)> {
    let in_year = |y| span_in_year(y, month, day);
    match (year.kind(), year.value()) {
        (_, Some(value)) => {
            let Some(kept) = year.significant_digits() else {
                return in_year(value);
            };
            let (first, last) = significant_range(value, kept, year.width())?;
            let ((earliest, _), (_, latest)) = (in_year(first)?, in_year(last)?);
            Some((earliest, latest))
        }
        (YearKind::Standard { negative, digits }, None) => {
            let years = matching_years(negative, digits)?;
            let (earliest, _) = years.clone().find_map(in_year)?;
            let (_, latest) = years.rev().find_map(in_year)?;
            Some((earliest, latest))
        }
        // Only a four-digit year is masked.
        (_, None) => None,
    }
}

/// The year range denoted by a value with `S<kept>` significant digits
/// over a `width`-digit form (ISO 8601-2 §4.4.3): keep the leading
/// `kept` digits, sweep the rest 0..9. A year has at most 18 digits
/// (decision D30), so the sweep tops out at `10^18 - 1` and fits `i64`;
/// `None` is a range outside `i64`, or more digits kept than the form has.
fn significant_range(value: i64, kept: u32, width: u32) -> Option<(i64, i64)> {
    let modulus = 10_i64.checked_pow(width.checked_sub(kept)?)?;
    let magnitude = value.checked_abs()?;
    let low = magnitude.checked_sub(magnitude.rem_euclid(modulus))?;
    let high = low.checked_add(modulus.checked_sub(1)?)?;
    if value < 0 {
        Some((high.checked_neg()?, low.checked_neg()?))
    } else {
        Some((low, high))
    }
}

/// First and last month of each sub-year grouping code (docs/spec-notes.md
/// D12), or `None` for a code outside 21–41. `wraps` means the grouping ends
/// in the following year.
const fn season_months(code: u8) -> Option<(u8, u8, bool)> {
    Some(match code {
        21 | 25 | 31 => (3, 5, false),  // spring (N), autumn (S)
        22 | 26 | 32 => (6, 8, false),  // summer (N), winter (S)
        23 | 27 | 29 => (9, 11, false), // autumn (N), spring (S)
        24 | 28 | 30 => (12, 2, true),  // winter (N), summer (S)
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

/// The years a masked four-digit year matches, in order from either end.
fn matching_years(
    negative: bool,
    digits: [Option<u8>; 4],
) -> Option<impl DoubleEndedIterator<Item = i64> + Clone> {
    // The masked positions all 0 give the smallest magnitude, all 9 the
    // largest.
    let filled = |free: u8| {
        digits.iter().try_fold(0_i64, |year, digit| {
            year.checked_mul(10)?
                .checked_add(i64::from(digit.unwrap_or(free)))
        })
    };
    let (smallest, largest) = (filled(0)?, filled(9)?);
    let years = if negative {
        // `-0000` is no year (D2), so the last before zero is -0001.
        largest.checked_neg()?..=smallest.max(1).checked_neg()?
    } else {
        smallest..=largest
    };
    let matches = move |year: &i64| {
        let magnitude = year.unsigned_abs();
        [1000, 100, 10, 1].iter().zip(digits).all(|(place, digit)| {
            digit.is_none_or(|d| u64::from(d) == magnitude.div_euclid(*place).rem_euclid(10))
        })
    };
    Some(years.filter(matches))
}

/// Earliest and latest day within year `y` matching a date's month and day,
/// if the year admits one. Almost every pattern resolves in the first year
/// asked; only a February 29 that year lacks sends the caller on to the
/// next completion. A season starts on the first day of its first month and
/// ends on the last day of its last, in the next year when it wraps (D12).
fn span_in_year(
    y: i64,
    month_field: Option<DateField>,
    day_field: Option<DateField>,
) -> Option<(BoundDate, BoundDate)> {
    let Some(month) = month_field else {
        return Some((BoundDate::first_of_year(y), BoundDate::last_of_year(y)));
    };
    if let Some(code) = month.value().filter(|code| *code > 12) {
        let (first, last, wraps) = season_months(code)?;
        let end_year = if wraps { y.checked_add(1)? } else { y };
        return Some((
            BoundDate {
                year: y,
                month: first,
                day: 1,
            },
            BoundDate {
                year: end_year,
                month: last,
                day: last_day(last, is_leap(end_year))?,
            },
        ));
    }
    let on = |m: u8, day: u8| BoundDate {
        year: y,
        month: m,
        day,
    };
    let in_month = |m: u8| {
        let length = last_day(m, is_leap(y))?;
        let (first, last) = match day_field {
            None => (1, length),
            Some(field) => ends(day_candidates_of(field).filter(|day| (1..=length).contains(day)))?,
        };
        Some((on(m, first), on(m, last)))
    };
    let ((earliest, _), (_, latest)) = ends(month_candidates_of(month).filter_map(in_month))?;
    Some((earliest, latest))
}

/// The first and the last of `values`: one value is both.
fn ends<T>(mut values: impl DoubleEndedIterator<Item = T>) -> Option<(T, T)>
where
    T: Copy,
{
    let first = values.next()?;
    Some((first, values.next_back().unwrap_or(first)))
}

/// Every month value a (possibly masked) month field admits, ascending: its
/// own value when specified, else the calendar months 01–12 its digits match
/// (D14).
pub(crate) fn month_candidates_of(f: DateField) -> impl DoubleEndedIterator<Item = u8> {
    candidates_of(f, 1..=12)
}

/// Every day value a (possibly masked) day field admits, ascending: its own
/// value when specified, else the days 1–31 its digits match. Whether the
/// month has the day is the caller's question.
pub(crate) fn day_candidates_of(f: DateField) -> impl DoubleEndedIterator<Item = u8> {
    candidates_of(f, 1..=31)
}

/// A field's own value when specified, else the values of `calendar` its
/// digits match.
fn candidates_of(
    f: DateField,
    calendar: RangeInclusive<u8>,
) -> impl DoubleEndedIterator<Item = u8> {
    f.value()
        .map_or(calendar, |v| v..=v)
        .filter(move |v| field_matches(f, *v))
}

/// Whether a concrete value matches a field's digits, masked positions free.
fn field_matches(f: DateField, v: u8) -> bool {
    let [tens, ones] = f.digits();
    tens.is_none_or(|p| p == v / 10) && ones.is_none_or(|p| p == v % 10)
}

/// Proleptic Gregorian leap rule on the astronomical year number.
pub(crate) const fn is_leap(y: i64) -> bool {
    y.rem_euclid(4) == 0 && (y.rem_euclid(100) != 0 || y.rem_euclid(400) == 0)
}

/// Last day of a month, honouring the leap flag for February; `None` for a
/// month outside 1–12.
pub(crate) const fn last_day(month: u8, leap: bool) -> Option<u8> {
    Some(match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    })
}

/// Bounds of an interval: its start's earliest and its end's latest.
const fn interval_bounds(iv: &Interval) -> Bounds {
    let earliest = match iv.start() {
        IntervalEndpoint::Open | IntervalEndpoint::OnOrBefore(_) => Bound::NegativeInfinity,
        IntervalEndpoint::Unknown => Bound::Unknown,
        IntervalEndpoint::Date(d) | IntervalEndpoint::OnOrAfter(d) => Bound::Date(d.span().0),
    };
    let latest = match iv.end() {
        IntervalEndpoint::Open | IntervalEndpoint::OnOrAfter(_) => Bound::PositiveInfinity,
        IntervalEndpoint::Unknown => Bound::Unknown,
        IntervalEndpoint::Date(d) | IntervalEndpoint::OnOrBefore(d) => Bound::Date(d.span().1),
    };
    Bounds { earliest, latest }
}

/// Bounds of a set: from its earliest member to its latest.
fn set_bounds(s: &Set) -> Bounds {
    widest(s.elements().iter().map(element_bounds))
}

/// The bounds of a list, from those of its elements: the earliest to the
/// latest.
fn widest(elements: impl Iterator<Item = Bounds>) -> Bounds {
    // No element yet: any bound is earlier than the one, later than the
    // other.
    let none = Bounds {
        earliest: Bound::PositiveInfinity,
        latest: Bound::NegativeInfinity,
    };
    elements.fold(none, |so_far, element| Bounds {
        earliest: earlier(so_far.earliest, element.earliest),
        latest: later(so_far.latest, element.latest),
    })
}

/// The earliest and latest calendar day one element of a set touches.
const fn element_bounds(element: &SetElement) -> Bounds {
    match element {
        SetElement::Date(d) => date_bounds(d),
        SetElement::DateTime(dt) => date_bounds(&dt.date()),
        SetElement::Interval(iv) => interval_bounds(iv),
        SetElement::Range(item) => item_bounds(item),
    }
}

/// The days one item of range notation runs between.
const fn item_bounds(item: &RangeItem) -> Bounds {
    match item {
        RangeItem::OnOrBefore(d) => Bounds {
            earliest: Bound::NegativeInfinity,
            latest: Bound::Date(d.span().1),
        },
        RangeItem::OnOrAfter(d) => Bounds {
            earliest: Bound::Date(d.span().0),
            latest: Bound::PositiveInfinity,
        },
        RangeItem::Between(r) => Bounds {
            earliest: Bound::Date(r.start().span().0),
            latest: Bound::Date(r.end().span().1),
        },
    }
}

/// The earlier of two bounds. Beside one that is not known, neither is the
/// answer (D30).
fn earlier(a: Bound, b: Bound) -> Bound {
    match (a, b) {
        (Bound::Unknown, _) | (_, Bound::Unknown) => Bound::Unknown,
        (Bound::NegativeInfinity, _) | (_, Bound::NegativeInfinity) => Bound::NegativeInfinity,
        (Bound::PositiveInfinity, other) | (other, Bound::PositiveInfinity) => other,
        (Bound::Date(one), Bound::Date(other)) => Bound::Date(one.min(other)),
    }
}

/// The later of two bounds: the mirror of [`earlier`].
fn later(a: Bound, b: Bound) -> Bound {
    match (a, b) {
        (Bound::Unknown, _) | (_, Bound::Unknown) => Bound::Unknown,
        (Bound::PositiveInfinity, _) | (_, Bound::PositiveInfinity) => Bound::PositiveInfinity,
        (Bound::NegativeInfinity, other) | (other, Bound::NegativeInfinity) => other,
        (Bound::Date(one), Bound::Date(other)) => Bound::Date(one.max(other)),
    }
}

/// White-box tests for the invariants the code above asserts.
///
/// Every value is built through the model's constructors, so it is valid
/// (decision D31); each test pins a guard that a valid value never reaches,
/// by calling the private function a caller would have to misuse.
#[cfg(test)]
mod tests {
    use super::{BoundDate, last_day, season_months, significant_range};

    // The sign split sits exactly at zero: year 0 sweeps upward like any
    // non-negative year, and a negative year mirrors its magnitude's sweep,
    // both ends negated, so the range still reads low to high.
    #[test]
    fn significant_range_splits_on_the_sign_at_zero() {
        assert_eq!(significant_range(0, 2, 4), Some((0, 99)));
        assert_eq!(significant_range(-1985, 2, 4), Some((-1999, -1900)));
    }

    // `season_months` answers for the 21..=41 codes validation admits;
    // anything else has no months rather than a wrong month pair.
    #[test]
    fn season_months_is_none_for_a_code_outside_the_table() {
        assert_eq!(season_months(42), None);
    }

    /// A fixture day, built by the constructor itself.
    fn bd(year: i64, month: u8, day: u8) -> Option<BoundDate> {
        BoundDate::new(year, month, day).ok()
    }

    /// A month end, a year end, 29 February in a leap year and its absence
    /// in 1900: each step lands on the true calendar neighbour, and each
    /// step undoes the other.
    #[test]
    fn next_day_and_previous_day_step_the_calendar() {
        let pairs = [
            (bd(1985, 4, 12), bd(1985, 4, 13)),
            (bd(1985, 4, 30), bd(1985, 5, 1)),
            (bd(1985, 12, 31), bd(1986, 1, 1)),
            (bd(2000, 2, 28), bd(2000, 2, 29)),
            (bd(2000, 2, 29), bd(2000, 3, 1)),
            (bd(1900, 2, 28), bd(1900, 3, 1)),
            (bd(0, 1, 1), bd(0, 1, 2)),
            (bd(-1, 12, 31), bd(0, 1, 1)),
        ];
        for (day, next) in pairs {
            assert_ne!(day, None);
            assert_ne!(next, None);
            assert_eq!(day.and_then(BoundDate::next_day), next, "{day:?}");
            assert_eq!(next.and_then(BoundDate::previous_day), day, "{next:?}");
        }
        let (last, first) = (bd(i64::MAX, 12, 31), bd(i64::MIN, 1, 1));
        assert_ne!(last, None);
        assert_ne!(first, None);
        assert_eq!(last.and_then(BoundDate::next_day), None);
        assert_eq!(first.and_then(BoundDate::previous_day), None);
    }

    #[test]
    fn last_day_is_none_for_a_month_outside_1_12() {
        assert_eq!(last_day(13, false), None);
    }
}

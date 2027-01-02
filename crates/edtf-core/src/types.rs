// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Data model for parsed EDTF expressions.
//!
//! The model preserves everything the string encodes beyond a yes/no answer:
//! per-component qualification, unspecified-digit masks, endpoint kinds, and
//! set semantics (see docs/spec-notes.md §6).
//!
//! A value that exists is valid (decision D31). Every type with a rule keeps
//! its state private and is built only through a constructor that checks
//! the rule and names it in a [`ValueError`] when it is broken; the parser
//! is one client of those constructors, and every other crate is another.

#[cfg(feature = "serde")]
use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::{error::Error, fmt, str::FromStr};

#[cfg(feature = "serde")]
use serde::de::Error as _;

use crate::{
    bounds::{BoundDate, completion_span},
    parser,
};

/// Error returned when an input is not valid EDTF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseError {
    /// Human-readable reason the input was rejected.
    pub message: &'static str,
    /// Byte offset into the original input where the problem was detected.
    pub offset: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid EDTF at offset {}: {}",
            self.offset, self.message
        )
    }
}

impl Error for ParseError {}

/// Error returned when a constructor's arguments break a rule of the model.
///
/// The message names the rule. It is the same text the parser reports, at
/// an offset, for input that breaks the same rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueError {
    /// The rule broken.
    message: &'static str,
}

/// Every rule's message exists once, here; the parser reports the same text.
impl ValueError {
    /// A year digit outside 0-9.
    pub(crate) const YEAR_DIGIT: &'static str = "year digits must be 0-9";
    /// There is no negative zero year.
    pub(crate) const NEGATIVE_ZERO: &'static str = "-0000 is not a valid year";
    /// D30: one supported year range.
    pub(crate) const YEAR_RANGE: &'static str = "year out of supported range";
    /// ISO 8601-2 4.7.2: `[negi]` is a positive or a negative integer.
    pub(crate) const Y_ZERO: &'static str = "a Y-prefixed year cannot be zero";
    /// ISO 8601-2 4.4.2: a significand is `[negi]`, which is never zero.
    pub(crate) const SIGNIFICAND_ZERO: &'static str = "exponential year significand cannot be zero";
    /// ISO 8601-2 4.4.2: an exponent is `[i]`, a positive integer.
    pub(crate) const EXPONENT_ZERO: &'static str = "exponential year exponent cannot be zero";
    /// ISO 8601-2 4.4.3: `S` is a precision on known digits.
    pub(crate) const SIGNIFICANT_MASKED: &'static str =
        "significant digits cannot combine with unspecified digits";
    /// ISO 8601-2 4.4.3: a four-digit year has one to four significant digits.
    pub(crate) const SIGNIFICANT_FOUR: &'static str =
        "significant digits must be 1-4 for a four-digit year";
    /// ISO 8601-2 4.7.4, D20: at most as many significant digits as written.
    pub(crate) const SIGNIFICANT_COUNT: &'static str =
        "significant digits exceed the year's digit count";
    /// A month or day digit outside 0-9.
    pub(crate) const FIELD_DIGIT: &'static str = "date field digits must be 0-9";
    /// A day is a day of some month.
    pub(crate) const DAY_WITHOUT_MONTH: &'static str = "a day requires a month";
    /// A month is a calendar month or a sub-year code (ISO 8601-2 4.8).
    pub(crate) const MONTH_RANGE: &'static str = "month must be 01-12 or a sub-year code 21-41";
    /// D14: a masked month matches calendar months only.
    pub(crate) const MONTH_MASK: &'static str = "no calendar month matches the unspecified digits";
    /// ISO 8601-2 4.8: a sub-year grouping has no days.
    pub(crate) const SUB_YEAR_DAY: &'static str = "sub-year groupings cannot carry a day";
    /// D11: a day has at least one valid calendar completion.
    pub(crate) const DAY_RANGE: &'static str = "day is out of range for the month";
    /// ISO 8601-1 4.3.8: an hour, of the day or of a shift, runs 00-23.
    pub(crate) const HOUR: &'static str = "hour must be 00-23 (24 is not allowed)";
    /// ISO 8601-1 4.3.9: a minute, of the day or of a shift, runs 00-59.
    pub(crate) const MINUTE: &'static str = "minute must be 00-59";
    /// ISO 8601-1 4.3.10: seconds run 00-60, 60 being a leap second.
    pub(crate) const SECOND: &'static str = "second must be 00-60";
    /// D3: a leap second is the last of a day of UTC.
    pub(crate) const LEAP_SECOND: &'static str = "second 60 must fall at 23:59:60 UTC";
    /// An hours-only shift (`±hh`) has no minutes to spell.
    pub(crate) const SHIFT_HOURS_ONLY: &'static str = "an hours-only time shift has no minutes";
    /// A.4.3: a date-time's date is complete, unqualified and unmasked.
    pub(crate) const DATETIME_DATE: &'static str =
        "a date-time's date must be complete, unqualified and without unspecified digits";
    /// D6: an interval has at least one dated end.
    pub(crate) const INTERVAL_UNDATED: &'static str = "interval needs at least one dated endpoint";
    /// D18: an interval's end does not precede its start.
    pub(crate) const INTERVAL_ORDER: &'static str = "interval end precedes interval start";
    /// ISO 8601-2 10.6: `date..` closes an interval, never opens it.
    pub(crate) const START_ON_OR_AFTER: &'static str =
        "'..'-suffixed date is only allowed as interval end";
    /// ISO 8601-2 10.6: `..date` opens an interval, never closes it.
    pub(crate) const END_ON_OR_BEFORE: &'static str =
        "'..'-prefixed date is only allowed as interval start";
    /// ISO 8601-2 6.1: a set has members.
    pub(crate) const SET_EMPTY: &'static str = "set must contain at least one element";
    /// ISO 8601-2 6.3: a range is one or more of its three forms.
    pub(crate) const RANGE_EMPTY: &'static str = "range must contain at least one item";
    /// D18: a range's end does not precede its start.
    pub(crate) const RANGE_ORDER: &'static str = "range end precedes range start";

    /// An error naming the rule `message`.
    pub(crate) const fn new(message: &'static str) -> Self {
        Self { message }
    }

    /// The rule the arguments break.
    #[must_use = "this only lends the rule's text: nothing is reported here"]
    pub const fn message(self) -> &'static str {
        self.message
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}

impl Error for ValueError {}

/// The largest year magnitude: 18 digits (decision D30). With at most 18
/// digits a significant-digit sweep tops out at `10^18 - 1`, so every year
/// can be bounded, compared, ordered and enumerated in `i64`.
const MAX_YEAR_MAGNITUDE: i64 = 999_999_999_999_999_999;

/// Uncertainty (`?`), approximation (`~`), or both (`%`), per ISO 8601-2
/// §3.2.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::exhaustive_structs,
    reason = "ISO 8601-2:2019 3.2.6 defines three qualifiers, uncertain, approximate and both, which are these two flags"
)]
pub struct Qualifier {
    /// The value's source is considered dubious (`?`).
    pub uncertain: bool,
    /// The value is an estimate (`~`).
    pub approximate: bool,
}

impl Qualifier {
    /// True if either flag is set.
    #[must_use = "this only tests the two flags, and has no other effect"]
    pub const fn is_qualified(self) -> bool {
        self.uncertain || self.approximate
    }

    /// Fold another component set into this one.
    pub(crate) const fn merge(&mut self, other: Self) {
        self.uncertain |= other.uncertain;
        self.approximate |= other.approximate;
    }
}

/// The three syntactic forms a calendar year can take.
///
/// A description, not a value: [`Year::new`] builds the year one describes,
/// and [`Year::kind`] gives the form of a year, which is four digits wherever
/// those can write its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "ISO 8601-2:2019 4.7.4 lists the forms of a year: four digits, letter-prefixed (4.7.2) and exponential (4.7.3)"
)]
pub enum YearKind {
    /// Four-digit year, possibly negative, possibly with `X` digits
    /// (`None` = unspecified digit).
    Standard {
        /// True for years before year 0000 (written with a leading `-`).
        negative: bool,
        /// The four digits, most significant first; `None` is an `X`.
        digits: [Option<u8>; 4],
    },
    /// `Y`-prefixed year (ISO 8601-2 §4.7.2). That of a [`Year`] is beyond
    /// ±9999.
    Big {
        /// The signed year value.
        value: i64,
    },
    /// `Y…E…` exponential year (ISO 8601-2 §4.7.3). That of a [`Year`] is
    /// beyond ±9999.
    Exponential {
        /// Signed significand; the year is `significand × 10^exponent`.
        significand: i64,
        /// Power-of-ten exponent, 1 or more.
        exponent: u32,
    },
}

/// A calendar year with optional significant-digit precision and qualification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Year {
    /// Which syntactic form the year uses, and its digits.
    kind: YearKind,
    /// The year's value, when every digit is specified.
    value: Option<i64>,
    /// `S`-suffix significant digits (ISO 8601-2 §4.4.3, §4.7.4).
    significant_digits: Option<u32>,
    /// Qualification applying to the year component.
    qualifier: Qualifier,
}

impl Year {
    /// The year `kind` describes, unqualified and without significant digits.
    ///
    /// A `Y` year within ±9999 is the four-digit year of its value, the form
    /// ISO 8601-2 §4.7.2 recommends there, so [`Year::kind`] answers
    /// [`YearKind::Standard`] for it.
    ///
    /// ```
    /// use edtf_core::{Year, YearKind};
    ///
    /// let prefixed = Year::new(YearKind::Big { value: 1985 });
    /// assert_eq!(prefixed, Year::from_value(1985));
    /// ```
    ///
    /// # Errors
    ///
    /// [`ValueError`] when a digit is outside 0-9, the year is `-0000`, a `Y`
    /// year, a significand or an exponent is zero, or a year is past the
    /// supported range (decision D30).
    pub fn new(kind: YearKind) -> Result<Self, ValueError> {
        match kind {
            YearKind::Standard { negative, digits } => {
                // Four digits fit `i64`, so only an `X` leaves no magnitude.
                let mut magnitude = Some(0_i64);
                for digit in &digits {
                    if digit.is_some_and(|d| d > 9) {
                        return Err(ValueError::new(ValueError::YEAR_DIGIT));
                    }
                    magnitude = magnitude.zip(*digit).and_then(|(leading, d)| {
                        leading.checked_mul(10)?.checked_add(i64::from(d))
                    });
                }
                let value = match (negative, magnitude) {
                    (true, Some(0)) => return Err(ValueError::new(ValueError::NEGATIVE_ZERO)),
                    (true, Some(before_zero)) => before_zero.checked_neg(),
                    (true, None) | (false, _) => magnitude,
                };
                Ok(Self::plain(kind, value))
            }
            YearKind::Big { value: 0 } => Err(ValueError::new(ValueError::Y_ZERO)),
            YearKind::Big { value } => Self::from_value(value),
            YearKind::Exponential {
                significand: 0,
                exponent: _,
            } => Err(ValueError::new(ValueError::SIGNIFICAND_ZERO)),
            YearKind::Exponential {
                significand: _,
                exponent: 0,
            } => Err(ValueError::new(ValueError::EXPONENT_ZERO)),
            YearKind::Exponential {
                significand,
                exponent,
            } => {
                let written_out = 10_i64
                    .checked_pow(exponent)
                    .and_then(|power| significand.checked_mul(power))
                    .ok_or(ValueError::new(ValueError::YEAR_RANGE))
                    .and_then(Self::from_value)?;
                Ok(match written_out.kind {
                    YearKind::Standard {
                        negative: _,
                        digits: _,
                    } => written_out,
                    YearKind::Big { value: _ }
                    | YearKind::Exponential {
                        significand: _,
                        exponent: _,
                    } => Self {
                        kind,
                        ..written_out
                    },
                })
            }
        }
    }

    /// The year `value` in its canonical form: four digits within ±9999,
    /// `Y`-prefixed beyond (ISO 8601-2 §4.7.2).
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the value is past the supported range (D30).
    pub fn from_value(value: i64) -> Result<Self, ValueError> {
        if (-9999..=9999).contains(&value) {
            let magnitude = value.unsigned_abs();
            let digit = |place: u64| u8::try_from(magnitude.div_euclid(place).rem_euclid(10)).ok();
            Self::new(YearKind::Standard {
                negative: value < 0,
                digits: [digit(1000), digit(100), digit(10), digit(1)],
            })
        } else if (-MAX_YEAR_MAGNITUDE..=MAX_YEAR_MAGNITUDE).contains(&value) {
            Ok(Self::plain(YearKind::Big { value }, Some(value)))
        } else {
            Err(ValueError::new(ValueError::YEAR_RANGE))
        }
    }

    /// A year of a checked form and its value, and nothing more.
    const fn plain(kind: YearKind, value: Option<i64>) -> Self {
        Self {
            kind,
            value,
            significant_digits: None,
            qualifier: Qualifier {
                uncertain: false,
                approximate: false,
            },
        }
    }

    /// This year with `count` significant digits (ISO 8601-2 §4.4.3, §4.7.4).
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the year has unspecified digits, or `count` is
    /// zero or more than the digits the year's form writes.
    pub const fn with_significant_digits(self, count: u32) -> Result<Self, ValueError> {
        if self.has_unspecified() {
            return Err(ValueError::new(ValueError::SIGNIFICANT_MASKED));
        }
        let message = match self.kind {
            YearKind::Standard {
                negative: _,
                digits: _,
            } => ValueError::SIGNIFICANT_FOUR,
            YearKind::Big { value: _ }
            | YearKind::Exponential {
                significand: _,
                exponent: _,
            } => ValueError::SIGNIFICANT_COUNT,
        };
        if count == 0 || count > self.width() {
            return Err(ValueError::new(message));
        }
        Ok(Self {
            significant_digits: Some(count),
            ..self
        })
    }

    /// This year with the first `count` digits of its value significant, as an
    /// `S` after a `Y` counts them (ISO 8601-2 §4.7.4 b, c).
    ///
    /// A four-digit year writes zeros before a smaller value, and each counts
    /// as one digit more: `Y12S1` is `0012S3`, and both are 0010 to 0019.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when `count` is zero or more than the digits of the
    /// year's value. A masked year has no value, and so no digit of one.
    pub(crate) fn with_significant_digits_of_value(self, count: u32) -> Result<Self, ValueError> {
        let digits = self
            .value
            .map_or(0, |value| decimal_digits(value.unsigned_abs()));
        if !(1..=digits).contains(&count) {
            return Err(ValueError::new(ValueError::SIGNIFICANT_COUNT));
        }
        // At most three zeros lead a four-digit year, so no step saturates.
        let leading_zeros = self.width().saturating_sub(digits);
        self.with_significant_digits(count.saturating_add(leading_zeros))
    }

    /// This year with its qualifier replaced by `qualifier`.
    #[must_use = "this year keeps its qualifier: only the one returned has the new one"]
    pub const fn with_qualifier(self, qualifier: Qualifier) -> Self {
        Self { qualifier, ..self }
    }

    /// Which syntactic form the year uses, and its digits.
    #[must_use = "this only reads the form and its digits, and has no other effect"]
    pub const fn kind(&self) -> YearKind {
        self.kind
    }

    /// `S`-suffix significant digits (ISO 8601-2 §4.4.3, §4.7.4).
    #[must_use = "this only reads the digit count, and has no other effect"]
    pub const fn significant_digits(&self) -> Option<u32> {
        self.significant_digits
    }

    /// Qualification applying to the year component.
    #[must_use = "this only reads the qualifier, and has no other effect"]
    pub const fn qualifier(&self) -> Qualifier {
        self.qualifier
    }

    /// The numeric year value, when every digit is specified. `None` for a
    /// masked year; every other year's value fits `i64` (decision D30).
    ///
    /// For a year with significant digits this is the estimate: 1950 for
    /// `1950S2`, "some year between 1900 and 1999, estimated to be 1950"
    /// (ISO 8601-2 §4.7.4). [`Year::exact`] says whether it is the one year
    /// meant.
    #[must_use = "this only reads the number: that the year is masked is told by the `None` alone"]
    pub const fn value(&self) -> Option<i64> {
        self.value
    }

    /// The one year this names, or `None` when it may be any of several.
    ///
    /// A year names several when a digit is unspecified (`195X`), or when it
    /// has fewer significant digits than its form writes (`1950S2`). With as
    /// many as it writes, it names one (`1950S4` is 1950).
    #[must_use = "this only reads the one year: that it may be several is told by the `None` alone"]
    pub const fn exact(&self) -> Option<i64> {
        match self.significant_digits {
            Some(count) if count < self.width() => None,
            Some(_) | None => self.value,
        }
    }

    /// True if any digit is unspecified (`X`).
    #[must_use = "this only tests for an `X`, and has no other effect"]
    pub const fn has_unspecified(&self) -> bool {
        self.value.is_none()
    }

    /// Digit width of the year's form, for significant-digit ranges: four
    /// for a four-digit year, every digit of its value for a `Y` year.
    pub(crate) const fn width(&self) -> u32 {
        match (self.kind, self.value) {
            (
                YearKind::Big { value: _ }
                | YearKind::Exponential {
                    significand: _,
                    exponent: _,
                },
                Some(value),
            ) => decimal_digits(value.unsigned_abs()),
            // Only a four-digit year is masked, and so has no value.
            (
                YearKind::Standard {
                    negative: _,
                    digits: _,
                },
                _,
            )
            | (_, None) => 4,
        }
    }
}

/// Number of decimal digits in `v` (at least one, for zero).
#[expect(
    clippy::arithmetic_side_effects,
    reason = "the base-10 logarithm this match takes of a `u64` is at most 19, so one more fits `u32`"
)]
const fn decimal_digits(v: u64) -> u32 {
    match v.checked_ilog10() {
        Some(highest_place) => highest_place + 1,
        None => 1,
    }
}

/// A two-digit month or day slot; `None` digits are unspecified (`X`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateField {
    /// Tens digit then ones digit; `None` is an `X`.
    digits: [Option<u8>; 2],
    /// Qualification applying to this component.
    qualifier: Qualifier,
}

impl DateField {
    /// An unqualified field of these digits. Whether they make a month or a
    /// day is the date's rule ([`Date::new`]).
    ///
    /// # Errors
    ///
    /// [`ValueError`] when a digit is outside 0-9.
    pub fn new(digits: [Option<u8>; 2]) -> Result<Self, ValueError> {
        if digits.iter().flatten().any(|d| *d > 9) {
            return Err(ValueError::new(ValueError::FIELD_DIGIT));
        }
        Ok(Self {
            digits,
            qualifier: Qualifier::default(),
        })
    }

    /// An unqualified, fully specified field holding `value`.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when `value` has more than two digits.
    pub fn from_value(value: u8) -> Result<Self, ValueError> {
        Self::new([Some(value.div_euclid(10)), Some(value.rem_euclid(10))])
    }

    /// This field with its qualifier replaced by `qualifier`.
    #[must_use = "this field keeps its qualifier: only the one returned has the new one"]
    pub const fn with_qualifier(self, qualifier: Qualifier) -> Self {
        Self { qualifier, ..self }
    }

    /// Tens digit then ones digit; `None` is an `X`.
    #[must_use = "this only reads the two digits, and has no other effect"]
    pub const fn digits(self) -> [Option<u8>; 2] {
        self.digits
    }

    /// Qualification applying to this component.
    #[must_use = "this only reads the qualifier, and has no other effect"]
    pub const fn qualifier(self) -> Qualifier {
        self.qualifier
    }

    /// The numeric value when both digits are specified.
    #[must_use = "this only reads the number: that a digit is an `X` is told by the `None` alone"]
    pub fn value(self) -> Option<u8> {
        let [tens, ones] = self.digits;
        tens?.checked_mul(10)?.checked_add(ones?)
    }

    /// True if either digit is unspecified (`X`).
    #[must_use = "this only tests for an `X`, and has no other effect"]
    pub fn has_unspecified(self) -> bool {
        self.digits.iter().any(Option::is_none)
    }
}

/// Precision of a date expression (its lowest specified component).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Precision {
    /// Year only (`1985`, `Y17E7`).
    Year,
    /// Year and calendar month (`1985-04`).
    Month,
    /// Month slot holds a sub-year grouping code 21–41 (ISO 8601-2 §4.8).
    Season,
    /// Complete calendar date (`1985-04-12`).
    Day,
}

/// A (possibly qualified, possibly partially unspecified) EDTF date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    /// The year component (always present).
    year: Year,
    /// Month 01–12 or sub-year grouping code 21–41.
    month: Option<DateField>,
    /// Calendar day of month.
    day: Option<DateField>,
    /// The earliest and latest calendar day of its completions, which the
    /// constructor found (D11).
    span: (BoundDate, BoundDate),
}

impl Date {
    /// A date of these components.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when a day has no month, the month is neither 01-12 nor
    /// a sub-year code 21-41 (a masked month must match a calendar month,
    /// D14), a sub-year code carries a day, or no completion of the components
    /// is a real calendar day (D11).
    pub fn new(
        year: Year,
        month: Option<DateField>,
        day: Option<DateField>,
    ) -> Result<Self, ValueError> {
        if let Some(m) = month {
            Self::check_month(m)?;
        }
        match (month, day) {
            (None, Some(_)) => return Err(ValueError::new(ValueError::DAY_WITHOUT_MONTH)),
            (Some(m), Some(_)) if m.value().is_some_and(|v| v > 12) => {
                return Err(ValueError::new(ValueError::SUB_YEAR_DAY));
            }
            _ => {}
        }
        let span =
            completion_span(&year, month, day).ok_or(ValueError::new(ValueError::DAY_RANGE))?;
        Ok(Self {
            year,
            month,
            day,
            span,
        })
    }

    /// The month rules a date checks before its day: a month is 01-12, a
    /// sub-year code 21-41, or a mask matching some calendar month (D14).
    ///
    /// The parser asks this of a refused date, to place a month error at the
    /// month.
    ///
    /// # Errors
    ///
    /// [`ValueError`] naming the month rule `m` breaks.
    pub(crate) fn check_month(m: DateField) -> Result<(), ValueError> {
        match m.value() {
            Some(v) if !((1..=12).contains(&v) || (21..=41).contains(&v)) => {
                Err(ValueError::new(ValueError::MONTH_RANGE))
            }
            // Any ones digit ends some month's number, but only 0 and 1
            // begin one.
            None if matches!(m.digits, [Some(2..), _]) => {
                Err(ValueError::new(ValueError::MONTH_MASK))
            }
            _ => Ok(()),
        }
    }

    /// The year component (always present).
    #[must_use = "this only reads the year, and has no other effect"]
    pub const fn year(&self) -> Year {
        self.year
    }

    /// Month 01–12 or sub-year grouping code 21–41.
    #[must_use = "this only reads the month or grouping code, and has no other effect"]
    pub const fn month(&self) -> Option<DateField> {
        self.month
    }

    /// Calendar day of month.
    #[must_use = "this only reads the day, and has no other effect"]
    pub const fn day(&self) -> Option<DateField> {
        self.day
    }

    /// The earliest and latest calendar day this date touches. Every date
    /// has both: one with no calendar completion is never built (D11).
    pub(crate) const fn span(&self) -> (BoundDate, BoundDate) {
        self.span
    }

    /// This date with `q` merged into the qualifier of every component it
    /// has: whole-expression qualification (ISO 8601-2 §8.4).
    #[must_use = "this date keeps its qualifiers: only the one returned has `q` merged in"]
    pub const fn qualified(self, q: Qualifier) -> Self {
        let mut out = self;
        out.year.qualifier.merge(q);
        if let Some(m) = &mut out.month {
            m.qualifier.merge(q);
        }
        if let Some(d) = &mut out.day {
            d.qualifier.merge(q);
        }
        out
    }

    /// The precision of this date (its lowest specified component).
    #[must_use = "this only reads which components the date has, and has no other effect"]
    pub fn precision(&self) -> Precision {
        if self.day.is_some() {
            Precision::Day
        } else if let Some(m) = &self.month {
            match m.value() {
                Some(v) if v >= 21 => Precision::Season,
                _ => Precision::Month,
            }
        } else {
            Precision::Year
        }
    }

    /// Whether any component of this value satisfies `f`.
    fn any_component<F>(&self, f: F) -> bool
    where
        F: Fn(Qualifier) -> bool,
    {
        f(self.year.qualifier)
            || self.month.is_some_and(|m| f(m.qualifier))
            || self.day.is_some_and(|d| f(d.qualifier))
    }

    /// True if any component is marked uncertain (`?` or `%`).
    #[must_use = "this only tests the qualifiers, and has no other effect"]
    pub fn is_uncertain(&self) -> bool {
        self.any_component(|q| q.uncertain)
    }

    /// True if any component is marked approximate (`~` or `%`).
    #[must_use = "this only tests the qualifiers, and has no other effect"]
    pub fn is_approximate(&self) -> bool {
        self.any_component(|q| q.approximate)
    }

    /// True if any component contains an unspecified digit (`X`).
    #[must_use = "this only tests for an `X`, and has no other effect"]
    pub fn has_unspecified(&self) -> bool {
        self.year.has_unspecified()
            || self.month.is_some_and(DateField::has_unspecified)
            || self.day.is_some_and(DateField::has_unspecified)
    }
}

/// UTC designator or a numeric shift from UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeShift {
    /// Minutes from UTC, `None` for the `Z` designator.
    minutes: Option<i16>,
    /// True when written in the hours-only form `±hh`.
    hours_only: bool,
}

impl TimeShift {
    /// `Z`.
    pub const UTC: Self = Self {
        minutes: None,
        hours_only: false,
    };

    /// A numeric shift of `minutes` from UTC, spelt `±hh` when `hours_only`
    /// and `±hh:mm` otherwise.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the shift's hour is past 23 (ISO 8601-1 4.3.13,
    /// 4.3.8), so beyond ±23:59, or the shift is hours-only and not a whole
    /// number of hours.
    pub const fn offset(minutes: i16, hours_only: bool) -> Result<Self, ValueError> {
        if minutes.unsigned_abs() >= 24 * 60 {
            return Err(ValueError::new(ValueError::HOUR));
        }
        if hours_only && minutes.rem_euclid(60) != 0 {
            return Err(ValueError::new(ValueError::SHIFT_HOURS_ONLY));
        }
        Ok(Self {
            minutes: Some(minutes),
            hours_only,
        })
    }

    /// True for the `Z` designator.
    #[must_use = "this only tests for the `Z`, and has no other effect"]
    pub const fn is_utc(self) -> bool {
        self.minutes.is_none()
    }

    /// Signed total offset from UTC in minutes, `None` for `Z`.
    #[must_use = "this only reads the offset, and has no other effect"]
    pub const fn minutes(self) -> Option<i16> {
        self.minutes
    }

    /// True when written in the hours-only form `±hh`.
    #[must_use = "this only tests how the shift is written, and has no other effect"]
    pub const fn hours_only(self) -> bool {
        self.hours_only
    }
}

/// A complete time of day `hh:mm:ss` with optional shift (EDTF level 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    /// Clock hour 00–23.
    hour: u8,
    /// Clock minute 00–59.
    minute: u8,
    /// Clock second 00–60 (60 is a leap second, D3).
    second: u8,
    /// Optional UTC designator or shift.
    shift: Option<TimeShift>,
}

impl Time {
    /// A time of day.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the hour is past 23, the minute past 59 or the
    /// second past 60, or as [`Time::with_shift`] says.
    pub const fn new(
        hour: u8,
        minute: u8,
        second: u8,
        shift: Option<TimeShift>,
    ) -> Result<Self, ValueError> {
        if hour > 23 {
            return Err(ValueError::new(ValueError::HOUR));
        }
        if minute > 59 {
            return Err(ValueError::new(ValueError::MINUTE));
        }
        if second > 60 {
            return Err(ValueError::new(ValueError::SECOND));
        }
        Self {
            hour,
            minute,
            second,
            shift: None,
        }
        .with_shift(shift)
    }

    /// This time with its shift replaced by `shift`.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the second is 60 and `shift` puts it elsewhere than
    /// at 23:59:60 UTC, where a leap second is (decision D3). With no shift
    /// the time may be that one at any hour and minute.
    pub const fn with_shift(self, shift: Option<TimeShift>) -> Result<Self, ValueError> {
        match shift {
            Some(known) if self.second == 60 && !self.is_in_last_utc_minute(known) => {
                Err(ValueError::new(ValueError::LEAP_SECOND))
            }
            _ => Ok(Self { shift, ..self }),
        }
    }

    /// Whether the hour and minute, at `shift` from UTC, are 23:59 in UTC.
    #[expect(
        clippy::as_conversions,
        reason = "each cast widens a u8 to i16, so neither can lose a value, and `From` is not const, so a const fn cannot call it"
    )]
    const fn is_in_last_utc_minute(self, shift: TimeShift) -> bool {
        let ahead = match shift.minutes {
            Some(minutes) => minutes,
            None => 0,
        };
        // A day of minutes and a shift are each under 1440, so no step here
        // saturates.
        let local = (self.hour as i16)
            .saturating_mul(60)
            .saturating_add(self.minute as i16);
        local.saturating_sub(ahead).rem_euclid(24 * 60) == 23 * 60 + 59
    }

    /// Clock hour 00–23.
    #[must_use = "this only reads the hour, and has no other effect"]
    pub const fn hour(self) -> u8 {
        self.hour
    }

    /// Clock minute 00–59.
    #[must_use = "this only reads the minute, and has no other effect"]
    pub const fn minute(self) -> u8 {
        self.minute
    }

    /// Clock second 00–60 (60 is a leap second, D3).
    #[must_use = "this only reads the second, and has no other effect"]
    pub const fn second(self) -> u8 {
        self.second
    }

    /// Optional UTC designator or shift.
    #[must_use = "this only reads the shift, and has no other effect"]
    pub const fn shift(self) -> Option<TimeShift> {
        self.shift
    }
}

/// A complete date and time of day (Annex A.4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    /// The complete calendar date.
    date: Date,
    /// The complete time of day.
    time: Time,
}

impl DateTime {
    /// A date-time (Annex A.4.3).
    ///
    /// # Errors
    ///
    /// [`ValueError`] unless `date` is complete, with no unspecified digit
    /// and no qualifier. Its year may take any form a year has (D1, D17).
    pub fn new(date: Date, time: Time) -> Result<Self, ValueError> {
        let plain = date.precision() == Precision::Day
            && !date.has_unspecified()
            && !date.is_uncertain()
            && !date.is_approximate();
        if !plain {
            return Err(ValueError::new(ValueError::DATETIME_DATE));
        }
        Ok(Self { date, time })
    }

    /// The complete calendar date.
    #[must_use = "this only reads the date, and has no other effect"]
    pub const fn date(&self) -> Date {
        self.date
    }

    /// The complete time of day.
    #[must_use = "this only reads the time, and has no other effect"]
    pub const fn time(&self) -> Time {
        self.time
    }
}

/// One side of a time interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "an interval's end is a date (ISO 8601-2:2019 A.4.4), open or unknown (10.2), or a date with `..` before or after it (10.6)"
)]
pub enum IntervalEndpoint {
    /// A concrete (possibly qualified/unspecified) date.
    Date(Date),
    /// `..` — open (unbounded).
    Open,
    /// Empty — unknown.
    Unknown,
    /// `..date` at the start: begins on or before this date (ISO 8601-2 §10.6).
    OnOrBefore(Date),
    /// `date..` at the end: ends on or after this date (ISO 8601-2 §10.6).
    OnOrAfter(Date),
}

impl IntervalEndpoint {
    /// True unless the endpoint is open (`..`) or unknown (empty).
    #[must_use = "this only tests the endpoint's kind, and has no other effect"]
    pub const fn is_dated(&self) -> bool {
        !matches!(self, Self::Open | Self::Unknown)
    }

    /// The date this value denotes, when it denotes exactly one.
    pub(crate) const fn date(&self) -> Option<&Date> {
        match self {
            Self::Date(d) | Self::OnOrBefore(d) | Self::OnOrAfter(d) => Some(d),
            Self::Open | Self::Unknown => None,
        }
    }
}

/// A time interval `start/end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    /// The start endpoint.
    start: IntervalEndpoint,
    /// The end endpoint.
    end: IntervalEndpoint,
}

impl Interval {
    /// An interval from `start` to `end`.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when `date..` starts the interval or `..date` ends it
    /// (ISO 8601-2 §10.6), neither end is dated (D6), or the end date
    /// precedes the start date (D18).
    pub fn new(start: IntervalEndpoint, end: IntervalEndpoint) -> Result<Self, ValueError> {
        if matches!(start, IntervalEndpoint::OnOrAfter(_)) {
            return Err(ValueError::new(ValueError::START_ON_OR_AFTER));
        }
        if matches!(end, IntervalEndpoint::OnOrBefore(_)) {
            return Err(ValueError::new(ValueError::END_ON_OR_BEFORE));
        }
        if !start.is_dated() && !end.is_dated() {
            return Err(ValueError::new(ValueError::INTERVAL_UNDATED));
        }
        // Comparable only when both endpoints are dates (cf. ISO 8601-2
        // §7.14.2 Example 2).
        if let (IntervalEndpoint::Date(a), IntervalEndpoint::Date(b)) = (&start, &end) {
            if out_of_order(a, b) {
                return Err(ValueError::new(ValueError::INTERVAL_ORDER));
            }
        }
        Ok(Self { start, end })
    }

    /// The start endpoint.
    #[must_use = "this only reads the start, and has no other effect"]
    pub const fn start(&self) -> IntervalEndpoint {
        self.start
    }

    /// The end endpoint.
    #[must_use = "this only reads the end, and has no other effect"]
    pub const fn end(&self) -> IntervalEndpoint {
        self.end
    }

    /// Whether the date of either endpoint satisfies `f`.
    fn any_date<F>(&self, f: F) -> bool
    where
        F: Fn(&Date) -> bool,
    {
        [self.start, self.end]
            .iter()
            .filter_map(IntervalEndpoint::date)
            .any(f)
    }
}

/// D18: `a` cannot precede-or-touch `b` — its earliest possible day is later
/// than `b`'s latest possible day.
fn out_of_order(a: &Date, b: &Date) -> bool {
    a.span().0 > b.span().1
}

/// `{…}` (all members) vs `[…]` (one member) — ISO 8601-2 §6.1–6.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "ISO 8601-2:2019 has two sets, all members (6.1) and one member (6.2)"
)]
pub enum SetKind {
    /// `{…}` — every member applies.
    AllMembers,
    /// `[…]` — exactly one (unknown) member applies.
    OneMember,
}

/// What range notation applies to: a date, or a date with time of day.
///
/// ISO 8601-2 §6.3 applies `..` to any date and time expression (§3.2.2),
/// so each is what it is on its own, with every qualifier and unspecified
/// digit it may have there. An interval is none: a `..` beside its end is
/// that end's (§10.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "ISO 8601-2:2019 6.3 applies to a date and time expression, and of those Annex A has (A.4.2, A.4.3, A.4.4) 10.6 leaves it a date and a date and time"
)]
pub enum RangeOperand {
    /// A single date.
    Date(Date),
    /// A date with time of day.
    DateTime(DateTime),
}

impl RangeOperand {
    /// The date this is, or the one its time of day is on.
    #[must_use = "this only reads the date, and has no other effect"]
    pub const fn date(&self) -> Date {
        match self {
            Self::Date(d) => *d,
            Self::DateTime(dt) => dt.date,
        }
    }
}

impl From<Date> for RangeOperand {
    fn from(date: Date) -> Self {
        Self::Date(date)
    }
}

/// `a..b`: everything between the two, inclusive (ISO 8601-2 §6.3 c).
///
/// A qualifier on an end is that end's alone. Which ranges expand to values
/// is [`Edtf::values`]'s question (decision D27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeSpan {
    /// The first end.
    start: RangeOperand,
    /// The last end.
    end: RangeOperand,
}

impl RangeSpan {
    /// The range from `start` to `end`.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when the latest day `end` can be is before the
    /// earliest day `start` can be (D18).
    pub fn new(start: RangeOperand, end: RangeOperand) -> Result<Self, ValueError> {
        if out_of_order(&start.date(), &end.date()) {
            return Err(ValueError::new(ValueError::RANGE_ORDER));
        }
        Ok(Self { start, end })
    }

    /// The first end.
    #[must_use = "this only reads the first end, and has no other effect"]
    pub const fn start(&self) -> RangeOperand {
        self.start
    }

    /// The last end.
    #[must_use = "this only reads the last end, and has no other effect"]
    pub const fn end(&self) -> RangeOperand {
        self.end
    }
}

/// One item of range notation (ISO 8601-2 §6.3).
///
/// It is an element of a [`Set`], or of a [`Range`] that stands alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "ISO 8601-2:2019 6.3 defines three forms, on or before (a), on or after (b) and all between (c)"
)]
pub enum RangeItem {
    /// `..a` — this date, or date and time, or any earlier one.
    OnOrBefore(RangeOperand),
    /// `a..` — this date, or date and time, or any later one.
    OnOrAfter(RangeOperand),
    /// `a..b` — everything between the two, inclusive.
    Between(RangeSpan),
}

impl RangeItem {
    /// Whether the date of an operand satisfies `f`.
    fn any_date<F>(&self, f: F) -> bool
    where
        F: Fn(&Date) -> bool,
    {
        match self {
            Self::OnOrBefore(x) | Self::OnOrAfter(x) => f(&x.date()),
            Self::Between(span) => f(&span.start.date()) || f(&span.end.date()),
        }
    }
}

/// An element of a set: a date and time expression (ISO 8601-2 §6.1, §6.2;
/// decision D9), or range notation (§6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetElement {
    /// A single date.
    Date(Date),
    /// A date with time of day (A.4.3).
    DateTime(DateTime),
    /// A time interval (A.4.4). A `..` in it belongs to its endpoint (§10.6).
    Interval(Interval),
    /// Range notation: `..a`, `a..` or `a..b`.
    Range(RangeItem),
}

/// A set expression (EDTF level 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    /// All-members (`{}`) or one-member (`[]`) semantics.
    kind: SetKind,
    /// The elements, in written order.
    elements: Vec<SetElement>,
}

impl Set {
    /// A set of `elements`, in written order.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when `elements` is empty.
    pub fn new(kind: SetKind, elements: Vec<SetElement>) -> Result<Self, ValueError> {
        if elements.is_empty() {
            return Err(ValueError::new(ValueError::SET_EMPTY));
        }
        Ok(Self { kind, elements })
    }

    /// All-members (`{}`) or one-member (`[]`) semantics.
    #[must_use = "this only reads which kind the set is, and has no other effect"]
    pub const fn kind(&self) -> SetKind {
        self.kind
    }

    /// The elements, in written order.
    #[must_use = "this only lends the elements, and has no other effect"]
    pub fn elements(&self) -> &[SetElement] {
        &self.elements
    }
}

/// A range that stands alone: range notation outside a set (ISO 8601-2
/// §6.3, EDTF level 2).
///
/// Braces claim every member of a set (§6.1) and square brackets one (§6.2);
/// a range claims neither. A plain date is no item of one: §6.3 d combines
/// its three forms and nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    /// The items, in written order.
    items: Vec<RangeItem>,
}

impl Range {
    /// A range of `items`, in written order.
    ///
    /// # Errors
    ///
    /// [`ValueError`] when `items` is empty.
    pub fn new(items: Vec<RangeItem>) -> Result<Self, ValueError> {
        if items.is_empty() {
            return Err(ValueError::new(ValueError::RANGE_EMPTY));
        }
        Ok(Self { items })
    }

    /// The items, in written order.
    #[must_use = "this only lends the items, and has no other effect"]
    pub fn items(&self) -> &[RangeItem] {
        &self.items
    }
}

/// Any EDTF expression.
///
/// Under the `serde` feature it serialises as its canonical EDTF text and
/// deserialises by parsing that text: the string is the standard's own
/// interchange form, and a value that parses is valid.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "ISO 8601-2:2019 Annex A has five expressions: a date (A.4.2), a date and time (A.4.3), an interval (A.4.4), a set (A.6.5, 6.1 and 6.2) and a range (A.6.5, 6.3)"
)]
pub enum Edtf {
    /// A single date.
    Date(Date),
    /// A date with time of day.
    DateTime(DateTime),
    /// A time interval.
    Interval(Interval),
    /// A set of dates, date-times and intervals (level 2).
    Set(Set),
    /// Range notation with no bracket around it (level 2).
    Range(Range),
}

#[cfg(feature = "serde")]
impl serde::Serialize for Edtf {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Edtf {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = <Cow<'de, str>>::deserialize(deserializer)?;
        Self::parse(&text).map_err(D::Error::custom)
    }
}

impl Edtf {
    /// Parse an EDTF string (levels 0–2, ISO 8601-2:2019 Annex A).
    ///
    /// # Errors
    ///
    /// [`ParseError`] with a byte offset and message pointing at the first
    /// place the input stops being valid EDTF.
    pub fn parse(input: &str) -> Result<Self, ParseError> {
        parser::parse(input).map(|read| read.value)
    }

    /// The level of this value (0, 1 or 2): the EDTF conformance level of its
    /// canonical form, which is the lowest able to express it.
    ///
    /// A text can be at a higher level than its value, and [`level`] answers
    /// for a text. `?1985-?04-?12` is a level 2 text, and its value is at
    /// level 1, because `1985-04-12?` means the same.
    ///
    /// [`level`]: crate::level
    #[must_use = "this only works out the level, and has no other effect"]
    pub fn level(&self) -> u8 {
        match self {
            Self::Date(d) => date_level(d),
            Self::DateTime(dt) => date_level(&dt.date),
            Self::Interval(iv) => interval_level(iv),
            Self::Set(_) | Self::Range(_) => 2,
        }
    }

    /// Whether any date inside this value satisfies `f`.
    fn any_date<F>(&self, f: F) -> bool
    where
        F: Fn(&Date) -> bool,
    {
        match self {
            Self::Date(d) => f(d),
            Self::DateTime(dt) => f(&dt.date),
            Self::Interval(iv) => iv.any_date(&f),
            Self::Set(s) => s.elements.iter().any(|e| match e {
                SetElement::Date(d) => f(d),
                SetElement::DateTime(dt) => f(&dt.date),
                SetElement::Interval(iv) => iv.any_date(&f),
                SetElement::Range(item) => item.any_date(&f),
            }),
            Self::Range(r) => r.items.iter().any(|item| item.any_date(&f)),
        }
    }

    /// True if any component anywhere is marked uncertain (`?` or `%`).
    #[must_use = "this only tests the qualifiers, and has no other effect"]
    pub fn is_uncertain(&self) -> bool {
        self.any_date(Date::is_uncertain)
    }

    /// True if any component anywhere is marked approximate (`~` or `%`).
    #[must_use = "this only tests the qualifiers, and has no other effect"]
    pub fn is_approximate(&self) -> bool {
        self.any_date(Date::is_approximate)
    }

    /// True if any component anywhere contains an unspecified digit (`X`).
    #[must_use = "this only tests for an `X`, and has no other effect"]
    pub fn has_unspecified(&self) -> bool {
        self.any_date(Date::has_unspecified)
    }
}

impl FromStr for Edtf {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// The conformance level an interval requires: the higher of its two ends'.
fn interval_level(iv: &Interval) -> u8 {
    endpoint_level(&iv.start).max(endpoint_level(&iv.end))
}

/// The conformance level one end of an interval requires, as a value.
///
/// A date is at its own level in an interval as it is alone: clause 10.3.2,
/// which Annex A.5.6 lists at level 1, lets an end use what clauses 4.5
/// (qualification) and 4.6 (unspecified digits) specify.
pub(crate) fn endpoint_level(endpoint: &IntervalEndpoint) -> u8 {
    match endpoint {
        IntervalEndpoint::Date(d) => date_level(d),
        // Clause 10.2, listed in Annex A.5.6.
        IntervalEndpoint::Open | IntervalEndpoint::Unknown => 1,
        // Clause 10.6, listed in Annex A.6.6.
        IntervalEndpoint::OnOrBefore(_) | IntervalEndpoint::OnOrAfter(_) => 2,
    }
}

/// The conformance level a date requires, as a value: the highest among its
/// features'.
pub(crate) fn date_level(d: &Date) -> u8 {
    let year = match d.year.kind {
        YearKind::Standard {
            negative,
            digits: _,
        } => u8::from(negative),
        YearKind::Big { value: _ } => 1,
        YearKind::Exponential {
            significand: _,
            exponent: _,
        } => 2,
    };
    let significant_digits = if d.year.significant_digits.is_some() {
        2
    } else {
        0
    };
    let season = match d.month.and_then(DateField::value) {
        Some(21..=24) => 1,
        Some(25..=41) => 2,
        _ => 0,
    };
    year.max(significant_digits)
        .max(season)
        .max(mask_level(d))
        .max(qualification_level(d))
}

/// 0 = unqualified; 1 = uniform ("complete") qualification; 2 = mixed.
fn qualification_level(d: &Date) -> u8 {
    let whole = d.year.qualifier;
    if !d.any_component(Qualifier::is_qualified) {
        0
    } else if d.any_component(|q| q != whole) {
        2
    } else {
        1
    }
}

/// 0 = no X digits; 1 = one of the level 1 shapes (Annex A.5.5); 2 = any other.
fn mask_level(d: &Date) -> u8 {
    /// No digit of a month or day is an `X`.
    const WRITTEN: [bool; 2] = [false; 2];
    /// Both digits of a month or day are an `X`.
    const MASKED: [bool; 2] = [true; 2];

    let year = match d.year.kind {
        YearKind::Standard {
            digits,
            negative: _,
        } => digits.map(|digit| digit.is_none()),
        YearKind::Big { value: _ }
        | YearKind::Exponential {
            significand: _,
            exponent: _,
        } => [false; 4],
    };
    let field = |f: DateField| f.digits.map(|digit| digit.is_none());
    match (year, d.month.map(field), d.day.map(field)) {
        ([false, false, false, false], None | Some(WRITTEN), None | Some(WRITTEN)) => 0,
        // `1985-04-XX`, `1985-XX-XX`; `2004-XX`; `201X`, `20XX`.
        ([false, false, false, false], Some(WRITTEN | MASKED), Some(MASKED))
        | ([false, false, false, false], Some(MASKED), None)
        | ([false, false, _, true], None, None) => 1,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A year-precision fixture, built by the constructors themselves.
    ///
    /// # Errors
    ///
    /// Whatever the constructors refuse; every fixture here is valid.
    fn year_date(year: i64, qualifier: Qualifier) -> Result<Date, ValueError> {
        Date::new(
            Year::from_value(year)?.with_qualifier(qualifier),
            None,
            None,
        )
    }

    /// The year `text` is, by its value and by the one year it names.
    fn value_and_exact(text: &str) -> Option<(Option<i64>, Option<i64>)> {
        match Edtf::parse(text) {
            Ok(Edtf::Date(date)) => Some((date.year().value(), date.year().exact())),
            _ => None,
        }
    }

    /// A year names one year when every digit is specified and significant;
    /// `value` gives the estimate of one that does not.
    #[test]
    fn a_year_is_exact_when_every_digit_is_significant() {
        for (text, value, exact) in [
            ("1950", Some(1950), Some(1950)),
            ("-1950", Some(-1950), Some(-1950)),
            ("195X", None, None),
            ("XXXX", None, None),
            ("1950S1", Some(1950), None),
            ("1950S2", Some(1950), None),
            ("1950S3", Some(1950), None),
            ("1950S4", Some(1950), Some(1950)),
            ("-1950S2", Some(-1950), None),
            // A zero is a digit its form writes.
            ("0050S3", Some(50), None),
            ("0050S4", Some(50), Some(50)),
            ("Y17E7", Some(170_000_000), Some(170_000_000)),
            ("Y171010000S3", Some(171_010_000), None),
            ("Y171010000S9", Some(171_010_000), Some(171_010_000)),
            // The digits of an exponential year are those of its value.
            ("Y3388E2S3", Some(338_800), None),
            ("Y3388E2S6", Some(338_800), Some(338_800)),
        ] {
            assert_eq!(value_and_exact(text), Some((value, exact)), "{text}");
        }
    }

    /// A qualifier on the year alone is enough: it is the first of the
    /// three components asked, with no month or day to answer instead.
    #[test]
    fn a_year_only_qualifier_marks_the_date() {
        let uncertain = Qualifier {
            uncertain: true,
            approximate: false,
        };
        let flags = year_date(1985, uncertain).map(|d| (d.is_uncertain(), d.is_approximate()));
        assert_eq!(flags, Ok((true, false)));
    }

    /// A qualifier on the month alone is enough too, with no day after it:
    /// each component answers on its own, none needs another to agree.
    #[test]
    fn a_month_only_qualifier_marks_the_date() {
        let uncertain = Qualifier {
            uncertain: true,
            approximate: false,
        };
        let date = DateField::from_value(4).and_then(|month| {
            Date::new(
                Year::from_value(1985)?,
                Some(month.with_qualifier(uncertain)),
                None,
            )
        });
        let flags = date.map(|d| (d.is_uncertain(), d.is_approximate()));
        assert_eq!(flags, Ok((true, false)));
    }

    /// An unqualified value is not approximate.
    #[test]
    fn an_unqualified_value_is_not_approximate() {
        let flags = year_date(1985, Qualifier::default())
            .map(Edtf::Date)
            .map(|e| (e.is_approximate(), e.is_uncertain()));
        assert_eq!(flags, Ok((false, false)));
    }

    /// A month outside 1-12 holds no day: a sub-year code carrying one is
    /// refused rather than given some month's length.
    #[test]
    fn a_month_outside_1_12_holds_no_day() {
        let date = Date::new(
            Year::from_value(2001).expect("a four-digit year"),
            DateField::from_value(21).ok(),
            DateField::from_value(1).ok(),
        );
        assert_eq!(date, Err(ValueError::new(ValueError::SUB_YEAR_DAY)));
    }

    /// A `Y` year's February ends by the one leap rule.
    #[test]
    fn a_y_year_has_its_own_leap_day() {
        let leap_day = |value| {
            Date::new(
                Year::new(YearKind::Big { value })?,
                DateField::from_value(2).ok(),
                DateField::from_value(29).ok(),
            )
            .map(drop)
        };
        assert_eq!(leap_day(20_000), Ok(()));
        assert_eq!(
            leap_day(12_345),
            Err(ValueError::new(ValueError::DAY_RANGE))
        );
    }

    /// An `S` after a `Y` counts the digits of the value alone, and a masked
    /// year has no value to count.
    #[test]
    fn significant_digits_of_a_value_leave_out_leading_zeros() {
        let counted =
            |year: Result<Year, ValueError>, count| year?.with_significant_digits_of_value(count);
        let twelve = Year::from_value(12);
        let refused = Err(ValueError::new(ValueError::SIGNIFICANT_COUNT));
        assert_eq!(
            counted(twelve, 1),
            twelve.and_then(|y| y.with_significant_digits(3))
        );
        assert_eq!(counted(twelve, 0), refused);
        assert_eq!(counted(twelve, 3), refused);
        let masked = Year::new(YearKind::Standard {
            negative: false,
            digits: [None; 4],
        });
        assert_eq!(counted(masked, 1), refused);
    }
}

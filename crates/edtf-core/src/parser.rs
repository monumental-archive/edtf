// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Hand-written recursive-descent parser and validator for EDTF levels 0–2.
//!
//! Grammar and validation rules follow docs/spec-notes.md, which cites the
//! ISO 8601-1/-2:2019 sections for every production. The D-decisions are
//! implemented as resolved there.
//!
//! Every error carries the byte offset (into the original input) where the
//! problem was detected; sub-parsers receive a `base` offset so positions
//! stay absolute inside intervals, sets and date-times.

use alloc::vec::Vec;

use crate::types::{
    Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, ParseError, Qualifier, Set,
    SetElement, SetKind, SetRange, Time, TimeShift, ValueError, Year, YearKind,
};

/// Parse a whole EDTF expression, or report where it stopped being one.
pub(crate) fn parse(input: &str) -> Result<Edtf, ParseError> {
    if input.is_empty() {
        return Err(err(0, "empty input"));
    }
    if let Some(pos) = input.bytes().position(|b| !b.is_ascii()) {
        return Err(err(pos, "EDTF permits ASCII characters only"));
    }
    if let Some(pos) = input
        .bytes()
        .position(|b| b == b' ' || b.is_ascii_control())
    {
        return Err(err(pos, "whitespace is not allowed"));
    }
    if input.starts_with(['{', '[']) {
        parse_set(input)
    } else if input.contains('/') {
        parse_interval(input)
    } else if input.contains('T') {
        parse_datetime(input)
    } else {
        parse_date_at(input, 0).map(Edtf::Date)
    }
}

/// A parse error at `offset` with a fixed message.
const fn err(offset: usize, message: &'static str) -> ParseError {
    ParseError { message, offset }
}

/// Byte offset of `part` (a slice borrowed from `whole`) within `whole`.
fn offset_in(whole: &str, part: &str) -> usize {
    part.as_ptr().addr().saturating_sub(whole.as_ptr().addr())
}

/// The value of an ASCII digit; `None` for any other byte.
fn digit_value(byte: u8) -> Option<u8> {
    byte.checked_sub(b'0').filter(|value| *value <= 9)
}

// ---------------------------------------------------------------- cursor

/// A cursor over the input's bytes, carrying its offset in the original.
struct Cur<'input> {
    /// The bytes still to be scanned.
    rest: &'input [u8],
    /// Offset of the first byte of `rest` within the original input.
    pos: usize,
}

impl<'input> Cur<'input> {
    /// A cursor over `s`, whose first byte sits at `base` in the original.
    const fn new(s: &'input str, base: usize) -> Self {
        Self {
            rest: s.as_bytes(),
            pos: base,
        }
    }

    /// A parse error at the current position.
    const fn fail(&self, message: &'static str) -> ParseError {
        err(self.pos, message)
    }

    /// The next byte without consuming it.
    const fn peek(&self) -> Option<u8> {
        self.rest.first().copied()
    }

    /// Consume and return the next byte.
    fn bump(&mut self) -> Option<u8> {
        let (byte, rest) = self.rest.split_first()?;
        self.pos = self.pos.checked_add(1)?;
        self.rest = rest;
        Some(*byte)
    }

    /// Consume the next byte if it is `c`; report whether it was.
    fn eat(&mut self, c: u8) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.bump();
        }
        found
    }

    /// Whether the cursor has reached the end of its input.
    const fn eof(&self) -> bool {
        self.rest.is_empty()
    }

    /// Consume a qualifier character; without one, nothing is qualified.
    fn take_qualifier(&mut self) -> Qualifier {
        let (uncertain, approximate) = match self.peek() {
            Some(b'?') => (true, false),
            Some(b'~') => (false, true),
            Some(b'%') => (true, true),
            _ => return Qualifier::default(),
        };
        self.bump();
        Qualifier {
            uncertain,
            approximate,
        }
    }

    /// Consume the next byte if it is a digit, and return the digit's value.
    fn take_digit(&mut self) -> Option<u8> {
        let digit = self.peek().and_then(digit_value)?;
        self.bump();
        Some(digit)
    }

    /// Consume consecutive digits into an `i64`; `None` when there are none.
    fn take_number(&mut self) -> Result<Option<i64>, ParseError> {
        let start = self.pos;
        let mut number = None;
        while let Some(digit) = self.take_digit() {
            let value = number
                .unwrap_or(0_i64)
                .checked_mul(10)
                .and_then(|tens| tens.checked_add(i64::from(digit)))
                .ok_or_else(|| err(start, "number out of supported range"))?;
            number = Some(value);
        }
        Ok(number)
    }

    /// Consume two digits as one number, or refuse with `message` at the
    /// first of them.
    fn take_pair(&mut self, message: &'static str) -> Result<u8, ParseError> {
        let start = self.pos;
        self.take_digit()
            .zip(self.take_digit())
            .and_then(|(tens, ones)| tens.checked_mul(10)?.checked_add(ones))
            .ok_or_else(|| err(start, message))
    }

    /// Consume `N` characters, each a digit or `X` (`None`), or refuse with
    /// `message` at the last character read.
    fn take_masked<const N: usize>(
        &mut self,
        message: &'static str,
    ) -> Result<[Option<u8>; N], ParseError> {
        let mut slots = [None; N];
        for slot in &mut slots {
            let byte = self.bump();
            *slot = byte.and_then(digit_value);
            if slot.is_none() && byte != Some(b'X') {
                return Err(err(self.pos.saturating_sub(1), message));
            }
        }
        Ok(slots)
    }

    /// Consume an `S<digits>` significant-digit suffix onto `year`, if one is
    /// present. A missing count is a count of zero, which no year admits.
    fn take_significant_digits(&mut self, year: Year) -> Result<Year, ParseError> {
        let marker = self.pos;
        if !self.eat(b'S') {
            return Ok(year);
        }
        let count_off = self.pos;
        let count = self.take_number()?.unwrap_or(0);
        year.with_significant_digits(u32::try_from(count).unwrap_or(u32::MAX))
            .map_err(|e| {
                let masked = e.message() == ValueError::SIGNIFICANT_MASKED;
                at(e, if masked { marker } else { count_off })
            })
    }
}

// ---------------------------------------------------------------- dates

/// Parse a date whose first byte sits at `base` in the original input.
fn parse_date_at(s: &str, base: usize) -> Result<Date, ParseError> {
    // Every caller (dispatcher, interval endpoints, set elements) rejects
    // empty slices with its own message first; a graceful error beats a
    // misleading one if that invariant ever breaks.
    if s.is_empty() {
        return Err(err(base, "empty date"));
    }
    if s.starts_with('Y') {
        return parse_prefixed_year(s, base);
    }
    let mut c = Cur::new(s, base);

    // Year: optional individual qualifier, optional '-', exactly four digit/X.
    let mut year_qual = c.take_qualifier();
    let sign_off = c.pos;
    let negative = c.eat(b'-');
    let year_off = c.pos;
    let digits = c.take_masked("year must have exactly four digits (or X)")?;
    let written = Year::new(YearKind::Standard { negative, digits }).map_err(|e| {
        // A sign that makes no year is reported at the sign itself.
        let signed_zero = e.message() == ValueError::NEGATIVE_ZERO;
        at(e, if signed_zero { sign_off } else { year_off })
    })?;
    let year = c.take_significant_digits(written)?;

    // Optional trailing qualifier (group: year, or complete if year-only).
    year_qual.merge(c.take_qualifier());

    if c.eof() {
        return finish_date(
            year.with_qualifier(year_qual),
            None,
            None,
            year_off,
            year_off,
        );
    }
    if year.significant_digits().is_some() {
        return Err(c.fail(ValueError::SIGNIFICANT_YEAR_ONLY));
    }
    if !c.eat(b'-') {
        return Err(c.fail("expected '-' before month"));
    }

    // Month.
    let mut month_qual = c.take_qualifier();
    let month_off = c.pos;
    let month_digits = c.take_masked("month must be two digits (or X)")?;
    // Group qualification: applies to this component and everything left.
    let month_group = c.take_qualifier();
    month_qual.merge(month_group);
    year_qual.merge(month_group);

    if c.eof() {
        let month = field(month_digits, month_qual, month_off)?;
        return finish_date(
            year.with_qualifier(year_qual),
            Some(month),
            None,
            month_off,
            month_off,
        );
    }
    if !c.eat(b'-') {
        return Err(c.fail("expected '-' before day"));
    }

    // Day.
    let mut day_qual = c.take_qualifier();
    let day_off = c.pos;
    let day_digits = c.take_masked("day must be two digits (or X)")?;
    // Trailing qualifier after the last component = complete qualification.
    let complete = c.take_qualifier();
    day_qual.merge(complete);
    month_qual.merge(complete);
    year_qual.merge(complete);
    if !c.eof() {
        return Err(c.fail("unexpected characters after day"));
    }
    finish_date(
        year.with_qualifier(year_qual),
        Some(field(month_digits, month_qual, month_off)?),
        Some(field(day_digits, day_qual, day_off)?),
        month_off,
        day_off,
    )
}

/// The parser's error for a constructor's `e`, at `offset`.
const fn at(e: ValueError, offset: usize) -> ParseError {
    err(offset, e.message())
}

/// A month or day field of scanned digits, qualified.
fn field(
    digits: [Option<u8>; 2],
    qualifier: Qualifier,
    off: usize,
) -> Result<DateField, ParseError> {
    DateField::new(digits)
        .map(|f| f.with_qualifier(qualifier))
        .map_err(|e| at(e, off))
}

/// Build the date, placing a month error at the month and any other at the
/// day: the month's rules are asked first so their offset is the month's.
fn finish_date(
    year: Year,
    month: Option<DateField>,
    day: Option<DateField>,
    month_off: usize,
    day_off: usize,
) -> Result<Date, ParseError> {
    if let Some(m) = month {
        Date::check_month(&year, m).map_err(|e| at(e, month_off))?;
    }
    Date::new(year, month, day).map_err(|e| at(e, day_off))
}

/// `Y…` years (ISO 8601-2 §4.7.2-4.7.4): year precision only, |value| > 9999.
///
/// The year's rules, its range among them (decision D30), are the model's:
/// a written-out run too wide for `i64` and an exponent too wide for `u32`
/// are handed on as values past that range, so every way of writing too
/// large a year is the same error.
fn parse_prefixed_year(s: &str, base: usize) -> Result<Date, ParseError> {
    let mut c = Cur::new(s, base);
    c.eat(b'Y');
    let negative = c.eat(b'-');
    let value_off = c.pos;
    let out_of_range = || err(value_off, ValueError::YEAR_RANGE);
    let leading_zero = c.peek() == Some(b'0');
    let mantissa = c
        .take_number()
        .map_err(|_too_wide| out_of_range())?
        .ok_or_else(|| err(value_off, "expected digits after 'Y'"))?;
    // Leading zeros are only meaningful in four-digit years (P1 4.5); in a
    // Y-year they would also desynchronize the S-digit budget from the
    // canonical (zero-stripped) rendering (decision D20).
    if mantissa > 0 && leading_zero {
        return Err(err(
            value_off,
            "leading zeros are not allowed in Y-prefixed years",
        ));
    }
    let signed = if negative {
        mantissa.checked_neg().ok_or_else(out_of_range)?
    } else {
        mantissa
    };
    let kind = if c.eat(b'E') {
        let exp_off = c.pos;
        let exponent = c
            .take_number()
            .map_err(|_too_wide| out_of_range())?
            .ok_or_else(|| err(exp_off, "expected digits after exponent 'E'"))?;
        YearKind::Exponential {
            significand: signed,
            exponent: u32::try_from(exponent).unwrap_or(u32::MAX),
        }
    } else {
        YearKind::Big { value: signed }
    };
    let written = Year::new(kind).map_err(|e| at(e, value_off))?;
    let year = c.take_significant_digits(written)?;
    let qualifier = c.take_qualifier();
    if !c.eof() {
        return Err(c.fail(ValueError::Y_YEAR_ONLY));
    }
    Date::new(year.with_qualifier(qualifier), None, None).map_err(|e| at(e, value_off))
}

// ---------------------------------------------------------------- datetime

/// Parse a date-time expression.
fn parse_datetime(s: &str) -> Result<Edtf, ParseError> {
    // The dispatcher only routes strings containing 'T' here; a graceful
    // error beats a library panic if that invariant ever breaks.
    let Some((date_part, time_part)) = s.split_once('T') else {
        return Err(err(0, "datetime requires 'T'"));
    };
    let date = parse_plain_complete_date(date_part)?;
    let time = parse_time(time_part, offset_in(s, time_part))?;
    DateTime::new(date, time)
        .map(Edtf::DateTime)
        .map_err(|e| at(e, 0))
}

/// Date-times exist only at level 0: a plain, complete, unqualified
/// YYYY-MM-DD (Annex A.4.3).
fn parse_plain_complete_date(s: &str) -> Result<Date, ParseError> {
    let [y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2] = *s.as_bytes() else {
        return Err(err(0, "date-times require a complete YYYY-MM-DD date"));
    };
    // `None` would be an unspecified digit, so no other byte may pass as one.
    let digit = |offset: usize, byte: u8| {
        digit_value(byte)
            .map(Some)
            .ok_or_else(|| err(offset, "date-times require a plain all-digit date"))
    };
    let digits = [digit(0, y1)?, digit(1, y2)?, digit(2, y3)?, digit(3, y4)?];
    let year = Year::new(YearKind::Standard {
        negative: false,
        digits,
    })
    .map_err(|e| at(e, 0))?;
    let month = field([digit(5, m1)?, digit(6, m2)?], Qualifier::default(), 5)?;
    let day = field([digit(8, d1)?, digit(9, d2)?], Qualifier::default(), 8)?;
    finish_date(year, Some(month), Some(day), 5, 8)
}

/// Parse the time half of a date-time.
fn parse_time(s: &str, base: usize) -> Result<Time, ParseError> {
    if !matches!(s.as_bytes(), [_, _, b':', _, _, b':', _, _, ..]) {
        return Err(err(base, "time must be hh:mm:ss"));
    }
    let digits = "time components must be two digits";
    let mut c = Cur::new(s, base);
    let hour = c.take_pair(digits)?;
    c.eat(b':');
    let minute_off = c.pos;
    let minute = c.take_pair(digits)?;
    c.eat(b':');
    let second_off = c.pos;
    let second = c.take_pair(digits)?;
    let time = Time::new(hour, minute, second, None).map_err(|e| {
        let component = if e.message() == ValueError::MINUTE {
            minute_off
        } else if e.message() == ValueError::SECOND {
            second_off
        } else {
            base
        };
        at(e, component)
    })?;
    let shift = match *c.rest {
        [] => None,
        [b'Z'] => Some(TimeShift::UTC),
        _ => Some(parse_shift(c)?),
    };
    Ok(time.with_shift(shift))
}

/// Parse the numeric time-zone shift that is the rest of `c`.
fn parse_shift(mut c: Cur<'_>) -> Result<TimeShift, ParseError> {
    let sign_off = c.pos;
    let negative = c.eat(b'-');
    if !negative && !c.eat(b'+') {
        return Err(err(
            sign_off,
            "time shift must be Z, +hh, +hh:mm or negative",
        ));
    }
    let hours_only = match *c.rest {
        [_, _] => true,
        [_, _, b':', _, _] => false,
        _ => return Err(err(sign_off, "time shift must be \u{b1}hh or \u{b1}hh:mm")),
    };
    let digits = "time shift components must be two digits";
    let hours = c.take_pair(digits)?;
    c.eat(b':');
    let minutes_off = c.pos;
    let minutes = if hours_only { 0 } else { c.take_pair(digits)? };
    if minutes > 59 {
        return Err(err(minutes_off, "shift minutes must be 00-59"));
    }
    if negative && hours == 0 && minutes == 0 {
        return Err(err(sign_off, "negative zero time shift is not allowed"));
    }
    let sign = if negative { -1 } else { 1 };
    let total = i16::from(hours)
        .checked_mul(60)
        .and_then(|total| total.checked_add(i16::from(minutes)))
        .and_then(|total| total.checked_mul(sign))
        .ok_or_else(|| err(sign_off, ValueError::SHIFT_RANGE))?;
    TimeShift::offset(total, hours_only).map_err(|e| at(e, sign_off))
}

// ---------------------------------------------------------------- intervals

/// Parse an interval expression.
fn parse_interval(s: &str) -> Result<Edtf, ParseError> {
    let Some((start_str, end_str)) = s.split_once('/') else {
        return Err(err(s.len(), "interval requires '/'"));
    };
    if let Some(extra) = end_str.matches('/').next() {
        return Err(err(
            offset_in(s, extra),
            "interval must contain exactly one '/'",
        ));
    }
    let end_off = offset_in(s, end_str);
    let start = parse_endpoint(s, start_str, true)?;
    let end = parse_endpoint(s, end_str, false)?;
    Interval::new(start, end).map(Edtf::Interval).map_err(|e| {
        let misordered = e.message() == ValueError::INTERVAL_ORDER;
        at(e, if misordered { end_off } else { 0 })
    })
}

/// Parse one endpoint of the interval `whole`. A `..` on the wrong side is
/// refused here, at its text, before the date beside it is read.
fn parse_endpoint(whole: &str, s: &str, is_start: bool) -> Result<IntervalEndpoint, ParseError> {
    if s.is_empty() {
        return Ok(IntervalEndpoint::Unknown);
    }
    if s == ".." {
        return Ok(IntervalEndpoint::Open);
    }
    if let Some(date) = s.strip_prefix("..") {
        if !is_start {
            return Err(err(offset_in(whole, s), ValueError::END_ON_OR_BEFORE));
        }
        return parse_date_at(date, offset_in(whole, date)).map(IntervalEndpoint::OnOrBefore);
    }
    if let Some(date) = s.strip_suffix("..") {
        if is_start {
            // A start opens the interval, so its length is an offset in it.
            return Err(err(date.len(), ValueError::START_ON_OR_AFTER));
        }
        return parse_date_at(date, offset_in(whole, date)).map(IntervalEndpoint::OnOrAfter);
    }
    parse_date_at(s, offset_in(whole, s)).map(IntervalEndpoint::Date)
}

// ---------------------------------------------------------------- sets

/// Parse a set expression.
fn parse_set(s: &str) -> Result<Edtf, ParseError> {
    let (kind, close) = if s.starts_with('{') {
        (SetKind::AllMembers, '}')
    } else {
        (SetKind::OneMember, ']')
    };
    let Some(inner) = s
        .strip_prefix(['{', '['])
        .and_then(|rest| rest.strip_suffix(close))
    else {
        return Err(err(s.len().saturating_sub(1), "unterminated set"));
    };
    if inner.is_empty() {
        return Err(err(1, ValueError::SET_EMPTY));
    }
    if let Some(bracket) = inner.matches(['{', '}', '[', ']']).next() {
        return Err(err(offset_in(s, bracket), "sets cannot nest"));
    }
    let mut elements = Vec::new();
    for part in inner.split(',') {
        if part.is_empty() {
            return Err(err(offset_in(s, part), "empty set element"));
        }
        elements.push(parse_set_element(s, part)?);
    }
    Set::new(kind, elements)
        .map(Edtf::Set)
        .map_err(|e| at(e, 1))
}

/// Parse one element of the set `whole`, which may itself be a range.
fn parse_set_element(whole: &str, element: &str) -> Result<SetElement, ParseError> {
    let base = offset_in(whole, element);
    if element == ".." {
        return Err(err(base, "'..' alone is not a set element"));
    }
    if let Some(date) = element.strip_prefix("..") {
        return parse_date_at(date, offset_in(whole, date)).map(SetElement::OnOrBefore);
    }
    if let Some(date) = element.strip_suffix("..") {
        return parse_date_at(date, base).map(SetElement::OnOrAfter);
    }
    let Some((start, end)) = element.split_once("..") else {
        return parse_date_at(element, base).map(SetElement::Date);
    };
    let end_off = offset_in(whole, end);
    if end.contains("..") {
        return Err(err(end_off, "set element cannot contain multiple '..'"));
    }
    let from = parse_date_at(start, base)?;
    let to = parse_date_at(end, end_off)?;
    // A range of the start alone breaks only the start's own rules (D27), so
    // asking it first places those errors at the start.
    SetRange::new(from, from).map_err(|e| at(e, base))?;
    SetRange::new(from, to)
        .map(SetElement::Range)
        .map_err(|e| at(e, end_off))
}

// ------------------------------------------------------------ guard tests
//
// The parser's own callers already exclude the inputs below, so these
// defensive arms are unreachable through `parse`. They are the contract for
// misuse of the private entry points — a positioned error, never a silent
// wrong answer — and only a white-box test can pin it.

#[cfg(test)]
mod tests {
    use super::*;

    /// Every caller filters empty slices first; the fallback must still be a
    /// positioned error rather than an index panic on the first byte.
    #[test]
    fn empty_date_slice_errors_at_its_base_offset() {
        let e = parse_date_at("", 7).expect_err("the input is refused");
        assert_eq!(e.message, "empty date");
        assert_eq!(e.offset, 7);
    }

    /// A digit run too wide for `i64` is real input, not only a guard.
    ///
    /// It has to be reported at the run's first digit rather than wrap around. An
    /// `S` count keeps `take_number`'s own message; in a year the same
    /// overflow is the one year-range error (decision D30).
    #[test]
    fn an_oversized_digit_run_errors_at_the_first_digit() {
        assert_err(
            "Y17E7S99999999999999999999",
            "number out of supported range",
            6,
        );
    }

    /// An exponent is limited only by the year it produces (decision D30):
    /// a run too wide for `i64`, and one that fits `i64` but not `u32`, are
    /// both the year-range error at the year's first digit.
    #[test]
    fn an_oversized_exponent_is_the_year_range_error() {
        assert_err("Y1E99999999999999999999", "year out of supported range", 1);
        assert_err("Y1E4294967296", "year out of supported range", 1);
    }

    /// The dispatcher only routes strings containing `/` here; without one the
    /// missing second half is reported at end of input.
    #[test]
    fn interval_without_a_slash_errors_at_end_of_input() {
        let e = parse_interval("1985").expect_err("the input is refused");
        assert_eq!(e.message, "interval requires '/'");
        assert_eq!(e.offset, 4);
    }

    /// The dispatcher only routes `T`-bearing strings here; without one the
    /// split fails and the error must say so.
    #[test]
    fn datetime_without_t_errors() {
        let e = parse_datetime("1985-04-12").expect_err("the input is refused");
        assert_eq!(e.message, "datetime requires 'T'");
        assert_eq!(e.offset, 0);
    }

    /// A date-time's month and day are the date's: the same rules, the same
    /// messages, at the month and the day of the `YYYY-MM-DD` it requires.
    #[test]
    fn datetime_month_and_day_follow_the_date_rules() {
        let month = ValueError::MONTH_RANGE;
        assert_err("2020-13-01T00:00:00", month, 5);
        assert_err(
            "2020-21-01T00:00:00",
            "sub-year groupings cannot carry a day",
            8,
        );
        assert_err("2019-02-29T00:00:00", ValueError::DAY_RANGE, 8);
    }

    /// Assert `input` fails with exactly this message at exactly this offset.
    fn assert_err(input: &str, message: &str, offset: usize) {
        let e = parse(input).expect_err(input);
        assert_eq!((e.message, e.offset), (message, offset), "{input:?}");
    }

    /// A space and a control character are each refused on their own, at
    /// their own byte, before any grammar runs.
    #[test]
    fn whitespace_and_control_bytes_are_each_refused() {
        assert_err("1985-01-01 ", "whitespace is not allowed", 10);
        assert_err("1985\t", "whitespace is not allowed", 4);
    }

    /// Error offsets inside a date are absolute: each component's position is
    /// added to the slice's base, so a date that is not the whole input (an
    /// interval end, a set element) reports where it really sits.
    #[test]
    fn date_errors_are_positioned_from_the_slice_base() {
        assert_err("1985-1", "month must be two digits (or X)", 5);
        assert_err("1985/1986-1", "month must be two digits (or X)", 10);
        assert_err("-0000", "-0000 is not a valid year", 0);
        assert_err(
            "198XS2",
            "significant digits cannot combine with unspecified digits",
            4,
        );
    }

    /// A masked month or year digit admits only the completions matching its
    /// specified digit: `X4` is April alone (no 31st), and a year ending in 1
    /// is never leap while one ending in 4 can be.
    #[test]
    fn masked_digits_admit_only_matching_completions() {
        assert_err("1985-X4-31", ValueError::DAY_RANGE, 8);
        assert_err("XXX1-02-29", ValueError::DAY_RANGE, 8);
        parse("XXX4-02-29").expect("a year ending in 4 can be leap");
    }

    /// A zero, however many digits write it, breaks its own rule: it is too
    /// small a year, or no significand. Only a number above zero is refused
    /// for its leading zeros (decision D20).
    #[test]
    fn a_zero_y_year_is_not_refused_for_leading_zeros() {
        assert_err("Y0", ValueError::Y_TOO_SMALL, 1);
        assert_err("Y00", ValueError::Y_TOO_SMALL, 1);
        assert_err("Y0E5", ValueError::EXPONENT_ZERO, 1);
        assert_err(
            "Y012345",
            "leading zeros are not allowed in Y-prefixed years",
            1,
        );
    }

    /// The S-digit count must be at least 1 and within the digit count, and
    /// a missing count is refused rather than read as no suffix.
    #[test]
    fn y_year_significant_digits_beyond_the_digit_count_are_refused() {
        let msg = "significant digits exceed the year's digit count";
        assert_err("Y12345S6", msg, 7);
        assert_err("Y12345S", msg, 7);
        assert_err("Y12345S0", msg, 7);
    }

    /// Every separator of a date-time is checked, each on its own: a wrong
    /// byte in any one position is enough to refuse the shape.
    #[test]
    fn datetime_separators_are_each_required() {
        let date = "date-times require a complete YYYY-MM-DD date";
        assert_err("1985X04-12T10:00:00", date, 0);
        assert_err("1985-04X12T10:00:00", date, 0);
        assert_err("1985-04-1T10:00:00", date, 0);
        assert_err("1985-04-12T10x00:00", "time must be hh:mm:ss", 11);
        assert_err("1985-04-12T10:00x00", "time must be hh:mm:ss", 11);
        assert_err(
            "1985-04-12T10:00:00+01x30",
            "time shift must be \u{b1}hh or \u{b1}hh:mm",
            19,
        );
    }

    /// Time and shift errors sit at the offending component, counted from
    /// the start of the whole input.
    #[test]
    fn time_errors_are_positioned_at_their_component() {
        assert_err(
            "1985-04-12T10:0a:00",
            "time components must be two digits",
            14,
        );
        assert_err("1985-04-12T10:60:00", "minute must be 00-59", 14);
        assert_err("1985-04-12T10:00:61", "second must be 00-60", 17);
        assert_err(
            "1985-04-12T10:00:00+01:60",
            "shift minutes must be 00-59",
            23,
        );
        let two = "time shift components must be two digits";
        assert_err("1985-04-12T10:00:00+0a", two, 20);
        assert_err("1985-04-12T10:00:00+01:0a", two, 23);
    }

    /// Interval errors sit where the offending part starts or ends.
    #[test]
    fn interval_errors_are_positioned_at_the_offending_part() {
        assert_err("1985/1986/1987", "interval must contain exactly one '/'", 9);
        assert_err("..1985-13/1990", ValueError::MONTH_RANGE, 7);
        assert_err(
            "1985../1990",
            "'..'-suffixed date is only allowed as interval end",
            4,
        );
    }

    /// An interval may start and end on the same day: only an end strictly
    /// before the start is out of order.
    #[test]
    fn a_one_day_interval_is_in_order() {
        parse("1985-01-01/1985-01-01").expect("one day is in order");
    }

    /// `{}` is a terminated set with nothing in it, not an unterminated one.
    #[test]
    fn an_empty_set_is_refused_as_empty_not_unterminated() {
        assert_err("{}", "set must contain at least one element", 1);
        assert_err("{", "unterminated set", 0);
    }

    /// Set errors sit at the offending element or range end, counted from
    /// the start of the whole input.
    #[test]
    fn set_errors_are_positioned_at_the_offending_element() {
        assert_err("{1985,{1986}}", "sets cannot nest", 6);
        let month = ValueError::MONTH_RANGE;
        assert_err("{..1985-13}", month, 8);
        assert_err("{1980,1985..1986-13}", month, 17);
        assert_err(
            "{1980,1985..1986..1987}",
            "set element cannot contain multiple '..'",
            12,
        );
        assert_err(
            "{1980,1985..1986~}",
            "set range endpoints cannot be qualified",
            12,
        );
        assert_err(
            "{1980,1985..1986-01}",
            "set range endpoints must share precision",
            12,
        );
        assert_err(
            "{1980,1986..1985}",
            "set range end precedes range start",
            12,
        );
    }
}

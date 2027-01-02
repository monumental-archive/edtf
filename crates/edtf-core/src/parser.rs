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
//!
//! A text has a level of its own, the highest that Annex A gives among the
//! features it uses. Two spellings of one value can differ in it, so it is
//! reported beside the value ([`Read`]), which does not keep how it was
//! written.

use alloc::vec::Vec;

use crate::types::{
    Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, ParseError, Qualifier, Range,
    RangeItem, RangeOperand, RangeSpan, Set, SetElement, SetKind, Time, TimeShift, ValueError,
    Year, YearKind, date_level, endpoint_level,
};

/// What was read of a text: the level of the text, and the value.
pub(crate) struct Read<T> {
    /// The highest level among the features the text uses, as written.
    pub level: u8,
    /// The value the text denotes.
    pub value: T,
}

impl<T> Read<T> {
    /// The value in `form`, which adds no feature to the text.
    fn map<U>(self, form: fn(T) -> U) -> Read<U> {
        Read {
            level: self.level,
            value: form(self.value),
        }
    }
}

impl From<Edtf> for Read<Edtf> {
    /// A set or a range, whose every spelling is at its own level.
    fn from(value: Edtf) -> Self {
        Self {
            level: value.level(),
            value,
        }
    }
}

/// Parse a whole EDTF expression, or report where it stopped being one.
pub(crate) fn parse(input: &str) -> Result<Read<Edtf>, ParseError> {
    if input.is_empty() {
        return Err(err(0, "empty input"));
    }
    if let Some(pos) = input.bytes().position(|b| !b.is_ascii_graphic()) {
        // A character outside ASCII is reported before any whitespace.
        return Err(input.bytes().position(|b| !b.is_ascii()).map_or_else(
            || err(pos, "whitespace is not allowed"),
            |wide| err(wide, "EDTF permits ASCII characters only"),
        ));
    }
    if matches!(input.as_bytes(), [b'{' | b'[', ..]) {
        parse_set(input).map(Read::from)
    } else if let Some((start, end)) = input.split_once('/') {
        parse_interval(input, start, end).map(|read| read.map(Edtf::Interval))
    } else if input.contains("..") {
        parse_range(input).map(Read::from)
    } else if let Some((date, time)) = input.split_once('T') {
        parse_datetime(input, date, time).map(|read| read.map(Edtf::DateTime))
    } else {
        read_date(input, 0).map(|read| read.map(Edtf::Date))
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
    /// Offset of the end of `rest` within the original input. It never
    /// moves, so the position is what is left before it.
    end: usize,
}

impl<'input> Cur<'input> {
    /// A cursor over `s`, whose first byte sits at `base` in the original.
    const fn new(s: &'input str, base: usize) -> Self {
        Self {
            rest: s.as_bytes(),
            end: base.saturating_add(s.len()),
        }
    }

    /// Offset of the next byte within the original input.
    const fn pos(&self) -> usize {
        self.end.saturating_sub(self.rest.len())
    }

    /// A parse error at the current position.
    const fn fail(&self, message: &'static str) -> ParseError {
        err(self.pos(), message)
    }

    /// The next byte without consuming it.
    const fn peek(&self) -> Option<u8> {
        self.rest.first().copied()
    }

    /// Consume the next byte if it is `c`; report whether it was.
    const fn eat(&mut self, c: u8) -> bool {
        match self.rest {
            [first, rest @ ..] if *first == c => {
                self.rest = rest;
                true
            }
            _ => false,
        }
    }

    /// Whether the cursor has reached the end of its input.
    const fn eof(&self) -> bool {
        self.rest.is_empty()
    }

    /// Consume a qualifier character; without one, nothing is qualified.
    fn take_qualifier(&mut self) -> Qualifier {
        let (uncertain, approximate, rest) = match self.rest {
            [b'?', rest @ ..] => (true, false, rest),
            [b'~', rest @ ..] => (false, true, rest),
            [b'%', rest @ ..] => (true, true, rest),
            _ => return Qualifier::default(),
        };
        self.rest = rest;
        Qualifier {
            uncertain,
            approximate,
        }
    }

    /// Consume the next byte if it is a digit, and return the digit's value.
    fn take_digit(&mut self) -> Option<u8> {
        let (byte, rest) = self.rest.split_first()?;
        let digit = digit_value(*byte)?;
        self.rest = rest;
        Some(digit)
    }

    /// Consume consecutive digits into an `i64`; `None` when there are none.
    fn take_number(&mut self) -> Result<Option<i64>, ParseError> {
        let start = self.pos();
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
        let start = self.pos();
        self.take_digit()
            .zip(self.take_digit())
            .and_then(|(tens, ones)| tens.checked_mul(10)?.checked_add(ones))
            .ok_or_else(|| err(start, message))
    }

    /// Consume `N` characters, each a digit or `X` (`None`), or refuse with
    /// `message` at the first that is neither, or at the last character of
    /// an input that ends before it has `N`.
    fn take_masked<const N: usize>(
        &mut self,
        message: &'static str,
    ) -> Result<[Option<u8>; N], ParseError> {
        let mut slots = [None; N];
        for slot in &mut slots {
            *slot = self.take_digit();
            if slot.is_none() && !self.eat(b'X') {
                let last = self.end.saturating_sub(1);
                return Err(err(self.pos().min(last), message));
            }
        }
        Ok(slots)
    }

    /// Refuse a zero where the digits of `[i]` start: it is a positive
    /// integer (ISO 8601-2 §4.4.2, §4.4.3), and zeros lead one in the explicit
    /// forms alone (§4.3.2, decision D20).
    const fn refuse_zero(&self) -> Result<(), ParseError> {
        if matches!(self.peek(), Some(b'0')) {
            return Err(self.fail(
                "the number after 'Y', 'E' or 'S' must be positive and have no leading zeros",
            ));
        }
        Ok(())
    }

    /// Consume a year in any of its forms, unqualified, and answer the level
    /// of its letters too, which its value does not keep: a `Y` is level 1
    /// (Annex A.5.2) and an `E` after it level 2 (A.6.2).
    fn take_year(&mut self) -> Result<(Year, u8), ParseError> {
        if self.eat(b'Y') {
            self.take_prefixed_year()
        } else {
            self.take_four_digit_year().map(|year| (year, 0))
        }
    }

    /// Consume a year of four digits, each of which may be `X`, its sign and
    /// its significant digits.
    fn take_four_digit_year(&mut self) -> Result<Year, ParseError> {
        let sign_off = self.pos();
        let negative = self.eat(b'-');
        let year_off = self.pos();
        let digits = self.take_masked("year must have exactly four digits (or X)")?;
        let year = Year::new(YearKind::Standard { negative, digits }).map_err(|e| {
            // A sign that makes no year is reported at the sign itself.
            let signed_zero = e.message() == ValueError::NEGATIVE_ZERO;
            at(e, if signed_zero { sign_off } else { year_off })
        })?;
        self.take_significant_digits(year, Year::with_significant_digits)
    }

    /// Consume the rest of a `Y…` year, after its `Y` (ISO 8601-2
    /// §4.7.2-4.7.4), and answer the level of its letters.
    ///
    /// The year's range (decision D30) is the model's: a written-out run too
    /// wide for `i64` and an exponent too wide for `u32` are handed on as
    /// values past that range, so every way of writing too large a year is
    /// the same error.
    fn take_prefixed_year(&mut self) -> Result<(Year, u8), ParseError> {
        let negative = self.eat(b'-');
        let value_off = self.pos();
        let out_of_range = || err(value_off, ValueError::YEAR_RANGE);
        self.refuse_zero()?;
        let magnitude = self
            .take_number()
            .map_err(|_too_wide| out_of_range())?
            .ok_or_else(|| err(value_off, "expected digits after 'Y'"))?;
        let signed = if negative {
            // The negative of an `i64` above zero is one too.
            magnitude.saturating_neg()
        } else {
            magnitude
        };
        let (kind, level) = if self.eat(b'E') {
            let exponent_off = self.pos();
            self.refuse_zero()?;
            let exponent = self
                .take_number()
                .map_err(|_too_wide| out_of_range())?
                .ok_or_else(|| err(exponent_off, "expected digits after exponent 'E'"))?;
            let kind = YearKind::Exponential {
                significand: signed,
                exponent: u32::try_from(exponent).unwrap_or(u32::MAX),
            };
            (kind, 2)
        } else {
            (YearKind::Big { value: signed }, 1)
        };
        let year = Year::new(kind).map_err(|e| at(e, value_off))?;
        self.take_significant_digits(year, Year::with_significant_digits_of_value)
            .map(|counted| (counted, level))
    }

    /// Consume an `S<digits>` suffix, if one is present, and give `year` the
    /// count by `counted`. A missing count is a count of zero, which no year
    /// admits.
    fn take_significant_digits(
        &mut self,
        year: Year,
        counted: fn(Year, u32) -> Result<Year, ValueError>,
    ) -> Result<Year, ParseError> {
        let marker = self.pos();
        if !self.eat(b'S') {
            return Ok(year);
        }
        let count_off = self.pos();
        self.refuse_zero()?;
        let count = self.take_number()?.unwrap_or(0);
        counted(year, u32::try_from(count).unwrap_or(u32::MAX)).map_err(|e| {
            let masked = e.message() == ValueError::SIGNIFICANT_MASKED;
            at(e, if masked { marker } else { count_off })
        })
    }
}

// ---------------------------------------------------------------- dates

/// Parse a date of a set or of range notation, which are level 2 however
/// their dates are written.
fn parse_date_at(s: &str, base: usize) -> Result<Date, ParseError> {
    read_date(s, base).map(|read| read.value)
}

/// Read a date whose first byte sits at `base` in the original input.
fn read_date(s: &str, base: usize) -> Result<Read<Date>, ParseError> {
    // Every caller (dispatcher, interval endpoints, list elements) rejects
    // empty slices with its own message first; a graceful error beats a
    // misleading one if that invariant ever breaks.
    if s.is_empty() {
        return Err(err(base, "empty date"));
    }
    let mut c = Cur::new(s, base);

    // Year: optional individual qualifier, then any form of the year.
    let year_own = c.take_qualifier();
    let year_off = c.pos();
    let (year, lettered) = c.take_year()?;

    // Optional trailing qualifier (group: year, or complete if year-only).
    let year_group = c.take_qualifier();
    let mut year_qual = year_own;
    year_qual.merge(year_group);

    if c.eof() {
        return finish_date(
            year.with_qualifier(year_qual),
            None,
            None,
            year_off,
            year_off,
        )
        .map(|date| as_written(date, lettered, &[year_own]));
    }
    if !c.eat(b'-') {
        return Err(c.fail("expected '-' before month"));
    }

    // Month.
    let month_own = c.take_qualifier();
    let month_off = c.pos();
    let month_digits = c.take_masked("month must be two digits (or X)")?;
    // Group qualification: applies to this component and everything left.
    let month_group = c.take_qualifier();
    let mut month_qual = month_own;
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
        )
        .map(|date| as_written(date, lettered, &[year_own, year_group, month_own]));
    }
    if !c.eat(b'-') {
        return Err(c.fail("expected '-' before day"));
    }

    // Day.
    let day_own = c.take_qualifier();
    let day_off = c.pos();
    let day_digits = c.take_masked("day must be two digits (or X)")?;
    // Trailing qualifier after the last component = complete qualification.
    let complete = c.take_qualifier();
    let mut day_qual = day_own;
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
    .map(|date| {
        let in_parts = [year_own, year_group, month_own, month_group, day_own];
        as_written(date, lettered, &in_parts)
    })
}

/// A date and the level of its text, whose year's letters are at level
/// `lettered` and whose qualifiers of a part of the date are `in_parts`: every
/// one but the last, when that stands at the right end.
///
/// Group and individual qualification are level 2 (ISO 8601-2 §8.4.4, §8.4.5;
/// Annex A.6.6), also where they say what complete qualification can, and a
/// `Y` is a feature of a text whose value four digits write. Every other
/// feature of the text is one of the value.
fn as_written(date: Date, lettered: u8, in_parts: &[Qualifier]) -> Read<Date> {
    let level = if in_parts.iter().any(|q| q.is_qualified()) {
        2
    } else {
        date_level(&date).max(lettered)
    };
    Read { level, value: date }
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
/// day: [`Date::new`] asks the month's rules first, so a refused date whose
/// month breaks one was refused for it.
fn finish_date(
    year: Year,
    month: Option<DateField>,
    day: Option<DateField>,
    month_off: usize,
    day_off: usize,
) -> Result<Date, ParseError> {
    Date::new(year, month, day).map_err(|e| {
        let month_refused = month.is_some_and(|m| Date::check_month(m).is_err());
        at(e, if month_refused { month_off } else { day_off })
    })
}

// ---------------------------------------------------------------- datetime

/// Parse a date-time of `whole` from the parts beside its first `T`. Its
/// date is read as any date is, and what of one a date-time does not take is
/// the model's rule, refused at the date (Annex A.4.3).
fn parse_datetime(
    whole: &str,
    date_part: &str,
    time_part: &str,
) -> Result<Read<DateTime>, ParseError> {
    let base = offset_in(whole, date_part);
    let Read { level, value: date } = read_date(date_part, base)?;
    let time = parse_time(time_part, offset_in(whole, time_part))?;
    let value = DateTime::new(date, time).map_err(|e| at(e, base))?;
    Ok(Read { level, value })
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
    let minute_off = c.pos();
    let minute = c.take_pair(digits)?;
    c.eat(b':');
    let second_off = c.pos();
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
    time.with_shift(shift).map_err(|e| at(e, second_off))
}

/// Parse the numeric time-zone shift that is the rest of `c`.
fn parse_shift(mut c: Cur<'_>) -> Result<TimeShift, ParseError> {
    let sign_off = c.pos();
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
    let hours_off = c.pos();
    let hours = c.take_pair(digits)?;
    c.eat(b':');
    let minutes_off = c.pos();
    let minutes = if hours_only { 0 } else { c.take_pair(digits)? };
    if minutes > 59 {
        return Err(err(minutes_off, ValueError::MINUTE));
    }
    if negative && hours == 0 && minutes == 0 {
        return Err(err(sign_off, "negative zero time shift is not allowed"));
    }
    // Two digits of hours are at most 99, so no step here saturates.
    let magnitude = i16::from(hours)
        .saturating_mul(60)
        .saturating_add(i16::from(minutes));
    let total = if negative {
        magnitude.saturating_neg()
    } else {
        magnitude
    };
    TimeShift::offset(total, hours_only).map_err(|e| at(e, hours_off))
}

// ---------------------------------------------------------------- intervals

/// Parse an interval of `whole` from the parts beside its first `/`. Its text
/// is at the higher level of its two ends' (D16).
fn parse_interval(
    whole: &str,
    start_str: &str,
    end_str: &str,
) -> Result<Read<Interval>, ParseError> {
    if let Some(extra) = end_str.matches('/').next() {
        return Err(err(
            offset_in(whole, extra),
            "interval must contain exactly one '/'",
        ));
    }
    let start = parse_endpoint(whole, start_str, true)?;
    let end = parse_endpoint(whole, end_str, false)?;
    let value = Interval::new(start.value, end.value).map_err(|e| {
        let misordered = e.message() == ValueError::INTERVAL_ORDER;
        let refused = if misordered { end_str } else { start_str };
        at(e, offset_in(whole, refused))
    })?;
    Ok(Read {
        level: start.level.max(end.level),
        value,
    })
}

/// Parse one endpoint of the interval `whole`. A `..` on the wrong side is
/// refused here, at its text, before the date beside it is read.
fn parse_endpoint(
    whole: &str,
    s: &str,
    is_start: bool,
) -> Result<Read<IntervalEndpoint>, ParseError> {
    // An end is at the level of its date's text, or of its own form if higher.
    let end = |value: IntervalEndpoint, date_text: u8| Read {
        level: endpoint_level(&value).max(date_text),
        value,
    };
    if s.is_empty() {
        return Ok(end(IntervalEndpoint::Unknown, 0));
    }
    if s == ".." {
        return Ok(end(IntervalEndpoint::Open, 0));
    }
    if let Some(date) = s.strip_prefix("..") {
        if !is_start {
            return Err(err(offset_in(whole, s), ValueError::END_ON_OR_BEFORE));
        }
        return read_date(date, offset_in(whole, date))
            .map(|read| end(IntervalEndpoint::OnOrBefore(read.value), read.level));
    }
    if let Some(date) = s.strip_suffix("..") {
        let base = offset_in(whole, date);
        if is_start {
            let dots = base.saturating_add(date.len());
            return Err(err(dots, ValueError::START_ON_OR_AFTER));
        }
        return read_date(date, base)
            .map(|read| end(IntervalEndpoint::OnOrAfter(read.value), read.level));
    }
    read_date(s, offset_in(whole, s))
        .map(|read| end(IntervalEndpoint::Date(read.value), read.level))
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
    let elements = parse_list(s, inner, parse_set_element)?;
    Set::new(kind, elements)
        .map(Edtf::Set)
        .map_err(|e| at(e, 1))
}

/// Parse range notation with no bracket around it. Every item is one of the
/// three forms of ISO 8601-2 §6.3, so a plain date among them is refused.
fn parse_range(s: &str) -> Result<Edtf, ParseError> {
    let items = parse_list(s, s, |whole, element| {
        parse_range_item(whole, element)?.ok_or_else(|| {
            let message = "a date in a range needs a '..' before or after it";
            err(offset_in(whole, element), message)
        })
    })?;
    Range::new(items).map(Edtf::Range).map_err(|e| at(e, 0))
}

/// Parse each part of `list`, a comma-separated slice of `whole`, as one
/// element of it.
fn parse_list<T>(
    whole: &str,
    list: &str,
    parse_element: fn(&str, &str) -> Result<T, ParseError>,
) -> Result<Vec<T>, ParseError> {
    list.split(',')
        .map(|part| {
            if part.is_empty() {
                return Err(err(offset_in(whole, part), "empty element"));
            }
            parse_element(whole, part)
        })
        .collect()
}

/// Parse one element of the set `whole`: a date, a date-time or an interval,
/// each as it is read on its own (D9), or range notation.
///
/// An element that holds a solidus is an interval, so a `..` in it belongs
/// to its endpoint (ISO 8601-2 §10.6).
fn parse_set_element(whole: &str, element: &str) -> Result<SetElement, ParseError> {
    if let Some((start, end)) = element.split_once('/') {
        parse_interval(whole, start, end).map(|read| SetElement::Interval(read.value))
    } else if let Some(item) = parse_range_item(whole, element)? {
        Ok(SetElement::Range(item))
    } else if let Some((date, time)) = element.split_once('T') {
        parse_datetime(whole, date, time).map(|read| SetElement::DateTime(read.value))
    } else {
        parse_date_at(element, offset_in(whole, element)).map(SetElement::Date)
    }
}

/// Parse one element of `whole` as range notation (ISO 8601-2 §6.3), or
/// answer `None` for an element that holds no `..`.
fn parse_range_item(whole: &str, element: &str) -> Result<Option<RangeItem>, ParseError> {
    let Some((start, end)) = element.split_once("..") else {
        return Ok(None);
    };
    let base = offset_in(whole, element);
    let end_off = offset_in(whole, end);
    let item = match (start, end) {
        ("", "") => return Err(err(base, "'..' alone is not an element")),
        ("", operand) => RangeItem::OnOrBefore(parse_operand(whole, operand)?),
        (operand, "") => RangeItem::OnOrAfter(parse_operand(whole, operand)?),
        _ if end.contains("..") => {
            return Err(err(end_off, "an element cannot contain multiple '..'"));
        }
        _ => {
            let (from, to) = (parse_operand(whole, start)?, parse_operand(whole, end)?);
            RangeItem::Between(RangeSpan::new(from, to).map_err(|e| at(e, end_off))?)
        }
    };
    Ok(Some(item))
}

/// Parse what a `..` of `whole` applies to: a date or a date-time, each as
/// it is read on its own (ISO 8601-2 §6.3, §3.2.2).
fn parse_operand(whole: &str, operand: &str) -> Result<RangeOperand, ParseError> {
    if let Some((date, time)) = operand.split_once('T') {
        parse_datetime(whole, date, time).map(|read| RangeOperand::DateTime(read.value))
    } else {
        parse_date_at(operand, offset_in(whole, operand)).map(RangeOperand::Date)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every caller refuses an empty slice first, with its own message, so
    /// no input reaches this arm: it is the contract for misuse of the
    /// private function, a positioned error and never a silent wrong answer.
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

    /// An error of a date-time's date sits where it does in the date alone,
    /// and a date that no date-time takes is refused at its start.
    #[test]
    fn a_datetime_reads_its_date_as_a_date() {
        assert_err("-0000-01-01T00:00:00", ValueError::NEGATIVE_ZERO, 0);
        assert_err("-1985-13-01T00:00:00", ValueError::MONTH_RANGE, 6);
        assert_err("-0003-02-29T00:00:00", ValueError::DAY_RANGE, 9);
        assert_err("Y12345-13-01T00:00:00", ValueError::MONTH_RANGE, 7);
        for input in [
            "-01XX-01-01T00:00:00",
            "1985-04-XXT00:00:00",
            "1985-04-12?T00:00:00",
            "1985-04T00:00:00",
            "1985T00:00:00",
        ] {
            assert_err(input, ValueError::DATETIME_DATE, 0);
        }
    }

    /// Assert `input` fails with exactly this message at exactly this offset.
    fn assert_err(input: &str, message: &str, offset: usize) {
        let e = Edtf::parse(input).expect_err(input);
        assert_eq!((e.message, e.offset), (message, offset), "{input:?}");
    }

    /// A space and a control character are each refused on their own, at
    /// their own byte, before any grammar runs.
    #[test]
    fn whitespace_and_control_bytes_are_each_refused() {
        assert_err("1985-01-01 ", "whitespace is not allowed", 10);
        assert_err("1985\t", "whitespace is not allowed", 4);
    }

    /// A character outside ASCII is reported where it stands, and before a
    /// space, on whichever side of it the space is.
    #[test]
    fn a_character_outside_ascii_is_reported_before_whitespace() {
        let ascii = "EDTF permits ASCII characters only";
        assert_err("1985\u{e9}", ascii, 4);
        assert_err("19 5\u{e9}", ascii, 4);
        assert_err("19\u{e9}5 ", ascii, 2);
    }

    /// A character that is neither a digit nor `X` is reported where it
    /// stands, and an input that ends too soon at its last character.
    #[test]
    fn a_short_or_foreign_component_is_reported_at_its_character() {
        let year = "year must have exactly four digits (or X)";
        assert_err("a985", year, 0);
        assert_err("19a5", year, 2);
        assert_err("198", year, 2);
        assert_err("-", year, 0);
        assert_err("1985-0a", "month must be two digits (or X)", 6);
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
        Edtf::parse("XXX4-02-29").expect("a year ending in 4 can be leap");
    }

    /// A masked month matches a calendar month (D14) for any ones digit, and
    /// for a tens digit of 0 or 1 only.
    #[test]
    fn a_masked_month_needs_a_calendar_tens_digit() {
        for month in ["0X", "1X", "X0", "X9", "XX"] {
            let input = ["1985-", month].concat();
            Edtf::parse(&input).expect(&input);
        }
        assert_err("1985-2X", ValueError::MONTH_MASK, 5);
        assert_err("1985-9X", ValueError::MONTH_MASK, 5);
    }

    /// The number after each letter is a positive integer that no zero leads
    /// (decision D20), and a zero is refused where it stands.
    #[test]
    fn a_zero_is_refused_where_a_number_starts() {
        let positive =
            "the number after 'Y', 'E' or 'S' must be positive and have no leading zeros";
        for (input, offset) in [
            ("Y0", 1),
            ("Y-0", 2),
            ("Y0E5", 1),
            ("Y012345", 1),
            ("Y17000E0", 7),
            ("Y17E07", 4),
            ("Y12345S0", 7),
            ("1950S02", 5),
        ] {
            assert_err(input, positive, offset);
        }
        assert_err("Y", "expected digits after 'Y'", 1);
        assert_err("Y17E", "expected digits after exponent 'E'", 4);
    }

    /// A component after a year of any form is positioned after that form.
    #[test]
    fn a_component_after_a_long_year_is_positioned_after_it() {
        assert_err("Y12345-13", ValueError::MONTH_RANGE, 7);
        assert_err("?Y12345-02-30", ValueError::DAY_RANGE, 11);
        assert_err("1900S4-02-29", ValueError::DAY_RANGE, 10);
        assert_err("Y12345x", "expected '-' before month", 6);
    }

    /// The S-digit count is within the digits of the value, whatever digits
    /// its canonical form adds, and a missing count is refused rather than
    /// read as no suffix.
    #[test]
    fn y_year_significant_digits_beyond_the_digit_count_are_refused() {
        let msg = "significant digits exceed the year's digit count";
        assert_err("Y12345S6", msg, 7);
        assert_err("Y12345S", msg, 7);
        assert_err("Y12S3", msg, 4);
    }

    /// Every separator of a date-time is checked, each on its own: a wrong
    /// byte in any one position is enough to refuse the shape.
    #[test]
    fn datetime_separators_are_each_required() {
        assert_err("1985X04-12T10:00:00", "expected '-' before month", 4);
        assert_err("1985-04X12T10:00:00", "expected '-' before day", 7);
        assert_err("1985-04-1T10:00:00", "day must be two digits (or X)", 8);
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
        assert_err("1985-04-12T10:00:60Z", ValueError::LEAP_SECOND, 17);
        assert_err("1985-04-12T10:00:60+01", ValueError::LEAP_SECOND, 17);
        assert_err("1985-04-12T10:00:00+01:60", "minute must be 00-59", 23);
        let hour = "hour must be 00-23 (24 is not allowed)";
        assert_err("1985-04-12T10:00:00+24", hour, 20);
        assert_err("1985-04-12T10:00:00+24:00", hour, 20);
        assert_err("1985-04-12T10:00:00-99:59", hour, 20);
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
        Edtf::parse("1985-01-01/1985-01-01").expect("one day is in order");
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
            "an element cannot contain multiple '..'",
            12,
        );
        assert_err("{1980,1985-13..1986}", month, 11);
        assert_err("{1980,1985..1986-04-12T24:00:00}", ValueError::HOUR, 23);
        assert_err("{1980,..1985-04-12T24:00:00}", ValueError::HOUR, 19);
        assert_err("{1980,1985-13-12T10:00:00..}", month, 11);
        assert_err("{1980,1986..1985}", "range end precedes range start", 12);
    }

    /// An interval and a date-time are read inside a set as they are on
    /// their own (D9), and each of their errors is counted from the start of
    /// the whole input.
    #[test]
    fn errors_in_a_member_are_positioned_in_the_whole_input() {
        let month = ValueError::MONTH_RANGE;
        assert_err("{1980,1985-13/1990}", month, 11);
        assert_err("{1980,1985/1990-13}", month, 16);
        assert_err("{1980,1990/1985}", ValueError::INTERVAL_ORDER, 11);
        assert_err("{1980,../..}", ValueError::INTERVAL_UNDATED, 6);
        assert_err("{1980,1985../1990}", ValueError::START_ON_OR_AFTER, 10);
        assert_err("{1980,1985/..1990}", ValueError::END_ON_OR_BEFORE, 11);
        assert_err(
            "{1980,1985/1990/1995}",
            "interval must contain exactly one '/'",
            15,
        );
        let date_time = ValueError::DATETIME_DATE;
        assert_err("{1980,1985-04T10:00:00}", date_time, 6);
        assert_err("{1980,19X5-04-12T10:00:00}", date_time, 6);
        assert_err("{1980,1985-13-12T10:00:00}", month, 11);
        assert_err("{1980,1985-04-31T10:00:00}", ValueError::DAY_RANGE, 14);
        // A sign moves every component after it, and is where `-0000` sits.
        assert_err("{1980,-1985-13-12T10:00:00}", month, 12);
        assert_err("{1980,-0000-04-12T10:00:00}", ValueError::NEGATIVE_ZERO, 6);
        assert_err("{1980,1985-04-12T24:00:00}", ValueError::HOUR, 17);
    }
}

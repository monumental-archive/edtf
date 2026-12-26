// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Canonical formatting: `Display` renders every expression in the
//! spec-preferred form (ISO 8601-2 §8.2.4 — complete qualification over
//! group, group over individual, no redundant qualifiers).
//!
//! Round-trip property: for any valid input, `parse(format(parse(input)))`
//! yields a semantically identical value; spellings that mean the same
//! thing (`?2004-?06-?11` vs `2004-06-11?`) normalize to one form.

use alloc::vec::Vec;
use core::{
    fmt::{self, Display, Formatter, Write as _},
    iter,
};

use crate::types::{
    Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, Qualifier, Set, SetElement,
    SetKind, Time, Year, YearKind,
};

impl Display for Edtf {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Date(d) => d.fmt(f),
            Self::DateTime(dt) => dt.fmt(f),
            Self::Interval(iv) => iv.fmt(f),
            Self::Set(s) => s.fmt(f),
        }
    }
}

/// The single character EDTF writes for a qualifier (`?`, `~`, `%`), or
/// `None` for no qualification.
const fn qual_symbol(q: Qualifier) -> Option<char> {
    match (q.uncertain, q.approximate) {
        (true, true) => Some('%'),
        (true, false) => Some('?'),
        (false, true) => Some('~'),
        (false, false) => None,
    }
}

/// The qualifier's symbol, or nothing for no qualification.
fn write_qualifier(f: &mut Formatter<'_>, q: Qualifier) -> fmt::Result {
    qual_symbol(q).map_or(Ok(()), |symbol| f.write_char(symbol))
}

/// One hyphen-separated part of a date, without its qualifier.
enum Part<'date> {
    /// The year, in the form it was written.
    Year(&'date Year),
    /// The month or the day.
    Field(DateField),
}

impl Display for Part<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Year(year) => write_year(f, year),
            Self::Field(field) => write_digits(f, &field.digits()),
        }
    }
}

/// The year's digits in the form the level requires, without its qualifier.
fn write_year(f: &mut Formatter<'_>, year: &Year) -> fmt::Result {
    match year.kind() {
        YearKind::Standard { negative, digits } => {
            if negative {
                f.write_char('-')?;
            }
            write_digits(f, &digits)?;
        }
        YearKind::Big { value } => write!(f, "Y{value}")?,
        YearKind::Exponential {
            significand,
            exponent,
        } => write!(f, "Y{significand}E{exponent}")?,
    }
    if let Some(count) = year.significant_digits() {
        write!(f, "S{count}")?;
    }
    Ok(())
}

/// Each digit in turn, with `X` in every masked position.
fn write_digits(f: &mut Formatter<'_>, digits: &[Option<u8>]) -> fmt::Result {
    digits.iter().try_for_each(|digit| match digit {
        Some(value) => write!(f, "{value}"),
        None => f.write_char('X'),
    })
}

/// Index of the last leading part sharing the year's qualifier `q0` — the
/// reach of one group marker. The first part is the year itself, so a
/// uniformly qualified date's marker reaches its last part.
fn qualified_prefix_end<T>(parts: &[(T, Qualifier)], q0: Qualifier) -> usize {
    parts.iter().skip(1).take_while(|(_, q)| *q == q0).count()
}

impl Display for Date {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let year = self.year();
        let q0 = year.qualifier();
        let fields = [self.month(), self.day()].into_iter().flatten();
        let parts: Vec<(Part<'_>, Qualifier)> = iter::once((Part::Year(&year), q0))
            .chain(fields.map(|field| (Part::Field(field), field.qualifier())))
            .collect();

        // The longest prefix sharing the year's qualifier takes one group
        // marker after it; each part beyond it takes its own, on its left.
        // A uniformly qualified date's prefix spans every part, so it gets
        // one trailing symbol; an unqualified part gets none.
        let prefix_end = qualified_prefix_end(&parts, q0);
        for (i, (part, q)) in parts.iter().enumerate() {
            if i > 0 {
                f.write_char('-')?;
            }
            if i > prefix_end {
                write_qualifier(f, *q)?;
            }
            part.fmt(f)?;
            if i == prefix_end {
                write_qualifier(f, q0)?;
            }
        }
        Ok(())
    }
}

impl Display for Time {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}",
            self.hour(),
            self.minute(),
            self.second()
        )?;
        let Some(shift) = self.shift() else {
            return Ok(());
        };
        let Some(minutes) = shift.minutes() else {
            return f.write_char('Z');
        };
        let sign = if minutes < 0 { '-' } else { '+' };
        let mag = minutes.unsigned_abs();
        let (h, m) = (mag / 60, mag % 60);
        // An hours-only shift is a whole number of hours (`TimeShift::offset`).
        if shift.hours_only() {
            write!(f, "{sign}{h:02}")
        } else {
            write!(f, "{sign}{h:02}:{m:02}")
        }
    }
}

impl Display for DateTime {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}T{}", self.date(), self.time())
    }
}

impl Display for Interval {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        fn endpoint(f: &mut Formatter<'_>, e: &IntervalEndpoint) -> fmt::Result {
            match e {
                IntervalEndpoint::Unknown => Ok(()),
                IntervalEndpoint::Open => f.write_str(".."),
                IntervalEndpoint::Date(d) => d.fmt(f),
                IntervalEndpoint::OnOrBefore(d) => write!(f, "..{d}"),
                IntervalEndpoint::OnOrAfter(d) => write!(f, "{d}.."),
            }
        }
        endpoint(f, &self.start())?;
        f.write_char('/')?;
        endpoint(f, &self.end())
    }
}

impl Display for Set {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let (open, close) = match self.kind() {
            SetKind::AllMembers => ('{', '}'),
            SetKind::OneMember => ('[', ']'),
        };
        f.write_char(open)?;
        for (i, e) in self.elements().iter().enumerate() {
            if i > 0 {
                f.write_char(',')?;
            }
            match e {
                SetElement::Date(d) => d.fmt(f)?,
                SetElement::OnOrBefore(d) => write!(f, "..{d}")?,
                SetElement::OnOrAfter(d) => write!(f, "{d}..")?,
                SetElement::Range(r) => write!(f, "{}..{}", r.start(), r.end())?,
            }
        }
        f.write_char(close)
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String};

    use super::*;

    const UNCERTAIN: Qualifier = Qualifier {
        uncertain: true,
        approximate: false,
    };

    /// `qual_symbol` has no symbol for "no qualification", so an unqualified
    /// part can put no character in the output.
    #[test]
    fn unqualified_has_no_symbol() {
        assert_eq!(qual_symbol(Qualifier::default()), None);
    }

    /// The prefix scan's length guard: parts that all share `q0` walk to the
    /// last index instead of indexing past the end. `Display for Date` hands
    /// it such a slice for every uniformly qualified date.
    #[test]
    fn prefix_scan_stops_at_the_final_part() {
        let uniform = [
            (String::from("2004"), UNCERTAIN),
            (String::from("06"), UNCERTAIN),
            (String::from("11"), UNCERTAIN),
        ];
        assert_eq!(qualified_prefix_end(&uniform, UNCERTAIN), 2);

        // A mixed shape, for contrast: the scan stops before the day.
        let mixed = [
            (String::from("2004"), UNCERTAIN),
            (String::from("06"), UNCERTAIN),
            (String::from("11"), Qualifier::default()),
        ];
        assert_eq!(qualified_prefix_end(&mixed, UNCERTAIN), 1);
    }

    /// A date whose every part carries the same qualifier renders as its
    /// plain body followed by one trailing symbol, or by nothing when
    /// unqualified: four qualifier states over the three date shapes.
    #[test]
    fn uniform_dates_render_one_trailing_qualifier() {
        let states = [
            (Qualifier::default(), ""),
            (UNCERTAIN, "?"),
            (
                Qualifier {
                    uncertain: false,
                    approximate: true,
                },
                "~",
            ),
            (
                Qualifier {
                    uncertain: true,
                    approximate: true,
                },
                "%",
            ),
        ];
        let year = Year::from_value(2004);
        let month = DateField::from_value(6).ok();
        let day = DateField::from_value(11).ok();
        for (q, symbol) in states {
            let shapes = [
                (None, None, "2004"),
                (month, None, "2004-06"),
                (month, day, "2004-06-11"),
            ];
            for (m, d, body) in shapes {
                let rendered = year
                    .and_then(|y| Date::new(y, m, d))
                    .map(|date| format!("{}", date.qualified(q)));
                assert_eq!(rendered, Ok(format!("{body}{symbol}")));
            }
        }
    }
}

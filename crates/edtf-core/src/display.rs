// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Canonical formatting: `Display` renders every expression in the
//! spec-preferred form (ISO 8601-2 §8.2.4 — the fewest qualification
//! characters, complete qualification over group, group over individual, no
//! redundant qualifiers; spec-notes section 4.5 has the order).
//!
//! Round-trip property: for any valid input, `parse(format(parse(input)))`
//! yields a semantically identical value; spellings that mean the same
//! thing (`?2004-?06-?11` vs `2004-06-11?`) normalize to one form.

use core::fmt::{self, Display, Formatter, Write as _};

use crate::types::{
    Date, DateTime, Edtf, Interval, IntervalEndpoint, Qualifier, Range, RangeItem, RangeOperand,
    Set, SetElement, SetKind, Time, Year, YearKind,
};

impl Display for Edtf {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Date(d) => d.fmt(f),
            Self::DateTime(dt) => dt.fmt(f),
            Self::Interval(iv) => iv.fmt(f),
            Self::Set(s) => s.fmt(f),
            Self::Range(r) => r.fmt(f),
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

/// What `q` says that `other` does not.
const fn without(q: Qualifier, other: Qualifier) -> Qualifier {
    Qualifier {
        uncertain: q.uncertain && !other.uncertain,
        approximate: q.approximate && !other.approximate,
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
    digits.iter().try_for_each(|digit| {
        f.write_char(digit.map_or('X', |value| char::from(b'0'.saturating_add(value))))
    })
}

impl Display for Date {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // 8.2.4 is met by each property, uncertain and approximate, on its
        // own. The components from the year on that all carry it take one
        // marker, after the last of them; each later one that carries it
        // takes its own, on its left. Where both properties have a marker
        // in one place, `%` is the two together.
        let year = self.year();
        let mut run = year.qualifier();
        write_year(f, &year)?;
        for field in [self.month(), self.day()].into_iter().flatten() {
            let own = field.qualifier();
            let ended = without(run, own);
            write_qualifier(f, ended)?;
            f.write_char('-')?;
            write_qualifier(f, without(own, run))?;
            write_digits(f, &field.digits())?;
            run = without(run, ended);
        }
        write_qualifier(f, run)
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
        write_list(f, self.elements())?;
        f.write_char(close)
    }
}

impl Display for Range {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_list(f, self.items())
    }
}

/// Each element in written order, with a comma between two.
fn write_list<T>(f: &mut Formatter<'_>, elements: &[T]) -> fmt::Result
where
    T: Display,
{
    for (i, element) in elements.iter().enumerate() {
        if i > 0 {
            f.write_char(',')?;
        }
        element.fmt(f)?;
    }
    Ok(())
}

impl Display for SetElement {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Date(d) => d.fmt(f),
            Self::DateTime(dt) => dt.fmt(f),
            Self::Interval(iv) => iv.fmt(f),
            Self::Range(item) => item.fmt(f),
        }
    }
}

impl Display for RangeItem {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::OnOrBefore(x) => write!(f, "..{x}"),
            Self::OnOrAfter(x) => write!(f, "{x}.."),
            Self::Between(span) => write!(f, "{}..{}", span.start(), span.end()),
        }
    }
}

impl Display for RangeOperand {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Date(d) => d.fmt(f),
            Self::DateTime(dt) => dt.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;
    use crate::types::DateField;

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

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Enumeration of the concrete calendar values an expression denotes.
//!
//! ISO 8601-2 grounds exactly three value-set constructions, and
//! [`Edtf::values`] enumerates those and nothing else:
//!
//! - ranges between two single values of one precision expand inclusively at that
//!   precision, standing alone or as set elements (§6.3 c, §6.4 Example 1:
//!   `{1667,1668,1670..1672}` *is* `{1667,1668,1670,1671, 1672}`);
//! - unspecified digits denote their valid completions (§9.2.2 Example 6:
//!   `1560-X2` is "either February or December");
//! - significant-digit years denote a swept year range (§4.4.3: `1950S2` is
//!   some year 1900–1999).
//!
//! Everything else is a singleton (a concrete date, datetime, season or
//! `Y`-year yields itself, verbatim) or [`Unenumerable`]: intervals denote
//! one continuous extent — Clause 10 has no enumeration language — the
//! `..`-prefixed/suffixed items of §6.3 a–b are "indication", never
//! "expansion" (§6.4 Example 2 pointedly leaves `1760-12..` unexpanded), and
//! the standard expands no range whose ends are anything but two single values
//! of one precision (D27).
//!
//! Values are yielded lazily in written element order, ascending within
//! each element, with qualifiers copied through unchanged (qualification
//! never moves the value set, §8.4.2 NOTE). Decisions D24–D29 in
//! docs/spec-notes.md.

use alloc::{
    collections::VecDeque,
    vec::{self, Vec},
};
use core::{
    error::Error,
    fmt::{self, Display, Formatter},
    ops::RangeInclusive,
};

use crate::{
    bounds::{BoundDate, day_candidates_of, month_candidates_of},
    types::{
        Date, DateField, DateTime, Edtf, Precision, RangeItem, RangeOperand, RangeSpan, SetElement,
        ValueError, Year, YearKind,
    },
};

/// Why [`Edtf::values`] cannot enumerate an expression (decisions D24, D25
/// and D27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unenumerable {
    /// The expression is an interval, or a set that holds one. An interval
    /// denotes a single continuous extent, not a collection of values (ISO
    /// 8601-2 Clause 10 defines no enumeration for it).
    Interval,
    /// The set, or the range that stands alone, contains a `..a` or `a..`
    /// element, whose value set is unbounded (§6.3 a–b give "indication",
    /// not "expansion").
    UnboundedSetElement,
    /// The set, or the range that stands alone, contains an `a..b` whose ends
    /// do not name single values of one precision: one is qualified, is a
    /// sub-year grouping, has unspecified or significant digits or a time of
    /// day, or the two differ in precision. The standard gives no expansion
    /// of such a range (D27).
    RangeWithoutValues,
}

impl Display for Unenumerable {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Interval => "intervals denote an extent, not enumerable values",
            Self::UnboundedSetElement => "'..'-open elements denote unbounded value sets",
            Self::RangeWithoutValues => "range ends do not name single values of one precision",
        })
    }
}

impl Error for Unenumerable {}

impl Edtf {
    /// Enumerate the concrete calendar values this expression denotes, each
    /// at its own precision (decisions D24–D29 in docs/spec-notes.md).
    ///
    /// The iterator is lazy — state is proportional to the number of
    /// elements, never to the number of values — so pathological
    /// cardinalities (`XXXX-XX-XX` denotes ~3.65 million days) stream
    /// in constant space. Errors are structural and complete at
    /// construction: iteration itself cannot fail.
    ///
    /// ```
    /// use edtf_core::Edtf;
    ///
    /// // ISO 8601-2 §6.4 Example 1, expanded exactly as the spec does:
    /// let set = Edtf::parse("{1667,1668,1670..1672}").unwrap();
    /// let years: Vec<String> = set.values().unwrap().map(|v| v.to_string()).collect();
    /// assert_eq!(years, ["1667", "1668", "1670", "1671", "1672"]);
    ///
    /// // Unspecified digits enumerate their valid completions (§9.2.2):
    /// let masked = Edtf::parse("1985-0X-31").unwrap();
    /// let months: Vec<String> = masked.values().unwrap().map(|v| v.to_string()).collect();
    /// assert_eq!(
    ///     months,
    ///     [
    ///         "1985-01-31",
    ///         "1985-03-31",
    ///         "1985-05-31",
    ///         "1985-07-31",
    ///         "1985-08-31"
    ///     ]
    /// );
    ///
    /// // Intervals denote one extent, not a collection:
    /// assert!(Edtf::parse("2004/2005").unwrap().values().is_err());
    /// ```
    ///
    /// # Errors
    ///
    /// [`Unenumerable`] when the value denotes no finite collection: an
    /// interval, a set that holds one, or a set or a range with an unbounded
    /// `..a`/`a..` element or with an `a..b` whose ends are not single values
    /// of one precision (D27). The first such element in written order
    /// names the error. Every year sweep fits the numeric range this library
    /// computes with (decision D30).
    pub fn values(&self) -> Result<Values, Unenumerable> {
        let state = match self {
            Self::Interval(_) => return Err(Unenumerable::Interval),
            Self::DateTime(dt) => State::One(ElementValues::DateTime(Some(*dt))),
            Self::Date(d) => State::One(ElementValues::Date(DateValues::new(d))),
            Self::Set(s) => {
                let queue: Result<VecDeque<_>, _> =
                    s.elements().iter().map(ElementValues::new).collect();
                State::Elements(queue?)
            }
            Self::Range(r) => {
                let queue: Result<VecDeque<_>, _> =
                    r.items().iter().map(ElementValues::of_item).collect();
                State::Elements(queue?)
            }
        };
        Ok(Values { state })
    }
}

/// Lazy iterator over the values an expression denotes; see [`Edtf::values`].
#[derive(Debug, Clone)]
pub struct Values {
    /// What the iterator is currently walking.
    state: State,
}

/// The shape of value the expression enumerates.
#[derive(Debug, Clone)]
enum State {
    /// An expression that is one element.
    One(ElementValues),
    /// A set or a range: the elements still to be drained, in written order.
    Elements(VecDeque<ElementValues>),
}

impl Iterator for Values {
    type Item = Edtf;

    fn next(&mut self) -> Option<Edtf> {
        match &mut self.state {
            State::One(element) => element.next(),
            State::Elements(queue) => loop {
                if let Some(value) = queue.front_mut()?.next() {
                    return Some(value);
                }
                queue.pop_front();
            },
        }
    }
}

/// How one element, of a set or a range or alone, enumerates.
#[derive(Debug, Clone)]
enum ElementValues {
    /// A date element, masked or concrete.
    Date(DateValues),
    /// A date-time element: itself, once.
    DateTime(Option<DateTime>),
    /// A range element, walked endpoint to endpoint.
    Range(RangeWalk),
}

impl ElementValues {
    /// Build a walker for one element, or say why it has none.
    fn new(element: &SetElement) -> Result<Self, Unenumerable> {
        match element {
            SetElement::Date(d) => Ok(Self::Date(DateValues::new(d))),
            SetElement::DateTime(dt) => Ok(Self::DateTime(Some(*dt))),
            SetElement::Interval(_) => Err(Unenumerable::Interval),
            SetElement::Range(item) => Self::of_item(item),
        }
    }

    /// Build a walker for one item of range notation, or say why it has
    /// none.
    fn of_item(item: &RangeItem) -> Result<Self, Unenumerable> {
        match item {
            RangeItem::Between(span) => RangeWalk::new(span)
                .map(Self::Range)
                .ok_or(Unenumerable::RangeWithoutValues),
            RangeItem::OnOrBefore(_) | RangeItem::OnOrAfter(_) => {
                Err(Unenumerable::UnboundedSetElement)
            }
        }
    }

    /// The next value this element yields, or `None` when drained.
    fn next(&mut self) -> Option<Edtf> {
        match self {
            Self::Date(walk) => walk.next().map(Edtf::Date),
            Self::DateTime(written) => written.take().map(Edtf::DateTime),
            Self::Range(walk) => walk.next().map(Edtf::Date),
        }
    }
}

/// A value enumeration builds from a valid one. Every value it yields is a
/// completion or a step of a valid value, so each constructor accepts it.
#[expect(
    clippy::unreachable,
    reason = "an iterator has no error to give, so the alternative to this panic is a shorter enumeration nobody is told about"
)]
fn built<T>(value: Result<T, ValueError>) -> T {
    value.unwrap_or_else(|e| unreachable!("enumeration builds only valid values: {e}"))
}

/// The date these numbers spell, at the precision of `source` and with each
/// component carrying its counterpart's qualifier there (D28). The year
/// takes its canonical form: four digits within ±9999 (D2: `-0000` cannot
/// arise — the value would be 0), `Y`-prefixed beyond (D1).
fn concrete_date(source: &Date, year: i64, month: Option<u8>, day: Option<u8>) -> Date {
    let field = |value: Option<u8>, slot: Option<DateField>| {
        value
            .zip(slot)
            .map(|(v, written)| built(DateField::from_value(v)).with_qualifier(written.qualifier()))
    };
    built(Date::new(
        built(Year::from_value(year)).with_qualifier(source.year().qualifier()),
        field(month, source.month()),
        field(day, source.day()),
    ))
}

/// Values of a single (possibly masked or significant-digit) date.
#[derive(Debug, Clone)]
enum DateValues {
    /// Fully specified: yields itself, verbatim, once.
    Singleton(Option<Date>),
    /// `S`-suffix year sweep (§4.4.3), ascending, year precision.
    Sweep {
        /// The date as written.
        source: Date,
        /// The years still to yield.
        years: RangeInclusive<i64>,
    },
    /// Unspecified digits: valid completions in ascending calendar order.
    Masked(Masked),
}

impl DateValues {
    /// Build a walker for one date.
    fn new(d: &Date) -> Self {
        if d.year().significant_digits().is_some() {
            Self::Sweep {
                source: *d,
                years: years_of(d),
            }
        } else if d.has_unspecified() {
            Self::Masked(Masked::new(d))
        } else {
            Self::Singleton(Some(*d))
        }
    }

    /// The next value, if any.
    fn next(&mut self) -> Option<Date> {
        match self {
            Self::Singleton(d) => d.take(),
            Self::Sweep { source, years } => Some(concrete_date(source, years.next()?, None, None)),
            Self::Masked(walk) => walk.next(),
        }
    }
}

/// The years a date's earliest and latest days span.
const fn years_of(d: &Date) -> RangeInclusive<i64> {
    let (earliest, latest) = d.span();
    earliest.year()..=latest.year()
}

/// Walk over the valid completions of a masked date: years ascend, months
/// ascend within each year and days within each month. Validation (D11)
/// guarantees at least one completion overall; a masked negative year never
/// completes to `-0000` (D2) and masked months draw from 01–12 only (D14).
///
/// A month or day the date does not have is a slot with one completion,
/// its absence, so one walk serves every precision.
#[derive(Debug, Clone)]
struct Masked {
    /// The masked date.
    mask: Date,
    /// The year being walked.
    year: i64,
    /// The years not yet tried against the mask.
    years: RangeInclusive<i64>,
    /// The months still to walk in `year`.
    months: vec::IntoIter<Option<u8>>,
    /// The month being walked.
    month: Option<u8>,
    /// The days still to try in `month`.
    days: vec::IntoIter<Option<u8>>,
}

impl Masked {
    /// Build the walk for a masked date, before its first year.
    fn new(d: &Date) -> Self {
        let years = years_of(d);
        Self {
            mask: *d,
            year: *years.start(),
            years,
            months: Vec::new().into_iter(),
            month: None,
            days: Vec::new().into_iter(),
        }
    }

    /// The next completion, or `None` once every year is spent.
    fn next(&mut self) -> Option<Date> {
        loop {
            let (year, month) = (self.year, self.month);
            if let Some(day) = self.days.find(|day| in_calendar(year, month, *day)) {
                return Some(concrete_date(&self.mask, year, month, day));
            }
            if let Some(next) = self.months.next() {
                self.month = next;
                self.days = slot_values(self.mask.day(), |f| day_candidates_of(f).collect());
            } else {
                let mask = self.mask.year();
                self.year = self.years.find(|candidate| completes(*candidate, &mask))?;
                self.months = slot_values(self.mask.month(), |f| month_candidates_of(f).collect());
            }
        }
    }
}

/// Whether the month has the day. A date without a day names no day the
/// calendar could lack.
fn in_calendar(year: i64, month: Option<u8>, day: Option<u8>) -> bool {
    month
        .zip(day)
        .is_none_or(|(m, d)| BoundDate::new(year, m, d).is_ok())
}

/// Whether a year has every digit `mask` specifies. The years of a mask's span
/// have its sign.
fn completes(year: i64, mask: &Year) -> bool {
    match (built(Year::from_value(year)).kind(), mask.kind()) {
        (
            YearKind::Standard {
                digits,
                negative: _,
            },
            YearKind::Standard {
                digits: pattern,
                negative: _,
            },
        ) => digits
            .iter()
            .zip(pattern)
            .all(|(digit, specified)| specified.is_none() || *digit == specified),
        _ => false,
    }
}

/// The values a month or day slot takes, ascending. A slot the date does
/// not have takes one: its absence.
fn slot_values(
    field: Option<DateField>,
    candidates_of: fn(DateField) -> Vec<u8>,
) -> vec::IntoIter<Option<u8>> {
    let values = field.map_or_else(
        || Vec::from([None]),
        |masked| candidates_of(masked).into_iter().map(Some).collect(),
    );
    values.into_iter()
}

/// The date a range's end is, when it names one calendar value (D27).
fn single_value(operand: RangeOperand) -> Option<Date> {
    let RangeOperand::Date(date) = operand else {
        return None;
    };
    let single = !date.has_unspecified()
        && !date.is_uncertain()
        && !date.is_approximate()
        && date.precision() != Precision::Season
        && date.year().significant_digits().is_none();
    single.then_some(date)
}

/// Inclusive expansion of `a..b` (§6.3 c, §6.4) by calendar successor at the
/// ends' shared precision. Both ends are single values of one precision
/// (D27), and a [`RangeSpan`] is in order (D18), so the walk terminates by
/// reaching `b` exactly.
#[derive(Debug, Clone)]
struct RangeWalk {
    /// The endpoint `a`, whose precision every value shares.
    start: Date,
    /// The first day of the next value, or `None` once `b` is yielded.
    next: Option<BoundDate>,
    /// The first day of the last value, `b`.
    last: BoundDate,
}

impl RangeWalk {
    /// Build a walker between a range's two ends, or `None` where they are
    /// not single values of one precision.
    fn new(r: &RangeSpan) -> Option<Self> {
        let (start, end) = (single_value(r.start())?, single_value(r.end())?);
        (start.precision() == end.precision()).then(|| Self {
            start,
            next: Some(start.span().0),
            last: end.span().0,
        })
    }

    /// The next value in the walk, if any.
    fn next(&mut self) -> Option<Date> {
        let first = self.next?;
        self.next = if first < self.last {
            self.after(first)
        } else {
            None
        };
        let (month, day) = (Some(first.month()), Some(first.day()));
        Some(concrete_date(&self.start, first.year(), month, day))
    }

    /// The first day of the value after the one `first` starts, or `None`
    /// past the last representable year. An expanded range's end is never a
    /// season (D27), so a month is a calendar month.
    fn after(&self, first: BoundDate) -> Option<BoundDate> {
        if self.start.day().is_some() {
            return first.next_day();
        }
        let next_month = self
            .start
            .month()
            .and_then(|_| first.month().checked_add(1))
            .filter(|month| *month <= 12);
        let (year, month) = match next_month {
            Some(month) => (first.year(), month),
            None => (first.year().checked_add(1)?, 1),
        };
        Some(built(BoundDate::new(year, month, 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Enumeration rebuilds values from valid ones, so a constructor's
    /// refusal is a broken invariant: it panics, naming the rule, rather
    /// than yield a wrong value or stop early.
    #[test]
    #[should_panic(expected = "enumeration builds only valid values: a day requires a month")]
    fn a_refused_rebuild_panics_naming_the_rule() {
        let refused: Result<Date, ValueError> = Err(ValueError::new(ValueError::DAY_WITHOUT_MONTH));
        let _refused = built(refused);
    }
}

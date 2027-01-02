// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The proptest engine: generate random *valid* EDTF values as structured
//! data, and strings the parser may refuse, and hold every one of them to
//! the rules in `properties`.
//!
//! The generated values are the complementary bug class to the strings
//! here and in the cargo-fuzz targets: values the parser may never produce
//! but the type system can represent, and rule violations on shapes random
//! strings rarely reach.
//!
//! The value generators are constructive rather than filtered: masks are
//! applied to an already-valid concrete date (so at least that completion
//! stays valid, decision D11), ranges are compare-and-swapped into order
//! using the same bounds comparison the parser applies (decision D18), and
//! time shifts are only generated in shapes `Display` can spell.
//!
//! A strategy yields what the constructors answered, so a generator that
//! asks for a value they refuse fails the test it feeds, with their reason.

use alloc::{
    format,
    string::{String, ToString as _},
    vec,
    vec::Vec,
};

use proptest::{
    collection, option,
    prelude::*,
    sample::{Selector, select},
};

use super::{
    check_bound_day, check_letters, check_order, check_pair, check_qualification, check_text,
    check_value, check_whitespace, observe_bound_day, observe_letters, observe_order, observe_pair,
    observe_qualification, observe_text, observe_value, observe_whitespace,
};
use crate::{
    Bound, BoundDate, Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, Qualifier,
    Range, RangeItem, RangeOperand, RangeSpan, Set, SetElement, SetKind, Time, TimeShift,
    ValueError, Year, YearKind,
};

// ------------------------------------------------------------ calendar

const fn is_leap(y: i64) -> bool {
    y.rem_euclid(4) == 0 && (y.rem_euclid(100) != 0 || y.rem_euclid(400) == 0)
}

/// The last day of a month; 0 for a month no calendar has.
const fn last_day(month: u8, leap: bool) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// The four decimal digits of a year up to 9999.
fn year_digits(year: u16) -> [Option<u8>; 4] {
    [year / 1000, year / 100, year / 10, year].map(|leading| u8::try_from(leading % 10).ok())
}

/// The two decimal digits of a month or day.
const fn field_digits(value: u8) -> [Option<u8>; 2] {
    [Some(value / 10), Some(value % 10)]
}

/// Whether `digits` completes `pattern`, whose `None`s stand for any digit.
fn completes(pattern: &[Option<u8>], digits: &[Option<u8>]) -> bool {
    pattern
        .iter()
        .zip(digits)
        .all(|(masked, digit)| masked.is_none() || masked == digit)
}

/// Turn digits into `X`s where `bits` says so.
fn mask<const N: usize>(mut digits: [Option<u8>; N], bits: [bool; N]) -> [Option<u8>; N] {
    for (d, m) in digits.iter_mut().zip(bits) {
        if m {
            *d = None;
        }
    }
    digits
}

/// What the constructors answered for a generated value.
type Built<T> = Result<T, ValueError>;

/// A year with its significant digits, as many as its form has or fewer, and
/// its qualifier.
///
/// # Errors
///
/// The rule the arguments break, which means the generator is wrong.
fn year_of(kind: YearKind, significant_digits: Option<u32>, qualifier: Qualifier) -> Built<Year> {
    let year = Year::new(kind)?;
    let counted = significant_digits.map_or(Ok(year), |asked| {
        year.with_significant_digits(asked.min(year.width()))
    });
    Ok(counted?.with_qualifier(qualifier))
}

/// A month or day field, qualified.
///
/// # Errors
///
/// The rule the digits break, which means the generator is wrong.
fn field_of(digits: [Option<u8>; 2], qualifier: Qualifier) -> Built<DateField> {
    Ok(DateField::new(digits)?.with_qualifier(qualifier))
}

/// The parser's interval/range ordering rule (decision D18): out of order
/// only when `a`'s earliest possible day is later than `b`'s latest.
fn dates_out_of_order(a: Date, b: Date) -> bool {
    let bounds = (
        Edtf::Date(a).bounds().earliest,
        Edtf::Date(b).bounds().latest,
    );
    match bounds {
        (Bound::Date(earliest), Bound::Date(latest)) => earliest > latest,
        _ => false,
    }
}

// ------------------------------------------------------------ strategies

fn qualifier() -> impl Strategy<Value = Qualifier> {
    (any::<bool>(), any::<bool>()).prop_map(|(uncertain, approximate)| Qualifier {
        uncertain,
        approximate,
    })
}

/// A four-digit year, masked where `bits` says so, and negative when asked
/// unless it is 0: -0000 is no year (D2).
fn standard_kind(year: u16, asks_negative: bool, bits: [bool; 4]) -> YearKind {
    YearKind::Standard {
        negative: asks_negative && year != 0,
        digits: mask(year_digits(year), bits),
    }
}

/// Four-digit year, possibly negative, possibly masked.
fn standard_year() -> impl Strategy<Value = Built<Year>> {
    (any::<bool>(), 0_u16..=9999, any::<[bool; 4]>(), qualifier()).prop_map(
        |(negative, year, bits, qualifier)| {
            year_of(standard_kind(year, negative, bits), None, qualifier)
        },
    )
}

/// Standard year with an `S` suffix: unmasked, 1-4 significant digits.
fn sig_standard_year() -> impl Strategy<Value = Built<Year>> {
    (any::<bool>(), 0_u16..=9999, 1_u32..=4, qualifier()).prop_map(
        |(negative, year, count, qualifier)| {
            year_of(
                standard_kind(year, negative, [false; 4]),
                Some(count),
                qualifier,
            )
        },
    )
}

/// A whole number above zero with at most 13 digits, as often one a four-digit
/// year can write as one beyond it.
fn magnitude() -> impl Strategy<Value = i64> {
    prop_oneof![1_i64..=9999, 10_000_i64..=9_999_999_999_999]
}

/// `Y`-prefixed year of any value.
fn big_year() -> impl Strategy<Value = Built<Year>> {
    (
        magnitude(),
        any::<bool>(),
        option::of(1_u32..=13),
        qualifier(),
    )
        .prop_map(|(magnitude, negative, count, qualifier)| {
            let value = with_sign(magnitude, negative);
            year_of(YearKind::Big { value }, count, qualifier)
        })
}

/// `Y…E…` year of any value.
fn exp_year() -> impl Strategy<Value = Built<Year>> {
    (
        1_i64..=999_999,
        any::<bool>(),
        1_u32..=12,
        option::of(1_u32..=18),
        qualifier(),
    )
        .prop_map(|(magnitude, negative, exponent, count, qualifier)| {
            let significand = with_sign(magnitude, negative);
            year_of(
                YearKind::Exponential {
                    significand,
                    exponent,
                },
                count,
                qualifier,
            )
        })
}

/// A year of any form with every digit written.
fn written_year() -> impl Strategy<Value = Built<Year>> {
    prop_oneof![sig_standard_year(), big_year(), exp_year()]
}

/// A concrete, valid calendar (year, month, day) triple.
fn ymd() -> impl Strategy<Value = (u16, u8, u8)> {
    (0_u16..=9999, 1_u8..=12).prop_flat_map(|(y, m)| {
        let hi = last_day(m, is_leap(i64::from(y)));
        (Just(y), Just(m), 1_u8..=hi)
    })
}

/// A year of any form, its digits written or not.
fn any_year() -> impl Strategy<Value = Built<Year>> {
    prop_oneof![4 => standard_year(), 3 => written_year()]
}

fn year_only_date() -> impl Strategy<Value = Built<Date>> {
    any_year().prop_map(|year| Date::new(year?, None, None))
}

/// A year of any form plus an explicit sub-year grouping code 21-41 (no day).
fn season_date() -> impl Strategy<Value = Built<Date>> {
    (any_year(), 21_u8..=41, qualifier()).prop_map(|(year, code, qualifier)| {
        Date::new(year?, Some(field_of(field_digits(code), qualifier)?), None)
    })
}

/// Year-month or year-month-day, starting from a concrete valid date and
/// masking digits — the concrete completion keeps every mask valid (D11).
fn month_day_date() -> impl Strategy<Value = Built<Date>> {
    (
        ymd(),
        any::<bool>(),
        any::<bool>(),
        any::<[bool; 4]>(),
        any::<[bool; 2]>(),
        any::<[bool; 2]>(),
        (qualifier(), qualifier(), qualifier()),
    )
        .prop_map(
            |((y, m, d), negative, with_day, ybits, mbits, dbits, (yq, mq, dq))| {
                let day = with_day.then(|| field_of(mask(field_digits(d), dbits), dq));
                Date::new(
                    year_of(standard_kind(y, negative, ybits), None, yq)?,
                    Some(field_of(mask(field_digits(m), mbits), mq)?),
                    day.transpose()?,
                )
            },
        )
}

/// A month and a day of the year `year` states, which are valid in it.
fn day_in(year: &Year, month: u8, day: u8) -> u8 {
    let leap = year.value().is_some_and(is_leap);
    day.min(last_day(month, leap))
}

/// Year-month or year-month-day under a year of any form with every digit
/// written. The day is one of the year as stated, which is among the years its
/// significant digits leave open, so every mask of it is valid (D11).
fn written_year_date() -> impl Strategy<Value = Built<Date>> {
    (
        (written_year(), 1_u8..=12, 1_u8..=31),
        any::<bool>(),
        any::<[bool; 2]>(),
        any::<[bool; 2]>(),
        (qualifier(), qualifier()),
    )
        .prop_map(|((built, m, asked), with_day, mbits, dbits, (mq, dq))| {
            let year = built?;
            let d = day_in(&year, m, asked);
            let day = with_day.then(|| field_of(mask(field_digits(d), dbits), dq));
            Date::new(
                year,
                Some(field_of(mask(field_digits(m), mbits), mq)?),
                day.transpose()?,
            )
        })
}

/// Any date. On the heap, since most of the other strategies hold several: by
/// value, two of `edtf` all but fill the stack of a test's thread.
fn date() -> BoxedStrategy<Built<Date>> {
    prop_oneof![
        2 => year_only_date(),
        1 => season_date(),
        3 => month_day_date(),
        2 => written_year_date(),
    ]
    .boxed()
}

/// Time shifts only in the shapes `Display` can spell: `hours_only`
/// requires a whole-hour offset.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "23 hours of minutes fit i16"
)]
fn shift() -> impl Strategy<Value = Option<TimeShift>> {
    prop_oneof![
        1 => Just(None),
        1 => Just(Some(TimeShift::UTC)),
        1 => (-23_i16..=23).prop_map(|hours| TimeShift::offset(hours * 60, true).ok()),
        1 => (-1439_i16..=1439).prop_map(|minutes| TimeShift::offset(minutes, false).ok()),
    ]
}

/// A time of day, one in five with a second of 60. That one is at any minute
/// where there is no shift, and where the shift puts it at 23:59 UTC
/// otherwise (D3).
fn time() -> impl Strategy<Value = Built<Time>> {
    (0_i16..1440, 0_u8..75, shift()).prop_map(|(any_minute, any_second, shift)| {
        let second = any_second.min(60);
        let of_day = match shift {
            // 23:59 UTC is the minute before the one the shift puts midnight at.
            Some(known) if second == 60 => known
                .minutes()
                .unwrap_or_default()
                .saturating_sub(1)
                .rem_euclid(1440),
            _ => any_minute,
        };
        let clock = |part: i16| u8::try_from(part).expect("a part of a clock time fits u8");
        Time::new(clock(of_day / 60), clock(of_day % 60), second, shift)
    })
}

/// A date-time: a complete, unqualified date with every digit written, under
/// a year of any form, and a time of day.
fn datetime() -> impl Strategy<Value = Built<DateTime>> {
    let any_form = prop_oneof![
        plain_year().prop_map(Year::from_value),
        written_year().prop_map(|built| Ok(built?.with_qualifier(Qualifier::default()))),
    ];
    (any_form, 1_u8..=12, 1_u8..=31, time()).prop_map(|(built, m, asked, time)| {
        let year = built?;
        let day = DateField::from_value(day_in(&year, m, asked))?;
        let date = Date::new(year, Some(DateField::from_value(m)?), Some(day))?;
        DateTime::new(date, time?)
    })
}

/// An interval with at least one dated end, its dates in order.
fn interval() -> impl Strategy<Value = Built<Interval>> {
    let start = prop_oneof![
        5 => date().prop_map(|built| built.map(IntervalEndpoint::Date)),
        1 => Just(Ok(IntervalEndpoint::Open)),
        1 => Just(Ok(IntervalEndpoint::Unknown)),
        2 => date().prop_map(|built| built.map(IntervalEndpoint::OnOrBefore)),
    ];
    let end = prop_oneof![
        5 => date().prop_map(|built| built.map(IntervalEndpoint::Date)),
        1 => Just(Ok(IntervalEndpoint::Open)),
        1 => Just(Ok(IntervalEndpoint::Unknown)),
        2 => date().prop_map(|built| built.map(IntervalEndpoint::OnOrAfter)),
    ];
    let undated = |endpoint: Built<IntervalEndpoint>| endpoint.is_ok_and(|built| !built.is_dated());
    (start, end)
        .prop_filter("interval needs a dated endpoint", move |&(first, last)| {
            !(undated(first) && undated(last))
        })
        .prop_map(|(first, last)| match (first?, last?) {
            // Comparable concrete endpoints get compare-and-swapped into
            // order; a swap is always sufficient because a single date's
            // bounds are themselves ordered.
            (IntervalEndpoint::Date(a), IntervalEndpoint::Date(b)) if dates_out_of_order(a, b) => {
                Interval::new(IntervalEndpoint::Date(b), IntervalEndpoint::Date(a))
            }
            (a, b) => Interval::new(a, b),
        })
}

/// A concrete, unqualified, unmasked date at the given precision
/// (0 = year, 1 = month, 2 = day) — the only shape of a range's end that
/// expands (D27).
///
/// # Errors
///
/// The rule the fields break, which means the generator is wrong.
fn plain_date(y: i64, m: u8, d: u8, precision: u8) -> Built<Date> {
    let month = (precision >= 1).then(|| DateField::from_value(m));
    let day = (precision >= 2).then(|| DateField::from_value(d));
    Date::new(Year::from_value(y)?, month.transpose()?, day.transpose()?)
}

/// A magnitude with its sign.
const fn with_sign(magnitude: i64, negative: bool) -> i64 {
    if negative {
        magnitude.saturating_neg()
    } else {
        magnitude
    }
}

/// A year up to 9999 with its sign.
fn signed(year: u16, negative: bool) -> i64 {
    with_sign(i64::from(year), negative)
}

/// The value of a year, as often one of four digits as one beyond them.
fn plain_year() -> impl Strategy<Value = i64> {
    prop_oneof![
        -9999_i64..=9999,
        (magnitude(), any::<bool>()).prop_map(|(year, negative)| with_sign(year, negative)),
    ]
}

/// A year's value and a month and day of it.
fn plain_ymd() -> impl Strategy<Value = (i64, u8, u8)> {
    (plain_year(), 1_u8..=12, 1_u8..=31)
        .prop_map(|(y, m, asked)| (y, m, asked.min(last_day(m, is_leap(y)))))
}

/// A span that expands (D27): both ends concrete, unqualified, non-season,
/// same-precision, compare-and-swapped into order at that precision.
fn expanding_span() -> impl Strategy<Value = Built<RangeSpan>> {
    (plain_ymd(), plain_ymd(), 0_u8..=2).prop_map(|(one, other, precision)| {
        let key = |(y, m, d): (i64, u8, u8)| match precision {
            0 => (y, 0, 0),
            1 => (y, m, 0),
            _ => (y, m, d),
        };
        let (first, last) = if key(one) <= key(other) {
            (one, other)
        } else {
            (other, one)
        };
        RangeSpan::new(
            plain_date(first.0, first.1, first.2, precision)?.into(),
            plain_date(last.0, last.1, last.2, precision)?.into(),
        )
    })
}

/// What a `..` applies to: any date, or a date and time (ISO 8601-2 6.3).
fn range_operand() -> impl Strategy<Value = Built<RangeOperand>> {
    prop_oneof![
        4 => date().prop_map(|built| built.map(RangeOperand::Date)),
        1 => datetime().prop_map(|built| built.map(RangeOperand::DateTime)),
    ]
}

/// A span between any two operands, compare-and-swapped into order: a swap
/// is enough, as for an interval.
fn any_span() -> impl Strategy<Value = Built<RangeSpan>> {
    (range_operand(), range_operand()).prop_map(|(one, other)| {
        let (first, last) = (one?, other?);
        if dates_out_of_order(first.date(), last.date()) {
            RangeSpan::new(last, first)
        } else {
            RangeSpan::new(first, last)
        }
    })
}

/// One of the three forms of ISO 8601-2 6.3. Boxed: it holds four of `date`,
/// and unboxed the strategy of a pair of values overflows a test's stack.
fn range_item() -> BoxedStrategy<Built<RangeItem>> {
    prop_oneof![
        1 => range_operand().prop_map(|built| built.map(RangeItem::OnOrBefore)),
        1 => range_operand().prop_map(|built| built.map(RangeItem::OnOrAfter)),
        2 => expanding_span().prop_map(|built| built.map(RangeItem::Between)),
        2 => any_span().prop_map(|built| built.map(RangeItem::Between)),
    ]
    .boxed()
}

fn set_element() -> impl Strategy<Value = Built<SetElement>> {
    prop_oneof![
        5 => date().prop_map(|built| built.map(SetElement::Date)),
        1 => datetime().prop_map(|built| built.map(SetElement::DateTime)),
        2 => interval().prop_map(|built| built.map(SetElement::Interval)),
        5 => range_item().prop_map(|built| built.map(SetElement::Range)),
    ]
}

/// The kind of a set that holds all its members, or one.
const fn set_kind(all: bool) -> SetKind {
    if all {
        SetKind::AllMembers
    } else {
        SetKind::OneMember
    }
}

/// A set of one to four elements.
fn set() -> impl Strategy<Value = Built<Set>> {
    (any::<bool>(), collection::vec(set_element(), 1..=4)).prop_map(|(all, elements)| {
        let members: Built<Vec<SetElement>> = elements.into_iter().collect();
        Set::new(set_kind(all), members?)
    })
}

/// A range of one to four items, standing alone.
fn range() -> impl Strategy<Value = Built<Range>> {
    collection::vec(range_item(), 1..=4)
        .prop_map(|items| Range::new(items.into_iter().collect::<Built<_>>()?))
}

fn edtf() -> impl Strategy<Value = Built<Edtf>> {
    prop_oneof![
        5 => date().prop_map(|built| built.map(Edtf::Date)),
        1 => datetime().prop_map(|built| built.map(Edtf::DateTime)),
        2 => interval().prop_map(|built| built.map(Edtf::Interval)),
        2 => set().prop_map(|built| built.map(Edtf::Set)),
        1 => range().prop_map(|built| built.map(Edtf::Range)),
    ]
}

// ------------------------------------------------------------ properties

/// How much of a (possibly astronomically large) value stream a property
/// consumes per case.
const VALUES_CAP: usize = 600;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Every generated value keeps the value rule: canonical form, level,
    /// qualification, bounds, enumeration and self-relation.
    #[test]
    fn every_value_keeps_the_value_rule(built in edtf()) {
        let value = built.expect("the generator builds valid values");
        check_value(&observe_value(&value, VALUES_CAP));
    }

    /// Every generated value's canonical form keeps the text rule, so the
    /// level of that text is the value's.
    #[test]
    fn every_canonical_form_keeps_the_text_rule(built in edtf()) {
        let value = built.expect("the generator builds valid values");
        check_text(&observe_text(&value.to_string()));
    }

    /// Every pair of generated values relates soundly.
    #[test]
    fn every_pair_relates_soundly(left in edtf(), right in edtf()) {
        let a = left.expect("the generator builds valid values");
        let b = right.expect("the generator builds valid values");
        check_pair(&observe_pair(&a, &b));
    }

    /// Order, relation and interval agree (D18, D23).
    #[test]
    fn order_relation_and_interval_agree(left in date(), right in date()) {
        let a = left.expect("the generator builds valid values");
        let b = right.expect("the generator builds valid values");
        check_order(&observe_order(a, b));
    }

    /// Qualification never moves bounds (D23 a).
    #[test]
    fn qualification_never_moves_bounds(built in date()) {
        let value = built.expect("the generator builds valid values");
        check_qualification(&observe_qualification(value));
    }

    /// EDTF letters are upper case only (D32).
    #[test]
    fn letters_are_upper_case_only(built in edtf()) {
        let value = built.expect("the generator builds valid values");
        check_letters(&observe_letters(&value.to_string()));
    }
}

proptest! {
    // Each case parses four variants per character of the canonical form.
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// No whitespace anywhere (spec-notes section 7, rule 11).
    #[test]
    fn whitespace_is_never_accepted(built in edtf()) {
        let value = built.expect("the generator builds valid values");
        check_whitespace(&observe_whitespace(&value.to_string()));
    }
}

// ------------------------------------------------------------ strings

/// Characters that actually appear in the EDTF grammar, so random inputs
/// exercise deep parser paths instead of failing on byte one.
const ALPHABET: &[u8] = b"0123456789XYESTZ?~%-+:./,{}[]";

/// How much of an enumeration each accepted input checks.
const VALUES_CHECKED: usize = 64;

/// Hold one input string to every rule a string can be held to: the text
/// rule, and, when it is accepted, the value, letters, whitespace and (for
/// a date) qualification rules.
fn check(input: &str) {
    let text = observe_text(input);
    check_text(&text);
    if let Ok(value) = text.parsed.as_ref() {
        check_value(&observe_value(value, VALUES_CHECKED));
        check_letters(&observe_letters(input));
        check_whitespace(&observe_whitespace(input));
        if let &Edtf::Date(date) = value {
            check_qualification(&observe_qualification(date));
        }
    }
}

/// One character of `ALPHABET`.
fn letter() -> impl Strategy<Value = char> {
    select(ALPHABET).prop_map(char::from)
}

/// A string of 1 to 24 characters of `ALPHABET`.
fn grammar_soup() -> impl Strategy<Value = String> {
    collection::vec(letter(), 1..=24).prop_map(String::from_iter)
}

/// One edit of a text, at a place chosen when it is applied.
#[derive(Debug, Clone)]
enum Edit {
    /// Put this character in the place of another.
    Replace(char),
    /// Add this character between two others, or at either end.
    Insert(char),
    /// Take a character out.
    Delete,
}

fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        letter().prop_map(Edit::Replace),
        letter().prop_map(Edit::Insert),
        Just(Edit::Delete),
    ]
}

/// Apply `edit` to `text` where `place` says. A text that earlier edits
/// emptied has no character to replace or delete, and stays empty.
fn apply(edit: &Edit, place: &Selector, text: &mut Vec<char>) {
    match *edit {
        Edit::Replace(new) => {
            if let Some(old) = place.try_select(text.iter_mut()) {
                *old = new;
            }
        }
        Edit::Insert(new) => text.insert(place.select(0..=text.len()), new),
        Edit::Delete => {
            if let Some(at) = place.try_select(0..text.len()) {
                text.remove(at);
            }
        }
    }
}

/// A valid input, or a near miss of one, after one to three edits.
fn mutated_valid_input() -> impl Strategy<Value = String> {
    let seeds = select(vec![
        "1985-04-12",
        "2004-06~-11",
        "?2004-06-~11",
        "Y3388E2S3",
        "~Y12345S3-04-12?",
        "1950S2-04-12",
        "156X-12-25",
        "1985-04-12T23:20:30+04:30",
        "..2004-06-01/2004-06-20..",
        "{..1983-12-31,1984-10-10..1984-11-01,1984-11-05..}",
        "..1983-12-31,1984-10-10..1984-11-01,1984-11-05..",
        "[1667,1760-12]",
        "{..1985/1990~,2000}",
        "[1985-04-12T23:20:30,1990]",
        "[198X~..1985-04-12T23:20:30,2001-21..2001-23]",
        "1985-04-12~/",
        "2001-24",
        "X*", // near-miss of explicit-form syntax
    ]);
    let placed_edits = collection::vec((edit(), any::<Selector>()), 1..=3);
    (seeds, placed_edits).prop_map(|(seed, edits)| {
        let mut text = seed.chars().collect();
        for (edit, place) in &edits {
            apply(edit, place, &mut text);
        }
        text.into_iter().collect()
    })
}

/// A `Y` year of any value as a text, with what may stand around it: an
/// exponent, significant digits, a qualifier on each side, and a month or a
/// sub-year code, and a day, after it.
fn prefixed_year_text() -> impl Strategy<Value = String> {
    const QUALIFIERS: [&str; 4] = ["", "?", "~", "%"];
    (
        (magnitude(), any::<bool>()),
        option::of(1_u32..=5),
        option::of(1_u32..=18),
        (select(&QUALIFIERS), select(&QUALIFIERS)),
        option::of((1_u8..=41, option::of(1_u8..=31))),
    )
        .prop_map(|((year, negative), exponent, count, (left, right), rest)| {
            let value = with_sign(year, negative);
            let power = exponent.map_or_else(String::new, |tens| format!("E{tens}"));
            let digits = count.map_or_else(String::new, |kept| format!("S{kept}"));
            let after = match rest {
                None => String::new(),
                Some((month, None)) => format!("-{month:02}"),
                Some((month, Some(day))) => format!("-{month:02}-{day:02}"),
            };
            format!("{left}Y{value}{power}{digits}{right}{after}")
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// A letter-prefixed year keeps every rule, whatever its value is and
    /// whatever stands around it.
    #[test]
    fn a_prefixed_year_keeps_every_rule(input in prefixed_year_text()) {
        check(&input);
    }

    /// A `Y` text is the year of its value, and its `S` counts the digits it
    /// writes: each one not counted is free (4.7.2, 4.7.4).
    #[test]
    fn a_prefixed_year_is_the_year_it_writes(
        (year, negative) in (magnitude(), any::<bool>()),
        dropped in 0_usize..=13,
    ) {
        let digits = year.to_string();
        let kept = digits.len().saturating_sub(dropped).max(1);
        let sign = if negative { "-" } else { "" };
        let plain = Edtf::parse(&format!("Y{sign}{digits}"));
        let stated = Date::new(
            Year::from_value(with_sign(year, negative)).expect("a year in range"),
            None,
            None,
        );
        prop_assert_eq!(plain, Ok(Edtf::Date(stated.expect("a year is a date"))));

        let counted = Edtf::parse(&format!("Y{sign}{digits}S{kept}")).expect("a year and a count");
        let ends = ['0', '9'].map(|free| {
            let filled: String = digits
                .char_indices()
                .map(|(place, digit)| if place < kept { digit } else { free })
                .collect();
            with_sign(filled.parse().expect("digits"), negative)
        });
        let bounds = counted.bounds();
        let (first, last) = (ends.into_iter().min(), ends.into_iter().max());
        prop_assert_eq!(
            (bounds.earliest, bounds.latest),
            (
                Bound::Date(BoundDate::new(first.expect("two"), 1, 1).expect("a day")),
                Bound::Date(BoundDate::new(last.expect("two"), 12, 31).expect("a day")),
            )
        );
    }

    /// Strings of the grammar's own characters keep every rule.
    #[test]
    fn grammar_soup_keeps_every_rule(input in grammar_soup()) {
        check(&input);
    }

    /// Any text at all keeps every rule.
    #[test]
    fn any_text_keeps_every_rule(input in any::<String>()) {
        check(&input);
    }

    /// Strings a few edits away from a valid input keep every rule.
    #[test]
    fn a_mutated_valid_input_keeps_every_rule(input in mutated_valid_input()) {
        check(&input);
    }
}

/// The edges of D30's one supported year range.
///
/// Whatever side of the line each lands on, an accepted one keeps the bound
/// promise. Before D30, `Y1E19` was accepted with unknown bounds.
#[test]
fn year_range_edges_keep_every_rule() {
    for input in [
        "Y999999999999999999",
        "Y-999999999999999999",
        "Y9E17",
        "Y9E17S1",
        "Y1E18",
        "Y1E19",
        "Y9E18S1",
        "Y1E30/1985",
        "[Y1E19,1985]",
        "{Y1E19..Y1E19}",
        "Y9E17/..",
        "/Y9E17",
    ] {
        check(input);
    }
}

// ----------------------------------------------------- values() oracles

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// A set of concrete singleton elements enumerates exactly those
    /// elements, verbatim, in written order (D29).
    #[test]
    fn set_of_singletons_yields_elements_in_order(
        parts in collection::vec((ymd(), 0_u8..=2), 1..=4),
        all in any::<bool>(),
    ) {
        let dates: Vec<Date> = parts
            .iter()
            .map(|&((y, m, d), precision)| plain_date(i64::from(y), m, d, precision))
            .collect::<Built<_>>()
            .expect("the generator builds valid values");
        let set = Edtf::Set(
            Set::new(set_kind(all), dates.iter().copied().map(SetElement::Date).collect())
                .expect("a set with members"),
        );
        let got: Vec<Edtf> = set.values().expect("a set of dates enumerates").collect();
        let want: Vec<Edtf> = dates.into_iter().map(Edtf::Date).collect();
        prop_assert_eq!(got, want, "{}", set);
    }

    /// The digits of a four-digit year that are not significant are any digit,
    /// as unspecified ones are (4.4.3, 4.6.3): a date under `1950S2` has the
    /// bounds and the values of the same date under `19XX`.
    #[test]
    fn significant_digits_leave_the_others_unspecified(
        ((y, m, d), negative) in (ymd(), any::<bool>()),
        kept in 1_usize..=4,
        code in option::of(prop_oneof![2 => Just(None), 1 => (21_u8..=41).prop_map(Some)]),
        (mbits, dbits) in any::<([bool; 2], [bool; 2])>(),
    ) {
        let counted = year_of(
            standard_kind(y, negative, [false; 4]),
            u32::try_from(kept).ok(),
            Qualifier::default(),
        );
        let open = [0_usize, 1, 2, 3].map(|place| place >= kept);
        let masked = year_of(standard_kind(y, negative, open), None, Qualifier::default());
        let field = |digits| field_of(digits, Qualifier::default()).expect("two digits");
        // A year, a year and a sub-year code, or a date with masks of its own.
        let (month, day) = match code {
            None => (None, None),
            Some(Some(grouping)) => (Some(field(field_digits(grouping))), None),
            Some(None) => (
                Some(field(mask(field_digits(m), mbits))),
                Some(field(mask(field_digits(d), dbits))),
            ),
        };
        let [one, other] = [counted, masked].map(|year| {
            Edtf::Date(
                Date::new(year.expect("a year"), month, day).expect("a date"),
            )
        });
        prop_assert_eq!(one.bounds(), other.bounds(), "{} and {}", one, other);
        let values = |date: &Edtf| -> Vec<Edtf> {
            date.values().expect("a date enumerates").take(VALUES_CAP).collect()
        };
        prop_assert_eq!(values(&one), values(&other), "{} and {}", one, other);
    }

    /// Mask completions equal brute-force enumeration of the whole digit
    /// domain (restricted to <= 2 masked year digits to keep the oracle
    /// small), including qualifier copy-through (D28).
    #[test]
    fn masked_date_values_equal_brute_force(built in month_day_date()) {
        let date = built.expect("the generator builds valid values");
        let (negative, digits) = match date.year().kind() {
            YearKind::Standard { negative, digits } => Some((negative, digits)),
            YearKind::Big { value: _ }
            | YearKind::Exponential { significand: _, exponent: _ } => None,
        }
        .expect("month_day_date generates standard years");
        prop_assume!(digits.iter().filter(|digit| digit.is_none()).count() <= 2);
        let years: Vec<i64> = date.year().value().map_or_else(
            || {
                let mut matching: Vec<i64> = (u16::from(negative)..=9999)
                    .filter(|&year| completes(&digits, &year_digits(year)))
                    .map(|year| signed(year, negative))
                    .collect();
                matching.sort_unstable();
                matching
            },
            |value| vec![value],
        );
        let month = date.month().expect("month_day_date always has a month");
        let mut want: Vec<Edtf> = Vec::new();
        for y in years {
            let year = Year::from_value(y)
                .expect("a four-digit year")
                .with_qualifier(date.year().qualifier());
            for m in (1..=12_u8).filter(|&m| completes(&month.digits(), &field_digits(m))) {
                let mf = field_of(field_digits(m), month.qualifier()).expect("two digits");
                let Some(day) = date.day() else {
                    want.push(Edtf::Date(Date::new(year, Some(mf), None).expect("a real month")));
                    continue;
                };
                for d in (1..=last_day(m, is_leap(y)))
                    .filter(|&d| completes(&day.digits(), &field_digits(d)))
                {
                    let df = field_of(field_digits(d), day.qualifier()).expect("two digits");
                    let completion = Date::new(year, Some(mf), Some(df)).expect("a real day");
                    want.push(Edtf::Date(completion));
                }
            }
        }
        let got: Vec<Edtf> = Edtf::Date(date).values().expect("a date enumerates").collect();
        prop_assert_eq!(got, want, "input {}", Edtf::Date(date));
    }
}

// ------------------------------------------- constructors (decision D31)

/// A digit argument: usually 0-9 or an `X`, sometimes any byte at all.
fn digit_arg() -> impl Strategy<Value = Option<u8>> {
    option::weighted(0.85, prop_oneof![9 => 0_u8..=9, 1 => any::<u8>()])
}

/// A year's arguments: any form, any value, any significant-digit count,
/// any qualifier, through either constructor.
fn year_args() -> BoxedStrategy<(Result<Year, ()>, Option<u32>, Qualifier)> {
    let kind = prop_oneof![
        3 => (any::<bool>(), [digit_arg(), digit_arg(), digit_arg(), digit_arg()])
            .prop_map(|(negative, digits)| YearKind::Standard { negative, digits }),
        1 => prop_oneof![any::<i64>(), -10_000_000_i64..=10_000_000]
            .prop_map(|value| YearKind::Big { value }),
        1 => (prop_oneof![any::<i64>(), -999_i64..=999], prop_oneof![any::<u32>(), 0_u32..=20])
            .prop_map(|(significand, exponent)| YearKind::Exponential {
                significand,
                exponent,
            }),
    ];
    let value = prop_oneof![any::<i64>(), -20_000_i64..=20_000];
    (
        prop_oneof![
            3 => kind.prop_map(|k| Year::new(k).map_err(drop)),
            1 => value.prop_map(|v| Year::from_value(v).map_err(drop)),
        ],
        option::weighted(0.2, prop_oneof![0_u32..=20, any::<u32>()]),
        qualifier(),
    )
        .boxed()
}

/// A month or day field's arguments, through either constructor.
fn field_args() -> BoxedStrategy<Result<DateField, ()>> {
    prop_oneof![
        [digit_arg(), digit_arg()].prop_map(|d| DateField::new(d).map_err(drop)),
        prop_oneof![0_u8..=42, any::<u8>()].prop_map(|v| DateField::from_value(v).map_err(drop)),
    ]
    .boxed()
}

/// A date's arguments: a year and, often, a month and a day.
type DateArgs = (
    (Result<Year, ()>, Option<u32>, Qualifier),
    Option<(Result<DateField, ()>, Qualifier)>,
    Option<(Result<DateField, ()>, Qualifier)>,
);

fn date_args() -> BoxedStrategy<DateArgs> {
    (
        year_args(),
        option::weighted(0.6, (field_args(), qualifier())),
        option::weighted(0.5, (field_args(), qualifier())),
    )
        .boxed()
}

/// Every constructor of the date, called on its arguments; `None` where one
/// refuses them.
fn build_date(((built, sig, yq), month, day): DateArgs) -> Option<Date> {
    let mut year = built.ok()?;
    if let Some(count) = sig {
        year = year.with_significant_digits(count).ok()?;
    }
    let field = |args: Option<(Result<DateField, ()>, Qualifier)>| {
        args.map(|(built_field, qualifier)| {
            built_field.map(|valid| valid.with_qualifier(qualifier))
        })
        .transpose()
    };
    Date::new(
        year.with_qualifier(yq),
        field(month).ok()?,
        field(day).ok()?,
    )
    .ok()
}

/// A plain complete date's arguments, for a date-time: any year value, any
/// month and day byte, rarely a qualifier.
fn plain_date_args() -> impl Strategy<Value = (i64, u8, u8, Qualifier)> {
    (
        prop_oneof![9 => -10_000_i64..=10_000, 1 => any::<i64>()],
        prop_oneof![9 => 0_u8..=13, 1 => any::<u8>()],
        prop_oneof![9 => 0_u8..=32, 1 => any::<u8>()],
        prop_oneof![9 => Just(Qualifier::default()), 1 => qualifier()],
    )
}

/// A time's arguments: any bytes, and any shift.
fn time_args() -> impl Strategy<Value = (u8, u8, u8, u8, i16, bool)> {
    (
        prop_oneof![0_u8..=25, any::<u8>()],
        prop_oneof![0_u8..=61, any::<u8>()],
        prop_oneof![0_u8..=61, any::<u8>()],
        0_u8..=2,
        prop_oneof![-1500_i16..=1500, any::<i16>()],
        any::<bool>(),
    )
}

/// Every value the constructors build from these arguments.
fn build_values(
    dates: &[DateArgs; 4],
    (year, month, day, qualifier): (i64, u8, u8, Qualifier),
    (hour, minute, second, shift_form, minutes, hours_only): (u8, u8, u8, u8, i16, bool),
    (start_form, end_form, all, members): (u8, u8, bool, [bool; 8]),
) -> Vec<Edtf> {
    let [d0, d1, d2, d3] = dates.map(build_date);
    let mut out: Vec<Edtf> = [d0, d1, d2, d3]
        .iter()
        .flatten()
        .copied()
        .map(Edtf::Date)
        .collect();

    let plain = Year::from_value(year).ok().and_then(|y| {
        let field = |v: u8| {
            DateField::from_value(v)
                .map(|f| f.with_qualifier(qualifier))
                .ok()
        };
        Date::new(y.with_qualifier(qualifier), field(month), field(day)).ok()
    });
    let built_shift = match shift_form {
        0 => Ok(None),
        1 => Ok(Some(TimeShift::UTC)),
        _ => TimeShift::offset(minutes, hours_only).map(Some),
    };
    let datetime = plain.zip(built_shift.ok()).and_then(|(date, shift)| {
        let time = Time::new(hour, minute, second, shift).ok()?;
        DateTime::new(date, time).ok()
    });
    out.extend(datetime.map(Edtf::DateTime));

    let endpoint = |form: u8, date: Option<Date>| match (form, date) {
        (0, Some(x)) => IntervalEndpoint::Date(x),
        (1, Some(x)) => IntervalEndpoint::OnOrBefore(x),
        (2, Some(x)) => IntervalEndpoint::OnOrAfter(x),
        (3, _) => IntervalEndpoint::Unknown,
        _ => IntervalEndpoint::Open,
    };
    let interval = Interval::new(endpoint(start_form, d0), endpoint(end_form, d1)).ok();
    out.extend(interval.map(Edtf::Interval));

    let [
        keep_date,
        keep_datetime,
        keep_interval,
        timed_start,
        timed_end,
        keep_items @ ..,
    ] = members;
    let operand = |timed: bool, date: Option<Date>| {
        if timed {
            datetime.map(RangeOperand::DateTime)
        } else {
            date.map(RangeOperand::Date)
        }
    };
    let span = operand(timed_start, d2)
        .zip(operand(timed_end, d3))
        .and_then(|(a, b)| RangeSpan::new(a, b).ok());
    let items: Vec<RangeItem> = [
        operand(timed_end, d1).map(RangeItem::OnOrBefore),
        operand(timed_start, d2).map(RangeItem::OnOrAfter),
        span.map(RangeItem::Between),
    ]
    .into_iter()
    .zip(keep_items)
    .filter_map(|(item, keep)| item.filter(|_| keep))
    .collect();
    let elements: Vec<SetElement> = [
        d0.filter(|_| keep_date).map(SetElement::Date),
        datetime.filter(|_| keep_datetime).map(SetElement::DateTime),
        interval.filter(|_| keep_interval).map(SetElement::Interval),
    ]
    .into_iter()
    .flatten()
    .chain(items.iter().copied().map(SetElement::Range))
    .collect();
    if let Ok(range) = Range::new(items) {
        out.push(Edtf::Range(range));
    }
    if let Ok(set) = Set::new(set_kind(all), elements) {
        out.push(Edtf::Set(set));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// A value that exists is valid (decision D31).
    ///
    /// Every constructor is called on arbitrary arguments (any `i64`, any
    /// `u8`, any digit mask) and returns; every value it builds keeps the
    /// value rule, and relates soundly to each value built beside it and
    /// to itself. A bound day the constructor accepts is a real day.
    #[test]
    fn constructors_build_only_valid_values(
        dates in [date_args(), date_args(), date_args(), date_args()],
        plain in plain_date_args(),
        time in time_args(),
        shape in (0_u8..=4, 0_u8..=4, any::<bool>(), any::<[bool; 8]>()),
        day in (prop_oneof![any::<i64>(), -10_000_i64..=10_000], any::<u8>(), any::<u8>()),
    ) {
        let values = build_values(&dates, plain, time, shape);
        for left in &values {
            check_value(&observe_value(left, 3));
            for right in &values {
                check_pair(&observe_pair(left, right));
            }
        }
        let (year, month, day_of_month) = day;
        if let Ok(bd) = BoundDate::new(year, month, day_of_month) {
            check_bound_day(&observe_bound_day(bd));
        }
    }
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Generative invariants (issue #21's test ceremony): round-trip identity
//! in both directions, offset monotonicity, and span lengths that match
//! the Julian calendar's own day counts.
//!
//! The arithmetic is also searched over its whole input domain (#345):
//! every `i64` year, edges weighted in, crossed with every `u8` month and
//! day. There the oracles are test-local: the Julian leap rule, month
//! lengths and a Julian day count are re-derived below, independently of
//! the crate (same spirit as `edtf-core/src/properties/proptests.rs`
//! re-deriving the leap rule), and the Gregorian side is `edtf-core`'s own
//! `BoundDate::julian_day_number`, so a bug in the crate's Julian
//! arithmetic cannot cancel itself out.

use edtf_calendars::{
    CalendarError, JulianDate, convert, gregorian_to_julian, is_julian_leap, julian_to_gregorian,
    parse_julian,
};
use edtf_core::{Bound, BoundDate, Edtf, ValueError};
use proptest::prelude::*;
#[cfg(feature = "serde")]
use serde_json::{Value, json};

/// The last day of a month; 0 for a month no calendar has, so that no day
/// is within it.
const fn last_day(month: u8, leap: bool) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// The written-date offset: how many days later the Julian nominal date
/// `year-month-day` falls than the Gregorian nominal date of those fields.
///
/// `None` when the fields are not a day in both calendars.
fn offset(year: i64, month: u8, day: u8) -> Option<i128> {
    let converted = julian_to_gregorian(JulianDate::new(year, month, day).ok()?).ok()?;
    let nominal = BoundDate::new(year, month, day).ok()?;
    converted
        .julian_day_number()
        .checked_sub(nominal.julian_day_number())
}

/// The earliest and latest Gregorian days of `value`; `None` when an end is
/// open or unknown, which this crate never builds.
fn bound_days(value: &Edtf) -> Option<(BoundDate, BoundDate)> {
    let bounds = value.bounds();
    match (bounds.earliest, bounds.latest) {
        (Bound::Date(earliest), Bound::Date(latest)) => Some((earliest, latest)),
        _ => None,
    }
}

/// How many days `earliest` to `latest` holds, both ends included.
fn day_count((earliest, latest): (BoundDate, BoundDate)) -> usize {
    (earliest.julian_day_number()..=latest.julian_day_number()).count()
}

/// The independent oracle for `parse_julian`'s shape.
///
/// Scanned from the end, the text is up to two `-dd` groups after an
/// optional `-` and one or more digits. Returns the year's sign and digits
/// and the groups' values when the shape holds.
fn julian_shape(text: &str) -> Option<(bool, &str, Vec<u8>)> {
    let two_digits = |group: &str| {
        (group.len() == 2 && group.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| group.parse().ok())
            .flatten()
    };
    let mut rest = text;
    let mut fields = Vec::new();
    for _ in 0_u8..2 {
        let Some((before, group)) = rest.rsplit_once('-') else {
            break;
        };
        // The group only counts if a year is left before it.
        if before.trim_start_matches('-').is_empty() {
            break;
        }
        let Some(field) = two_digits(group) else {
            break;
        };
        fields.insert(0, field);
        rest = before;
    }
    let (negative, digits) = rest
        .strip_prefix('-')
        .map_or((false, rest), |unsigned| (true, unsigned));
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some((negative, digits, fields))
}

/// A string near the three forms (signs, letters, short and long fields,
/// extra groups), mixed with arbitrary text. In the last, most are a real
/// day, or one just past its month.
fn julian_text() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[-+]?[0-9]{0,25}(-[0-9a+]{0,3}){0,3}",
        "-?[0-9]{1,6}(-[0-9]{2}){0,2}",
        "-?[0-9]{1,6}-(0[1-9]|1[0-2])-[0-3][0-9]",
    ]
}

const fn is_gregorian_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

/// The year, month and day of a valid proleptic Gregorian date across a
/// wide year range.
fn gregorian_fields() -> impl Strategy<Value = (i64, u8, u8)> {
    (-1_000_000_i64..=1_000_000, 1_u8..=12).prop_flat_map(|(year, month)| {
        (1_u8..=last_day(month, is_gregorian_leap(year))).prop_map(move |day| (year, month, day))
    })
}

/// Two years, the first no later than the second.
fn ordered_years() -> impl Strategy<Value = (i64, i64)> {
    (-100_000_i64..=100_000).prop_flat_map(|earlier| (Just(earlier), earlier..=200_000))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Gregorian to Julian and back is the identity.
    #[test]
    fn round_trips_from_gregorian((year, month, day) in gregorian_fields()) {
        let gregorian = BoundDate::new(year, month, day).expect("a real Gregorian day");
        let julian = gregorian_to_julian(gregorian).expect("valid Gregorian date converts");
        prop_assert_eq!(julian_to_gregorian(julian), Ok(gregorian), "via {}", julian);
    }

    /// The Julian-Gregorian offset never shrinks as time advances: for the
    /// same nominal month/day, a later year's offset is >= an earlier
    /// year's (day <= 28 so the nominal date exists in every year).
    #[test]
    fn offset_is_monotonic(
        (earlier, later) in ordered_years(), month in 1_u8..=12, day in 1_u8..=28
    ) {
        let before = offset(earlier, month, day).expect("a day both calendars have");
        let after = offset(later, month, day).expect("a day both calendars have");
        prop_assert!(before <= after, "{} then {}", before, after);
    }

    /// A year span covers exactly the Julian year's own day count, and its
    /// endpoints are the converted first and last days.
    #[test]
    fn year_span_has_julian_length(year in -9_000_i64..=9_000) {
        let value = convert(year, None, None).expect("year converts");
        let span = bound_days(&value).expect("a converted year is closed");
        let expected = if is_julian_leap(year) { 366 } else { 365 };
        prop_assert_eq!(day_count(span), expected, "Julian {} spans {}..{}", year, span.0, span.1);
    }

    /// A month span covers exactly the Julian month's own day count.
    #[test]
    fn month_span_has_julian_length(year in -9_000_i64..=9_000, month in 1_u8..=12) {
        let value = convert(year, Some(month), None).expect("month converts");
        let span = bound_days(&value).expect("a converted month is closed");
        prop_assert_eq!(day_count(span), usize::from(last_day(month, is_julian_leap(year))));
    }

    /// Day-precision conversion agrees with the span endpoints: converting
    /// the first/last Julian day of a month lands on its span's bounds.
    #[test]
    fn day_conversion_agrees_with_spans(year in -9_000_i64..=9_000, month in 1_u8..=12) {
        let value = convert(year, Some(month), None).expect("month converts");
        let (earliest, latest) = bound_days(&value).expect("a converted month is closed");
        let first = convert(year, Some(month), Some(1)).expect("day converts");
        prop_assert_eq!(bound_days(&first), Some((earliest, earliest)));
        let last_julian = last_day(month, is_julian_leap(year));
        let last = convert(year, Some(month), Some(last_julian)).expect("day converts");
        prop_assert_eq!(bound_days(&last), Some((latest, latest)));
    }

    /// `convert` over any parts returns, and agrees with the arithmetic.
    ///
    /// An `Ok` value's bounds are the
    /// arithmetic's first and last Gregorian days of the Julian span, and
    /// its text parses back to it; an `OutOfRange` is a span whose
    /// arithmetic is refused or leaves the years -9999 to 9999.
    #[test]
    fn convert_returns_edtf_matching_the_arithmetic(
        year in prop_oneof![any::<i64>(), -10_100_i64..=10_100],
        month in prop_oneof![any::<Option<u8>>(), (1_u8..=12).prop_map(Some), Just(None)],
        day in prop_oneof![any::<Option<u8>>(), (1_u8..=31).prop_map(Some), Just(None)],
    ) {
        let result = convert(year, month, day);
        let days_of_year = |first: (u8, u8), last: (u8, u8)| {
            Ok((JulianDate::new(year, first.0, first.1)?, JulianDate::new(year, last.0, last.1)?))
        };
        let span = match (month, day) {
            (Some(named), Some(only)) => days_of_year((named, only), (named, only)),
            (Some(named), None) => {
                days_of_year((named, 1), (named, last_day(named, is_julian_leap(year))))
            }
            (None, None) => days_of_year((1, 1), (12, 31)),
            (None, Some(_)) => Err(CalendarError::InvalidDate),
        };
        let Ok((first, last)) = span else {
            prop_assert_eq!(result, Err(CalendarError::InvalidDate));
            return Ok(());
        };
        let days = julian_to_gregorian(first)
            .and_then(|earliest| Ok((earliest, julian_to_gregorian(last)?)));
        match (result, days) {
            (Ok(value), Ok(expected)) => {
                prop_assert_eq!(bound_days(&value), Some(expected));
                prop_assert_eq!(Edtf::parse(&value.to_string()), Ok(value.clone()));
                prop_assert_eq!(matches!(value, Edtf::Date(_)), day.is_some());
            }
            (Err(CalendarError::OutOfRange), Ok((earliest, latest))) => {
                let four_digits = |date: BoundDate| (-9999..=9999).contains(&date.year());
                prop_assert!(
                    !four_digits(earliest) || !four_digits(latest),
                    "{}..{} is within four digits", earliest, latest
                );
            }
            (Err(refusal), Err(arithmetic)) => prop_assert_eq!(refusal, arithmetic),
            (other, arithmetic) => {
                return Err(TestCaseError::fail(format!("{other:?} for {arithmetic:?}")));
            }
        }
    }

    /// `parse_julian` reads exactly the three forms.
    ///
    /// Any text the oracle
    /// shapes as `Y`, `Y-MM` or `Y-MM-DD` reads to its parts (or is out of
    /// range when the year will not fit `i64`), and any other text is
    /// `Malformed`.
    #[test]
    fn parse_julian_accepts_exactly_the_three_forms(text in julian_text()) {
        let parsed = parse_julian(&text);
        match julian_shape(&text) {
            None => prop_assert_eq!(parsed, Err(CalendarError::Malformed)),
            Some((negative, digits, fields)) => {
                let expected = digits
                    .parse::<i128>()
                    .ok()
                    .and_then(|size| if negative { size.checked_neg() } else { Some(size) })
                    .and_then(|signed| i64::try_from(signed).ok())
                    .map(|year| (year, fields.first().copied(), fields.get(1).copied()))
                    .ok_or(CalendarError::OutOfRange);
                prop_assert_eq!(parsed, expected);
            }
        }
    }
}

/// The Julian leap rule, re-derived: every fourth year, no century
/// exception, astronomical numbering. Deliberately not the crate's
/// `is_julian_leap`, so a change to that rule is a counter-example here.
const fn julian_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0
}

/// Whether the fields name a proleptic Julian calendar date.
fn names_julian_date(year: i64, month: u8, day: u8) -> bool {
    (1..=last_day(month, julian_leap(year))).contains(&day)
}

/// Julian Day Number of a proleptic Julian date, by counting days.
///
/// Not the crate's Fliegel–Van Flandern form: the days before `year`
/// (365 a year plus one per leap year from 0 up to it, which is
/// `⌊(year + 3) / 4⌋` for either sign), then the days before the month,
/// then the day. Julian 0000-01-01 is JDN 1 721 058.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "an i64 year times 365 is far inside i128, so no term can overflow"
)]
fn julian_day_count(year: i64, month: u8, day: u8) -> i128 {
    let years = i128::from(year);
    let before_month: i128 = (1..month)
        .map(|earlier| i128::from(last_day(earlier, julian_leap(year))))
        .sum();
    1_721_058 + 365 * years + (years + 3).div_euclid(4) + before_month + i128::from(day) - 1
}

/// The JDNs of the first and last Gregorian days whose year fits `i64`.
///
/// # Errors
///
/// `BoundDate` refuses a 1 January or a 31 December, which every year has.
fn gregorian_jdn_limits() -> Result<(i128, i128), ValueError> {
    let first = BoundDate::new(i64::MIN, 1, 1)?;
    let last = BoundDate::new(i64::MAX, 12, 31)?;
    Ok((first.julian_day_number(), last.julian_day_number()))
}

/// Any `i64` year, with the edges weighted in: the `i64` limits, the
/// Julian years where the Gregorian year leaves `i64`, the years around
/// zero and the reform, and leap and century years.
///
/// `None` when a Gregorian limit has no Julian year in `i64`.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "both edges are far more than 400 years inside i64, and the multiples stay inside its limits"
)]
fn any_year() -> Option<impl Strategy<Value = i64>> {
    // Where the Gregorian year leaves `i64`. Only a centre for sampling;
    // the properties judge the result by the oracles above.
    let edge = |year, month, day| {
        let limit = BoundDate::new(year, month, day).ok()?;
        Some(gregorian_to_julian(limit).ok()?.year())
    };
    let low = edge(i64::MIN, 1, 1)?;
    let high = edge(i64::MAX, 12, 31)?;
    Some(prop_oneof![
        4 => any::<i64>(),
        2 => i64::MIN..=i64::MIN + 400,
        2 => i64::MAX - 400..=i64::MAX,
        2 => low - 400..=low + 400,
        2 => high - 400..=high + 400,
        2 => -10_000_i64..=10_000,
        2 => (i64::MIN.div_euclid(400) + 1..=i64::MAX.div_euclid(400))
            .prop_map(|cycle| cycle * 400),
        2 => (i64::MIN.div_euclid(100) + 1..=i64::MAX.div_euclid(100))
            .prop_map(|century| century * 100),
    ])
}

/// Any month and day value.
///
/// Most draws are `0..=13` and `0..=32`, where
/// the valid values and the first invalid ones on each side sit; February
/// and the days 28 to 32, where the leap rule and the month lengths
/// decide, are weighted in; the rest are any `u8`.
fn any_fields() -> impl Strategy<Value = (u8, u8)> {
    let month = prop_oneof![3 => 0_u8..=13, 1 => Just(2_u8), 1 => any::<u8>()];
    let day = prop_oneof![2 => 0_u8..=32, 2 => 28_u8..=32, 1 => any::<u8>()];
    (month, day)
}

/// Any Julian day, over the years of [`any_year`] and weighted as
/// [`any_fields`] is.
///
/// `None` as for [`any_year`].
fn any_julian_date() -> Option<impl Strategy<Value = JulianDate>> {
    Some(
        (any_year()?, any_fields())
            .prop_filter_map("no such Julian day", |(year, (month, day))| {
                JulianDate::new(year, month, day).ok()
            }),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8192))]

    /// `JulianDate::new` returns for any `i64` year and any `u8` month and
    /// day: the day of those fields when they name one, and `InvalidDate`
    /// when they do not.
    #[test]
    fn a_julian_date_is_built_exactly_from_a_real_day(
        year in any_year().expect("both limits convert"), (month, day) in any_fields()
    ) {
        let built = JulianDate::new(year, month, day)
            .map(|date| (date.year(), date.month(), date.day()));
        let expected = if names_julian_date(year, month, day) {
            Ok((year, month, day))
        } else {
            Err(CalendarError::InvalidDate)
        };
        prop_assert_eq!(built, expected);
    }

    /// Every day `julian_to_gregorian` returns is the Julian date's own
    /// day, and `gregorian_to_julian` takes it back to the date given,
    /// over the whole `i64` year range.
    #[test]
    fn every_converted_day_round_trips_over_all_years(
        date in any_julian_date().expect("both limits convert")
    ) {
        if let Ok(converted) = julian_to_gregorian(date) {
            prop_assert_eq!(
                converted.julian_day_number(),
                julian_day_count(date.year(), date.month(), date.day()),
                "Julian {} gave {}", date, converted
            );
            prop_assert_eq!(gregorian_to_julian(converted), Ok(date), "via {}", converted);
        }
    }

    /// The only refusal is `OutOfRange`, and it comes exactly when the
    /// Julian date's Gregorian year leaves `i64`.
    #[test]
    fn out_of_range_only_past_the_i64_years(
        date in any_julian_date().expect("both limits convert")
    ) {
        let (first, last) = gregorian_jdn_limits().expect("every year has both days");
        let day_number = julian_day_count(date.year(), date.month(), date.day());
        let past = !(first..=last).contains(&day_number);
        prop_assert_eq!(
            julian_to_gregorian(date).err(),
            past.then_some(CalendarError::OutOfRange),
            "Julian {}", date
        );
    }
}

/// A stored document (decision D31): a text near the three forms, or the
/// object of three numbers a `JulianDate` once was.
#[cfg(feature = "serde")]
fn document() -> impl Strategy<Value = Value> {
    prop_oneof![
        3 => julian_text().prop_map(Value::String),
        1 => (any::<i64>(), any_fields())
            .prop_map(|(year, (month, day))| json!({"year": year, "month": month, "day": day})),
    ]
}

#[cfg(feature = "serde")]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(8192))]

    /// Every `JulianDate` serialises to its printed text, and that
    /// text deserialises to it.
    #[test]
    fn a_julian_date_is_stored_as_its_text(
        date in any_julian_date().expect("both limits convert")
    ) {
        let stored = serde_json::to_string(&date).expect("a Julian day serialises");
        prop_assert_eq!(&stored, &format!("\"{date}\""));
        prop_assert_eq!(serde_json::from_str::<JulianDate>(&stored).ok(), Some(date));
    }

    /// A document deserialises if and only if it is a text
    /// `parse_julian` gives three parts for, and `JulianDate::new`
    /// takes them.
    #[test]
    fn only_the_text_of_a_real_day_deserialises(stored in document()) {
        let named = stored.as_str().and_then(|text| match parse_julian(text) {
            Ok((year, Some(month), Some(day))) => JulianDate::new(year, month, day).ok(),
            _ => None,
        });
        let read = serde_json::from_str::<JulianDate>(&stored.to_string()).ok();
        prop_assert_eq!(read, named, "{}", stored);
    }
}

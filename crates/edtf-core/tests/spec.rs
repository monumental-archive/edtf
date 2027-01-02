// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Spec-derived tests beyond ISO's own examples, which `tests/iso.rs` holds
//! the parser to: the edges of the calendar, the reject list (spec-notes §5)
//! and the D-decisions (spec-notes §9).

use edtf_core::{
    Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, Precision, Qualifier, Range,
    RangeSpan, Relation, Set, SetKind, Time, TimeShift, ValueError, Year, YearKind, is_valid,
    level,
};

fn assert_level(input: &str, want: u8) {
    assert_eq!(level(input), Some(want), "level of {input:?}");
}

fn assert_invalid(input: &str) {
    assert!(!is_valid(input), "{input:?} should be invalid");
}

#[test]
fn level0_dates() {
    assert_level("2000-02-29", 0); // leap day, leap year
}

/// A leap second follows 23:59:59 UTC (ISO 8601-1 4.3.10, 3.1.1.24), which
/// with no shift may be any minute of the local day (D3).
#[test]
fn a_second_of_60_is_the_last_of_a_utc_day() {
    for time in [
        "23:59:60Z",
        "19:59:60-04:00",
        "05:29:60+05:30",
        "00:59:60+01",
        "23:59:60",
        "12:00:60",
    ] {
        let input = format!("1985-04-12T{time}");
        let parsed = Edtf::parse(&input);
        assert_eq!(
            parsed.as_ref().map(Edtf::level),
            Ok(0),
            "level of {input:?}"
        );
        assert_eq!(
            parsed.map(|value| value.to_string()).as_deref(),
            Ok(input.as_str()),
            "{input:?} prints as written"
        );
    }
    for time in ["12:00:60Z", "23:58:60Z", "12:00:60+01:00", "23:59:60+01:00"] {
        assert_invalid(&format!("1985-04-12T{time}"));
    }
}

/// A shift is an hour of 00 to 23 and a minute of 00 to 59 with its sign
/// (ISO 8601-1 4.3.13, 4.3.8, 4.3.9), and is positive at zero (D4).
#[test]
fn a_shift_is_an_hour_and_a_minute() {
    for shift in ["+15:00", "+14:30", "+23:59", "-23:59", "+23", "-23"] {
        let input = format!("1985-04-12T23:20:30{shift}");
        let parsed = Edtf::parse(&input);
        assert_eq!(
            parsed.as_ref().map(Edtf::level),
            Ok(0),
            "level of {input:?}"
        );
        assert_eq!(
            parsed.map(|value| value.to_string()).as_deref(),
            Ok(input.as_str()),
            "{input:?} prints as written"
        );
    }
    for shift in ["+24:00", "+24", "+04:60", "-00:00", "-00"] {
        assert_invalid(&format!("1985-04-12T23:20:30{shift}"));
    }
}

#[test]
fn level1_features() {
    assert_level("Y170000002", 1);
    assert_level("Y-170000002", 1);
    assert_level("2001-24", 1);
    assert_level("1985%", 1);
}

#[test]
fn level2_features() {
    assert_level("2001-41", 2); // semestral 2
    assert_level("[..1984]", 2);
    assert_level("[1984..]", 2);
    assert_level("[1670..1672]", 2);
    assert_level("{..1983-12-31,1984-10-10..1984-11-01,1984-11-05..}", 2);
    assert_level("..2004-06-01/2004-06-20..", 2);
}

/// The level of a text is of the features it uses, and that of a value is of
/// its canonical form (spec-notes §8).
#[test]
fn the_level_of_a_text_is_of_the_features_it_uses() {
    for (input, of_text, of_value) in [
        // Individual (8.4.5) and group (8.4.4) qualification, which A.6.6
        // lists at level 2, of what complete qualification can say.
        ("?1985", 2, 1),
        ("?1985-?04-?12", 2, 1),
        ("2015-02?-?28", 2, 1),
        ("?1985?", 2, 1),
        ("?-1985", 2, 1),
        ("?1985-04?", 2, 1),
        ("1985?-?04", 2, 1),
        ("1985?-04?", 2, 1),
        ("1985?-04-12?", 2, 1),
        ("1985-?04?", 2, 1),
        ("1985-04?-12?", 2, 1),
        ("1985-04-?12?", 2, 1),
        // An end of an interval is at the level of its own text.
        ("?1985/1990", 2, 1),
        ("1985/?1990", 2, 1),
        ("../?1985", 2, 1),
        ("?1985/", 2, 1),
        // Each of these is its value's canonical form.
        ("1985?", 1, 1),
        ("1985-04-12?", 1, 1),
        ("Y17000?", 1, 1),
        ("1985?/1990", 1, 1),
        ("2004-06~-11", 2, 2),
        ("1985-?04", 2, 2),
        ("..?1985/1990", 2, 2),
    ] {
        assert_level(input, of_text);
        assert_eq!(
            Edtf::parse(input).as_ref().map(Edtf::level),
            Ok(of_value),
            "level of the value of {input:?}"
        );
    }
}

/// An interval asks for no more than its parts do (10.3.2, D16).
#[test]
fn an_interval_is_at_the_level_of_its_parts() {
    // The masks are shapes of A.5.5.
    assert_level("2004-06-XX/2004-07-03", 1);
    assert_level("201X/2020", 1);
    assert_level("1985-XX-XX/..", 1);
    assert_level("/20XX", 1);
    // The masks are shapes of 9.2.2, level 2 on their own (A.6.7).
    assert_level("1XX3/2020", 2);
    assert_level("156X-12-25/1570", 2);
    assert_level("XXXX/1990", 2);
    assert_level("../198X-01-02~", 2);
}

#[test]
fn calendar_validation() {
    assert_invalid("1985-02-30");
    assert_invalid("1985-04-31");
    assert_invalid("2001-02-29"); // not a leap year
    assert_invalid("1900-02-29"); // centennial, not leap
    assert!(is_valid("2000-02-29")); // divisible by 400
    assert!(is_valid("1985-0X-31")); // months 01,03,05,07,08 complete it (D11)
    assert_invalid("1985-02-3X"); // no completion: Feb has no day 30-39
    assert_invalid("X900-02-29"); // no X900 year is a leap year
    assert!(is_valid("XXXX-02-29")); // some leap year exists
    assert_invalid("1985-00");
    assert_invalid("1985-13");
    assert_invalid("2004-20"); // 13-20 unassigned
    assert_invalid("1985-04-00");
    assert_invalid("1985-04-32");
    assert_invalid("2001-21-05"); // seasons cannot carry a day
}

#[test]
fn reject_list_not_edtf() {
    assert_invalid("P1Y2M"); // duration
    assert_invalid("R12/1985/1990"); // recurring interval
    assert_invalid("1985-4-12"); // single-digit month
    assert_invalid("1985-04-12T23:20"); // reduced-precision time
    assert_invalid("1985-04-12T24:00:00"); // hour 24
    assert_invalid("hello");
    assert_invalid("");
    assert_invalid("1985 -04"); // whitespace
}

/// A.6.5 examples 3 to 6: the three forms of 6.3, and their combination,
/// are expressions of their own.
#[test]
fn bare_ranges_are_read_at_level_2() {
    for text in [
        "..1984",
        "1984..",
        "1670..1673",
        "..1983-12-31,1984-10-10..1984-11-01,1984-11-05..",
    ] {
        let range = Edtf::parse(text).expect(text);
        assert!(
            matches!(&range, Edtf::Range(value) if value.items().len() == text.split(',').count()),
            "expected a range with an item for each part, got {range:?}"
        );
        assert_eq!(range.level(), 2, "{text}");
        assert_eq!(range.to_string(), text);
    }
}

/// 6.3 d combines the three forms of 6.3 and nothing else.
#[test]
fn a_range_never_holds_a_plain_date() {
    for text in ["1984,1985", "1984,1985..1990", "1985..1990,1984"] {
        assert_invalid(text);
    }
}

/// An item of a range that stands alone breaks the rules it breaks in a
/// set, at its own place in the text.
#[test]
fn a_bare_range_keeps_the_rules_of_a_range_in_a_set() {
    for (text, message, offset) in [
        ("..", "'..' alone is not an element", 0),
        ("1984..,", "empty element", 7),
        (",1984..", "empty element", 0),
        ("1984,1985..1990", "needs a '..' before or after it", 0),
        ("1984..1990..", "cannot contain multiple '..'", 6),
        ("1984..1990..1995", "cannot contain multiple '..'", 6),
        ("..1980,1985-13..1990", "month must be", 12),
        ("1985..1985-04-12T24:00:00", "hour must be", 17),
        ("1990..1985", "range end precedes range start", 6),
        ("1984.. ", "whitespace is not allowed", 6),
    ] {
        let refused = Edtf::parse(text).expect_err(text);
        assert!(refused.message.contains(message), "{text}: {refused}");
        assert_eq!(refused.offset, offset, "{text}");
    }
}

/// A solidus makes an interval, whose `..` belongs to its end (10.6).
#[test]
fn a_text_with_a_solidus_is_an_interval() {
    let bounded = Edtf::parse("..1985/1990").expect("an interval parses");
    assert!(matches!(bounded, Edtf::Interval(_)), "{bounded:?}");
}

/// The marks of each item are the range's, those of either end of `a..b`
/// among them.
#[test]
fn a_bare_range_answers_for_the_marks_of_its_items() {
    for (text, flags) in [
        ("1670..1673,..1985?", (true, false, false)),
        ("1985~..", (false, true, false)),
        ("..198X", (false, false, true)),
        ("1670..1673", (false, false, false)),
        ("1670?..1673", (true, false, false)),
        ("1670..1673~", (false, true, false)),
        ("167X..1673", (false, false, true)),
        ("1985-04-12T23:20:30..1986", (false, false, false)),
    ] {
        let range = Edtf::parse(text).expect(text);
        let marks = (
            range.is_uncertain(),
            range.is_approximate(),
            range.has_unspecified(),
        );
        assert_eq!(marks, flags, "{text}");
    }
}

#[test]
fn decisions() {
    assert_invalid("-0000"); // D2
    assert_invalid("../.."); // D6: no dated endpoint
    assert_invalid("/");
    assert_invalid("../");
    assert_invalid("/..");
    assert_invalid("1950S0"); // D7: precision bounds
    assert_invalid("1950S5");
    assert!(is_valid("1950S4"));
    assert_invalid("195XS2"); // S cannot combine with X
    assert_invalid("-12345"); // D13: >4-digit negative needs Y-form
    assert!(is_valid("-1985-04-12")); // D17: negative year with month/day
    assert_level("-1985-04-12", 1);

    // D20: no leading zeros in Y-year significands. Found by cargo-fuzz:
    // "Y08470847E1S9" used to parse with a 9-digit S-budget, then its
    // canonical zero-stripped form failed to reparse.
    assert_invalid("Y08470847E1S9");
    assert_invalid("Y-01694194E1S9");
    assert_invalid("Y018470");
    assert_invalid("Y012E3");
    assert!(is_valid("Y8470847E1S8"));
    assert_invalid("{}");
    assert_invalid("{1960,}");
    assert_invalid("{1960, 1961}"); // space
    assert_invalid("[..]");
    assert_invalid("1985-04-12/1985-04-12T10:00:00"); // datetime interval endpoint

    // D32: EDTF letters are upper case only.
    assert_invalid("198x");
    assert_invalid("y17e7");
    assert_invalid("1950s2");
    assert_invalid("1985-04-12t23:20:30z");
}

/// What `input` prints as, and whether that text parses to the same value.
fn canonical(input: &str) -> Option<(String, bool)> {
    let value = Edtf::parse(input).ok()?;
    let text = value.to_string();
    let same = Edtf::parse(&text).is_ok_and(|reparsed| reparsed == value);
    Some((text, same))
}

/// Assert `input` prints as `text`, and is the value `text` parses to.
fn assert_canonical(input: &str, text: &str) {
    assert_eq!(canonical(input), Some((text.to_owned(), true)), "{input:?}");
}

/// The level of `input` as a text, and of its value.
fn levels(input: &str) -> Option<(u8, u8)> {
    level(input).zip(Edtf::parse(input).ok().map(|value| value.level()))
}

/// 4.7.2 recommends against a letter-prefixed year within ±9999 and does not
/// refuse it (D1): it is the year its four-digit form writes.
#[test]
fn a_should_is_a_recommendation() {
    for (input, text, of_text, of_value) in [
        ("Y1985", "1985", 1, 0),
        ("Y-1985", "-1985", 1, 1),
        ("Y12", "0012", 1, 0),
        ("Y9999", "9999", 1, 0),
        ("Y1E3", "1000", 2, 0),
        ("Y999E1", "9990", 2, 0),
        // The four digits write two zeros more, and both count (4.4.3).
        ("Y12S1", "0012S3", 2, 2),
        ("Y-1E3S1", "-1000S1", 2, 2),
        ("Y1985-04-12", "1985-04-12", 1, 0),
        ("Y1985-04-12T23:20:30", "1985-04-12T23:20:30", 1, 0),
    ] {
        assert_canonical(input, text);
        assert_eq!(levels(input), Some((of_text, of_value)), "{input:?}");
    }
    // One past the four digits has no other form.
    assert_canonical("Y10000", "Y10000");
    assert_canonical("Y1E4", "Y1E4");
}

/// Each form of a year is the year component (4.7.2, 4.7.3, 4.7.4), so a
/// month, a sub-year code and a day follow any of them, and the calendar's
/// rules hold for the date (D11).
#[test]
fn a_year_in_any_form_takes_a_month_and_a_day() {
    for (input, of_value) in [
        ("Y12345-04-12", 1),
        ("Y-12345-04", 1),
        ("Y12345-XX", 1),
        ("Y12345-21", 1),
        ("Y17E7-04", 2),
        ("Y17E7S3-04-12", 2),
        ("1950S2-04-12", 2),
        ("1950S2-02-29", 2),
        ("-1950S2-33", 2),
        ("1950S2-XX-3X", 2),
        ("Y12345-04-12T23:20:30", 1),
        ("-1985S2-04-12T23:20:30Z", 2),
        ("Y12345-04-12/Y12346", 1),
        ("{Y12345-04..Y12346-02}", 2),
        ("[1950S2-04,..Y17E7-04]", 2),
        ("[1950S2-04..1960-04]", 2),
        ("Y12345-04..Y12345-06", 2),
    ] {
        assert_canonical(input, input);
        assert_eq!(levels(input), Some((of_value, of_value)), "{input:?}");
    }
    for refused in [
        // 1900 is the one year the digits admit, and is no leap year.
        "1900S4-02-29",
        "Y12345-02-30",
        "Y12345-02-29",
        "Y12345-13",
        "Y12345-21-01",
        // 10^17 years, and no February has the day.
        "Y900000000000000000S1-02-30",
        "Y9E17S1-0X-32",
        "19XXS2-04",
        "Y12345-04T23:20:30",
        "Y12345-04-12?T23:20:30",
    ] {
        assert_invalid(refused);
    }
}

/// The letter-prefixed year substitutes for the year component (4.7.2), so a
/// qualifier stands at its left as at any component's (4.5, 8.4.5).
#[test]
fn a_year_in_any_form_takes_a_qualifier_to_its_left() {
    for (input, text, of_value) in [
        ("?Y17000", "Y17000?", 1),
        ("~Y17000?", "Y17000%", 1),
        ("?Y17E7", "Y17E7?", 2),
        ("?Y17000S3", "Y17000S3?", 2),
        ("?Y17000-04", "Y17000?-04", 2),
        ("?Y17000-?04", "Y17000-04?", 1),
        ("?Y1985", "1985?", 1),
    ] {
        assert_canonical(input, text);
        assert_eq!(levels(input), Some((2, of_value)), "{input:?}");
    }
}

/// An exponent and a count are each `[i]`, a positive integer (4.4.2, 4.4.3),
/// which zeros lead in the explicit forms alone (4.3.2; D20).
#[test]
fn an_exponent_and_a_count_are_positive_integers() {
    for refused in [
        "Y17000E0",
        "Y17E07",
        "1950S02",
        "Y12345S02",
        "Y0",
        "Y-0",
        "Y01985",
        "Y17E-7",
    ] {
        assert_invalid(refused);
    }
}

/// A negative year is a number of years before year zero (4.4.1.2), so its
/// open digits never reach 0000.
#[test]
fn a_negative_year_never_reaches_year_zero() {
    for refused in ["0000/-0050S2", "0000/-0099", "-0000S2"] {
        assert_invalid(refused);
    }
    assert_canonical("-0099/-0050S2", "-0099/-0050S2");
    let before_zero = Edtf::parse("-0050S2").expect("a negative year of two digits");
    let zero = Edtf::parse("0000").expect("year zero");
    assert_eq!(
        before_zero.relation(&zero).definite(),
        Some(Relation::Before)
    );
}

/// A rule of a four-digit year holds for the negative one (4.4.1.2 a, D17):
/// its digits may be unspecified (4.6.3), and it dates a time of day
/// (A.4.3). Its level is that of its parts.
#[test]
fn a_negative_year_is_the_year_component() {
    for (input, level) in [
        ("-01XX", 1),
        ("-201X", 1),
        ("-1XX3", 2),
        ("-XXXX", 2),
        ("-01XX-12-25", 2),
        ("-1985-04-12T23:20:30", 1),
        ("-1985-04-12T23:20:30Z", 1),
    ] {
        assert_level(input, level);
        assert_eq!(
            Edtf::parse(input).map(|value| value.to_string()),
            Ok(input.to_owned()),
            "{input} prints back as written"
        );
    }
    for refused in [
        "-0000",
        "-01XXS2",
        "-1985-04-XXT23:20:30",
        "-1985-04-12?T23:20:30",
        "-0000-04-12T23:20:30",
        // No year ending in 1 is a leap year, before zero as after (D11).
        "-00X1-02-29",
    ] {
        assert_invalid(refused);
    }
}

/// The date `value` is, if it is one.
const fn as_date(value: &Edtf) -> Option<Date> {
    match *value {
        Edtf::Date(date) => Some(date),
        Edtf::DateTime(_) | Edtf::Interval(_) | Edtf::Set(_) | Edtf::Range(_) => None,
    }
}

#[test]
fn model_accessors() {
    let parsed = Edtf::parse("2004-06~-11").expect("a qualified day parses");
    let day = as_date(&parsed).expect("a day is a date");
    assert!(day.year().qualifier().approximate);
    assert!(day.month().expect("a month").qualifier().approximate);
    assert!(!day.day().expect("a day").qualifier().is_qualified());
    assert_eq!(day.precision(), Precision::Day);
    assert_eq!(day.year().value(), Some(2004));

    let spring = Edtf::parse("2001-21").expect("a season parses");
    let season = as_date(&spring).expect("a season is a date");
    assert_eq!(season.precision(), Precision::Season);

    let interval = Edtf::parse("1985-04-12/..").expect("an interval parses");
    assert!(
        matches!(&interval, Edtf::Interval(value) if matches!(value.end(), IntervalEndpoint::Open)),
        "expected an interval with an open end, got {interval:?}"
    );

    let set = Edtf::parse("[1667,1760-12]").expect("a set parses");
    assert!(
        matches!(&set, Edtf::Set(value)
            if value.kind() == SetKind::OneMember && value.elements().len() == 2),
        "expected a one-member set of two elements, got {set:?}"
    );
}

/// Each of two seasons can be any day of its year (D12), so only their years
/// can be out of order (D18).
#[test]
fn seasons_of_one_year_are_in_order() {
    for text in ["2012-23/2012-21", "2012-21/2012-23"] {
        assert_eq!(level(text), Some(1), "{text}");
    }
    let refused = Edtf::parse("2013-21/2012-23").expect_err("a later year comes first");
    assert_eq!(refused.message, "interval end precedes interval start");
    assert_eq!(refused.offset, 8);
}

#[test]
fn error_offsets_point_at_the_problem() {
    fn offset_of(input: &str) -> Option<usize> {
        Edtf::parse(input).err().map(|err| err.offset)
    }
    assert_eq!(offset_of("1985-13"), Some(5)); // the bad month
    assert_eq!(offset_of("1985-02-30"), Some(8)); // the bad day
    assert_eq!(offset_of("1985-04-12T25:00:00"), Some(11)); // the bad hour
    assert_eq!(offset_of("1985-04-12T23:20:30+24:00"), Some(20)); // the bad shift hour
    assert_eq!(offset_of("1985 -04"), Some(4)); // the space
    assert_eq!(offset_of("2004/2003"), Some(5)); // the out-of-order end
    assert_eq!(offset_of("{1960,1985-00}"), Some(11)); // bad month inside a set
    assert_eq!(offset_of("../1985-13"), Some(8)); // bad month after '..' prefix
}

#[test]
fn rejection_edges_carry_precise_errors() {
    fn assert_message(input: &str, expected: &str) {
        let message = Edtf::parse(input).map_err(|err| err.to_string());
        assert!(
            message.as_ref().is_err_and(|text| text.contains(expected)),
            "{input:?} should be refused with {expected:?}, got {message:?}"
        );
    }
    // One year range for every spelling (D30): an exponent too large is
    // the same error as the year it would produce.
    assert_message("Y1E100001", "year out of supported range");
    // A shift's hour and minute are refused as the time of day's are.
    assert_message("1985-04-12T10:00:00+24:00", "hour must be 00-23");
    assert_message("1985-04-12T10:00:00+05:60", "minute must be 00-59");
    // A range is a single '..' between two dates.
    assert_message("[1985..1990..1995]", "multiple '..'");
}

/// Decision D30: a year has at most 18 digits, whichever way it is spelled,
/// and every year that parses can be bounded, compared and ordered.
#[test]
fn years_have_one_supported_range() {
    fn message_of(input: &str) -> Option<&'static str> {
        Edtf::parse(input).err().map(|err| err.message)
    }
    for input in [
        "Y999999999999999999",
        "Y-999999999999999999",
        "Y9E17",
        "Y99E16",
    ] {
        assert!(is_valid(input), "{input:?} is at or inside the limit");
    }
    for input in [
        "Y1000000000000000000",
        "Y1E18",
        "Y-1E18",
        "Y9223372036854775807",
        "Y1E19",
        "Y1E30",
        "Y1E100000",
        "Y10000000000000000000",
        "Y99999999999999999999",
        "Y1E100001",
    ] {
        assert_eq!(
            message_of(input),
            Some("year out of supported range"),
            "{input:?}"
        );
    }
    // The error sits at the year's first digit, after any sign.
    for (input, offset) in [
        ("Y10000000000000000000", 1),
        ("Y99999999999999999999", 1),
        ("Y1E100001", 1),
        ("Y-1E18", 2),
    ] {
        assert_eq!(
            Edtf::parse(input).map_err(|err| err.offset),
            Err(offset),
            "{input:?}"
        );
    }
    // A significant-digit sweep stays inside the limit because the year does.
    assert_invalid("Y9E18S1");
    assert_invalid("Y99E17S1");
    let sweep = Edtf::parse("Y9E17S1")
        .expect("the widest sweep parses")
        .summary();
    assert_eq!(
        (sweep.earliest.as_deref(), sweep.latest.as_deref()),
        (
            Some("900000000000000000-01-01"),
            Some("999999999999999999-12-31")
        )
    );
    // No interval or set can hide an uncomputable year any more.
    for input in [
        "Y1E30/1985",
        "Y2E30/Y1E30",
        "Y8E20202/Y9E18S1",
        "[Y1E19,1985]",
        "{Y1E19..Y1E19}",
    ] {
        assert_invalid(input);
    }
    assert_eq!(
        message_of("Y9E17/Y8E17"),
        Some("interval end precedes interval start")
    );
}

#[test]
fn a_set_holds_intervals_and_date_times() {
    // D9: a member is any date and time expression (ISO 8601-2 6.1, 6.2;
    // 8601-1 3.1.3.1), and a `..` in an interval is its endpoint's (10.6).
    for input in [
        "{1985/1990,2000}",
        "[1985-04-12T23:20:30,1990]",
        "[-1985-04-12T23:20:30,1990]",
        "[..1985/1990]",
        "{1985/,2000}",
    ] {
        assert_level(input, 2);
        let printed = Edtf::parse(input).map(|set| set.to_string());
        assert_eq!(printed.as_deref(), Ok(input));
    }
}

/// A `..` applies to any date and time expression (6.3, 3.2.2): a date in
/// any form, or a date and time. An interval is none, since a `..` beside
/// its end is that end's (10.6), nor is a set.
#[test]
fn a_range_end_is_any_date() {
    for input in [
        "[1800~..1829~]",
        "[198X..1990]",
        "[2001-21..2001-23]",
        "[1985..1990-05]",
        "[1950S2..2000]",
        "[1985-04-12T23:20:30..1985-04-13T01:00:00]",
        "[..1985-04-12T23:20:30]",
        "[1985-04-12T23:20:30Z..]",
        "[-0100..Y17E7]",
        "[2004-~06-11..2005]",
        "1985-04-12T23:20:30..1990,..198X~",
        // Bounds are days (D23), so two times of one day are in order.
        "[1985-04-12T23:20:30..1985-04-12T01:00:00]",
    ] {
        assert_level(input, 2);
        let printed = Edtf::parse(input).map(|value| value.to_string());
        assert_eq!(printed.as_deref(), Ok(input));
    }
    for input in [
        "[1985/1990..2000]",
        "[1990..198X]",
        "[1985-04-12T23:20:30..1985-04-11T23:20:30]",
        "{{1985},1990}",
        "[[1985]..1990]",
    ] {
        assert_invalid(input);
    }
}

#[test]
fn component_flags_reach_into_sets() {
    // The `any_date` sweep must see every set element shape.
    let uncertain = Edtf::parse("[1985?]").expect("an uncertain member parses");
    assert!(uncertain.is_uncertain());
    let approximate = Edtf::parse("[..1985~]").expect("an approximate bound parses");
    assert!(approximate.is_approximate());
    let masked = Edtf::parse("[198X]").expect("a masked member parses");
    assert!(masked.has_unspecified());
    for input in ["{1985?/1990,2000}", "{1985/1990?,2000}"] {
        let interval = Edtf::parse(input).expect("an uncertain interval member parses");
        assert!(interval.is_uncertain(), "{input}");
    }
    let plain = Edtf::parse("[1985/1990,1985-04-12T23:20:30]").expect("plain members parse");
    assert!(!plain.is_uncertain());
    for (input, marked) in [
        ("[1985..1990]", false),
        ("[1985?..1990]", true),
        ("[1985..1990?]", true),
    ] {
        let range = Edtf::parse(input).expect("a range parses");
        assert_eq!(range.is_uncertain(), marked, "{input}");
    }
}

#[test]
fn edtf_implements_fromstr() {
    let value: Edtf = "1985-04".parse().expect("a month parses");
    assert_eq!(value.to_string(), "1985-04");
    "1985-13".parse::<Edtf>().expect_err("there is no month 13");
}

#[test]
fn component_flags_reach_into_interval_endpoints() {
    // Open/unknown endpoints carry no date: the sweep must fall through to
    // the other endpoint, and short-circuit when the first already matches.
    for (input, uncertain) in [("../1985?", true), ("1985?/..", true), ("../1985", false)] {
        let interval = Edtf::parse(input).expect("an open interval parses");
        assert_eq!(interval.is_uncertain(), uncertain, "{input}");
    }
}

#[test]
fn summary_spells_every_kind_precision_and_bound() {
    // Kinds, and the precision word only dates and datetimes carry.
    for (input, kind, precision) in [
        ("1985", "date", Some("year")),
        ("1985-04", "date", Some("month")),
        ("2001-21", "date", Some("season")),
        ("1985-04-12", "date", Some("day")),
        ("1985-04-12T10:00:00Z", "datetime", Some("day")),
        ("1985/1987", "interval", None),
        ("[1985,1987]", "set", None),
        ("1985..1987", "range", None),
    ] {
        let summary = Edtf::parse(input).expect("every kind parses").summary();
        assert_eq!(summary.kind, kind, "{input}");
        assert_eq!(summary.precision, precision, "{input}");
    }
    // The four bound cases: a day, either infinity, and unknown (None).
    for (input, earliest, latest) in [
        ("../1985-04", Some("-infinity"), Some("1985-04-30")),
        ("1985-04-12/..", Some("1985-04-12"), Some("infinity")),
        ("1985/", Some("1985-01-01"), None),
    ] {
        let summary = Edtf::parse(input).expect("an interval parses").summary();
        assert_eq!(summary.earliest.as_deref(), earliest, "{input}");
        assert_eq!(summary.latest.as_deref(), latest, "{input}");
    }
    // Canonical form, level and the three flags ride along.
    let uncertain = Edtf::parse("?2004-?06-?11")
        .expect("a qualified day parses")
        .summary();
    assert_eq!(uncertain.canonical, "2004-06-11?");
    assert_eq!(uncertain.level, 1);
    assert!(uncertain.uncertain && !uncertain.approximate && !uncertain.unspecified);
    let masked = Edtf::parse("156X~")
        .expect("a qualified decade parses")
        .summary();
    assert!(!masked.uncertain && masked.approximate && masked.unspecified);
}

/// Under the `serde` feature a value is its canonical EDTF text.
///
/// It serialises as the string and deserialises by parsing it, so JSON can
/// only build what the parser accepts (decision D31). The object is the
/// field-by-field shape the model once had, holding month 16: it is
/// refused, not deserialised into a value whose bounds would panic.
#[cfg(feature = "serde")]
#[test]
fn serde_is_the_canonical_string() {
    let value: Edtf =
        serde_json::from_str("\"2004-06-11%\"").expect("the canonical string deserialises");
    assert_eq!(
        value,
        Edtf::parse("2004-06-11%").expect("the same text parses")
    );
    assert_eq!(
        serde_json::to_string(&value).expect("a value serialises"),
        "\"2004-06-11%\""
    );
    let messy: Edtf =
        serde_json::from_str("\"?2004-?06-?11\"").expect("a non-canonical string deserialises");
    assert_eq!(
        serde_json::to_string(&messy).expect("a value serialises"),
        "\"2004-06-11?\""
    );

    let refused =
        serde_json::from_str::<Edtf>("\"2004-16-11%\"").expect_err("there is no month 16");
    assert!(
        refused
            .to_string()
            .contains("month must be 01-12 or a sub-year code 21-41"),
        "{refused}"
    );
    let object = r#"{"Date":{"year":{"kind":{"Standard":{"negative":false,"digits":[2,0,0,4]}},"significant_digits":null,"qualifier":{"uncertain":true,"approximate":true}},"month":{"digits":[1,6],"qualifier":{"uncertain":true,"approximate":true}},"day":{"digits":[1,1],"qualifier":{"uncertain":true,"approximate":true}}}}"#;
    assert_eq!(serde_json::from_str::<Edtf>(object).ok(), None);
}

/// Assert each result is refused with exactly its rule's message.
fn assert_rules(cases: Vec<(Result<(), ValueError>, &str)>) {
    for (result, message) in cases {
        assert_eq!(
            result.map_err(ValueError::message),
            Err(message),
            "expected the rule {message:?}"
        );
    }
}

/// The date of these fields.
///
/// # Errors
///
/// The rule the year, a field or their combination breaks.
fn date(year: i64, month: Option<u8>, day: Option<u8>) -> Result<Date, ValueError> {
    Date::new(
        Year::from_value(year)?,
        month.map(DateField::from_value).transpose()?,
        day.map(DateField::from_value).transpose()?,
    )
}

/// A four-digit year of these digits.
///
/// # Errors
///
/// The rule the digits break, which is what the tests below ask for.
fn standard(negative: bool, digits: [Option<u8>; 4]) -> Result<Year, ValueError> {
    Year::new(YearKind::Standard { negative, digits })
}

/// Every rule a year's constructors check, named in the error: the same
/// text the parser reports for input that breaks the same rule (D31).
#[test]
fn year_constructors_name_the_rule_their_arguments_break() {
    let exponential = |significand, exponent| {
        Year::new(YearKind::Exponential {
            significand,
            exponent,
        })
        .map(drop)
    };
    let masked = standard(false, [Some(1), Some(9), None, None]);
    assert_rules(vec![
        (
            standard(false, [Some(10), Some(0), Some(0), Some(0)]).map(drop),
            "year digits must be 0-9",
        ),
        (
            standard(true, [Some(0); 4]).map(drop),
            "-0000 is not a valid year",
        ),
        (
            Year::new(YearKind::Big { value: i64::MAX }).map(drop),
            "year out of supported range",
        ),
        (
            Year::new(YearKind::Big { value: 0 }).map(drop),
            "a Y-prefixed year cannot be zero",
        ),
        (
            exponential(0, 5),
            "exponential year significand cannot be zero",
        ),
        (exponential(2, 64), "year out of supported range"),
        (exponential(1, 18), "year out of supported range"),
        (
            exponential(17_000, 0),
            "exponential year exponent cannot be zero",
        ),
        (
            Year::from_value(i64::MIN).map(drop),
            "year out of supported range",
        ),
        (
            masked
                .and_then(|valid| valid.with_significant_digits(2))
                .map(drop),
            "significant digits cannot combine with unspecified digits",
        ),
        (
            Year::from_value(1985)
                .and_then(|valid| valid.with_significant_digits(5))
                .map(drop),
            "significant digits must be 1-4 for a four-digit year",
        ),
        (
            Year::from_value(1985)
                .and_then(|valid| valid.with_significant_digits(0))
                .map(drop),
            "significant digits must be 1-4 for a four-digit year",
        ),
        (
            Year::from_value(12_345)
                .and_then(|valid| valid.with_significant_digits(6))
                .map(drop),
            "significant digits exceed the year's digit count",
        ),
    ]);
    assert_eq!(exponential(17, 7), Ok(()));
    // Within ±9999 the year is the one its four digits write (4.7.2).
    assert_eq!(
        Year::new(YearKind::Big { value: -9999 }),
        Year::from_value(-9999)
    );
    // Zeros beside an unspecified digit are not the year -0000.
    assert_eq!(
        standard(true, [Some(0), Some(0), Some(0), None]).map(|year| year.value()),
        Ok(None)
    );
}

/// Every rule a date's constructors check, named in the error (D31).
#[test]
fn date_constructors_name_the_rule_their_arguments_break() {
    let whole = Year::from_value(1900)
        .and_then(|valid| valid.with_significant_digits(4))
        .expect("four significant digits fit a four-digit year");
    let common_year = Year::from_value(1985).expect("a four-digit year");
    let february = DateField::from_value(2).expect("two digits");
    let masked_month = DateField::new([Some(2), None]).expect("a masked field");
    assert_rules(vec![
        (
            DateField::new([Some(0), Some(10)]).map(drop),
            "date field digits must be 0-9",
        ),
        (
            DateField::from_value(100).map(drop),
            "date field digits must be 0-9",
        ),
        (
            Date::new(whole, Some(february), DateField::from_value(29).ok()).map(drop),
            "day is out of range for the month",
        ),
        (
            date(1985, None, Some(1)).map(drop),
            "a day requires a month",
        ),
        (
            date(1985, Some(13), None).map(drop),
            "month must be 01-12 or a sub-year code 21-41",
        ),
        (
            date(1985, Some(0), None).map(drop),
            "month must be 01-12 or a sub-year code 21-41",
        ),
        (
            Date::new(common_year, Some(masked_month), None).map(drop),
            "no calendar month matches the unspecified digits",
        ),
        (
            date(1985, Some(21), Some(1)).map(drop),
            "sub-year groupings cannot carry a day",
        ),
        (
            date(1985, Some(2), Some(29)).map(drop),
            "day is out of range for the month",
        ),
        (
            date(1985, Some(4), Some(0)).map(drop),
            "day is out of range for the month",
        ),
    ]);
    // The rules refuse only what they name: a leap day in a leap year builds.
    assert_eq!(date(2000, Some(2), Some(29)).map(drop), Ok(()));
}

/// Every rule a time's and a date-time's constructors check (D31).
#[test]
fn time_constructors_name_the_rule_their_arguments_break() {
    let midnight = Time::new(0, 0, 0, None).expect("midnight is a time");
    let datetime_date =
        "a date-time's date must be complete, unqualified and without unspecified digits";
    let day = date(-1985, Some(4), Some(12)).expect("a day of a negative year");
    let qualified = |uncertain, approximate| {
        let qualifier = Qualifier {
            uncertain,
            approximate,
        };
        DateTime::new(day.qualified(qualifier), midnight).map(drop)
    };
    let masked_day = DateField::new([Some(1), None])
        .and_then(|masked| Date::new(day.year(), day.month(), Some(masked)))
        .expect("a masked day");
    assert_rules(vec![
        (
            Time::new(24, 0, 0, None).map(drop),
            "hour must be 00-23 (24 is not allowed)",
        ),
        (Time::new(0, 60, 0, None).map(drop), "minute must be 00-59"),
        (Time::new(0, 0, 61, None).map(drop), "second must be 00-60"),
        (
            TimeShift::offset(1440, false).map(drop),
            "hour must be 00-23 (24 is not allowed)",
        ),
        (
            TimeShift::offset(-1440, true).map(drop),
            "hour must be 00-23 (24 is not allowed)",
        ),
        (
            TimeShift::offset(90, true).map(drop),
            "an hours-only time shift has no minutes",
        ),
        (
            date(1985, Some(4), None)
                .and_then(|month| DateTime::new(month, midnight))
                .map(drop),
            datetime_date,
        ),
        (DateTime::new(masked_day, midnight).map(drop), datetime_date),
        (qualified(true, false), datetime_date),
        (qualified(false, true), datetime_date),
    ]);
    assert_eq!(qualified(false, false), Ok(()));
    for (minutes, hours_only) in [(1439, false), (-1439, false), (1380, true), (-1380, true)] {
        assert_eq!(
            TimeShift::offset(minutes, hours_only).map(drop),
            Ok(()),
            "{minutes} minutes"
        );
    }
}

/// A time with its shift holds a second of 60 only at 23:59 UTC (D3), whether
/// the shift comes with the time or after it.
#[test]
fn a_time_holds_a_second_of_60_at_the_end_of_a_utc_day() {
    let offset = |minutes, hours_only| {
        TimeShift::offset(minutes, hours_only)
            .map(Some)
            .expect("a shift")
    };
    let utc = Some(TimeShift::UTC);
    let refused = Err("second 60 must fall at 23:59:60 UTC");
    for (hour, minute, shift, want) in [
        (23, 59, utc, Ok(())),
        (19, 59, offset(-240, false), Ok(())),
        (5, 29, offset(330, false), Ok(())),
        (0, 59, offset(60, true), Ok(())),
        (23, 59, None, Ok(())),
        (12, 0, None, Ok(())),
        (12, 0, utc, refused),
        (23, 58, utc, refused),
        (12, 0, offset(60, false), refused),
        (23, 59, offset(60, false), refused),
    ] {
        let whole = Time::new(hour, minute, 60, shift);
        let added = Time::new(hour, minute, 60, None).and_then(|time| time.with_shift(shift));
        assert_eq!(whole, added, "{hour}:{minute} with {shift:?}");
        assert_eq!(
            whole.map(drop).map_err(ValueError::message),
            want,
            "{hour}:{minute} with {shift:?}"
        );
    }
    // No other second is asked where it falls.
    assert_eq!(Time::new(12, 0, 59, utc).map(drop), Ok(()));
}

/// `Z` is the UTC designator; a numeric shift is not one, even of zero.
#[test]
fn only_the_designator_is_utc() {
    let zero = TimeShift::offset(0, false).expect("a zero shift");
    assert!(TimeShift::UTC.is_utc(), "Z");
    assert!(!zero.is_utc(), "+00:00");
}

/// Every rule an interval's and a set's constructors check (D31).
#[test]
fn interval_and_set_constructors_name_the_rule_their_arguments_break() {
    let earlier = date(1985, None, None).expect("a year");
    let later = date(1990, None, None).expect("a year");
    assert_rules(vec![
        (
            Interval::new(IntervalEndpoint::OnOrAfter(earlier), IntervalEndpoint::Open).map(drop),
            "'..'-suffixed date is only allowed as interval end",
        ),
        (
            Interval::new(
                IntervalEndpoint::Open,
                IntervalEndpoint::OnOrBefore(earlier),
            )
            .map(drop),
            "'..'-prefixed date is only allowed as interval start",
        ),
        (
            Interval::new(IntervalEndpoint::Open, IntervalEndpoint::Unknown).map(drop),
            "interval needs at least one dated endpoint",
        ),
        (
            Interval::new(
                IntervalEndpoint::Date(later),
                IntervalEndpoint::Date(earlier),
            )
            .map(drop),
            "interval end precedes interval start",
        ),
        (
            Set::new(SetKind::OneMember, Vec::new()).map(drop),
            "set must contain at least one element",
        ),
        (
            Range::new(Vec::new()).map(drop),
            "range must contain at least one item",
        ),
        (
            RangeSpan::new(later.into(), earlier.into()).map(drop),
            "range end precedes range start",
        ),
    ]);
}

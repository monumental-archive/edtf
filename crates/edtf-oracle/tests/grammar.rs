// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the reader reads beside ISO's own examples: the edges of each rule
//! and condition, and that it reads what it writes.

extern crate alloc;

use alloc::collections::BTreeSet;

use edtf_oracle::{Rule, characters, grammar, read, rules, write};
use proptest::{collection::vec, prelude::*, sample::select};

/// The level of `text`; `None` is a refusal.
fn level(text: &str) -> Option<u8> {
    read(text).map(|reading| reading.level())
}

/// Assert each text is EDTF, whatever its level.
fn assert_read(texts: &[&str]) {
    for text in texts {
        assert!(read(text).is_some(), "{text:?} is refused");
    }
}

/// Assert each text is refused.
fn assert_refused(texts: &[&str]) {
    for text in texts {
        let reading = read(text);
        assert!(reading.is_none(), "{text:?} is read: {reading:?}");
    }
}

/// Whether `text` is EDTF, and its reading uses `rule`.
fn is_read_by(text: &str, rule: &'static Rule) -> bool {
    read(text).is_some_and(|reading| reading.read_by(rule).next().is_some())
}

proptest! {
    /// The one grammar writes and reads: what it writes with a rule, it
    /// reads with that rule.
    #[test]
    fn a_rule_writes_what_it_reads(
        rule in select(rules().collect::<Vec<_>>()),
        choices in vec(any::<u8>(), 0..256),
    ) {
        let text = write(rule, &choices);
        prop_assert!(is_read_by(&text, rule), "{} wrote {text:?}", rule.name);
    }
}

/// With no choices left each choice is the first, and a writer stops there.
#[test]
fn the_first_choices_of_each_rule_write_a_text_it_reads() {
    for rule in rules() {
        let text = write(rule, &[]);
        assert!(is_read_by(&text, rule), "{} wrote {text:?}", rule.name);
    }
}

/// Choices that break a condition are spent, and those left write another
/// text: `02-30` of no month is not what comes back.
#[test]
fn choices_that_write_no_edtf_are_passed_over() {
    let texts: BTreeSet<String> = (0..64_u8)
        .flat_map(|first| [0_u8, 1, 2, 3, 4].map(|second| [first, second].repeat(20)))
        .map(|choices| write(&grammar::COMPLETE_DATE, &choices))
        .collect();
    assert!(texts.len() > 50, "{texts:?}");
    for text in &texts {
        assert!(is_read_by(text, &grammar::COMPLETE_DATE), "{text:?}");
    }
}

#[test]
fn the_name_of_each_rule_is_its_own() {
    let names: BTreeSet<&str> = rules().map(|rule| rule.name).collect();
    assert_eq!(names.len(), rules().count());
}

#[test]
fn the_characters_are_those_the_grammar_names() {
    assert_eq!(
        characters(),
        "0123456789XYESTZ-+:/.,?~%{}[]"
            .chars()
            .collect::<BTreeSet<_>>()
    );
}

/// The level of a text is the lowest of its readings, and the highest of the
/// rules one reading used.
#[test]
fn a_text_has_the_lowest_level_of_its_readings() {
    // 9.2.2 reads these at level 2, and A.5.5 at level 1.
    assert_eq!(level("1985-XX"), Some(1));
    assert_eq!(level("1985-04-XX?"), Some(1));
    assert_eq!(level("-1985-XX"), Some(1));
    // An individual qualifier is level 2 whatever its value says.
    assert_eq!(level("?1985"), Some(2));
    assert_eq!(level("1985-21/.."), Some(1));
    assert_eq!(level("1985/1XX3"), Some(2));
    assert_eq!(level(""), None);
}

/// A rule is said to have read the parts it read, and no other's.
#[test]
fn a_reading_gives_the_text_of_each_use() {
    let reading = read("1984-10/1985-11").expect("an interval");
    let parts = |rule| reading.read_by(rule).collect::<Vec<_>>();
    assert_eq!(parts(&grammar::MONTH), ["10", "11"]);
    assert_eq!(parts(&grammar::YEAR_AND_MONTH), ["1984-10", "1985-11"]);
    assert_eq!(parts(&grammar::DATED_INTERVAL), ["1984-10/1985-11"]);
    assert_eq!(parts(&grammar::DAY), [""; 0]);
}

/// An end with unspecified digits is read by 4.6, qualified or not, and one
/// with every digit written by 4.5.
#[test]
fn an_interval_end_is_read_by_what_it_uses() {
    for (text, rule) in [
        ("2004-06-XX/2004-07-03", &grammar::UNSPECIFIED_ENDPOINT),
        ("2004-06-XX~/2004-07-03", &grammar::UNSPECIFIED_ENDPOINT),
        ("2004-06~/2004-07-03", &grammar::QUALIFIED_ENDPOINT),
        (
            "2004-~06-XX/2004-07-03",
            &grammar::PARTLY_QUALIFIED_ENDPOINT,
        ),
    ] {
        assert!(is_read_by(text, rule), "{text:?} by {}", rule.name);
    }
}

/// ISO 8601-1 Table 1, and the leap year of 3.1.1.21.
#[test]
fn a_month_has_the_days_of_table_1() {
    let lengths = [
        ("01", 31_u8),
        ("02", 28_u8),
        ("03", 31_u8),
        ("04", 30_u8),
        ("05", 31_u8),
        ("06", 30_u8),
        ("07", 31_u8),
        ("08", 31_u8),
        ("09", 30_u8),
        ("10", 31_u8),
        ("11", 30_u8),
        ("12", 31_u8),
    ];
    for (month, length) in lengths {
        for day in 1..=31_u8 {
            let text = format!("1985-{month}-{day:02}");
            assert_eq!(read(&text).is_some(), day <= length, "{text:?}");
        }
    }
    assert_read(&["2000-02-29", "1984-02-29", "0000-02-29", "-0004-02-29"]);
    assert_refused(&["1900-02-29", "1985-02-29", "-0001-02-29", "2000-02-30"]);
    assert_refused(&["1985-00", "1985-13", "1985-20", "1985-42", "1985-04-00"]);
    assert_refused(&["1985-4", "1985-04-1", "1985-21-05", "2004?-04-31"]);
}

#[test]
fn an_unspecified_digit_has_a_completion() {
    assert_read(&["1985-0X-31", "XXXX-02-29", "XXX4-02-29", "1985-04-3X"]);
    assert_read(&["1985-XX-31", "XX00-02-29", "1985-X2-2X"]);
    assert_refused(&["1985-02-3X", "X900-02-29", "XXX1-02-29", "1985-X4-31"]);
    assert_refused(&["1985-2X", "-01XXS2", "195XS2", "1985-04-4X"]);
}

/// A negative year is the year component (4.4.1.2 a): any digit of it may be
/// unspecified (4.6.3), and its level is that of its digits' shape.
#[test]
fn a_negative_year_has_unspecified_digits() {
    for (texts, of) in [
        (["-201X", "-01XX", "-01XX?", "-000X"], 1),
        (["-1XXX", "-XXXX", "-1XX3", "-X985"], 2),
        (["-01XX-12-25", "-198X-04", "-XXXX-21", "?-01XX"], 2),
    ] {
        for text in texts {
            assert_eq!(level(text), Some(of), "{text:?}");
        }
    }
    assert_refused(&["-0000", "-00X1-02-29", "--01XX", "-XXX", "X-198"]);
    // No completion is -0000, so the last is -0001 (D2).
    assert_read(&["-0001/-000X", "-000X/-0009", "-000X/0000", "-01XX/-0199"]);
    assert_refused(&["0000/-000X", "-000X/-0010", "-0099/-01XX"]);
    // Without the sign, 0000 is one (8601-1 4.3.2).
    assert_read(&["000X/0000", "XXXX/0000"]);
}

#[test]
fn a_year_is_in_range() {
    assert_read(&["Y10000", "Y-10000", "Y1E4", "Y999999999999999999", "Y1E17"]);
    // 4.7.2 recommends four digits for these, and does not refuse them.
    assert_read(&["Y9999", "Y1985", "Y-1985", "Y1E3", "Y1"]);
    assert_refused(&["Y0", "Y-0", "Y012345", "Y"]);
    assert_refused(&["Y1000000000000000000", "Y1E18", "Y10E17", "Y1E19", "Y1E"]);
    assert_refused(&["12345", "-12345", "-0000"]);
    // An exponent is a positive integer, and no zero leads it (4.4.2).
    assert_refused(&["Y17000E0", "Y17000E00", "Y17E07", "Y017E7"]);
}

/// 4.7.2, 4.7.3 and 4.7.4 each define the year component: it is qualified on
/// either side (4.5), and a month and a day follow it.
#[test]
fn each_form_of_a_year_is_the_year_component() {
    for (texts, of) in [
        (["Y17000?", "Y12345-04", "Y12345-04-12", "Y-12345-21"], 1),
        (["Y17E7?", "Y17E7-04", "1950S2-04-12", "1950S2-33"], 2),
        (["?Y17000", "~Y17000?", "?Y17E7S2", "?Y17000-04"], 2),
        (["Y17000?-04", "Y17000-04?-12", "1950S2-~04", "Y17E7-XX"], 2),
        (["Y12345-XX", "Y12345-04-XX", "Y12345-XX-XX", "Y1985-24"], 1),
    ] {
        for text in texts {
            assert_eq!(level(text), Some(of), "{text:?}");
        }
    }
    assert_eq!(level("Y12345-04-12T23:20:30"), Some(1));
    assert_eq!(level("1950S2-04-12T23:20:30"), Some(2));
    // A date under open digits has a completion (D11).
    assert_read(&["1950S2-02-29", "Y20000-02-29", "Y9E17S1-02-29"]);
    assert_refused(&["1900S4-02-29", "Y12345-02-29", "Y12345-02-30"]);
    assert_refused(&["Y9E17S1-02-30", "Y9E17S1-02-3X", "19XXS2-04"]);
    assert_read(&["Y12345-04-12/Y12346", "Y12345-04..Y12346-02"]);
    assert_refused(&["Y12346/Y12345-12", "Y12345-04..Y12345-03"]);
}

/// The years of a negative year end before year zero (4.4.1.2), where its
/// count of significant digits leaves every digit but zeros open.
#[test]
fn a_negative_year_ends_before_year_zero() {
    assert_read(&["-0099/-0050S2", "-0050S2/-0099", "-0050S2/0000"]);
    assert_refused(&["0000/-0050S2", "0000/-0009S3", "-0000S2"]);
    assert_read(&["0000/0050S2", "0050S2/0000"]);
}

#[test]
fn significant_digits_are_within_the_year() {
    assert_read(&["1950S1", "1950S4", "-1985S2", "Y12345S5"]);
    assert_read(&["Y17E7S9", "Y100000000000000000S18", "0000S2"]);
    assert_refused(&[
        "1950S0", "1950S04", "1950S5", "1950S", "Y12345S6", "Y17E7S10", "1950S14",
    ]);
}

#[test]
fn a_time_of_day_has_its_ranges() {
    assert_read(&[
        "1985-04-12T00:00:00",
        "1985-04-12T23:59:59",
        "1985-04-12T12:30:60",
    ]);
    assert_refused(&[
        "1985-04-12T24:00:00",
        "1985-04-12T23:60:00",
        "1985-04-12T23:20:61",
    ]);
    assert_refused(&[
        "1985-04T23:20:30",
        "1985-02-30T23:20:30",
        "-1985-02-29T23:20:30",
        "-0000-04-12T23:20:30",
        "-1985-04-XXT23:20:30",
        "-01XX-04-12T23:20:30",
        "-1985-04-12?T23:20:30",
    ]);
    assert_eq!(level("1985-04-12T23:20:30"), Some(0));
    assert_eq!(level("-1985-04-12T23:20:30"), Some(1));
    assert_eq!(level("-1985-04-12T23:20:30Z"), Some(1));
    assert_read(&["1985-04-12T23:20:30+23:59", "1985-04-12T23:20:30-23:59"]);
    assert_read(&["1985-04-12T23:20:30+00", "1985-04-12T23:20:30+00:00"]);
    assert_read(&["1985-04-12T23:20:30-00:01", "1985-04-12T23:20:30-23"]);
    assert_refused(&["1985-04-12T23:20:30-00", "1985-04-12T23:20:30-00:00"]);
    assert_refused(&["1985-04-12T23:20:30+24", "1985-04-12T23:20:30+04:60"]);
}

/// A leap second follows 23:59:59 UTC (8601-1 4.3.10, 3.1.1.24), counted
/// round the day; with no shift it may be in any minute.
#[test]
fn a_leap_second_ends_a_day_of_utc() {
    assert_read(&["1985-04-12T23:59:60Z", "1985-04-12T23:59:60+00"]);
    assert_read(&["1985-04-12T19:59:60-04:00", "1985-04-12T05:29:60+05:30"]);
    assert_read(&["1985-04-12T00:59:60+01", "1985-04-12T22:59:60-01"]);
    assert_read(&["1985-04-12T23:59:60", "1985-04-12T12:00:60"]);
    assert_read(&["Y12345-04-12T23:59:60Z"]);
    assert_refused(&["Y12345-04-12T12:00:60Z"]);
    assert_refused(&["1985-04-12T12:00:60Z", "1985-04-12T23:58:60Z"]);
    assert_refused(&["1985-04-12T12:00:60+01:00", "1985-04-12T23:59:60+01:00"]);
    assert_refused(&["1985-04-12T23:59:60-01", "1985-04-12T00:59:60-01"]);
    assert_read(&["1985-04-12T12:00:59Z", "1985-04-12T12:00:59+01:00"]);
}

/// A start can be as early as the end is late, and no later (D18).
#[test]
fn an_end_is_not_before_its_start() {
    assert_read(&["2004-06/2004", "198X/1985", "1985/198X", "1985/1985"]);
    assert_read(&["1985-04-12/1985-04-12", "-0100/-0099", "-0001/0000"]);
    assert_refused(&["2004/2003", "1985-04-12/1985-04-11", "-0099/-0100"]);
    assert_refused(&["199X/1989", "1985-XX-31/1985-01-30", "1990/198X"]);
    assert_read(&["1985-XX-31/1985-01-31", "1985-12-31/1985-XX-XX"]);
    assert_read(&["1985-02-28/1985-02", "2000-02-29/2000-02"]);
    assert_refused(&["1985-03-01/1985-02", "2000-03-01/2000-02"]);
    // The digits that are not significant are any, counted from the left.
    assert_read(&["1999/1950S2", "1950S2/1900", "Y171999999/Y171010000S3"]);
    assert_refused(&["2000/1950S2", "1950S2/1899", "Y172000000/Y171010000S3"]);
    assert_read(&["-1950S2/-1999", "-1900/-1950S2", "Y339000/Y339E3"]);
    assert_refused(&["-1950S2/-2000", "-1899/-1950S2", "Y17E7/Y169999999"]);
    // A start that is `..date` has no earliest day.
    assert_read(&["..2004/2003", "2004/2003.."]);
    assert_refused(&["[1673..1670]", "1984-10-10..1984-10-09"]);
}

/// The months of each sub-year grouping (D12), a season's being its whole
/// year: it starts no later than the last day of its first month, and ends on
/// the last day of its last.
#[test]
fn a_grouping_has_its_months() {
    let months = [
        (
            "21 22 23 24 25 26 27 28 29 30 31 32",
            "2001-01",
            "2000-12",
            "2001-12-31",
            "2002-01-01",
        ),
        ("33", "2001-01", "2000-12", "2001-03-31", "2001-04-01"),
        ("34", "2001-04", "2001-03", "2001-06-30", "2001-07-01"),
        ("35", "2001-07", "2001-06", "2001-09-30", "2001-10-01"),
        ("36", "2001-10", "2001-09", "2001-12-31", "2002-01-01"),
        ("37", "2001-01", "2000-12", "2001-04-30", "2001-05-01"),
        ("38", "2001-05", "2001-04", "2001-08-31", "2001-09-01"),
        ("39", "2001-09", "2001-08", "2001-12-31", "2002-01-01"),
        ("40", "2001-01", "2000-12", "2001-06-30", "2001-07-01"),
        ("41", "2001-07", "2001-06", "2001-12-31", "2002-01-01"),
    ];
    for (codes, first, before, last, after) in months {
        for code in codes.split(' ') {
            assert_read(&[
                &format!("2001-{code}/{first}"),
                &format!("{last}/2001-{code}"),
            ]);
            assert_refused(&[
                &format!("2001-{code}/{before}"),
                &format!("{after}/2001-{code}"),
            ]);
        }
    }
    // Each of two seasons can be any day of its year, so only the years order.
    assert_read(&["2012-23/2012-21", "2012-28/2012-25"]);
    assert_refused(&["2013-21/2012-23", "2000-01-01/1999-24"]);
}

#[test]
fn an_interval_has_one_dated_end() {
    assert_refused(&["../..", "/", "../", "/..", "1985/1986/1987"]);
    assert_refused(&["1985../1990", "1985/..1990", "1985/1990-04-12T23:20:30"]);
    assert_read(&[
        "..1985/",
        "/1985..",
        "../1985..",
        "..1985/..",
        "..1985/1990..",
    ]);
}

#[test]
fn a_set_is_closed_and_has_members() {
    assert_read(&["{1985}", "[1985]", "{1985/1990,2000}", "[..1985/1990]"]);
    assert_read(&["[1985-04-12T23:20:30,1990]", "{..1985,1986..}"]);
    assert_refused(&[
        "{}",
        "{1985",
        "{1985]",
        "{1985,}",
        "{,1985}",
        "{1985,,1986}",
    ]);
    assert_refused(&["{[1985],1986}", "{1985, 1986}", "[..]", "{1985}{1986}"]);
}

#[test]
fn a_range_standing_alone_holds_ranges() {
    assert_read(&["1984..1990,1995..", "..-0100", "Y-17000..1985"]);
    assert_refused(&["1984,1985", "1984,1985..1990", "..1984,", "..", "..1984.."]);
}

/// What a `..` applies to is any date, or a date and time of day (6.3,
/// 3.2.2), and never an interval (10.6).
#[test]
fn a_range_applies_to_any_date() {
    for text in [
        "[1985..1990-05]",
        "[198X..1990]",
        "[1985?..1990]",
        "[2001-21..2001-23]",
        "[1950S2..1990]",
        "[1950S4-04..1990-01]",
        "Y12345-04-12T23:20:30..Y12346-02",
        "1985..Y17E7-04-12T23:20:30Z",
        "[1985-04-12T23:20:30..1990-01-01]",
        "1985-04-12T23:20:30..",
        "..1985-04-12T23:20:30Z",
    ] {
        assert_eq!(level(text), Some(2), "{text:?}");
    }
    assert_refused(&["[1985/1990..2000]", "[1985..1990/2000]", "[1990..198X]"]);
    assert_refused(&["Y12345-04-12T23:20:30..Y12345-04-11"]);
}

/// A time of day is on its day, whatever its shift, and two on one day are
/// in order (D18, D23).
#[test]
fn a_range_of_times_is_ordered_by_its_days() {
    assert_read(&[
        "1985-04-12T23:20:30..1985-04-12T01:00:00",
        "1985-04-12T23:20:30-05:00..1985-04-12T01:00:00+04",
        "1985-04-12T23:20:30..1985-04",
        "1985-04..1985-04-01T00:00:00",
        "-1985-04-12T23:20:30..-1985-04-12",
    ]);
    assert_refused(&[
        "1985-04-12T23:20:30..1985-04-11T23:20:30",
        "1985-04-12T23:20:30-05:00..1985-04-11",
        "1985-05..1985-04-30T23:20:30Z",
    ]);
}

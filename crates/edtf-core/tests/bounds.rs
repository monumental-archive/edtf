// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bounds tests: spec-derived expectations plus the legacy corpus's
//! earliest/latest fields wherever they are concrete dates or infinities.
//! (Corpus rows with null bounds encode the legacy Postgres layer's
//! convention for years outside the Postgres date range, not the core's;
//! edtf-postgres now saturates those to ±infinity instead (#304). They are
//! skipped here and covered by the explicit cases below.)

#[path = "support/corpus.rs"]
pub mod corpus;

use corpus::{cases, fixture, text};
use edtf_core::{Bound, BoundDate, Edtf, Year, YearKind, is_valid};

/// A bound as the corpus writes it.
fn bound_str(bound: Bound) -> String {
    match bound {
        // Corpus format: big years unpadded, 4-digit years padded.
        Bound::Date(date) if date.year() > 9999 => {
            format!("{}-{:02}-{:02}", date.year(), date.month(), date.day())
        }
        Bound::Date(date) => date.to_string(),
        Bound::NegativeInfinity => "-infinity".into(),
        Bound::PositiveInfinity => "infinity".into(),
        Bound::Unknown => "unknown".into(),
    }
}

/// Assert that `input` parses and spans exactly `earliest` to `latest`.
fn assert_bounds(input: &str, earliest: &str, latest: &str) {
    let spanned = Edtf::parse(input).map(|value| {
        let bounds = value.bounds();
        (bound_str(bounds.earliest), bound_str(bounds.latest))
    });
    assert_eq!(
        spanned,
        Ok((earliest.to_owned(), latest.to_owned())),
        "earliest and latest of {input:?}"
    );
}

#[test]
fn corpus_concrete_bounds_match() {
    let corpus =
        fixture("legacy/edtf-conformance-corpus.json").expect("the conformance corpus reads");
    for section in ["level0", "level1", "level2"] {
        for case in cases(&corpus, section).expect("section is an array") {
            let edtf = text(case, "edtf").expect("edtf field");
            let (Some(earliest), Some(latest)) = (text(case, "earliest"), text(case, "latest"))
            else {
                continue; // null bounds = archive DB convention, not core
            };
            assert_bounds(edtf, earliest, latest);
        }
    }
}

#[test]
fn masked_digit_bounds() {
    assert_bounds("156X", "1560-01-01", "1569-12-31");
    assert_bounds("XXXX", "0000-01-01", "9999-12-31"); // four-digit by spec (9.2.1.2 c4)
    assert_bounds("1XX3", "1003-01-01", "1993-12-31");
    assert_bounds("1560-X2", "1560-02-01", "1560-12-31");
    assert_bounds("1985-0X-31", "1985-01-31", "1985-08-31"); // 09 has 30 days
    assert_bounds("XXXX-02-29", "0000-02-29", "9996-02-29"); // leap completions only
    assert_bounds("196X-02-29", "1960-02-29", "1968-02-29");
    assert_bounds("XXXX-12-XX", "0000-12-01", "9999-12-31");
}

/// The first and the last match of a month or day are the first and the
/// last the calendar has: a written value is both, a match past either end
/// of the month is neither, and a day with no match left is refused.
#[test]
fn the_ends_of_a_masked_month_or_day_are_calendar_days() {
    assert_bounds("1985-04-12", "1985-04-12", "1985-04-12");
    assert_bounds("1985-1X", "1985-10-01", "1985-12-31");
    assert_bounds("1985-04-0X", "1985-04-01", "1985-04-09"); // no day 00
    assert_bounds("1985-04-X1", "1985-04-01", "1985-04-21"); // no 31 April
    assert_bounds("1985-04-3X", "1985-04-30", "1985-04-30");
    assert_bounds("1985-02-2X", "1985-02-20", "1985-02-28");
    assert_bounds("2004-02-2X", "2004-02-20", "2004-02-29");
    assert_bounds("1985-XX-31", "1985-01-31", "1985-12-31");
    assert_bounds("1985-X2-30", "1985-12-30", "1985-12-30"); // not February
    for none in ["1985-02-3X", "1985-04-00", "1985-04-31", "1985-04-45"] {
        assert!(!is_valid(none), "{none}");
    }
}

/// D12: a season is somewhere in the calendar year it divides, wherever it
/// was written (3.1.3.1, 4.8.1). The other groupings have their months.
#[test]
fn a_season_is_bounded_by_its_year() {
    for code in 21_u8..=32 {
        assert_bounds(&format!("2001-{code}"), "2001-01-01", "2001-12-31");
    }
    assert_bounds("2001-33", "2001-01-01", "2001-03-31"); // quarters
    assert_bounds("2001-34", "2001-04-01", "2001-06-30");
    assert_bounds("2001-35", "2001-07-01", "2001-09-30");
    assert_bounds("2001-36", "2001-10-01", "2001-12-31");
    assert_bounds("2001-37", "2001-01-01", "2001-04-30"); // quadrimesters
    assert_bounds("2001-38", "2001-05-01", "2001-08-31");
    assert_bounds("2001-39", "2001-09-01", "2001-12-31");
    assert_bounds("2001-40", "2001-01-01", "2001-06-30"); // semestrals
    assert_bounds("2001-41", "2001-07-01", "2001-12-31");
    // A masked year bounds a season by its first and last completion.
    assert_bounds("200X-24", "2000-01-01", "2009-12-31");
}

#[test]
fn a_date_under_open_years_is_bounded_by_them() {
    assert_bounds("1950S2-04-12", "1900-04-12", "1999-04-12");
    // Only leap years have the day, and 1900 is none.
    assert_bounds("1950S2-02-29", "1904-02-29", "1996-02-29");
    assert_bounds("1950S2-24", "1900-01-01", "1999-12-31");
    assert_bounds("Y12345-04", "12345-04-01", "12345-04-30");
    assert_bounds("Y-17E7-02", "-170000000-02-01", "-170000000-02-29");
    // `Y12S1` is 10 to 19, and so is its canonical form.
    assert_bounds("Y12S1", "0010-01-01", "0019-12-31");
    assert_bounds("0012S3", "0010-01-01", "0019-12-31");
}

#[test]
fn a_negative_year_is_bounded_before_year_zero() {
    assert_bounds("-0050S2", "-0099-01-01", "-0001-12-31");
    assert_bounds("-0001S1", "-0999-01-01", "-0001-12-31");
    assert_bounds("-0009S3", "-0009-01-01", "-0001-12-31");
    assert_bounds("-0150S2", "-0199-01-01", "-0100-12-31");
    assert_bounds("-0050S2-04-12", "-0099-04-12", "-0001-04-12");
    // Without the sign, year zero is a year.
    assert_bounds("0050S2", "0000-01-01", "0099-12-31");
}

#[test]
fn significant_digit_bounds() {
    assert_bounds("1950S2", "1900-01-01", "1999-12-31");
    assert_bounds("1950S4", "1950-01-01", "1950-12-31");
    // Annex A.6.3 Example 2 prints "171010000-171010999", contradicting the
    // normative rule in §4.4.3 (keep the leftmost P digits — its own Example 2)
    // and the LoC EDTF original. The normative clause wins (spec-notes D19).
    assert_bounds("Y171010000S3", "171000000-01-01", "171999999-12-31");
    assert_bounds("Y3388E2S3", "338000-01-01", "338999-12-31");
    assert_bounds("Y17E7", "170000000-01-01", "170000000-12-31");
    // Found by cargo-fuzz: 9e18 fits in i64 but the S1 sweep's upper end
    // (9999999999999999999) does not. No such year exists (D30, D31); at
    // the limit the widest sweep still fits.
    assert_bounds(
        "Y9E17S1",
        "900000000000000000-01-01",
        "999999999999999999-12-31",
    );
}

#[test]
fn negative_year_bounds() {
    assert_bounds("-1985", "-1985-01-01", "-1985-12-31");
    assert_bounds("-0001", "-0001-01-01", "-0001-12-31");
    assert_bounds("-1985-04-12", "-1985-04-12", "-1985-04-12");
    // Year 0 and -4 are leap years in the astronomical/proleptic reckoning.
    assert_bounds("0000-02-29", "0000-02-29", "0000-02-29");
    assert!(is_valid("-0004-02-29"));
    assert!(!is_valid("-0003-02-29"));
    assert_bounds("-1985-04-12T23:20:30", "-1985-04-12", "-1985-04-12");
}

/// A masked negative year spans the years its digits admit, the largest
/// magnitude first, and never reaches `-0000` (D2).
#[test]
fn masked_negative_year_bounds() {
    assert_bounds("-01XX", "-0199-01-01", "-0100-12-31");
    assert_bounds("-000X", "-0009-01-01", "-0001-12-31");
    assert_bounds("-XXXX", "-9999-01-01", "-0001-12-31");
    assert_bounds("-X000", "-9000-01-01", "-1000-12-31");
    assert_bounds("-1XX3", "-1993-01-01", "-1003-12-31");
    assert_bounds("-01XX-02-29", "-0196-02-29", "-0104-02-29"); // leap years only
}

#[test]
fn interval_and_set_bounds() {
    assert_bounds("1985-04-12/..", "1985-04-12", "infinity");
    assert_bounds("../1985-04-12", "-infinity", "1985-04-12");
    assert_bounds("1986-04/", "1986-04-01", "unknown");
    assert_bounds("/1985", "unknown", "1985-12-31");
    assert_bounds("..2004-06-01/2004-06-20..", "-infinity", "infinity");
    assert_bounds("[..1984]", "-infinity", "1984-12-31");
    assert_bounds("[1984..]", "1984-01-01", "infinity");
    assert_bounds("{1667,1668,1670..1672}", "1667-01-01", "1672-12-31");
    assert_bounds("..1984", "-infinity", "1984-12-31");
    assert_bounds("1984..", "1984-01-01", "infinity");
    assert_bounds("1670..1673", "1670-01-01", "1673-12-31");
    assert_bounds("1680..1690,1670..1673", "1670-01-01", "1690-12-31");
    assert_bounds(
        "..1983-12-31,1984-10-10..1984-11-01,1984-11-05..",
        "-infinity",
        "infinity",
    );
    // A range runs from its start's earliest day to its end's latest (D27).
    assert_bounds("[198X..1990]", "1980-01-01", "1990-12-31");
    assert_bounds("[1985..1990-05]", "1985-01-01", "1990-05-31");
    assert_bounds("[1985-04-12T23:20:30..1986-02]", "1985-04-12", "1986-02-28");
    assert_bounds("..1985-04-12T23:20:30", "-infinity", "1985-04-12");
    assert_bounds("1985-04-12T23:20:30..", "1985-04-12", "infinity");
    assert_bounds("{1961-12,1960}", "1960-01-01", "1961-12-31"); // order-independent
    assert_bounds("{1985/1990,2000}", "1985-01-01", "2000-12-31");
    assert_bounds("[1985-04-12T23:20:30,1984]", "1984-01-01", "1985-04-12");
    // An open end is an infinity, and an unknown one leaves its side of the
    // whole set unknown, whatever stands beside it (D30).
    assert_bounds("{1985/..,2000}", "1985-01-01", "infinity");
    assert_bounds("{2000,../1985}", "-infinity", "2000-12-31");
    assert_bounds("{1985/,2000}", "1985-01-01", "unknown");
    assert_bounds("{2000,/1985}", "unknown", "2000-12-31");
    assert_bounds("{1985/,2000..}", "1985-01-01", "unknown");
    assert_bounds("{..2000,/1985}", "unknown", "2000-12-31");
}

#[test]
fn qualification_does_not_move_bounds() {
    assert_bounds("1985~", "1985-01-01", "1985-12-31");
    assert_bounds("2004-06-~01/2004-06-~20", "2004-06-01", "2004-06-20");
}

#[test]
fn interval_ordering_enforced() {
    // Decision D18: an interval whose end cannot reach its start is invalid.
    assert!(!is_valid("2004/2003"));
    assert!(!is_valid("2004-06-11/2004-06-10"));
    assert!(!is_valid("{1672..1670}"));
    // Overlap suffices — these remain valid:
    assert!(is_valid("2004-06/2004"));
    assert!(is_valid("198X/1985")); // 1980 ≤ 1985 possible
    assert!(is_valid("2004-02-01/2005-02-08"));
}

#[test]
fn masked_leap_day_bounds_search_year_completions() {
    // XXXX-02-29 exists only in leap years: the extremum walk must find the
    // first and last leap completions (0000 and 9996).
    let bounds = Edtf::parse("XXXX-02-29")
        .expect("a masked leap day parses")
        .bounds();
    let leap_day =
        |year| Bound::Date(BoundDate::new(year, 2, 29).expect("a leap year has the day"));
    assert_eq!(bounds.earliest, leap_day(0));
    assert_eq!(bounds.latest, leap_day(9996));
}

#[test]
fn a_year_past_the_supported_range_does_not_exist() {
    // 9E18 is past D30's 18-digit line, whichever way it is built: the
    // parser refuses the string and the constructor the kind, so no value
    // can reach bounds with a sweep that does not fit.
    assert_eq!(
        Edtf::parse("Y9E18S1")
            .expect_err("the year is out of range")
            .message,
        "year out of supported range"
    );
    let past = Year::new(YearKind::Exponential {
        significand: 9,
        exponent: 18,
    });
    assert_eq!(
        past.expect_err("the year is out of range").message(),
        "year out of supported range"
    );
}

/// The bound-day constructor builds only real proleptic-Gregorian days, so
/// the two orders a day has agree: by fields, and by Julian Day Number.
#[test]
fn bound_days_are_real_days_and_order_like_their_day_numbers() {
    for (year, month, day) in [
        (2000, 13, 1),
        (2000, 0, 1),
        (2000, 1, 0),
        (2000, 2, 31),
        (1900, 2, 29),
    ] {
        assert_eq!(
            BoundDate::new(year, month, day)
                .expect_err("not a real day")
                .message(),
            "not a proleptic-Gregorian calendar day",
            "{year}-{month}-{day}"
        );
    }
    let days: Vec<BoundDate> = [
        (-1, 12, 31),
        (0, 2, 29),
        (2000, 2, 28),
        (2000, 2, 29),
        (2000, 3, 1),
        (2000, 12, 31),
        (2001, 1, 1),
    ]
    .into_iter()
    .map(|(year, month, day)| BoundDate::new(year, month, day).expect("a real day"))
    .collect();
    for left in &days {
        for right in &days {
            assert_eq!(
                left.cmp(right),
                left.julian_day_number().cmp(&right.julian_day_number()),
                "{left} vs {right}"
            );
        }
    }
}

#[test]
fn julian_day_numbers_match_known_days() {
    // Known Julian Day Numbers of proleptic-Gregorian days (astronomical
    // years): the J2000 and Unix epochs, the leap day 2000-02-29 (the
    // formula's a is 1 for January and February alike), the first Gregorian
    // day, the turn of 1 BC (year 0) into AD 1, and Postgres's floor (JDN 0)
    // and ceiling.
    for (year, month, day, jdn) in [
        (2000, 1, 1, 2_451_545),
        (2000, 2, 29, 2_451_604),
        (1970, 1, 1, 2_440_588),
        (1582, 10, 15, 2_299_161),
        (1, 1, 1, 1_721_426),
        (0, 1, 1, 1_721_060),
        (-4713, 11, 24, 0),
        (-4713, 11, 23, -1),
        (5_874_897, 12, 31, 2_147_483_493),
    ] {
        let date = BoundDate::new(year, month, day).expect("a real day");
        assert_eq!(date.julian_day_number(), jdn, "JDN of {date}");
    }
}

#[test]
fn bound_dates_print_every_year() {
    // i64::MIN has no negation: the negative branch prints the magnitude
    // as unsigned, so the most negative year prints with one minus sign.
    let date = |year| BoundDate::new(year, 1, 1).expect("1 January exists in every year");
    assert_eq!(date(i64::MIN).to_string(), "-9223372036854775808-01-01");
    assert_eq!(date(-5).to_string(), "-0005-01-01");
    assert_eq!(date(5).to_string(), "0005-01-01");
}

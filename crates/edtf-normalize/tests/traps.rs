// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The acceptance trap list from issue #20, plus the grammar edges each
//! N-decision in docs/normalize-notes.md commits to. Every expected string
//! here must parse in edtf-core at the asserted level — enforced inline.

#[path = "support/english.rs"]
pub mod english;
#[path = "support/outcome.rs"]
pub mod outcome;

use edtf_core::{Edtf, level};
use edtf_normalize::{
    Century, Language, NoMatchReason, Note, NumericOrder, Options, Outcome, normalize,
    normalize_with,
};
use english::{ambiguous, no_match};
use outcome::assert_normalized;

/// Assert that `input` is refused for exactly this reason.
#[track_caller]
fn refused(input: &str, expected: NoMatchReason) {
    let outcome = normalize(input);
    assert!(
        matches!(outcome, Outcome::NoMatch { reason } if reason == expected),
        "expected NoMatch({expected:?}) for {input:?}, got {outcome:?}"
    );
}

/// Assert a Normalized outcome with the given canonical EDTF and level.
#[track_caller]
fn ok(input: &str, expected: &str, want: u8) {
    assert_normalized(input, Options::default(), expected);
    assert_eq!(level(expected), Some(want), "level of {expected:?}");
}

// ---------------------------------------------------------------------------
// The issue #20 trap list, verbatim

#[test]
fn bc_years_are_astronomical() {
    // 500 BC is astronomical -0499: year 0 exists (N3).
    ok("500 BC", "-0499", 1);
    ok("500 BCE", "-0499", 1);
    // 64 BCE is astronomical -0063 — python-edtf emits -0064, applying the
    // year-0 offset to centuries but not years (documented divergence, N3).
    ok("c64 BCE", "-0063~", 1);
    ok("1 AD", "0001", 0);
    ok("79 CE", "0079", 0);
}

/// N3: an era is read with the year of a date of any precision, in the
/// order the date is written in and under every construct a date stands in.
#[test]
fn an_era_belongs_to_the_year_of_any_date() {
    ok("June 500 BC", "-0499-06", 1);
    ok("15 March 44 BC", "-0043-03-15", 1);
    ok("March 15, 44 B.C.", "-0043-03-15", 1);
    ok("spring 500 BC", "-0499-21", 1);
    ok("12 January 85 CE", "0085-01-12", 0);
    // The common era may stand first, beside its year.
    ok("AD 500", "0500", 0);
    ok("A.D. 500", "0500", 0);
    ok("A. D. 500", "0500", 0);
    ok("anno domini 500", "0500", 0);
    ok("March 15, AD 44", "0044-03-15", 0);
    ok("27 BC - AD 14", "-0026/0014", 1);
    // The year may open its date, with the era beside it or at the end.
    ok("500 BC June", "-0499-06", 1);
    ok("500 June BC", "-0499-06", 1);
    // A date in digits has a year too, the last of three numbers.
    ok("15/03/44 BC", "-0043-03-15", 1);
    ok("1985/03/15 BC", "-1984-03-15", 1);
    // Of two numbers it is the one of four digits, as without an era.
    ok("9/1989 BC", "-1988-09", 1);
    ambiguous("04/03/44 BC", &["-0043-03-04", "-0043-04-03"]);
    // A qualifier, a shared year, and before and after.
    ok("circa June 500 BC", "-0499-06~", 1);
    ok("June-July 500 BC", "-0499-06/-0499-07", 1);
    ok("June or July 500 BC", "[-0499-06,-0499-07]", 2);
    ok("before June 500 BC", "[..-0499-05]", 2);
    ok("after 15 March 44 BC", "[-0043-03-16..]", 2);
}

/// N3: what an era gives no year to is refused.
#[test]
fn an_era_without_its_year_is_refused() {
    refused("30 February 44 BC", NoMatchReason::ImpossibleDate);
    for input in [
        // Without an era the century of two digits is unknown (N5).
        "12 January 85",
        // BC and CE stand after the year only, and AD beside it.
        "BC 500",
        "CE 500",
        "AD 12 January 500",
        "AD 12/04/1985",
        // A day, a month and a decade are no year.
        "12 January BC",
        "June BC",
        "1930s BC",
        "500 BC AD",
        // EDTF states its own sign.
        "-0044 BC",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N3: a year without an era is a number of three or four digits, whatever its
/// value.
#[test]
fn year_zero_is_a_year_beside_a_word() {
    ok("June 0000", "0000-06", 0);
    ok("0000 June", "0000-06", 0);
    ok("1 June 0000", "0000-06-01", 0);
    ok("June 1, 0000", "0000-06-01", 0);
    ok("spring 0000", "0000-21", 1);
    ok("June to July 0000", "0000-06/0000-07", 0);
    ok("before June 0000", "[..0000-05]", 2);
    ok("spring 0000 - 0001", "0000-21/0001", 1);
    ambiguous("winter 0000 - 0001", &["0000-24/0001-24", "0000-24/0001"]);
    ok("000", "0000", 0);
    ok("June 000", "0000-06", 0);
    // A comma after a month and a number is between a day and a year.
    ok("June 17,000", "0000-06-17", 0);
}

/// N3, N4: an era has no year 0 and a sign none either, and a number of one or
/// two digits is no year without an era.
#[test]
fn year_zero_has_no_era_no_sign_and_three_digits_or_four() {
    for input in [
        "0 BC",
        "000 BC",
        "0000 BC",
        "June 0000 BC",
        "AD 0",
        "AD 0000",
        "-0000",
        "-0000 June",
        "June 0",
        "June 00",
        "the year 0",
        "the year 00",
        // Its shortened end is refused, as that of any year BC (N4).
        "000 to 18",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // The hyphen is the separator of a range alone.
    ok("January -0000", "0000-01/0000", 0);
}

/// A year of each kind that had no words: each phrase is its value, or is
/// refused where it names none (N2, N3, N6, N9).
#[test]
fn a_year_has_words_that_read_back() {
    // A decade, a century and a millennium by their years (N2).
    ok("the decade 1900 to 1909", "190X", 1);
    ok("the century 1900 to 1999", "19XX", 1);
    ok("the millennium 1000 to 1999", "1XXX", 2);
    ok("the decade 1980 to 1989", "198X", 1);
    ok("the decade 980 to 989", "098X", 1);
    ok("the decade 1900\u{2013}1909", "190X", 1);
    ok("the decade 0 to 9", "000X", 1);
    ok("the century 0 to 99", "00XX", 1);
    ok("the millennium 0 to 999", "0XXX", 2);
    ok("before the decade 1900 to 1909", "[..1899]", 2);
    ok("the decade 1900 to 1909 to 1919", "190X/1919", 1);
    ok("the 980s", "098X", 1);
    ambiguous("the 500s", &["050X", "05XX"]);
    // A part of a date that is unknown (N9).
    ok("an unknown year", "XXXX", 2);
    ok("an unknown month in 1985", "1985-XX", 1);
    ok("an unknown day in April 1985", "1985-04-XX", 1);
    ok("an unknown day in 1985", "1985-XX-XX", 1);
    ok("an unknown day in June 500 BC", "-0499-06-XX", 1);
    ok("an unknown day in 500 June BC", "-0499-06-XX", 1);
    ok("an unknown month in -0500", "-0500-XX", 1);
    ok(
        "an unknown month in the year 170,000,000",
        "Y170000000-XX",
        1,
    );
    ok("an unknown day in June", "XXXX-06-XX", 2);
    // A year beyond four digits, its groups joined by commas or not (N3).
    ok("the year 170000000", "Y170000000", 1);
    ok("the year 170,000,000", "Y170000000", 1);
    ok("the year 170,000,000 BC", "Y-169999999", 1);
    ok("the year 1985", "1985", 0);
    ok("1,000,000 BC", "Y-999999", 1);
    ok("12,500-10,000 BC", "Y-12499/-9999", 1);
    ok("June 1,000,000 BC", "Y-999999-06", 1);
    ok("12 June 1,500 BC", "-1499-06-12", 1);
    // After a month the first group is its day, as it was.
    ok("June 12,500 BC", "-0499-06-12", 1);
    ok("June 12 10,000 BC", "-9999-06-12", 1);
    ok("June 12,500", "0500-06-12", 0);
    ok("some year from 12,000 to 13000", "[Y12000..Y13000]", 2);
    ok("every year up to 12,000", "{..Y12000}", 2);
    // A year with an estimate (N6). The count is of the leading digits, so the
    // years 171010000 to 171010999 leave six of them (D19 of spec-notes).
    for (input, expected, want) in [
        (
            "some year from 1900 to 1999, estimated to be 1950",
            "1950S2",
            2,
        ),
        (
            "some year from 171,010,000 to 171,010,999, estimated to be 171,010,000",
            "Y171010000S6",
            2,
        ),
        (
            "some year from 171,000,000 to 171,999,999, estimated to be 171,010,000",
            "Y171010000S3",
            2,
        ),
        (
            "some year from 2000 BC to 1901 BC, estimated to be 1951 BC",
            "-1950S2",
            2,
        ),
        (
            "some year from 1950 to 1950, estimated to be 1950",
            "1950S4",
            2,
        ),
        (
            "before some year from 1900 to 1999, estimated to be 1950",
            "[..1899]",
            2,
        ),
    ] {
        ok(input, expected, want);
    }
    // A qualifier word stands before each (N10).
    for (input, expected, want) in [
        ("around the decade 1900 to 1909", "190X~", 1),
        ("around an unknown day in April 1985", "1985-04-XX~", 1),
        ("around the year 170,000,000", "Y170000000~", 1),
        (
            "around some year from 1900 to 1999, estimated to be 1950",
            "1950S2~",
            2,
        ),
    ] {
        ok(input, expected, want);
    }
    for input in [
        "the decade 1900 to 1910",
        "the century 1950 to 2049",
        "the year 17,00",
        "some year from 1900 to 1998, estimated to be 1950",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N9: an unknown part is the item's that its words open (N14, N4), and takes
/// the year (N16) and the era (N20) that the text writes once.
#[test]
fn an_unknown_part_takes_what_is_written_once() {
    for (input, expected) in [
        (
            "an unknown day in April or May 1985",
            "[1985-04-XX,1985-05]",
        ),
        (
            "an unknown day in April or an unknown day in May 1985",
            "[1985-04-XX,1985-05-XX]",
        ),
        (
            "an unknown day in April and May 1985",
            "{1985-04-XX,1985-05}",
        ),
        ("an unknown month in 500 or 490 BC", "[-0499-XX,-0489]"),
    ] {
        ok(input, expected, 2);
    }
    ok(
        "an unknown day in April to June 1985",
        "1985-04-XX/1985-06",
        1,
    );
}

/// What no year, or no part of one, is said to be is refused (N2, N3, N6, N9).
#[test]
fn words_that_say_no_year_are_refused() {
    for input in [
        "the decade 1905 to 1914",
        "the century 1900 to 1909",
        "the decade 10000 to 10009",
        "the decade 1900 or 1909",
        "the decade 1900",
        "the decade 1901 BC to 1892 BC",
        "an unknown month in June 1985",
        "an unknown day in 12 June 1985",
        "an unknown year in 1985",
        "an unknown year BC",
        // A season takes no day, nor does any other part of a year (N7).
        "an unknown day in spring 1849",
        "an unknown day in Q1 1940",
        "an unknown day in the first half of 1940",
        "an unknown month in the first quarter of 1940",
        "an unknown day in an unknown month in 1985",
        // Commas stand between groups of three digits or nowhere.
        "the year 1,0000",
        "the year 1000,000",
        "the year 17,000,00",
        "the year 017,000",
        "the year 17,,000",
        "the year 1,985",
        "170,000,000",
        "170000000",
        "June 170000000",
        "some year from 1900 to 1999, estimated to be 1850",
        "some year from 1900 to 1999, estimated to be 1950s",
        "some year from 1900 to 1999, estimated to be 1950?-04",
        "some year from 1900 to 1999, estimated to be",
        "from some year from 1900 to 1999, estimated to be 1950 to 2000",
        "every year from 1900 to 1999, estimated to be 1950",
        "some month from 1900 to 1999, estimated to be 1950",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    refused(
        "some year from 1999 to 1900, estimated to be 1950",
        NoMatchReason::ImpossibleDate,
    );
}

/// N20: an era after the end of a range is the start's too, where the start
/// has none.
#[test]
fn an_era_after_a_range_scopes_both_ends() {
    for input in [
        "500-400 BC",
        "500\u{2013}400 BC",
        "from 500 to 400 BC",
        "500-400 BCE",
    ] {
        ok(input, "-0499/-0399", 1);
        assert!(shares_an_era(input), "{input}");
    }
    // Two short numbers are two years.
    ok("10-5 BC", "-0009/-0004", 1);
    ok("44-3 BC", "-0043/-0002", 1);
    ok("10-50 AD", "0010/0050", 0);
    // A year with an era has any number of digits (N3).
    ok("20000-10000 BC", "Y-19999/-9999", 1);
    ok("12000-11000 BC", "Y-11999/Y-10999", 1);
    assert!(shares_an_era("10-50 AD"));
    // The year N16 lends carries its era.
    ok("June-July 500 BC", "-0499-06/-0499-07", 1);
    assert!(!shares_an_era("June-July 500 BC"));
    ok("3rd-2nd century BC", "-02XX/-01XX", 1);
    assert!(shares_an_era("3rd-2nd century BC"));
    ok("circa 500-400 BC", "-0499~/-0399~", 1);
    // An era, or a minus sign, on the start alone is the start's alone.
    ok("500 BC to 400", "-0499/0400", 1);
    ok("100 BC - 100 AD", "-0099/0100", 1);
    ok("-1985-4 BC", "-1985/-0003", 1);
    // A start that reads the same without the era has nothing shared with it.
    ok("100-200 AD", "0100/0200", 0);
    assert!(!shares_an_era("100-200 AD"));
    refused("400-500 BC", NoMatchReason::ImpossibleDate);
    // A shortened end (N4).
    refused("510-08 BC", NoMatchReason::ImpossibleDate);
    // The 1st century BC is a set, which is no interval's end (N2).
    refused("2nd-1st century BC", NoMatchReason::OutOfGrammar);
    refused(
        "1st century BC - 1st century AD",
        NoMatchReason::OutOfGrammar,
    );
}

/// N2, N20: an era and the word "century" written once after a list, or a
/// range, are every item's that has none.
#[test]
fn what_follows_a_list_holds_for_every_item() {
    for (input, expected) in [
        ("500 or 490 BC", "[-0499,-0489]"),
        ("500 or 495 or 490 BC", "[-0499,-0494,-0489]"),
        ("June 500 or July 490 BC", "[-0499-06,-0489-07]"),
        ("before 500 or 490 BC", "[..-0500,-0489]"),
        ("40 or 50 AD", "[0040,0050]"),
        // On either side of the last year, and before the first.
        ("40 or AD 50", "[0040,0050]"),
        ("AD 50 or 60", "[0050,0060]"),
        ("AD 50 or 60 or 70", "[0050,0060,0070]"),
        ("before AD 50 or 60", "[..0049,0060]"),
        // The last item's year may open its date, or a phrase follow it.
        ("500 or 490 BC June", "[-0499,-0489-06]"),
        ("500 or 490 BC or later", "[-0499,-0489..]"),
        // A range is an alternative too.
        ("500-490 or 480 BC", "[-0499/-0489,-0479]"),
        ("5th or 4th century BC", "[-04XX,-03XX]"),
        (
            "late 5th or early 4th century BC",
            "[-0429..-0400,-0399..-0370]",
        ),
    ] {
        ok(input, expected, 2);
        assert!(shares_an_era(input), "{input}");
    }
    for (input, expected) in [
        // An era is not shared forward, and the common era says nothing of
        // what reads without it.
        ("500 BC or 490", "[-0499,0490]"),
        ("500 BC or 490 BC", "[-0499,-0489]"),
        ("500 or 490 AD", "[0500,0490]"),
        ("19th or 20th century", "[18XX,19XX]"),
        ("17-18th or 19th century", "[16XX/17XX,18XX]"),
        ("early or mid 19th century", "[1800..1829,1830..1869]"),
        ("early 18th or mid-19th century", "[1700..1729,1830..1869]"),
        // "first" leaves out "half": it is no 1st century.
        (
            "first or second half of the 19th century",
            "[1800..1849,1850..1899]",
        ),
    ] {
        ok(input, expected, 2);
        assert!(!shares_an_era(input), "{input}");
    }
    for (input, expected) in [("10 - AD 50", "0010/0050"), ("10 to AD 50", "0010/0050")] {
        ok(input, expected, 0);
        assert!(shares_an_era(input), "{input}");
    }
    // Opened by an era, an end that is no shortened year takes it (N4).
    ok("AD 10 - 50", "0010/0050", 0);
    ok("AD 5 - 10", "0005/0010", 0);
    refused("500 or BC 490", NoMatchReason::OutOfGrammar);
}

/// N1, N2: a range with the century word once reads as the range with it on
/// both ends, notes included.
#[test]
fn a_shortened_range_of_centuries_reads_as_its_spelled_out_form() {
    for (input, whole, expected) in [
        (
            "late 19th to early 20th century",
            "late 19th century to early 20th century",
            "18XX/19XX",
        ),
        (
            "early to mid 19th century",
            "early 19th century to mid 19th century",
            "18XX/18XX",
        ),
        (
            "first to second half of the 19th century",
            "first half of the 19th century to second half of the 19th century",
            "18XX/18XX",
        ),
    ] {
        ok(input, expected, 1);
        assert_eq!(normalize(input), normalize(whole), "{input}");
        assert!(
            matches!(normalize(input), Outcome::Normalized(n)
                if n.notes.contains(&Note::ModifierDropped)),
            "{input}"
        );
    }
    // A part takes no ordinal from an end that has no part.
    refused("first half-19th century", NoMatchReason::OutOfGrammar);
}

/// Whether the one reading of `input` notes that an item of its range or list
/// took the era another states.
fn shares_an_era(input: &str) -> bool {
    matches!(normalize(input), Outcome::Normalized(n) if n.notes.contains(&Note::EraDistributed))
}

/// N3: a date counted back from year one says so, whatever its precision.
#[test]
fn a_bc_date_notes_its_astronomical_year() {
    for (input, expected) in [
        ("500 BC", vec![Note::AstronomicalYear]),
        ("15 March 44 BC", vec![Note::AstronomicalYear]),
        ("500 June BC", vec![Note::AstronomicalYear]),
        (
            "spring 500 BC",
            vec![Note::SeasonCode, Note::AstronomicalYear],
        ),
        ("15 March 44 CE", vec![]),
        ("AD 500", vec![]),
    ] {
        let outcome = normalize(input);
        assert!(
            matches!(&outcome, Outcome::Normalized(n) if n.notes == expected),
            "{input:?} gives {outcome:?}"
        );
    }
}

#[test]
fn centuries_are_off_by_one() {
    ok("19th century", "18XX", 1);
    ok("1st century", "00XX", 1);
    ok("nineteenth century", "18XX", 1);
    ok("10c", "09XX", 1);
    ok("2nd century AD", "01XX", 1);
}

#[test]
fn a_bc_century_is_a_mask_from_the_second_back() {
    // ISO counts centuries back from 1 BC (ISO 8601-2 4.4.1.8), and a mask
    // holds the years of each from the 2nd (N2).
    ok("2nd century BC", "-01XX", 1);
    ok("2nd century BCE", "-01XX", 1);
    ok("13th century BC", "-12XX", 1);
    ok("circa 2nd century BC", "-01XX~", 1);
    // A part of it is a set, as a part of any century is (N1).
    ok("early 2nd century BC", "[-0199..-0170]", 2);
    // The 1st holds the year 0000, which -00XX does not: it is the set of its
    // years.
    ok("1st century BC", "[-0099..0000]", 2);
}

#[test]
fn a_bc_century_notes_how_it_is_written() {
    for (input, expected) in [
        (
            "2nd century BC",
            vec![Note::CenturyMask, Note::AstronomicalYear],
        ),
        (
            "1st century BC",
            vec![Note::AstronomicalYear, Note::BcCentury],
        ),
        (
            "circa early 2nd century BC",
            vec![
                Note::CenturyPart,
                Note::AstronomicalYear,
                Note::QualifierDistributed,
            ],
        ),
    ] {
        let outcome = normalize(input);
        assert!(
            matches!(&outcome, Outcome::Normalized(n) if n.notes == expected),
            "{input:?} gives {outcome:?}"
        );
    }
}

#[test]
fn century_parts_are_decade_rounded_one_of_ranges() {
    // N1: thirds (early/mid/late) and halves, rounded to decades, of ISO's
    // century (P1 3.1.2.23: the 19th century is 1800 to 1899). A vague
    // date is one year of the span, not a period over it (A.4.4, 6.2).
    ok("early 19th century", "[1800..1829]", 2);
    ok("mid 19th century", "[1830..1869]", 2);
    ok("late 19th century", "[1870..1899]", 2);
    ok("first half of the 19th century", "[1800..1849]", 2);
    ok("second half of the 19th century", "[1850..1899]", 2);
    ok("early 1st century", "[0000..0029]", 2);
    // BC centuries take their parts chronologically.
    ok("late 2nd century BC", "[-0129..-0100]", 2);
    ok("early 2nd century BC", "[-0199..-0170]", 2);
}

/// N1: every wording of each part, a quarter among them, and a part word
/// before a shorter period, which is dropped and noted.
#[test]
fn a_part_of_a_century_reads_in_every_wording() {
    for (input, expected) in [
        ("beginning of the 19th century", "[1800..1829]"),
        ("beginning of the 20th century", "[1900..1929]"),
        ("start of the 19th century", "[1800..1829]"),
        ("start of 19th century", "[1800..1829]"),
        ("middle of the 19th century", "[1830..1869]"),
        ("end of the 19th century", "[1870..1899]"),
        ("end of 19th century", "[1870..1899]"),
        ("first half of the 19th century", "[1800..1849]"),
        ("1st half of the 19th century", "[1800..1849]"),
        ("2nd half of the 19th century", "[1850..1899]"),
        ("2nd half of 19th century", "[1850..1899]"),
        ("first quarter of the 19th century", "[1800..1824]"),
        ("1st quarter of the 19th century", "[1800..1824]"),
        ("second quarter of the 19th century", "[1825..1849]"),
        ("2nd quarter of the 19th century", "[1825..1849]"),
        ("third quarter of the 19th century", "[1850..1874]"),
        ("3rd quarter of the 19th century", "[1850..1874]"),
        ("fourth quarter of the 19th century", "[1875..1899]"),
        ("4th quarter of 19th century", "[1875..1899]"),
        ("last quarter of the 19th century", "[1875..1899]"),
    ] {
        ok(input, expected, 2);
        assert_eq!(notes_of(input), [Note::CenturyPart], "{input:?}");
    }
    // A quarter takes an era and a qualifier as every part does.
    ok("last quarter of the 2nd century BC", "[-0124..-0100]", 2);
    ok(
        "circa first quarter of the 19th century",
        "[1800~..1824~]",
        2,
    );
    for (input, expected, level) in [
        ("early 1850s", "185X", 1),
        ("early 1850", "1850", 0),
        ("mid-1850", "1850", 0),
        ("end of 1850", "1850", 0),
        ("beginning of 1850", "1850", 0),
        ("first half of the 1850s", "185X", 1),
        ("early June 1940", "1940-06", 0),
        ("end of June 1940", "1940-06", 0),
        ("first half of June 1940", "1940-06", 0),
        ("last quarter of June 1940", "1940-06", 0),
    ] {
        ok(input, expected, level);
        assert_eq!(notes_of(input), [Note::ModifierDropped], "{input:?}");
    }
    // Two parts of one period read as their spelled-out form does.
    for (input, whole, expected, level) in [
        (
            "mid to late 1850s",
            "mid 1850s to late 1850s",
            "185X/185X",
            1,
        ),
        ("mid or late 1850s", "mid 1850s or late 1850s", "185X", 1),
        (
            "early to mid 1850",
            "early 1850 to mid 1850",
            "1850/1850",
            0,
        ),
        (
            "early or mid June 1940",
            "early June 1940 or mid June 1940",
            "1940-06",
            0,
        ),
        (
            "first to last quarter of the 19th century",
            "first quarter of the 19th century to last quarter of the 19th century",
            "18XX/18XX",
            1,
        ),
        (
            "beginning or end of the 19th century",
            "beginning of the 19th century or end of the 19th century",
            "[1800..1829,1870..1899]",
            2,
        ),
    ] {
        ok(input, expected, level);
        assert_eq!(normalize(input), normalize(whole), "{input:?}");
    }
    for input in [
        "fifth quarter of the 19th century",
        "turn of the 20th century",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N1: where the last item of a list is a range, its start says what the part
/// before it is of, and not its end.
#[test]
fn a_part_before_a_range_is_of_the_period_that_starts_it() {
    for (input, whole, expected) in [
        (
            "early or mid 19th century to 20th century",
            "early 19th century or mid 19th century to 20th century",
            "[1800..1829,18XX/19XX]",
        ),
        (
            "early or mid 19th to 20th century",
            "early 19th century or mid 19th century to 20th century",
            "[1800..1829,18XX/19XX]",
        ),
        (
            "early or late 18th century to mid 19th century",
            "early 18th century or late 18th century to mid 19th century",
            "[1700..1729,17XX/18XX]",
        ),
        (
            "early or mid 1850 to 1860",
            "early 1850 or mid 1850 to 1860",
            "[1850,1850/1860]",
        ),
        (
            "early or mid 1850s to 1860s",
            "early 1850s or mid 1850s to 1860s",
            "[185X,185X/186X]",
        ),
        (
            "early or mid to late 19th century",
            "early 19th century or mid 19th century to late 19th century",
            "[1800..1829,18XX/18XX]",
        ),
    ] {
        ok(input, expected, 2);
        assert_eq!(normalize(input), normalize(whole), "{input:?}");
    }
}

/// The notes of the one reading of `input`; none for any other outcome.
fn notes_of(input: &str) -> Vec<Note> {
    match normalize(input) {
        Outcome::Normalized(n) => n.notes,
        Outcome::Ambiguous(_) | Outcome::NoMatch { reason: _ } => Vec::new(),
    }
}

#[test]
fn a_qualified_century_part_keeps_its_part() {
    // N1: the qualifier is on both ends of the part's range (N10), and a
    // whole century with a mask keeps the mask.
    let drops_the_modifier = |input| {
        matches!(normalize(input), Outcome::Normalized(n)
            if n.notes.contains(&Note::ModifierDropped))
    };
    for (input, expected, level) in [
        ("circa early 19th century", "[1800~..1829~]", 2),
        ("early 19th century?", "[1800?..1829?]", 2),
        ("early 19th century maybe", "[1800?..1829?]", 2),
        ("early 19th century%", "[1800%..1829%]", 2),
        ("circa early 2nd century BC", "[-0199~..-0170~]", 2),
        ("circa early 1st century BC", "[-0099~..-0070~]", 2),
        ("circa 1st century BC", "[-0099~..0000~]", 2),
        ("circa 19th century", "18XX~", 1),
        ("circa 2nd century BC", "-01XX~", 1),
    ] {
        ok(input, expected, level);
        assert!(!drops_the_modifier(input), "{input:?}");
    }
    assert!(drops_the_modifier("early 1930s"));
}

#[test]
fn decades() {
    ok("1980s", "198X", 1);
    ok("1980's", "198X", 1);
}

#[test]
fn bare_decades_are_ambiguous() {
    ambiguous("the 80s", &["188X", "198X"]);
    ambiguous("'80s", &["188X", "198X"]);
    let mut opts = Options::default();
    opts.default_century = Century::new(1900);
    let outcome = normalize_with("the 80s", opts);
    assert!(
        matches!(&outcome, Outcome::Normalized(n)
            if n.edtf == "198X"
                && n.notes.contains(&Note::DefaultCenturyApplied)),
        "got {outcome:?}"
    );
}

#[test]
fn century_boundary_decades_are_ambiguous() {
    // "1900s" is the 1900–1909 decade or the whole century (N6).
    ambiguous("1900s", &["190X", "19XX"]);
    ambiguous("1800s", &["180X", "18XX"]);
}

#[test]
fn qualifiers() {
    ok("circa 1920", "1920~", 1);
    ok("ca. 1920", "1920~", 1);
    ok("c.1920", "1920~", 1);
    ok("c1920", "1920~", 1);
    ok("about 1920", "1920~", 1);
    ok("possibly 1920", "1920?", 1);
    ok("probably 1920", "1920?", 1);
    ok("circa 1840s", "184X~", 1);
    ok("possibly circa 1920", "1920%", 1);
    ok("19th century?", "18XX?", 1);
    ok("ca. 19c", "18XX~", 1);
}

#[test]
fn seasons() {
    ok("spring 2001", "2001-21", 1);
    ok("Summer 1872", "1872-22", 1);
    ok("Autumn 1872", "1872-23", 1);
    ok("Fall 1872", "1872-23", 1);
    ok("Winter 1872", "1872-24", 1);
    ok("about Spring 1849", "1849-21~", 1);
}

/// N7, N9, N16: a season word with no year reads wherever a month word with
/// none does, and takes the year stated beside it.
#[test]
fn a_season_without_a_year_reads_as_a_month_does() {
    ok("spring", "XXXX-21", 2);
    ok("spring to summer", "XXXX-21/XXXX-22", 2);
    ok("spring-summer 1940", "1940-21/1940-22", 1);
    ok("spring or summer 1940", "[1940-21,1940-22]", 2);
    ok("spring to 1940", "1940-21/1940", 1);
    ok("until spring", "../XXXX-21", 2);
    ok("since spring", "XXXX-21/..", 2);
    ok("circa spring", "XXXX-21~", 2);
    // Both decisions are cited, and the mask's gives way to a stated year.
    for (input, notes) in [
        ("spring", vec![Note::SeasonCode, Note::MissingYearMasked]),
        (
            "spring to 1940",
            vec![Note::SeasonCode, Note::EndpointYearDistributed],
        ),
    ] {
        let outcome = normalize(input);
        assert!(
            matches!(&outcome, Outcome::Normalized(n) if n.notes == notes),
            "{input:?} has {notes:?}: got {outcome:?}"
        );
    }
    // N8: it is an operand of no row that reads a unit off its year. N1: it
    // has no part, and it takes no day.
    for input in [
        "before spring",
        "after spring",
        "no later than spring",
        "no earlier than spring",
        "early spring",
        "12 spring",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // Core orders a range, and a season can be any part of its year (D12).
    ok("winter to spring 1941", "1941-24/1941-21", 1);
    // N4: the hyphen before a year separates a range here too.
    ambiguous("spring -0500", &["-0500-21", "0500-21/0500"]);
}

#[test]
fn ranges() {
    ok("1914-1918", "1914/1918", 0);
    ok("1914\u{2013}18", "1914/1918", 0); // en-dash, elided century (N4)
    ok("from 1914 to 1918", "1914/1918", 0);
    ok("between 1914 and 1918", "1914/1918", 0);
    ok("1851-52", "1851/1852", 0);
    ok("1852 - 1860", "1852/1860", 0);
    ok("1860s-1870s", "186X/187X", 1);
    ok("1856-ca. 1865", "1856/1865~", 1);
    ok("1857-mid 1860s", "1857/186X", 1); // modifier dropped, recorded (N1)
    ok("17-19th centuries", "16XX/18XX", 1);
    // There is no century 0: a bare left ordinal is refused, not
    // computed with (found by the normalize fuzz target).
    no_match("0-19th centuries");
}

#[test]
fn reversed_ranges_are_rejected() {
    no_match("1918-1914");
}

#[test]
fn before_after_take_iso_forms() {
    // N8: strictly before and after exclude the operand; on or before and
    // after include it (ISO 8601-2 6.3 a, b); "until" and "since" state a
    // period, an open interval with the current-spec `..`.
    ok("before 1917", "[..1916]", 2);
    ok("earlier than 1917", "[..1916]", 2);
    ok("no later than 1917", "[..1917]", 2);
    ok("by 1917", "[..1917]", 2);
    ok("until 1917", "../1917", 1);
    ok("after 1917", "[1918..]", 2);
    ok("later than 1917", "[1918..]", 2);
    ok("no earlier than 1917", "[1917..]", 2);
    ok("since 1917", "1917/..", 1);
    // A step is one unit at the operand's own precision.
    ok("before June 1940", "[..1940-05]", 2);
    ok("before January 1940", "[..1939-12]", 2);
    ok("before 12 June 1940", "[..1940-06-11]", 2);
    ok("before 1 March 1900", "[..1900-02-28]", 2);
    ok("before 1 March 2000", "[..2000-02-29]", 2);
    ok("after 31 December 1999", "[2000-01-01..]", 2);
    ok("before January 1928", "[..1927-12]", 2);
    ok("before approx January 18 1928", "[..1928-01-17~]", 2);
    // A masked or span operand gives its earliest or latest unit.
    ok("before the 1980s", "[..1979]", 2);
    ok("no later than the 1980s", "[..1989]", 2);
    ok("until the 1980s", "../198X", 1);
    ok("after about the 1920s", "[1930~..]", 2);
    ok("before 19th century", "[..1799]", 2);
    ok("before early 19th century", "[..1799]", 2);
    ok("no later than early 19th century", "[..1829]", 2);
    ok("no later than early 19th century~", "[..1829~]", 2);
    ok("after early 19th century", "[1830..]", 2);
    ok("before 1914-1918", "[..1913]", 2);
    ok("after 1914-1918", "[1919..]", 2);
    // A set of one interval with two dated ends is that interval.
    ok("before [1914/1918]", "[..1913]", 2);
    ok("after {1914/1918}", "[1919..]", 2);
    no_match("before [1914/1918,1920]");
    no_match("before [1914/..]");
    no_match("before [1985-04-12T23:20:30]");
    // An unmasked date is its own lo and hi, as written; a stepped or cut
    // unit takes the year form its value takes (ISO 8601-2 4.7.2).
    ok("no later than y17e7", "[..Y17E7]", 2);
    ok("before y17e7", "[..Y169999999]", 2);
    ok("before Y10000", "[..9999]", 2);
    ok("after Y-10000", "[-9999..]", 2);
    ok("after 9999", "[Y10000..]", 2);
    ok("before -9999", "[..Y-10000]", 2);
    // Y17E7S3 is some year in 170000000..170999999.
    ok("before y17e7s3", "[..Y169999999]", 2);
    ok("no later than y17e7s3", "[..Y170999999]", 2);
    // A year-less operand has no unit of its own (N8, N9): only "until"
    // and "since" take it, as written.
    for input in [
        "before June",
        "after June",
        "no later than June",
        "no earlier than June",
        "before xxxx",
        "no later than xxxx",
    ] {
        no_match(input);
    }
    ok("until June", "../XXXX-06", 2);
    ok("since June", "XXXX-06/..", 2);
    // A partly masked year still reads.
    ok("before 19XX", "[..1899]", 2);
    ok("before 1985-XX", "[..1984-12]", 2);
    // The unit carries the operand's qualifier.
    ok("before circa 1917", "[..1916~]", 2);
    // A season has no predecessor or successor (4.8.1).
    no_match("before spring 1920");
    no_match("after winter 1941");
    ok("no later than spring 1920", "[..1920-21]", 2);
    // One reading with no form refuses the input (N13, N14).
    no_match("before 1914-21");
}

/// N8: a period starts or ends where its operand does, as the operand is
/// written, whether that is one date or a span.
#[test]
fn a_period_row_takes_a_spans_end_as_written() {
    ok("since xxxx to 1900", "XXXX/..", 2);
    ok("until 1900 to xxxx", "../XXXX", 2);
    ok("since XXXX-01/1985", "XXXX-01/..", 2);
    ok("until 1985/XXXX-01", "../XXXX-01", 2);
    ok("since June to July", "XXXX-06/..", 2);
    ok("since 198X to 1995", "198X/..", 1);
    ok("until 1975 to 198X", "../198X", 1);
    ok("since 1950S2 to 1990", "1950S2/..", 2);
    // A span whose ends have every digit, and one date.
    ok("since January-March 1940", "1940-01/..", 1);
    ok("since xxxx", "XXXX/..", 2);
    // The end keeps its own qualifier and takes the phrase's.
    ok("since 198X? to 1995", "198X?/..", 1);
    ok("until circa 1975 to 198X?", "../198X%", 1);
    // A season is its own unit in a set row, but not without a year.
    ok("since XXXX-21", "XXXX-21/..", 2);
    // A set row counts from a day, and a year not stated has none.
    for input in [
        "no earlier than xxxx to 1900",
        "before June",
        "no later than XXXX-21",
        "no earlier than XXXX-21",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// `-XXXX` states a year before year zero, so nothing of it is missing (N9):
/// it takes no year from the date beside it (N16), and it is an operand of
/// before and after (N8).
#[test]
fn a_signed_masked_year_is_a_stated_year() {
    for (input, edtf) in [
        ("-XXXX-06 or 1985", "[-XXXX-06,1985]"),
        ("-XXXX-06 to 1985", "-XXXX-06/1985"),
        ("before -XXXX-06", "[..-9999-05]"),
        ("after -XXXX-06", "[-0001-07..]"),
    ] {
        let outcome = normalize(input);
        assert!(
            matches!(
                &outcome,
                Outcome::Normalized(n)
                    if n.edtf == edtf && !n.notes.contains(&Note::EndpointYearDistributed)
            ),
            "{input:?} is {edtf}: got {outcome:?}"
        );
    }
    // A date that states no year takes none that is not fully specified.
    no_match("June or -XXXX");
    ok("XXXX-06 or 1985", "[1985-06,1985]", 2);
    no_match("before XXXX-06");
}

#[test]
fn a_date_past_the_four_digit_years_is_written_in_the_y_form() {
    // N8: the unit past the edge is a month or a day in a `Y` year
    // (ISO 8601-2 4.7.2).
    ok("after 9999-12", "[Y10000-01..]", 2);
    ok("after 9999-12-31", "[Y10000-01-01..]", 2);
    ok("after December 9999", "[Y10000-01..]", 2);
    ok("after 31 December 9999", "[Y10000-01-01..]", 2);
    ok("after circa December 9999", "[Y10000-01~..]", 2);
    ok("later than 9999-xx", "[Y10000-01..]", 2);
    ok("after 1900 to 9999-12", "[Y10000-01..]", 2);
    ok("before -9999-01", "[..Y-10000-12]", 2);
    ok("before January 10000 BC", "[..Y-10000-12]", 2);
    ok("before -9999-01-01", "[..Y-10000-12-31]", 2);
    // Back over the edge, and beyond it.
    ok("before Y10000-01", "[..9999-12]", 2);
    ok("after Y-10000-12-31", "[-9999-01-01..]", 2);
    ok("before Y12345-04", "[..Y12345-03]", 2);
    ok("no later than Y12345-XX", "[..Y12345-12]", 2);
    // One unit short of the edge, a year alone, and the rows that step no
    // unit.
    ok("after 9999-11", "[9999-12..]", 2);
    ok("after 9999", "[Y10000..]", 2);
    ok("no later than 9999-12", "[..9999-12]", 2);
    ok("no earlier than 9999-12", "[9999-12..]", 2);
    ok("since 9999-12", "9999-12/..", 1);
    ok("Y12345-04-12", "Y12345-04-12", 1);
    ok("no later than Y12345-04", "[..Y12345-04]", 2);
    // A month takes its year from the date beside it (N16), and a shortened
    // end year its century (N4), whatever the year's form.
    ok("June or Y17000", "[Y17000-06,Y17000]", 2);
    ok("from June to Y17E7", "Y170000000-06/Y17E7", 2);
    refused("29 February or Y17001", NoMatchReason::ImpossibleDate);
    ok("Y17000 - 18", "Y17000/Y17018", 1);
    ambiguous("Y17000 - 21", &["Y17000-21", "Y17000/Y17021"]);
    // A year past the one core holds is no result (D30).
    refused("after Y999999999999999999-12", NoMatchReason::OutOfGrammar);
    refused(
        "before Y-999999999999999999-01-01",
        NoMatchReason::OutOfGrammar,
    );
}

#[test]
fn month_and_day_forms() {
    ok("June 1940", "1940-06", 0);
    ok("Jun 1940", "1940-06", 0);
    ok("Jun. 1940", "1940-06", 0);
    ok("12 April 1985", "1985-04-12", 0);
    ok("April 12, 1985", "1985-04-12", 0);
    ok("12th April 1985", "1985-04-12", 0);
    ok("the year 1800", "1800", 0);
}

#[test]
fn missing_year_is_masked() {
    // N9: no year → XXXX, never an assumed current year.
    ok("January", "XXXX-01", 2);
    ok("January 12", "XXXX-01-12", 2);
}

#[test]
fn numeric_dates_report_ambiguity() {
    // N5: both fields ≤ 12 and no context → both readings.
    ambiguous("12/04/1985", &["1985-04-12", "1985-12-04"]);
    let mut day_first = Options::default();
    day_first.numeric_order = Some(NumericOrder::DayFirst);
    let outcome = normalize_with("12/04/1985", day_first);
    assert!(
        matches!(&outcome, Outcome::Normalized(n)
            if n.edtf == "1985-04-12"
                && n.notes.contains(&Note::NumericResolvedByOption)),
        "got {outcome:?}"
    );
    // A field over 12 proves the order (N5).
    ok("13/04/1985", "1985-04-13", 0);
    ok("04/13/1985", "1985-04-13", 0);
    ok("1985/04/12", "1985-04-12", 0);
    // Equal fields: order cannot matter.
    ok("04/04/1985", "1985-04-04", 0);
    // Month-year numerics.
    ok("7/2008", "2008-07", 0);
    // Two-digit years are not adopted: unknowable century (N5).
    no_match("12/04/85");
}

/// The notes of each reading of `input`.
fn notes(input: &str, opts: Options) -> Vec<Vec<Note>> {
    match normalize_with(input, opts) {
        Outcome::Normalized(n) => vec![n.notes],
        Outcome::Ambiguous(offered) => offered
            .interpretations
            .into_iter()
            .map(|reading| reading.notes)
            .collect(),
        Outcome::NoMatch { reason: _ } => Vec::new(),
    }
}

/// N5: every all-numeric date of a text is read day first, or every one
/// month first.
#[test]
fn one_text_has_one_numeric_order() {
    // An order that one date proves is the order of all, before or after it,
    // in either layout, and over the option and the language's convention.
    let proved = [Note::NumericUnambiguous; 2];
    let mut month_first = Options::default();
    month_first.numeric_order = Some(NumericOrder::MonthFirst);
    for (input, expected) in [
        ("12/04/1985 - 15/04/1985", "1985-04-12/1985-04-15"),
        ("13/04/1985 - 15/04/1985", "1985-04-13/1985-04-15"),
        ("13/04/1985 - 05/06/1985", "1985-04-13/1985-06-05"),
        ("12-04-1985-15-04-1985", "1985-04-12/1985-04-15"),
    ] {
        ok(input, expected, 0);
        assert_eq!(notes(input, Options::default()), [proved], "{input}");
        assert_normalized(input, month_first, expected);
        assert_eq!(notes(input, month_first), [proved], "{input}");
    }
    ok("04/12/1985 - 04/15/1985", "1985-04-12/1985-04-15", 0);
    let mut russian = Options::default();
    russian.language = Language::Russian;
    assert_normalized("04.12.1985 - 04.15.1985", russian, "1985-04-12/1985-04-15");
    // An era's year has any width (N3).
    ok("15/03/44 BC - 4/5/43 BC", "-0043-03-15/-0042-05-04", 1);
    // The start of a range is a date in the era after its end (N20).
    for (input, expected) in [
        ("13/4/44 - 5/6/43 BC", "-0043-04-13/-0042-06-05"),
        ("13-4-44 - 5-6-43 BC", "-0043-04-13/-0042-06-05"),
        ("13-4-44-5-6-43 BC", "-0043-04-13/-0042-06-05"),
        ("4/13/44 - 5/6/43 BC", "-0043-04-13/-0042-05-06"),
        ("5/6/44 - 13/4/43 BC", "-0043-06-05/-0042-04-13"),
        ("13/4/443 - 442 June BC", "-0442-04-13/-0441-06"),
    ] {
        ok(input, expected, 1);
    }
    // "15-4-5" is no date of this one, so it proves no order for the end.
    ambiguous(
        "1985-1-15-4-5-43 BC",
        &["-1984-01-15/-0042-05-04", "-1984-01-15/-0042-04-05"],
    );
    // However many eras follow it.
    ok(
        "13/4/44 - 5/6/43 BC or 5 BC",
        "[-0043-04-13/-0042-06-05,-0004]",
        2,
    );
    refused("13/4/44 - 4/13/43 BC", NoMatchReason::ImpossibleDate);
    // Where none proves it, each order is a reading of them all.
    ambiguous(
        "5/1/1972 or 6/2/1980",
        &["[1972-01-05,1980-02-06]", "[1972-05-01,1980-06-02]"],
    );
    ambiguous(
        "5/1/1972 - 6/2/1972",
        &["1972-01-05/1972-02-06", "1972-05-01/1972-06-02"],
    );
    assert_normalized("5/1/1972 - 6/2/1972", month_first, "1972-05-01/1972-06-02");
    assert_normalized("5.1.1972 - 6.2.1972", russian, "1972-01-05/1972-02-06");
    // Equal numbers are the same date in both.
    ambiguous(
        "5/5/1972 or 6/2/1980",
        &["[1972-05-05,1980-02-06]", "[1972-05-05,1980-06-02]"],
    );
    // Two that prove opposite orders are an impossible date, wherever they
    // stand.
    for opposite in [
        "13/04/1985 - 04/13/1985",
        "04/13/1985 - 13/04/1985",
        "13/04/1985 or 04/13/1985",
        "1863 or 13/04/1985 or before 04/13/1985",
    ] {
        refused(opposite, NoMatchReason::ImpossibleDate);
    }
    // A date with its year first has no order to settle.
    ok("1985/04/12 - 15/04/1985", "1985-04-12/1985-04-15", 0);
    ambiguous(
        "1972/01/31 or 6/2/1980",
        &["[1972-01-31,1980-02-06]", "[1972-01-31,1980-06-02]"],
    );
    // Only a month and a day prove an order: "10-1902-1999" is no date.
    ambiguous("1-10-1902-1999", &["1902-10-01/1999", "1902-01-10/1999"]);
    // A text outside the grammar still is (N11).
    refused("13/04/1985 04/13/1985", NoMatchReason::OutOfGrammar);
}

#[test]
fn impossible_numeric_dates_fail_closed() {
    // 31/02/1985: invalid as DMY (Feb 31) and as MDY (month 31).
    no_match("31/02/1985");
    // 30/02/1985: DMY is Feb 30 (invalid), MDY is month 30 (invalid).
    no_match("30/02/1985");
    // 02/29/1985: 1985 is not a leap year — the core re-parse catches it.
    no_match("02/29/1985");
    ok("02/29/1984", "1984-02-29", 0);
}

#[test]
fn season_code_range_collision() {
    // "1914-21" is valid EDTF (spring 1914) AND a plausible elided range (N13);
    // every sub-year code 21..=41 collides the same way.
    ambiguous("1914-21", &["1914-21", "1914/1921"]);
    ambiguous("1910-30", &["1910-30", "1910/1930"]);
    // Outside the code range there is only the elided-range reading.
    ok("1914-18", "1914/1918", 0);
    ok("1861-67", "1861/1867", 0);
    ok("1869-70", "1869/1870", 0);
}

#[test]
fn a_marked_colliding_code_reads_as_the_spaced_one() {
    // N13: one symbol written straight after the code hides no reading.
    for symbol in ["?", "~", "%"] {
        for template in [
            "1914-21{}",
            "1914-21{} at the earliest",
            "1914-21{} or earlier",
            "1914-21{} or 1930",
            "from 1914-21{} to 1930",
            "no earlier than 1914-21{}",
            "until 1914-21{}",
        ] {
            let attached = template.replace("{}", symbol);
            let spaced = template.replace("{}", &format!(" {symbol}"));
            assert_eq!(normalize(&attached), normalize(&spaced), "{attached:?}");
        }
    }
    ambiguous("1914-21?", &["1914-21?", "1914?/1921?"]);
    ambiguous("1914-21? at the earliest", &["[1914-21?..]", "[1914?..]"]);
    ambiguous("1914-21? or earlier", &["[..1914-21?]", "[..1921?]"]);
    ambiguous(
        "1914-21? or 1930",
        &["[1914-21?,1930]", "[1914?/1921?,1930]"],
    );
    refused("from 1914-21? to 1930", NoMatchReason::OutOfGrammar);
    ambiguous("no earlier than 1914-21?", &["[1914-21?..]", "[1914?..]"]);
    // A symbol inside the text is EDTF's own (N10), 1921 is no end for 1985,
    // and a whole interval is one value.
    for (edtf, level) in [
        ("1914?-21", 2),
        ("1914-?21", 2),
        ("1914-~21", 2),
        ("1985-21?", 1),
        ("1914-21?/1930", 1),
        ("1914-21/1930", 1),
    ] {
        ok(edtf, edtf, level);
    }
}

#[test]
fn a_mark_before_the_code_keeps_both_readings() {
    // N13: one symbol written straight before the code hides no reading. The
    // season has it on its year, and the range as "~1914-18" has it.
    for (input, expected) in [
        ("~1914-21", ["1914~-21", "1914~/1921~"]),
        ("?1914-21", ["1914?-21", "1914?/1921?"]),
        ("%1914-21", ["1914%-21", "1914%/1921%"]),
        ("~1914-21?", ["1914~-21?", "1914%/1921%"]),
        ("the ~1914-21", ["1914~-21", "1914~/1921~"]),
        ("no earlier than ~1914-21", ["[1914~-21..]", "[1914~..]"]),
        ("~1914-21 at the earliest", ["[1914~-21..]", "[1914~..]"]),
        ("~1914-21 or later", ["[1914~-21..]", "[1914~..]"]),
        ("no later than ~1914-21", ["[..1914~-21]", "[..1921~]"]),
        ("~1914-21 at the latest", ["[..1914~-21]", "[..1921~]"]),
        ("~1914-21 or earlier", ["[..1914~-21]", "[..1921~]"]),
        ("until ~1914-21", ["../1914~-21", "../1921~"]),
        ("since ~1914-21", ["1914~-21/..", "1914~/.."]),
        ("?1914-21 at the earliest", ["[1914?-21..]", "[1914?..]"]),
        ("%1914-21 at the earliest", ["[1914%-21..]", "[1914%..]"]),
        ("?1914-21 at the latest", ["[..1914?-21]", "[..1921?]"]),
        // Only the range's mark is the whole list's, and only where it opens
        // the list (N10).
        (
            "~1914-21 or 1930",
            ["[1914~-21,1930]", "[1914~/1921~,1930~]"],
        ),
        (
            "1930 or ~1914-21",
            ["[1930,1914~-21]", "[1930,1914~/1921~]"],
        ),
        (
            "?1914-21 or 1930",
            ["[1914?-21,1930]", "[1914?/1921?,1930?]"],
        ),
        (
            "?1914-21 at the earliest or 1930",
            ["[1914?-21..,1930]", "[1914?..,1930?]"],
        ),
        (
            "~1914-21 at the earliest or 1930",
            ["[1914~-21..,1930]", "[1914~..,1930~]"],
        ),
        (
            "no earlier than ~1914-21 or 1930",
            ["[1914~-21..,1930]", "[1914~..,1930]"],
        ),
        (
            "no later than ~1914-21 or 1930",
            ["[..1914~-21,1930]", "[..1921~,1930]"],
        ),
        (
            "until ~1914-21 or 1930",
            ["[../1914~-21,1930]", "[../1921~,1930]"],
        ),
        (
            "since ~1914-21 or 1930",
            ["[1914~-21/..,1930]", "[1914~/..,1930]"],
        ),
    ] {
        ambiguous(input, &expected);
    }
    // Strictly before or after a season has no form, and the code is no
    // range endpoint, with a symbol as without one.
    for input in [
        "before ~1914-21",
        "after ~1914-21",
        "from ~1914-21 to 1930",
        "1910 to ?1914-21",
        "1910-~1914-21",
        "?1914-21-1930",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    for (input, edtf, level) in [
        ("~1985-21", "1985~-21", 2),
        ("1914?-21", "1914?-21", 2),
        ("~1914-21/1930", "1914~-21/1930", 2),
        // An era makes the second number a year, so there is no code (N20).
        ("~1914-21 BC", "-1913~/-0020~", 1),
    ] {
        ok(input, edtf, level);
    }
}

#[test]
fn or_alternatives() {
    // N14: python-edtf silently keeps the first; ISO's one-of set (6.2)
    // says exactly what was written.
    ok("1863 or 1864", "[1863,1864]", 2);
    ok("1863 or 1864 or 1865", "[1863,1864,1865]", 2);
    ok("circa 1863 or 1864", "[1863~,1864~]", 2);
    ok("1863 or before 1850", "[1863,..1849]", 2);
    ok("June or July 1940", "[1940-06,1940-07]", 2);
    ok("1863 or early 19th century", "[1863,1800..1829]", 2);
    ok("1914 or [1667,1668]", "[1914,1667,1668]", 2);
    ok("1914 or [1985/1990,2000]", "[1914,1985/1990,2000]", 2);
    ok(
        "1914 or [1985-04-12T23:20:30]",
        "[1914,1985-04-12T23:20:30]",
        2,
    );
    ambiguous("1863 or 1900s", &["[1863,190X]", "[1863,19XX]"]);
    ok("1914 or 1914", "1914", 0);
}

/// An interval and a date and time are date and time expressions, which ISO
/// 8601-2 6.2 takes as members of a set (N14).
#[test]
fn an_or_list_with_a_period_is_one_set() {
    ok("from 1914 to 1918 or 1920", "[1914/1918,1920]", 2);
    ok(
        "1914 or 1985-04-12T23:20:30",
        "[1914,1985-04-12T23:20:30]",
        2,
    );
    ok("until 1900 or 1950", "[../1900,1950]", 2);
    // A list left with one member is that member.
    ok("1914/1918 or 1914/1918", "1914/1918", 0);
    ok("[1914/1918] or 1914/1918", "1914/1918", 0);
    ok(
        "1985-04-12T23:20:30 or 1985-04-12T23:20:30",
        "1985-04-12T23:20:30",
        0,
    );
    // A period takes the list's qualifier (N10), and one across two years
    // neither gives nor takes a year (N16).
    ok("circa 1914-1918 or 1920", "[1914~/1918~,1920~]", 2);
    ok("June or 1914-1918", "[XXXX-06,1914/1918]", 2);
    // An all-members set is no date and time expression, so it is no member.
    ambiguous("1914 or {1667,1668}", &["1914", "{1667,1668}"]);
    ambiguous(
        "1914/1918 or {1667,1668} or 1920",
        &["1914/1918", "{1667,1668}", "1920"],
    );
    refused("from 1918 to 1914 or 1920", NoMatchReason::ImpossibleDate);
}

/// A range that stands alone is read where a set is, by the same rows
/// (N8, N14, N18).
#[test]
fn a_bare_range_is_read_wherever_a_set_is() {
    for text in ["..1984", "1984..", "1670..1673", "..1850,1863..1864"] {
        ok(text, text, 2);
    }
    // One `a..b` is a span, read by its start or its end.
    ok("before 1670..1673", "[..1669]", 2);
    ok("after 1670..1673", "[1674..]", 2);
    ok("no later than 1670..1673", "[..1673]", 2);
    ok("until 1670..1673", "../1673", 1);
    // An open side or a second item leaves no operand.
    for operand in ["..1850", "1850..", "1670..1673,1680..1681"] {
        refused(&format!("before {operand}"), NoMatchReason::OutOfGrammar);
    }
    // An alternative's items join the one-of set in place.
    ok("1863 or ..1850", "[1863,..1850]", 2);
    // A mark it ends with is its own (N10).
    ok("1914 or ..1985~", "[1914,..1985~]", 2);
    ok("1670..1673,1680.. or 1863", "[1670..1673,1680..,1863]", 2);
    ok("1670..1673 or 1670..1673", "[1670..1673]", 2);
    // It is never a range's end, and takes no qualifier from outside.
    refused("from 1600 to 1670..1673", NoMatchReason::OutOfGrammar);
    refused("circa 1670..1673", NoMatchReason::OutOfGrammar);
}

#[test]
fn unknown_is_no_match() {
    // N12: the form decides what "unknown" means.
    no_match("unknown");
    no_match("undated");
    no_match("n.d.");
    no_match("");
    no_match("   ");
}

#[test]
fn no_substring_extraction() {
    // N11: whole-input only; extraction is the caller's job.
    no_match("this isn't a date");
    no_match("23rd Dynasty");
    no_match("1851-1852; printed 1853-1854");
    no_match("1863, printed 1870");
    no_match("notcirca 1860");
    no_match("attica 1802");
    no_match("birthday in 1872");
    no_match("90");
}

#[test]
fn valid_edtf_passes_through() {
    ok("1985-04-12", "1985-04-12", 0);
    ok("198X", "198X", 1);
    ok("2004-06~-11", "2004-06~-11", 2);
    ok("1858/1860", "1858/1860", 0); // python-edtf rewrites this to a set; we don't
    let outcome = normalize("1860?");
    assert!(
        matches!(&outcome, Outcome::Normalized(n) if n.notes.contains(&Note::AlreadyValidEdtf)),
        "got {outcome:?}"
    );
}

#[test]
fn cyrillic_lookalikes_are_refused_in_english() {
    // English has no lookalike row: the language option says which script
    // the prose is in, and English refuses Cyrillic (N18).
    no_match("\u{445}\u{445}\u{445}\u{445}"); // хххх
    no_match("198\u{445}"); // 198х
}

#[test]
fn whole_expression_qualifier_distributes() {
    // N10: "circa 1914-1918" qualifies both endpoints.
    let outcome = normalize("circa 1914-1918");
    assert!(
        matches!(&outcome, Outcome::Normalized(n)
            if n.edtf == "1914~/1918~"
                && n.notes.contains(&Note::QualifierDistributed)),
        "got {outcome:?}"
    );
    ok("1868-1871?", "1868?/1871?", 1);
}

/// N8, N10, N18: what a symbol before a date covers is decided by the date it
/// is written on, and never by where that date stands.
#[test]
fn a_mark_before_a_date_means_one_thing() {
    for (input, expected, level) in [
        // A word that is EDTF with its mark is EDTF: the mark is on the year.
        ("~1985-04", "1985~-04", 2),
        ("the ~1985-04", "1985~-04", 2),
        ("~1985-04 at the earliest", "[1985~-04..]", 2),
        ("~1985-04 or 1990", "[1985~-04,1990]", 2),
        ("1980 or ~1985-04", "[1980,1985~-04]", 2),
        ("~1985-04 to 1990", "1985~-04/1990", 2),
        ("~1985-04-1990", "1985~-04/1990", 2),
        ("from the ~1985-04 to 1990", "1985~-04/1990", 2),
        ("~1985-04-12 or later", "[1985~-04-12..]", 2),
        ("until ~1985-04", "../1985~-04", 2),
        ("?1985-04 or 1990", "[1985?-04,1990]", 2),
        ("~1985/1990 or 1995", "[1985~/1990,1995]", 2),
        // A year alone it covers whole, and so the expression it opens.
        ("~1985-1990", "1985~/1990~", 1),
        ("~1985 or 1990", "[1985~,1990~]", 2),
        ("?1985 or 1990", "[1985?,1990?]", 2),
        ("%1985 or 1990", "[1985%,1990%]", 2),
        ("?1985-1990", "1985?/1990?", 1),
        ("?1985 to 1990", "1985?/1990?", 1),
        ("~-0500", "-0500~", 1),
        ("~-0500 or 1990", "[-0500~,1990~]", 2),
        ("1980 or ?1985", "[1980,1985?]", 2),
        // A before or after row keeps each mark on its part.
        ("before 1985?-04", "[..1985?-03]", 2),
        ("before 1985-?04", "[..1985-?03]", 2),
        ("after 1985?-04", "[1985?-05..]", 2),
        ("before 1985-04-~12", "[..1985-04-~11]", 2),
        ("before ~1985-04", "[..1985~-03]", 2),
        ("before 1985?-01", "[..1984?-12]", 2),
        ("no later than 1985?-XX", "[..1985?-12]", 2),
        ("before 1985-04?", "[..1985-03?]", 2),
        ("before circa 1917", "[..1916~]", 2),
        // Before a date in words it is the word it stands for.
        ("~June 1985", "1985-06~", 1),
        ("?June 1985", "1985-06?", 1),
        ("%June 1985", "1985-06%", 1),
        ("?12 June 1985", "1985-06-12?", 1),
        ("? 1985", "1985?", 1),
        ("?1980s", "198X?", 1),
        ("~ 1985-04", "1985-04~", 1),
        ("?June 1985 or 1990", "[1985-06?,1990?]", 2),
        ("~first half of the 19th century", "[1800~..1849~]", 2),
        ("~AD 500", "0500~", 1),
        ("?1,000,000 BC", "Y-999999?", 1),
        ("?the decade 1900 to 1909", "190X?", 1),
        ("~12-13 January 1940", "1940-01-12~/1940-01-13~", 1),
        ("~-0500 June", "-0500-06~", 1),
        ("?~1985", "1985%", 1),
        // So it is where the word with it is no EDTF.
        ("~1985-04-1 or 1990", "[1985-04-01~,1990~]", 2),
        ("~c1860", "1860~", 1),
        ("c1985-04", "1985-04~", 1),
        // An era makes the text no EDTF (N3, N20).
        ("~1985-04 BC", "-1984-04~", 1),
        ("~1985-04 to 1900 BC", "-1984-04~/-1899~", 1),
        ("~1985-04 or 500 BC", "[-1984-04~,-0499~]", 2),
        ("from ~1985-04 to 1900 BC", "-1984-04~/-1899", 1),
        ("from ~1985 to 1900 BC", "-1984~/-1899", 1),
        // A mark that stands apart between two dates is the first one's.
        ("1914 ?-1918", "1914?/1918", 1),
    ] {
        ok(input, expected, level);
    }
    // A letter is a prefix of a number only, and a row of several words is none.
    refused("cJune 1985", NoMatchReason::OutOfGrammar);
    refused("c1st half of 1940", NoMatchReason::OutOfGrammar);
    refused("?unknown", NoMatchReason::ExplicitNoDate);
}

/// N10: a mark before two years a solidus joins is the whole expression's, as
/// the word it stands for is ("circa 1939/40").
#[test]
fn a_mark_before_a_solidus_is_the_whole_expressions() {
    for mark in ["?", "~", "%"] {
        let with_mark = |text: &str| text.replace('M', mark);
        let readings = ["1939M/1940M", "[1939M,1940M]"].map(with_mark);
        ambiguous(
            &with_mark("M1939/40"),
            &readings.each_ref().map(String::as_str),
        );
    }
}

/// N10, N13: a mark before a date spreads over a list only where it opens the
/// list, whichever symbol it is and whether the date is a year or a colliding
/// code. After a phrase or a range word it is inside.
#[test]
fn a_mark_inside_a_phrase_does_not_spread() {
    for mark in ["?", "~", "%"] {
        let with_mark = |text: &str| text.replace('M', mark);
        for (input, expected) in [
            ("no earlier than M1985 or 1990", "[1985M..,1990]"),
            ("no later than M1985 or 1990", "[..1985M,1990]"),
            ("before M1985 or 1990", "[..1984M,1990]"),
            ("until M1985 or 1990", "[../1985M,1990]"),
            ("since M1985 or 1990", "[1985M/..,1990]"),
            ("from M1985 to 1987 or 1990", "[1985M/1987,1990]"),
            ("before M1985-04 or 1990", "[..1985M-03,1990]"),
            ("M1985 at the earliest or 1990", "[1985M..,1990M]"),
        ] {
            ok(&with_mark(input), &with_mark(expected), 2);
        }
        for (input, expected) in [
            (
                "no earlier than M1914-21 or 1930",
                ["[1914M-21..,1930]", "[1914M..,1930]"],
            ),
            (
                "no later than M1914-21 or 1930",
                ["[..1914M-21,1930]", "[..1921M,1930]"],
            ),
            (
                "until M1914-21 or 1930",
                ["[../1914M-21,1930]", "[../1921M,1930]"],
            ),
            (
                "since M1914-21 or 1930",
                ["[1914M-21/..,1930]", "[1914M/..,1930]"],
            ),
            (
                "M1914-21 at the earliest or 1930",
                ["[1914M-21..,1930]", "[1914M..,1930M]"],
            ),
        ] {
            let readings = expected.map(with_mark);
            ambiguous(&with_mark(input), &readings.each_ref().map(String::as_str));
        }
    }
}

#[test]
fn negated_and_prior_spellings_read_as_their_meaning() {
    // N8: a row per plain spelling, each with its meaning's output.
    ok("not later than 1985", "[..1985]", 2);
    ok("not after 1985", "[..1985]", 2);
    ok("not earlier than 1985", "[1985..]", 2);
    ok("not before 1985", "[1985..]", 2);
    ok("prior to 1985", "[..1984]", 2);
    ok("not before March 30 1985", "[1985-03-30..]", 2);
    // An impossible operand is refused as impossible (N14).
    refused("not before 30 February 1985", NoMatchReason::ImpossibleDate);
    // A year-less operand has no unit of its own (N9).
    no_match("not before January");
}

/// The EDTF of one date, and what the rows before and after it make of it: the
/// date, the unit before it and the unit after it.
const OPERANDS: [(&str, &str, &str, &str); 3] = [
    ("1900", "1900", "1899", "1901"),
    ("June 1940", "1940-06", "1940-05", "1940-07"),
    ("12 June 1940", "1940-06-12", "1940-06-11", "1940-06-13"),
];

/// N8: a period that is open, a bound, and a range between two bounds, in the
/// words they are written with every day.
#[test]
fn an_open_date_reads_in_everyday_words() {
    for (prose, date, before, after) in OPERANDS {
        for (forms, expected) in [
            (
                &[
                    "from {}",
                    "{} onwards",
                    "{} onward",
                    "from {} onwards",
                    "from {} onward",
                    "{} to present",
                    "from {} to present",
                    "{} through now",
                    "{}-present",
                    "{} \u{2013} now",
                    "{}-",
                    "{}\u{2013}",
                    "{} -",
                ][..],
                format!("{date}/.."),
            ),
            (&["up to {}", "through {}", "to {}"], format!("../{date}")),
            (&["{} and later", "{} and after"], format!("[{date}..]")),
            (&["{} and earlier", "{} and before"], format!("[..{date}]")),
            (&["pre-{}", "ante {}"], format!("[..{before}]")),
            (&["post-{}", "post {}"], format!("[{after}..]")),
        ] {
            for form in forms {
                let input = form.replace("{}", prose);
                assert_normalized(&input, Options::default(), &expected);
                assert_eq!(
                    Edtf::parse(&expected).map(|value| value.to_string()),
                    Ok(expected.clone())
                );
            }
        }
    }
    // "present" and "now" are an end, whatever joins them to a start.
    for (input, expected) in [
        ("between 1900 and the present", "1900/.."),
        ("circa 1900 to present", "1900~/.."),
        ("500 BC - now", "-0499/.."),
        ("1850 or 1900 to present", "[1850,1900/..]"),
    ] {
        assert_normalized(input, Options::default(), expected);
    }
    ambiguous("1/2/1900-present", &["1900-02-01/..", "1900-01-02/.."]);
    refused("30 February 1900 to now", NoMatchReason::ImpossibleDate);
    for input in [
        "present",
        "now",
        "to present",
        "present to 1900",
        "1900 or present",
        // As an "or" the solidus has no reading (N4).
        "1900/present",
        "1914-1918 to present",
        "1900 to circa present",
        "from 1900 through now",
        "from 1900-present",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // A start with its end written is not open.
    ok("from 1900 to 1950", "1900/1950", 0);
    ok("1900 - 1950", "1900/1950", 0);
    ok("-1985", "-1985", 1);
    for input in [
        "from 1900-1950",
        "from 1914 - 1918",
        "from 1914 through 1918",
        "from [1914/1918]",
        "from {1914/1918}",
        "[1914/1918] -",
        "from before 1900",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    refused("from 1950 to 1900", NoMatchReason::ImpossibleDate);
    ok("since 1914-1918", "1914/..", 1);
    // After three digits a dash, or a sign after a blank, is a range's alone.
    ok("185\u{2013}", "0185/..", 1);
    ok("185 -", "0185/..", 1);
    // The other rules of an operand (N9, N7, N14).
    ok("from June", "XXXX-06/..", 2);
    ok("from early 19th century", "1800/..", 1);
    refused("June and later", NoMatchReason::OutOfGrammar);
    refused("pre-spring 1940", NoMatchReason::OutOfGrammar);
    refused("from 30 February 1900", NoMatchReason::ImpossibleDate);
}

/// N8: a phrase written onto its operand takes any operand and a qualifier, as
/// every other form does.
#[test]
fn a_phrase_written_onto_a_date_takes_any_operand() {
    ok("pre-19th century", "[..1799]", 2);
    ok("pre-[1984..1986]", "[..1983]", 2);
    ok("circa pre-1850?", "[..1849%]", 2);
    ok("~pre-1850", "[..1849~]", 2);
    ok("pre-~1985-04", "[..1985~-03]", 2);
    ok("pre-1850 (?)", "[..1849?]", 2);
    ok("pre-0000", "[..-0001]", 2);
    // So does every other form.
    ok("1900- (?)", "1900?/..", 1);
    ok("1900 (?) to present", "1900?/..", 1);
    ok("from 1940 January 12 onwards", "1940-01-12/..", 1);
    ok("19th cent. to present", "18XX/..", 1);
    ok("0000-", "0000/..", 1);
    ok("from June 0000", "0000-06/..", 1);
    ok("after 0000 and before 0005", "[0001..0004]", 2);
    ok("1863 or post-1900", "[1863,1901..]", 2);
    // It is no part word, which may stand apart.
    for input in [
        "pre- 1850",
        "pre 1850",
        "pre\u{2013}1850",
        "pre-",
        "pre-June",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N8: a lower and an upper bound joined by "and" are the range between them.
#[test]
fn two_bounds_are_the_range_between_them() {
    ok("after 1850 and before 1860", "[1851..1859]", 2);
    ok("before 1860 and after 1850", "[1851..1859]", 2);
    ok("not before 1850 and not after 1860", "[1850..1860]", 2);
    ok("1850 or later and 1860 or earlier", "[1850..1860]", 2);
    ok("1850 and later and pre-1860", "[1850..1859]", 2);
    ok(
        "after June 1940 and before 12 June 1941",
        "[1940-07..1941-06-11]",
        2,
    );
    ok("after 1850 and before 1852", "[1851..1851]", 2);
    // A qualifier of the whole is on both ends, and an era is shared.
    ok("circa after 1850 and before 1860", "[1851~..1859~]", 2);
    ok("after circa 1850 and before 1860", "[1851~..1859]", 2);
    ok("after 500 and before 400 BC", "[-0498..-0400]", 2);
    ambiguous(
        "after 1/2/1850 and before 3/4/1860",
        &["[1850-02-02..1860-04-02]", "[1850-01-03..1860-03-03]"],
    );
    for input in [
        "after 1860 and before 1850",
        "after 1850 and before 1851",
        "after 30 February 1850 and before 1860",
        "after 1850 and before 30 February 1860",
    ] {
        refused(input, NoMatchReason::ImpossibleDate);
    }
    // It is no list: no note says that it names every member.
    assert_eq!(
        notes("after 1850 and before 1860", Options::default()),
        [vec![Note::BeforeAfter]]
    );
    // A period row is an interval, which a set of all members holds.
    ok("since 1850 and until 1860", "{1850/..,../1860}", 2);
    for input in [
        "after 1850 and after 1860",
        "before 1850 and before 1860",
        "after 1850 and before 1860 and 1870",
        "after 1850 and before 1860 or 1870",
        "after 1850 and 1860",
        "[1850..] and [..1860]",
        "after June and before 1860",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

#[test]
fn phrases_holding_or_read_as_their_meaning() {
    // N8: the "or" inside a before/after phrase is part of the phrase, not
    // an alternative (N14); both forms include the date (ISO 8601-2 6.3 a,
    // b).
    ok("on or after 1985", "[1985..]", 2);
    ok("1985 or later", "[1985..]", 2);
    ok("1985 at the earliest", "[1985..]", 2);
    ok("on or before 1985", "[..1985]", 2);
    ok("1985 or earlier", "[..1985]", 2);
    ok("1985 at the latest", "[..1985]", 2);
    ok("on or after March 30 1985", "[1985-03-30..]", 2);
    // A postfix phrase ends an alternative: the end of the expression or
    // an "or" word follows it.
    ok("1985 or later or 1990", "[1985..,1990]", 2);
    ok("1985 or later, or 1990", "[1985..,1990]", 2);
    ok("1863 or on or after 1900", "[1863,1900..]", 2);
    // Before anything else its "or" separates alternatives (N14).
    ok("1985 or later than 1990", "[1985,1991..]", 2);
    ok("1985 or later, than 1990", "[1985,1991..]", 2);
    // A trailing qualifier scopes the whole expression, as it does after a
    // prefix phrase (N10).
    ok("1985 or later?", "[1985?..]", 2);
    ok("1985 or later approx", "[1985~..]", 2);
    ok("1985 or later maybe", "[1985?..]", 2);
    ok("1985 at the latest?", "[..1985?]", 2);
    // Inside a list it scopes its own alternative.
    ok("1985 or later? or 1990", "[1985?..,1990]", 2);
    ok("1985 or later approx or 1990", "[1985~..,1990]", 2);
    // The operand is refused as under every other row (N9, N14).
    refused("30 February 1985 or later", NoMatchReason::ImpossibleDate);
    refused("June or later", NoMatchReason::OutOfGrammar);
    // A postfix phrase follows its operand.
    refused("at the earliest 1985", NoMatchReason::OutOfGrammar);
}

#[test]
fn range_endpoints_inherit_the_stated_year() {
    // N16: the year is elided, not missing — never XXXX inside these.
    ok("June-July 1940", "1940-06/1940-07", 0);
    ok("June to July 1940", "1940-06/1940-07", 0);
    ok("between May and June 1940", "1940-05/1940-06", 0);
    ok("12 January to 15 March 1940", "1940-01-12/1940-03-15", 0);
    ok("from January 1940 to June", "1940-01/1940-06", 0);
    // Reversed month ranges are prose errors and fail closed.
    no_match("July-June 1940");
}

#[test]
fn a_day_alone_takes_its_month_and_year() {
    // N16: the month is written once, after the last day or before the first.
    for input in [
        "12-13 January 1940",
        "12 - 13 January 1940",
        "12–13 January 1940",
        "12 to 13 January 1940",
        "from 12 to 13 January 1940",
        "between 12 and 13 January 1940",
        "12th-13th January 1940",
        "January 12-13, 1940",
        "January 12th to 13th, 1940",
    ] {
        ok(input, "1940-01-12/1940-01-13", 0);
    }
    for input in ["12 or 13 January 1940", "January 12 or 13, 1940"] {
        ok(input, "[1940-01-12,1940-01-13]", 2);
    }
    for input in ["12 and 13 January 1940", "January 12 and 13, 1940"] {
        ok(input, "{1940-01-12,1940-01-13}", 2);
    }
    ok(
        "12 or 13 or 15 January 1940",
        "[1940-01-12,1940-01-13,1940-01-15]",
        2,
    );
    // A period takes the year the list states, and gives the one it is in; one
    // across two years does neither.
    for (input, expected) in [
        (
            "12-13 January or 15 February 1940",
            "[1940-01-12/1940-01-13,1940-02-15]",
        ),
        (
            "January 12-13 or 15, 1940",
            "[1940-01-12/1940-01-13,1940-01-15]",
        ),
        ("June-July or September 1940", "[1940-06/1940-07,1940-09]"),
        ("June or July-September 1940", "[1940-06,1940-07/1940-09]"),
        ("June-July or 1940", "[1940-06/1940-07,1940]"),
        ("June-July and September 1940", "{1940-06/1940-07,1940-09}"),
        ("June or 1914-1918", "[XXXX-06,1914/1918]"),
    ] {
        ok(input, expected, 2);
    }
    // No year is stated, so none is made up (N9).
    ok("12-13 January", "XXXX-01-12/XXXX-01-13", 2);
    ok("January 12-13", "XXXX-01-12/XXXX-01-13", 2);
    // Every rule of a date holds for the day it makes: a qualifier over the
    // whole (N10), the calendar and the order of a range (N14).
    ok("circa 12-13 January 1940", "1940-01-12~/1940-01-13~", 1);
    for input in [
        "30-31 February 1940",
        "30 or 31 February 1940",
        "13-12 January 1940",
        "January 13-12, 1940",
    ] {
        refused(input, NoMatchReason::ImpossibleDate);
    }
    // After a year the number may be a shortened one, so it is read as no day,
    // and as a year only where it is a later one (N4).
    for input in [
        "February 5, 1710–11",
        "February 5, 1940 or 6",
        "from February 5, 1940 to 6",
        "January 12, 1940 - 13",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    ok("February 5, 1941-42", "1941-02-05/1942", 0);
    // A number of 1 to 31 beside its month is a day whatever the calendar says
    // of it, so it takes no era another states, and is the year of one written
    // beside it (N3, N20).
    for input in [
        "April 31 - 5 BC",
        "April 31 to 5 BC",
        "April 31 or 5 BC",
        "February 30 or 44 BC",
        "April 31 or April 1, 1 BC",
        "31 April - 5 BC",
    ] {
        refused(input, NoMatchReason::ImpossibleDate);
    }
    ok("April 30 or 5 BC", "[-0004-04-30,-0004]", 2);
    ok("April 31 BC", "-0030-04", 1);
    ok("April 45 - 5 BC", "-0044-04/-0004", 1);
    // A month alone has no day, so nothing says the number is one.
    for input in [
        "12 or January 1940",
        "12-January 1940",
        "January or 12, 1940",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

#[test]
fn a_season_across_two_years() {
    // N17: one season across the turn of the year, or the season through the
    // whole end year? Both readings, honestly.
    for input in ["winter 1941-42", "winter 1941-1942"] {
        ambiguous(input, &["1941-24/1942-24", "1941-24/1942"]);
    }
    ambiguous("summer 1941-42", &["1941-22/1942-22", "1941-22/1942"]);
    // No hemisphere has a spring or an autumn across the turn of the year.
    ok("spring 1941-42", "1941-21/1942", 1);
    ok("autumn 1941-42", "1941-23/1942", 1);
    // An end year that is not the next is a plain range.
    ok("winter 1941-45", "1941-24/1945", 1);
    ok("summer 1941-45", "1941-22/1945", 1);
    ok("winter 1941", "1941-24", 1);
}

#[test]
fn bc_starts_refuse_elided_end_years() {
    // N4: an elided end after a BC start has no deterministic reading —
    // truncating arithmetic would fabricate one.
    no_match("500 BC to 18");
    no_match("100 BC-18");
    no_match("1900 BC to 5");
    ok("500 BC to 418 BC", "-0499/-0417", 1);
}

/// N4, N13: a shortened end year has one or two digits in every range form,
/// and a solidus is a range sign and an "or".
#[test]
fn a_shortened_end_year_reads_in_every_form() {
    for (inputs, expected) in [
        (
            &["1/2/1914 - 18", "from 1/2/1914 to 18"][..],
            &["1914-02-01/1918", "1914-01-02/1918"][..],
        ),
        (
            &[
                "1911\u{2013}12",
                "1911 \u{2013} 12",
                "1911 - 12",
                "from 1911 to 12",
            ],
            &["1911-12", "1911/1912"],
        ),
        (&["1904\u{2013}5", "1904-5"], &["1904-05", "1904/1905"]),
        (&["1999/00"], &["1999/2000", "[1999,2000]"]),
        // Under a phrase each reading is what its sign gives there (N8, N14).
        (
            &["no later than 1911/12"],
            &["[..1911-12]", "[..1912]", "[..1911,1912]"],
        ),
        (
            &["1911/12", "1911 / 12"],
            &["1911-12", "1911/1912", "[1911,1912]"],
        ),
        (&["1066/7"], &["1066-07", "1066/1067", "[1066,1067]"]),
        (&["1939/40", "1939 / 40"], &["1939/1940", "[1939,1940]"]),
        (&["1914/18"], &["1914/1918", "[1914,1918]"]),
        (
            &["June/July 1940"],
            &["1940-06/1940-07", "[1940-06,1940-07]"],
        ),
        (&["19th/20th century"], &["18XX/19XX", "[18XX,19XX]"]),
        (&["circa 1939/40"], &["1939~/1940~", "[1939~,1940~]"]),
        (&["10/9 BC"], &["-0009/-0008", "[-0009,-0008]"]),
        // The year has four digits in a month's date (N5), so a shorter one,
        // or one with an era, has none.
        (&["911/12"], &["0911/0912", "[0911,0912]"]),
        (
            &["winter 1911\u{2013}12"],
            &["1911-24/1912-24", "1911-24/1912"],
        ),
        (
            &["winter 1939/40"],
            &["1939-24/1940-24", "1939-24/1940", "[1939-24,1940]"],
        ),
        // A part word is dropped before a month as before a year (N1).
        (
            &["early 1904\u{2013}5", "early 1904-5"],
            &["1904-05", "1904/1905"],
        ),
        // Each reading of it is an operand or an alternative (N8, N14).
        (&["before 1904-5"], &["[..1904-04]", "[..1903]"]),
        (&["1904-5 or 1920"], &["[1904-05,1920]", "[1904/1905,1920]"]),
    ] {
        for input in inputs {
            ambiguous(input, expected);
        }
    }
    for (input, expected, level) in [
        ("13/2/1914 - 18", "1914-02-13/1918", 0),
        ("1999\u{2013}00", "1999/2000", 0),
        ("from 1999 to 00", "1999/2000", 0),
        ("1985/03", "1985-03", 0),
        ("2008/07", "2008-07", 0),
        ("before 1985/03", "[..1985-02]", 2),
        ("1914\u{2013}18", "1914/1918", 0),
        // EDTF is that alone, and so is an all-numeric date (N5).
        ("1939/1945", "1939/1945", 0),
        ("1911-12", "1911-12", 0),
        ("1911\u{2010}12", "1911-12", 0),
        ("1985-21", "1985-21", 1),
        ("1999/12", "1999-12", 0),
        ("911\u{2013}12", "0911/0912", 0),
        ("1911 AD \u{2013} 12", "1911/1912", 0),
        // Two joined numbers, one of four digits, are N5's with an era too.
        ("1985/4 BC", "-1984-04", 1),
        // As the end of a range it is its date (N13).
        ("1904-5 to 1910", "1904-05/1910", 0),
        // A month or a day before the years keeps the ends from 13 on.
        ("24 February 1941-42", "1941-02-24/1942", 0),
        ("June 1940\u{2013}41", "1940-06/1941", 0),
        ("1911-04 - 18", "1911-04/1918", 0),
    ] {
        ok(input, expected, level);
    }
    let mut day_first = Options::default();
    day_first.numeric_order = Some(NumericOrder::DayFirst);
    assert_normalized("1/2/1914 - 18", day_first, "1914-02-01/1918");
    for input in [
        "1909\u{2013}1",
        "1914-13",
        "1990\u{2013}85",
        "1998\u{2013}10",
        "1998\u{2013}02",
        "1985\u{2013}03",
        "1998 - 10",
        "from 1998 to 10",
        "24 February 1710/11",
        "24 February 1710\u{2013}11",
        "24 February 1999\u{2013}00",
        "June 1911\u{2013}12",
        "12 May 1915 - 5",
        "1911-04 - 12",
        "June 1940/41",
        // A spaced solidus is no date's own separator either.
        "1999 / 12",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N10, N13: where a shortened end reads as the month or the code of one date
/// too, each part of that date has the qualifiers of the end it is in the
/// range.
#[test]
fn each_part_of_a_colliding_date_keeps_its_own_qualifier() {
    for (input, expected) in [
        ("1914 - circa 21", ["1914-~21", "1914/1921~"]),
        ("from 1914 to circa 21", ["1914-~21", "1914/1921~"]),
        ("1914? - ca. 21", ["1914?-~21", "1914?/1921~"]),
        ("from circa 1914 to 21", ["1914~-21", "1914~/1921"]),
        ("from 1914 ? to 21", ["1914?-21", "1914?/1921"]),
        ("1914 ? - 21", ["1914?-21", "1914?/1921"]),
        ("from 1914? to 21", ["1914?-21", "1914?/1921"]),
        ("circa 1914 - 21", ["1914-21~", "1914~/1921~"]),
        ("from circa 1914 to circa 21", ["1914-21~", "1914~/1921~"]),
        ("1914 - 21?", ["1914-21?", "1914?/1921?"]),
        ("from circa 1914 to 21?", ["1914~-21?", "1914%/1921?"]),
        (
            "no later than 1914 - circa 21",
            ["[..1914-~21]", "[..1921~]"],
        ),
        ("1911 \u{2013} circa 12", ["1911-~12", "1911/1912~"]),
        ("from circa 1911 to 12", ["1911~-12", "1911~/1912"]),
    ] {
        ambiguous(input, &expected);
    }
    ambiguous("1911?/c12", &["1911?-~12", "1911?/1912~", "[1911?,1912~]"]);
}

/// N8, N10, N14: a phrase or a qualifier around a solidus is around each of its
/// readings.
#[test]
fn what_stands_around_a_solidus_holds_for_each_reading() {
    for (input, expected) in [
        // A qualifier of the whole is each item's, a period's too.
        (
            "circa January -1000/9990",
            [
                "-1000-01~/9990~",
                "[-1000-01~,9990~]",
                "[1000-01~/1000~,9990~]",
            ],
        ),
        // A phrase is that of the item it stands beside in the "or".
        (
            "before 1911/12",
            ["[..1911-11]", "[..1910]", "[..1910,1912]"],
        ),
        (
            "1911/12 or later",
            ["[1911-12..]", "[1911..]", "[1911,1912..]"],
        ),
    ] {
        ambiguous(input, &expected);
    }
}

/// N4, N10, N20: where a solidus cuts a word that is EDTF as a whole, each half
/// reads as it does alone.
#[test]
fn each_half_of_a_cut_word_is_the_date_it_is_alone() {
    for (inputs, expected) in [
        // A mark inside EDTF is the date's own, whichever it is (N10).
        (
            &["January 1000/1000-01-%01", "January 1000 / 1000-01-%01"][..],
            &["1000-01/1000-01-%01", "[1000-01,1000-01-%01]"][..],
        ),
        (
            &["1 February 1789/1956?-01-%22"],
            &["1789-02-01/1956?-01-%22", "[1789-02-01,1956?-01-%22]"],
        ),
        // Each half of an EDTF interval is the date it is alone, so an era
        // shared with it is no part's of it (N20).
        (
            &[
                "later than Y-10000-01/2914 BC January",
                "later than Y-10000-01 / 2914 BC January",
            ],
            &["[-2913-02..]", "[Y-10000-02..,-2913-01]"],
        ),
        (
            &["before 3000-01/2914 or 5 BC"],
            &["[..-3000-12,-0004]", "[..-3000-12,-2913,-0004]"],
        ),
        // A year's sign is one beside a solidus too (N4).
        (
            &["January -1000/9990", "January -1000 / 9990"],
            &["-1000-01/9990", "[-1000-01,9990]", "[1000-01/1000,9990]"],
        ),
        // A mark after the last item is both items' (N10).
        (
            &["winter 1941/1942~"],
            &["1941-24~/1942-24~", "1941-24~/1942~", "[1941-24~,1942~]"],
        ),
    ] {
        for input in inputs {
            ambiguous(input, expected);
        }
    }
}

/// N4: what stands beside a solidus reads as it does beside a hyphen and
/// beside an "or".
#[test]
fn a_solidus_stands_between_any_two_items() {
    for (inputs, expected) in [
        (&["AD 50/60"][..], &["0050/0060", "[0050,0060]"][..]),
        // A mark, an approximate prefix and EDTF stand beside a solidus as
        // beside a hyphen.
        (&["1939?/40"], &["1939?/1940", "[1939?,1940]"]),
        (&["1939/c1945"], &["1939/1945~", "[1939,1945~]"]),
        (
            &["1985-04/June 1990", "1985-04 / June 1990"],
            &["1985-04/1990-06", "[1985-04,1990-06]"],
        ),
        // An era after a list is each item's, cut or not (N20).
        (
            &["10/9 or 5 BC"],
            &["[-0009/-0008,-0004]", "[-0009,-0008,-0004]"],
        ),
        // A day alone takes its month and year across a solidus, alone and in a
        // list (N16).
        (
            &[
                "12/13 January 1940",
                "12 / 13 January 1940",
                "January 12/13, 1940",
                "12th/13th January 1940",
            ],
            &["1940-01-12/1940-01-13", "[1940-01-12,1940-01-13]"],
        ),
        (
            &["12/13 or 15 January 1940"],
            &[
                "[1940-01-12/1940-01-13,1940-01-15]",
                "[1940-01-12,1940-01-13,1940-01-15]",
            ],
        ),
        (
            &["12 or 13/14 January 1940"],
            &[
                "[1940-01-12,1940-01-13/1940-01-14]",
                "[1940-01-12,1940-01-13,1940-01-14]",
            ],
        ),
        // A year's digits may be in groups (N3), and a part of a year and a
        // clause stand beside a solidus (N7, N10).
        (
            &["2,000,000/1,000,000 BC"],
            &["Y-1999999/Y-999999", "[Y-1999999,Y-999999]"],
        ),
        (&["q1/q3 1940"], &["1940-33/1940-35", "[1940-33,1940-35]"]),
        (
            &[
                "1914/18, the year uncertain",
                "1914/1918, the year uncertain",
            ],
            &["1914/1918?", "[1914,1918?]"],
        ),
        (
            &["an unknown day in 1985/1990"],
            &["1985-XX-XX/1990", "[1985-XX-XX,1990]"],
        ),
        // A stated year is that of each item of both readings (N16).
        (
            &["June/July or September 1940"],
            &["[1940-06/1940-07,1940-09]", "[1940-06,1940-07,1940-09]"],
        ),
        (
            &["June or July/August 1940"],
            &["[1940-06,1940-07/1940-08]", "[1940-06,1940-07,1940-08]"],
        ),
        (&["early 1914/1918"], &["1914/1918", "[1914,1918]"]),
    ] {
        for input in inputs {
            ambiguous(input, expected);
        }
    }
    for input in [
        // Three items are no range.
        "June/July/August 1940",
        // "before June or July 1940" has no form: a month without a year (N8).
        "before June/July 1940",
        // A set of one of its items is no member of a set of all (N14).
        "1939/40 and 1945",
        // The years of the list disagree (N16).
        "1939/40 or June",
        // A double year of Old Style, whichever way its day is written.
        "February 5, 1710/11",
        "June 1939/",
        "/1940 June",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // A range that ends before it starts refuses the "or" too (N14).
    for input in [
        "July/June 1940",
        "9/44 BC",
        "1945/1940",
        // An era beside a year that was part of an EDTF interval is its era.
        "00XX/1028 BC January",
        "1985-04/1980-05",
        // A day after its month's name takes no shared era (N20).
        "April 31/5 BC",
        // Nor does the "or" need a form then.
        "no later than XXXX / June -1965",
    ] {
        refused(input, NoMatchReason::ImpossibleDate);
    }
}

#[test]
fn spaced_hyphens_mirror_the_unspaced_limits() {
    // N4/N13: spacing must not smuggle readings past the NNNN-NN rules.
    ambiguous("2000 - 05", &["2000-05", "2000/2005"]);
    ambiguous("1914 - 21", &["1914-21", "1914/1921"]);
    ok("1914 - 18", "1914/1918", 0);
}

#[test]
fn a_hyphen_before_a_year_is_also_its_sign() {
    // N4: it touches the year and follows a month, a day or a season, so it
    // has two readings.
    for hyphen in [
        '-', '\u{2010}', '\u{2212}', '\u{2011}', '\u{fe63}', '\u{ff0d}',
    ] {
        for before in ["", " "] {
            let sign = format!("{before}{hyphen}");
            ambiguous(&format!("January{sign}0500"), &["-0500-01", "0500-01/0500"]);
            ambiguous(&format!("spring{sign}0500"), &["-0500-21", "0500-21/0500"]);
            for day in ["12 January", "January 12"] {
                ambiguous(
                    &format!("{day}{sign}0500"),
                    &["-0500-01-12", "0500-01-12/0500"],
                );
            }
        }
    }
    // A sign is not written apart from its number, and a dash is no sign.
    ok("January - 0500", "0500-01/0500", 0);
    ok("spring - 0500", "0500-21/0500", 1);
    for dash in ['\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}'] {
        ok(&format!("January {dash} 0500"), "0500-01/0500", 0);
        ok(&format!("January {dash}0500"), "0500-01/0500", 0);
    }
    // A reading that dies refuses the input (N14).
    refused("30 February -0500", NoMatchReason::ImpossibleDate);
    // Where the separator has no reading, a hyphen written as a sign is the
    // sign alone, and one written as a joiner is a guess.
    ok("June-July -0500", "-0500-06/-0500-07", 1);
    ok("June to July -0500", "-0500-06/-0500-07", 1);
    for joined in [
        "June-July-1940",
        "spring-summer-1940",
        "from January-0500 to 1900",
        "before-0500",
    ] {
        refused(joined, NoMatchReason::OutOfGrammar);
    }
}

#[test]
fn a_hyphen_with_no_date_part_before_it_is_the_years_sign() {
    // N4: the text reads as it does with the year unsigned, negative.
    ok("-0500", "-0500", 1);
    ok("-0500 June", "-0500-06", 1);
    ok("-0500 spring", "-0500-21", 1);
    ok("circa -0500 June", "-0500-06~", 1);
    ok("before -0500 June", "[..-0500-05]", 2);
    ok("-0500 June or 1900", "[-0500-06,1900]", 2);
    ok("1900 or -0500 June", "[1900,-0500-06]", 2);
    ok("-0600 - -0500 June", "-0600/-0500-06", 1);
    ok("from -0500 June to 1900", "-0500-06/1900", 1);
    // An all-numeric date with its year first too (N5).
    for input in ["-1985/4/1", "-1985.4.1", "-1985-4-1", "-1985-04-1"] {
        ok(input, "-1985-04-01", 1);
    }
    for input in ["-1985/4", "-1985-4"] {
        ok(input, "-1985-04", 1);
    }
    ambiguous("-1985-9-1989", &["-1985/1989-09", "-1985-09/1989"]);
    // An EDTF interval that starts with a sign is that interval alone, though
    // its other hyphen cuts a range that reads.
    ok("-1000-01/0000", "-1000-01/0000", 1);
    // An era says which side of year one its year is on, so it takes no sign
    // (N3), and a hyphen before it is a separator alone.
    for input in ["-0500 BC", "-0500 June BC", "-0500 BC June", "-1985-04 BC"] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    ok("January -0500 BC", "-0499-01/-0499", 1);
    ok("-1985-4 BC", "-1985/-0003", 1);
    ambiguous("-1985/4 BC", &["-1985/-0003", "[-1985,-0003]"]);
    // A year of another width has no sign here, and core has no year -0000.
    refused("-500 June", NoMatchReason::OutOfGrammar);
    refused("-0000 June", NoMatchReason::OutOfGrammar);
}

#[test]
fn a_signed_year_after_a_month_is_read_inside_any_construct() {
    // N8, N10, N14: each reading of the date is one of the construct's.
    ambiguous("before January -0500", &["[..-0501-12]", "[..0499-12]"]);
    ambiguous("circa January -0500", &["-0500-01~", "0500-01~/0500~"]);
    ambiguous(
        "January -0500 or 1900",
        &["[-0500-01,1900]", "[0500-01/0500,1900]"],
    );
    // A range's end is no range, so there the hyphen is the sign alone.
    ok("from January -0500 to 1900", "-0500-01/1900", 1);
    ok("from -0600 to January -0500", "-0600/-0500-01", 1);
}

#[test]
fn dead_readings_poison_the_whole_input() {
    // N14: an impossible alternative is a prose error — never collapse to
    // the survivor.
    no_match("31 June 1940 or 1 July 1940");
    no_match("29 February 1900 or 1901");
    // Reversed decade ranges must not resolve to the century reading.
    no_match("1910s to 1900s");
    no_match("1990s-1980s");
    // Two valid alternatives still make one set.
    ok("1 July 1940 or 2 July 1940", "[1940-07-01,1940-07-02]", 2);
}

#[test]
fn default_century_holds_only_a_century() {
    // Only a century's first year constructs: a multiple of 100 in
    // 0..=9900 (N6). 1950 is refused, never read as 1900.
    for first_year in [0, 1900, 9900] {
        let century = Century::new(first_year).expect("a first year constructs");
        assert_eq!(century.first_year(), first_year);
    }
    for not_a_century in [1950, 9999, 10000] {
        assert_eq!(Century::new(not_a_century), None, "{not_a_century}");
    }
    let mut opts = Options::default();
    opts.default_century = Century::new(1900);
    let outcome = normalize_with("the 80s", opts);
    assert!(
        matches!(&outcome, Outcome::Normalized(n) if n.edtf == "198X"),
        "got {outcome:?}"
    );
}

#[test]
fn no_match_reasons_discriminate() {
    // N11/N12/N14: bulk-import triage routes on the reason.
    refused("unknown", NoMatchReason::ExplicitNoDate);
    refused("birthday in 1872", NoMatchReason::OutOfGrammar);
    refused("30/02/1985", NoMatchReason::ImpossibleDate);
}

/// N14: a date the calendar refuses is refused as impossible wherever it
/// stands.
///
/// That holds as a range end on either side, and under before or after. Core
/// refuses it at construction (D31), so the refusal reaches the outcome
/// before any construct around the date is read.
#[test]
fn an_impossible_date_is_impossible_inside_any_construct() {
    for input in [
        "February 30 1985 to 1990",
        "1990 to February 30 1985",
        "before February 30 1985",
        "after 30 February 1985",
        "before February 30",
        "until February 30 1985",
        "29 February 1985 or 1986",
    ] {
        refused(input, NoMatchReason::ImpossibleDate);
    }
}

#[test]
fn notes_cite_decisions() {
    let outcome = normalize("500 BC");
    assert!(
        matches!(&outcome, Outcome::Normalized(n)
        if n.notes.iter().any(|note| {
            note.decision() == Some("N3") && !note.message().is_empty()
        })),
        "got {outcome:?}"
    );
}

// ---------------------------------------------------------------------------
// Sets, ranges in a set and unknown ends (#675)

/// N14, N8 and N4: a list joined by "and", a range by its unit and an unknown
/// end each have words.
#[test]
fn a_list_a_range_and_an_unknown_end_have_words() {
    ok("1960 and 1961", "{1960,1961}", 2);
    ok("1960 and 1961 and April 1962", "{1960,1961,1962-04}", 2);
    ok("between 1960 and 1961", "1960/1961", 0);
    ok("some year from 1670 to 1673", "[1670..1673]", 2);
    ok("every year from 1670 to 1673", "{1670..1673}", 2);
    ok(
        "some month from April 1985 to June 1985",
        "[1985-04..1985-06]",
        2,
    );
    ok(
        "some day from 12 April 1985 to 3 May 1985",
        "[1985-04-12..1985-05-03]",
        2,
    );
    // Such a range is a side of a list as the set it is.
    ok("1914 and {1667,1668}", "{1914,1667,1668}", 2);
    ok("1914 or [1667,1668]", "[1914,1667,1668]", 2);
    ok(
        "1960 or some year from 1670 to 1673",
        "[1960,1670..1673]",
        2,
    );
    ok(
        "1960 and every year from 1670 to 1673",
        "{1960,1670..1673}",
        2,
    );
    ambiguous(
        "1960 or every year from 1670 to 1673",
        &["1960", "{1670..1673}"],
    );
    ok("every year up to 1985", "{..1985}", 2);
    ok("every year from 1985 onwards", "{1985..}", 2);
    ok("every month up to April 1985", "{..1985-04}", 2);
    ok("every day from 12 April 1985 onwards", "{1985-04-12..}", 2);
    ok("from 1985, end unknown", "1985/", 1);
    ok("to 1985, start unknown", "/1985", 1);
    for input in [
        "1863 and before 1850",
        "1863 and early 19th century",
        "1960 and [1670,1671]",
        "1960 and some year from 1670 to 1673",
        "1960 and 1961 or 1962",
        "1960 or 1961 and 1962",
        "some year from 1670 to April 1673",
        "some month from 1670 to 1673",
        "some year from 167X to 1673",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N14: what holds for "or" holds for "and".
#[test]
fn an_and_list_is_read_as_an_or_list_is() {
    // A stated year and a qualifier scope every side.
    ok("June and July 1940", "{1940-06,1940-07}", 2);
    ok("circa 1960 and 1961", "{1960~,1961~}", 2);
    // Equal members are written once, and one alone is itself.
    ok("1914 and 1914", "1914", 0);
    // A period is a member, its own "and" no separator.
    ok("from 1914 to 1918 and 1920", "{1914/1918,1920}", 2);
    ok("between 1960 and 1961 and 1965", "{1960/1961,1965}", 2);
    ok("1965 and between 1960 and 1961", "{1965,1960/1961}", 2);
    ok("between 1960 and 1961 or 1965", "[1960/1961,1965]", 2);
    // What is written once is every side's (N2, N20).
    for (input, expected) in [
        ("500 and 490 BC", "{-0499,-0489}"),
        ("AD 50 and 60", "{0050,0060}"),
    ] {
        ok(input, expected, 2);
        assert!(shares_an_era(input), "{input}");
    }
    ok("19th and 20th century", "{18XX,19XX}", 2);
    // A symbol before a code is the list's where the code is a range (N13).
    ambiguous(
        "~1914-21 and 1930",
        &["{1914~-21,1930}", "{1914~/1921~,1930~}"],
    );
    // A part of a century is a one-of set, and so is the 1st before year one.
    refused("early and mid 19th century", NoMatchReason::OutOfGrammar);
    refused("2nd and 1st century BC", NoMatchReason::OutOfGrammar);
    // A set of all its members gives them in place.
    ok(
        "every year from 1670 to 1673 and 1680",
        "{1670..1673,1680}",
        2,
    );
    ambiguous("1863 and 1900s", &["{1863,190X}", "{1863,19XX}"]);
    refused("1960 and 31 June 1961", NoMatchReason::ImpossibleDate);
    assert!(
        matches!(normalize("1960 and 1961"), Outcome::Normalized(n) if n.notes == [Note::AndMembers])
    );
}

/// N14: a comma or a semicolon parts the items of a list, where the text has no
/// reading without it doing so.
#[test]
fn a_comma_parts_the_items_of_a_list() {
    // The word before the last item says which set it is.
    for input in [
        "1984, 1986 or 1988",
        "1984, 1986, or 1988",
        "1984; 1986 or 1988",
        "1984; 1986; or 1988",
        "1984;1986 or 1988",
        "1984,1986 or 1988",
    ] {
        ok(input, "[1984,1986,1988]", 2);
    }
    ok("1984, 1986 and 1988", "{1984,1986,1988}", 2);
    // Once the word is written, every later item has it before it.
    ok("1984, 1986 or 1988 or 1990", "[1984,1986,1988,1990]", 2);
    ok("1984; 1986; or 1988; or 1990", "[1984,1986,1988,1990]", 2);
    ok("1984, 1985 or June 5, 1986", "[1984,1985,1986-06-05]", 2);
    for input in [
        "1984, 1986 and 1988 or 1990",
        "1984 or 1986, 1988",
        "1984 or 1986; 1988",
        "1984, 1986 and 1988, 1990",
        "1984, 1986 or 1988, 1990",
        "1984 or 1986;",
        "1984; 1986 or; 1988",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // With no such word it is either.
    for input in ["1984, 1986", "1984; 1986", "1984,1986", "1984, , 1986,"] {
        ambiguous(input, &["[1984,1986]", "{1984,1986}"]);
    }
    assert!(
        matches!(normalize("1984, 1986"), Outcome::Ambiguous(offered)
        if offered.interpretations.iter().map(|one| (one.reading.as_str(), one.notes.as_slice())).eq([
            ("one of the dates listed", &[Note::OrAlternatives][..]),
            ("all of the dates listed", &[Note::AndMembers][..]),
        ]))
    );
    ok("1984, 1984", "1984", 0);
    // A text that reads without it reads as it did.
    ok("January 12, 1940", "1940-01-12", 0);
    ok("January 12, 1940 or 1941", "[1940-01-12,1941]", 2);
    ok("1985 or before, 1990", "[1985,..1989]", 2);
    // What is written once after the last item holds for each.
    ok("June, July or August 1940", "[1940-06,1940-07,1940-08]", 2);
    ok(
        "12, 13 or 14 January 1940",
        "[1940-01-12,1940-01-13,1940-01-14]",
        2,
    );
    ok("500, 490 or 480 BC", "[-0499,-0489,-0479]", 2);
    // So is an era that opens the list, and the start of a range that ends it.
    ok("AD 50, 60 or 70", "[0050,0060,0070]", 2);
    ok(
        "early, mid or late 18th to 19th century",
        "[1700..1729,1730..1769,17XX/18XX]",
        2,
    );
    ambiguous("17th, 18th, century", &["[16XX,17XX]", "{16XX,17XX}"]);
    ok("17th, 18th and 19th centuries", "{16XX,17XX,18XX}", 2);
    ok("circa 1984, 1986 or 1988", "[1984~,1986~,1988~]", 2);
    ok(
        "early, mid or late 19th century",
        "[1800..1829,1830..1869,1870..1899]",
        2,
    );
}

/// N14: a range sign joins nothing across a comma or a semicolon beside it.
#[test]
fn a_range_sign_beside_a_comma_has_no_end_there() {
    // A mark on the sign's other side is the date's.
    for (input, expected) in [
        ("1900-, 1950", ["[1900/..,1950]", "{1900/..,1950}"]),
        ("1900 -, 1950", ["[1900/..,1950]", "{1900/..,1950}"]),
        ("1900\u{2013}; 1950", ["[1900/..,1950]", "{1900/..,1950}"]),
        ("1900-?, 1950", ["[1900?/..,1950]", "{1900?/..,1950}"]),
        ("1900, -1950", ["[1900,-1950]", "{1900,-1950}"]),
        ("1900, ~-1950", ["[1900,-1950~]", "{1900,-1950~}"]),
    ] {
        ambiguous(input, &expected);
    }
    ok("1900-, 1950 or 1960", "[1900/..,1950,1960]", 2);
    ok("18--, 19-- or 1950", "[18XX,19XX,1950]", 2);
    ambiguous(
        "185-, 1900 or 1950",
        &["[185X,1900,1950]", "[0185/..,1900,1950]"],
    );
    ok("1900-,", "1900/..", 1);
    ok("January, -0500", "-0500-01", 1);
    // A range word is no sign.
    ok("1900 to, 1950", "1900/1950", 0);
    for input in [
        "1900, - 1950",
        "1900, \u{2013}1950",
        "1900; - 1950",
        "1900, -",
        "the decade 1900-, 1909",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    ok("the decade 1900 to, 1909", "190X", 1);
}

/// N2: one text reads the hyphen after three digits one way.
#[test]
fn a_hyphen_for_a_digit_is_read_one_way_in_a_list() {
    for (input, expected) in [
        ("185- or 186-", ["[185X,186X]", "[0185/..,0186/..]"]),
        ("185- and 186-", ["{185X,186X}", "{0185/..,0186/..}"]),
        (
            "185-, 186- or 1900",
            ["[185X,186X,1900]", "[0185/..,0186/..,1900]"],
        ),
        (
            "185-? or circa 186-",
            ["[185X?,186X~]", "[0185?/..,0186~/..]"],
        ),
        ("185- or 185-", ["185X", "0185/.."]),
        // Whatever stands between the two.
        (
            "185- or 1900 or 186-",
            ["[185X,1900,186X]", "[0185/..,1900,0186/..]"],
        ),
        // A form that has one reading takes either.
        ("185- or 18--", ["[185X,18XX]", "[0185/..,18XX]"]),
        ("185- or before 186-", ["[185X,..1859]", "[0185/..,..1859]"]),
    ] {
        ambiguous(input, &expected);
    }
    // It is another form than a date in digits, which has an order (N5).
    ambiguous(
        "1/2/1985, 185- or 186-",
        &[
            "[1985-02-01,185X,186X]",
            "[1985-02-01,0185/..,0186/..]",
            "[1985-01-02,185X,186X]",
            "[1985-01-02,0185/..,0186/..]",
        ],
    );
    // So any number of them adds two combinations at most (N19).
    ambiguous(&["185-"; 40].join(" or "), &["185X", "0185/.."]);
}

/// N14: a comma is inside an item wherever the text around it reads as one.
#[test]
fn a_list_has_the_fewest_items_its_commas_part() {
    for (input, expected) in [
        ("January 12, 1940, 1941 or 1942", "[1940-01-12,1941,1942]"),
        (
            "12 January, 1940, 3 February, 1941 or 1942",
            "[1940-01-12,1941-02-03,1942]",
        ),
        // The day is of the month beside it, and the year is the day's.
        ("June 5, 6 or 7, 1940", "[1940-06-05,1940-06-06,1940-06-07]"),
        (
            "June, 5, 6, 1940 or June 7, 1940",
            "[1940-06-05,1940-06-06,1940-06-07]",
        ),
        (
            "5, 6, June, 1940 or 7 June 1940",
            "[1940-06-05,1940-06-06,1940-06-07]",
        ),
        // A range and a clause hold theirs.
        (
            "from June 5, 1940, to June 6, 1940, 1945 or 1950",
            "[1940-06-05/1940-06-06,1945,1950]",
        ),
        (
            "1985, the year uncertain, 1986 or 1987",
            "[1985?,1986,1987]",
        ),
        // An interval that is open beside the comma ends there.
        ("1005/, 1254-05-10 or Q2", "[1005/,1254-05-10,1254-34]"),
        (
            "1 January 1000, /1730 or June",
            "[1000-01-01,/1730,1000-06]",
        ),
        // Nothing reads across a semicolon.
        ("1940; June or 1941; 1942", ""),
        ("1940; June or July", "[1940,1940-06,1940-07]"),
    ] {
        if expected.is_empty() {
            refused(input, NoMatchReason::OutOfGrammar);
        } else {
            ok(input, expected, 2);
        }
    }
    // Every way to part it with the fewest items is reported, left to right.
    ambiguous(
        "1984, June, 1985 or 1986",
        &["[1984,1985-06,1986]", "[1984-06,1985,1986]"],
    );
    ambiguous(
        "1984, June, 1985",
        &[
            "[1984,1985-06]",
            "[1984-06,1985]",
            "{1984,1985-06}",
            "{1984-06,1985}",
        ],
    );
    let all = normalize("1984, June, 1985; 1986, June, 1987 or 1988");
    assert!(
        matches!(&all, Outcome::Ambiguous(offered)
        if offered.interpretations.iter().map(|one| one.edtf.as_str()).eq([
            "[1984,1985-06,1986,1987-06,1988]",
            "[1984,1985-06,1986-06,1987,1988]",
            "[1984-06,1985,1986,1987-06,1988]",
            "[1984-06,1985,1986-06,1987,1988]",
        ])),
        "got {all:?}"
    );
}

/// N14: a list with commas is refused wherever the list with its word is.
#[test]
fn a_list_with_commas_is_refused_as_any_list_is() {
    for input in [
        // A side with no item, and no second item.
        "or 1984, 1986",
        "1984, 1986 or",
        "1984;",
        "1984, nonsense",
        "unknown, 1940",
        "12, 13",
        // A one-of set is no member of a set, so the list cannot be either.
        "1863, before 1850",
        "1985; the year uncertain",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // The comma before a date's year is the date's, and the number after that
    // year has no one meaning (N4, N16).
    for input in [
        "February 5, 1710–11 or 1715",
        "5 February, 1710–11 or 1715",
        "February 5, 1710 to 11 or 1715",
        "February 5, 1710/11 or 1715",
        "June, 1911–12 or 1915",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    // Nor does a comma part a number that is not well written (N3).
    for input in ["1000,000", "1984,500 or 1986", "1984,1986,500"] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
    ok("1984,1986, 500 or 600", "[1984,1986,0500,0600]", 2);
    ok("January, 1401 Q4 or 1401", "[1401-01,1401-36,1401]", 2);
    // A semicolon is no date's.
    ambiguous(
        "5 June 1710; 1710–11 or 1715",
        &["[1710-06-05,1710-11,1715]", "[1710-06-05,1710/1711,1715]"],
    );
    // Nor does it part the date where its year disagrees with another (N16).
    refused("January, 1065/1717 or XXXX-22", NoMatchReason::OutOfGrammar);
    // Nor is the comma after an open interval a later year's.
    ambiguous(
        "100-, 1000-1001 or 1100",
        &["[100X,1000/1001,1100]", "[0100/..,1000/1001,1100]"],
    );
    ok("1052/, 1835–2043 or 2045", "[1052/,1835/2043,2045]", 2);
    // Nor is that of a month which has its year before it.
    ambiguous(
        "1700, June, 1911–12 or 1915",
        &["[1700-06,1911-12,1915]", "[1700-06,1911/1912,1915]"],
    );
    refused("1863, 31 June 1940", NoMatchReason::ImpossibleDate);
    refused("31 June 1940, before 1850", NoMatchReason::ImpossibleDate);
    // Each way to part it counts, and so does each reading of an item (N19).
    let ways = |groups: usize| -> String {
        let listed: Vec<String> = (0..groups)
            .map(|at| format!("{}, June, {}", 1100 + 2 * at, 1101 + 2 * at))
            .collect();
        listed.join("; ")
    };
    let most = normalize(&format!("{} or 1990", ways(6)));
    assert!(
        matches!(&most, Outcome::Ambiguous(offered) if offered.interpretations.len() == 64),
        "got {most:?}"
    );
    for input in [
        format!("{} or 1990", ways(7)),
        format!("{} or 1900s", ways(6)),
    ] {
        refused(&input, NoMatchReason::TooManyReadings);
    }
}

/// N8: a comma or a semicolon ends an alternative, and a phrase read after its
/// operand with it.
#[test]
fn a_phrase_after_an_item_ends_at_a_comma() {
    ok("1985 or later, 1990 or 1995", "[1985..,1990,1995]", 2);
    ok("1985 or later; 1990 or 1995", "[1985..,1990,1995]", 2);
    ok("1985 or later?, 1990 or 1995", "[1985?..,1990,1995]", 2);
    ok("1985 at the latest, 1990 or 1995", "[..1985,1990,1995]", 2);
    // The words after "or" open a phrase of their own across it.
    ok("1985 or later, than 1990", "[1985,1991..]", 2);
    ok(
        "1984, 1985 or later, than 1990 or 1995",
        "[1984,1985,1991..,1995]",
        2,
    );
    refused("1985 or later 1990", NoMatchReason::OutOfGrammar);
    // So with "and", whose phrase across the comma is no member of a list.
    ok("1985 and later, 1990 or 1995", "[1985..,1990,1995]", 2);
    refused("1985 and before, 1990", NoMatchReason::OutOfGrammar);
    // A word for the open end ends its item, and the list's word is written in
    // "after 1850 and before 1860" before the comma is.
    ok("1900 to present, 1950 or 1960", "[1900/..,1950,1960]", 2);
    refused(
        "after 1850 and before 1860, 1870",
        NoMatchReason::OutOfGrammar,
    );
    // An open set is one-of alone, and a list with no word may be either.
    refused("1985 or later, 1990", NoMatchReason::OutOfGrammar);
}

/// N8: each end of a range of units is one unit, and no less.
#[test]
fn a_range_of_units_has_two_whole_units() {
    // Its ends are read as those of any range.
    ok("some year from 500 to 400 BC", "[-0499..-0399]", 2);
    ok(
        "some month from April to June 1985",
        "[1985-04..1985-06]",
        2,
    );
    ok("circa some year from 1670 to 1673", "[1670~..1673~]", 2);
    ok(
        "some year from 1670 to 1673 or 1680",
        "[1670..1673,1680]",
        2,
    );
    ok("before some year from 1670 to 1673", "[..1669]", 2);
    refused("some year from 1673 to 1670", NoMatchReason::ImpossibleDate);
    refused(
        "every day up to 30 February 1985",
        NoMatchReason::ImpossibleDate,
    );
    for input in [
        "some year from 1670? to 1673",
        "some year from 1950S2 to 1990",
        "some month from spring 1985 to June 1985",
        "some day from April 1985 to June 1985",
        "some month from April to June",
        "some year",
        "some 1670 to 1673",
        "some year 1670 to 1673",
        // "1985 or earlier" says it of one (N8).
        "some year up to 1985",
        "every year up to April 1985",
        "every year up to 198X",
        "every year from circa 1985 onwards",
        "every year up to 1985 to 1990",
        "every year from 1985",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N4: the known end is whatever an interval's end may be.
#[test]
fn an_unknown_end_stands_beside_any_date() {
    ok("from June 500 BC, end unknown", "-0499-06/", 1);
    ok("to the 1980s, start unknown", "/198X", 1);
    ok("from circa 1985, end unknown", "1985~/", 1);
    ok("from 1985, end unknown?", "1985?/", 1);
    ok("from 1985, end unknown or 1990", "[1985/,1990]", 2);
    ambiguous("from the 1900s, end unknown", &["190X/", "19XX/"]);
    refused(
        "from 30 February 1985, end unknown",
        NoMatchReason::ImpossibleDate,
    );
    for input in [
        "from 1985, start unknown",
        "to 1985, end unknown",
        "from 1985 to 1990, end unknown",
        "from 1985/1990, end unknown",
        "before from 1985, end unknown",
        "end unknown",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

// ---------------------------------------------------------------------------
// Parts of a year, times of day and doubt about a part (#674)

/// N5, N7, N10, N21: the names of the parts of a year, a time of day, doubt
/// about one part of a date and "of" before a month.
#[test]
fn a_part_of_a_year_a_time_and_a_doubt_have_words() {
    for (input, expected) in [
        ("northern spring 1940", "1940-25"),
        ("northern summer 1940", "1940-26"),
        ("northern autumn 1940", "1940-27"),
        ("northern fall 1940", "1940-27"),
        ("northern winter 1940", "1940-28"),
        ("southern spring 1940", "1940-29"),
        ("southern summer 1940", "1940-30"),
        ("southern autumn 1940", "1940-31"),
        ("southern fall 1940", "1940-31"),
        ("southern winter 1940", "1940-32"),
        ("the first quarter of 1940", "1940-33"),
        ("the second quarter of 1940", "1940-34"),
        ("the third quarter of 1940", "1940-35"),
        ("the fourth quarter of 1940", "1940-36"),
        ("Q1 1940", "1940-33"),
        ("Q2 1940", "1940-34"),
        ("Q3 1940", "1940-35"),
        ("Q4 1940", "1940-36"),
        ("the first quadrimester of 1940", "1940-37"),
        ("the second quadrimester of 1940", "1940-38"),
        ("the third quadrimester of 1940", "1940-39"),
        ("the first half of 1940", "1940-40"),
        ("the second half of 1940", "1940-41"),
        // Each wording a half and a quarter have of a century (N1).
        ("1st half of 1940", "1940-40"),
        ("2nd half of 1940", "1940-41"),
        ("second half 1940", "1940-41"),
        ("latter half of 1940", "1940-41"),
        ("1st quarter of 1940", "1940-33"),
        ("2nd quarter of 1940", "1940-34"),
        ("3rd quarter of 1940", "1940-35"),
        ("4th quarter of 1940", "1940-36"),
        ("last quarter of 1940", "1940-36"),
    ] {
        ok(input, expected, 2);
    }
    ok("12 April 1985 at 23:20:30", "1985-04-12T23:20:30", 0);
    ok("12 April 1985 23:20:30", "1985-04-12T23:20:30", 0);
    ok("12 April 1985 at 23:20:30 UTC", "1985-04-12T23:20:30Z", 0);
    ok(
        "12 April 1985 at 23:20:30 UTC+04:30",
        "1985-04-12T23:20:30+04:30",
        0,
    );
    ok(
        "12 April 1985 at 23:20:30 UTC-05:00",
        "1985-04-12T23:20:30-05:00",
        0,
    );
    ok(
        "12 April 1985 at 23:20:30 UTC+04",
        "1985-04-12T23:20:30+04",
        0,
    );
    ok("11 June 2004, the day approximate", "2004-06-~11", 2);
    ok(
        "11 June 2004, the year and month uncertain",
        "2004-06?-11",
        2,
    );
    ok(
        "11 June 2004, the year uncertain, the day approximate",
        "2004?-06-~11",
        2,
    );
    // Core writes the year's mark after it: the same value as before it.
    assert_eq!(Edtf::parse("?2004-06-~11"), Edtf::parse("2004?-06-~11"));
    ok(
        "11 June 2004, the month uncertain and approximate",
        "2004-%06-11",
        2,
    );
    for input in [
        "12th of April 1985",
        "the 12th of April 1985",
        "12 of April 1985",
    ] {
        ok(input, "1985-04-12", 0);
    }
    for input in [
        "the fifth quarter of 1940",
        "Q5 1940",
        "12 April 1985 at 23:20",
        "April 1985 at 23:20:30",
        "June 2004, the day approximate",
        "11 June 2004, the day approximate, the day uncertain",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N7, N8, N16, N17: every rule of a season is a rule of the other parts of a
/// year.
#[test]
fn a_part_of_a_year_reads_as_a_season_does() {
    ok("1940 Q1", "1940-33", 2);
    ok("first half 1940", "1940-40", 2);
    ok("circa Q1 1940", "1940-33~", 2);
    ok("the first half of 500 BC", "-0499-40", 2);
    ok("the first quarter", "XXXX-33", 2);
    ok("spring of 1940", "1940-21", 1);
    ok(
        "the first quarter to the third quarter of 1940",
        "1940-33/1940-35",
        2,
    );
    ok("first half or second half of 1940", "[1940-40,1940-41]", 2);
    ok("no later than Q1 1940", "[..1940-33]", 2);
    ok("since the second half of 1940", "1940-41/..", 2);
    ok("Q1 1940-41", "1940-33/1941", 2);
    ok("first or second half of 1940", "[1940-40,1940-41]", 2);
    // N1: a range that ends a list says what its start writes once. N16: a
    // range that begins and ends in one year gives that year to the list.
    ok(
        "first half or second half of 1940 to 1945",
        "[1940-40,1940-41/1945]",
        2,
    );
    ok(
        "first half or second half to 1163",
        "[1163-40,1163-41/1163]",
        2,
    );
    ok("June or July to 1163", "[1163-06,1163-07/1163]", 2);
    ok("first to second half of 1940", "1940-40/1940-41", 2);
    ok("first half of 1914-18", "1914-40/1918", 2);
    ok("first half of 1914-21", "1914-40/1921", 2);
    ok("first half of -0500", "-0500-40", 2);
    ambiguous("first half -0500", &["-0500-40", "0500-40/0500"]);
    ambiguous("Q1 -0500", &["-0500-33", "0500-33/0500"]);
    // The hemisphere says whose season lies across the turn of the year.
    ambiguous(
        "northern winter 1941-42",
        &["1941-28/1942-28", "1941-28/1942"],
    );
    ambiguous(
        "southern summer 1941-42",
        &["1941-30/1942-30", "1941-30/1942"],
    );
    ok("southern winter 1941-42", "1941-32/1942", 2);
    ok("northern summer 1941-42", "1941-26/1942", 2);
    for input in [
        "before Q1 1940",
        "after the first half of 1940",
        "before the first quarter",
        "early Q1 1940",
        "12 Q1 1940",
        "Q1 of April 1940",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N1, N7: a half is a century's where a century follows it, in a list too.
#[test]
fn a_half_is_of_the_year_or_the_century_it_stands_beside() {
    ok("the first half of the 19th century", "[1800..1849]", 2);
    ok("the first quarter of the 19th century", "[1800..1824]", 2);
    ok("first half of the 1930s", "193X", 1);
    // What a range or a list writes once is every item's (N2, N16).
    ok(
        "first half or second half of the 19th century",
        "[1800..1849,1850..1899]",
        2,
    );
    ok(
        "first half to second half of the 19th century",
        "18XX/18XX",
        1,
    );
    ok("first half or second half of 1940", "[1940-40,1940-41]", 2);
    refused("first half or 19th century", NoMatchReason::OutOfGrammar);
    // Any other month or season keeps its place beside one (N14).
    ok("spring or early 19th century", "[XXXX-21,1800..1829]", 2);
    ok(
        "first quarter or early 19th century",
        "[1800..1824,1800..1829]",
        2,
    );
    ok(
        "first half of 1940 or second half of the 19th century",
        "[1940-40,1850..1899]",
        2,
    );
    ok("XXXX-40 or early 19th century", "[XXXX-40,1800..1829]", 2);
}

/// N2, N5, N6, N7, N10: a spelling in everyday use is read as the date it
/// writes.
#[test]
fn an_everyday_spelling_is_read() {
    // "Of" before the year of a season or a month.
    ok("summer of 1940", "1940-22", 1);
    ok("the summer of 1940", "1940-22", 1);
    ok("June of 1940", "1940-06", 0);
    ok("12 June of 1940", "1940-06-12", 0);
    // And before the century of a decade.
    ok("the 80s of the 19th century", "188X", 1);
    ok("80s of the nineteenth century", "188X", 1);
    ok("80s of 19th century", "188X", 1);
    ok("the 00s of the 20th century", "190X", 1);
    // The day after a year and a month's name.
    ok("1940 January 12", "1940-01-12", 0);
    // A symbol in round brackets.
    for (symbol, want) in [("?", 1), ("~", 1), ("%", 1)] {
        let date = format!("1850{symbol}");
        ok(&format!("1850 ({symbol})"), &date, want);
        ok(&format!("1850({symbol})"), &date, want);
    }
    // "Cent" for century.
    ok("19th cent.", "18XX", 1);
    ok("19th cent", "18XX", 1);
    for input in [
        "the 80s of the 2nd century BC",
        "the 80s in the 19th century",
        "80s the 19th century",
        "summer of",
        "1940 12 January",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N5, N16, N20: a date that its year opens stands where any date does, and a
/// number after its day is another day, never a shortened year.
#[test]
fn a_date_with_its_year_first_is_read_inside_any_construct() {
    ok("1940 January 12th", "1940-01-12", 0);
    ok("before 1940 January 12", "[..1940-01-11]", 2);
    ok("circa 1940 January 12", "1940-01-12~", 1);
    ok("1940 January 12 at 23:20:30", "1940-01-12T23:20:30", 0);
    ok("-0500 January 12", "-0500-01-12", 1);
    ok("1910 January 12-13", "1910-01-12/1910-01-13", 0);
    ok("1910 January 12 or 13", "[1910-01-12,1910-01-13]", 2);
    ok("1910 January 12 - 15 February", "1910-01-12/1910-02-15", 0);
    // The era is that of the year, wherever it is written.
    ok("500 BC January 12", "-0499-01-12", 1);
    ok("500 January 12 BC", "-0499-01-12", 1);
    ok("%500 January 12 BC", "-0499-01-12%", 1);
    ok("c500 January 12 BC", "-0499-01-12~", 1);
    ok("510-500 January 12 BC", "-0509/-0499-01-12", 1);
    ok("500 April 30 - 490 BC", "-0499-04-30/-0489", 1);
    refused("1940 February 30", NoMatchReason::ImpossibleDate);
    refused("500 April 31 or 5 BC", NoMatchReason::ImpossibleDate);
    for input in [
        "1910 January 12-45",
        "1910 or January 12 BC 1911",
        "AD 500 January 12 BC",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N10: brackets around one symbol alone are the symbol, and text with them is
/// no EDTF, so the mark is the whole expression's.
#[test]
fn a_symbol_in_round_brackets_scopes_what_a_bare_one_does() {
    ok("1863 or 1864 (?)", "[1863?,1864?]", 2);
    ok("1850(?) - 1860", "1850?/1860", 1);
    ok("19th c.(?)", "18XX?", 1);
    ok("44 BC(~)", "-0043~", 1);
    ok("1914/1918~", "1914/1918~", 1);
    ok("1914/1918(~)", "1914~/1918~", 1);
    ambiguous("1914-21(?)", &["1914-21?", "1914?/1921?"]);
    assert_eq!(notes("1850(?)", Options::default()), [vec![]]);
    for input in [
        "(?)",
        "(?) 1850",
        "(?)1850",
        "until (?) 1850",
        "1850 (?~)",
        "1850 (circa)",
        "1850 (?",
        "1850 ?)",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N5: "of" stands between a part of a date and what that is a part of, and
/// nowhere else in it.
#[test]
fn of_stands_between_a_part_of_a_date_and_its_whole() {
    ok("12th of April", "XXXX-04-12", 2);
    ok(
        "12th of April to 15th of May 1985",
        "1985-04-12/1985-05-15",
        0,
    );
    ok("before the 12th of April 1985", "[..1985-04-11]", 2);
    ok("15th of March 44 BC", "-0043-03-15", 1);
    ok("12th of April of 1985", "1985-04-12", 0);
    ok("12-13 April of 1985", "1985-04-12/1985-04-13", 0);
    ok("June or July of 500 BC", "[-0499-06,-0499-07]", 2);
    ok("early June of 1940", "1940-06", 0);
    ok("the 80s or 90s of the 19th century", "[188X,189X]", 2);
    refused("30th of February 1985", NoMatchReason::ImpossibleDate);
    for input in [
        "April of 12 1985",
        "April of 12",
        "April 12 of 1985",
        "April of of 1985",
        "12 of 1985",
        "1985 of April",
        "12 of of April 1985",
        "12 on April 1985",
        "12 of April 1985 1986",
        "of",
        "12 of",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N21: the day is any writing of a complete day, and the time is core's.
#[test]
fn a_time_of_day_follows_a_complete_day() {
    ok("1985-04-12 at 23:20:30", "1985-04-12T23:20:30", 0);
    ok(
        "on the 12th of April 1985, 23:20:30",
        "1985-04-12T23:20:30",
        0,
    );
    ok("15 March 44 BC at 10:00:00", "-0043-03-15T10:00:00", 1);
    ok("12 April 1985 at 23:59:60 utc", "1985-04-12T23:59:60Z", 0);
    ok(
        "12 April 1985 at 23:20:30 UTC\u{2212}05",
        "1985-04-12T23:20:30-05",
        0,
    );
    ok(
        "1914 or 12 April 1985 at 23:20:30",
        "[1914,1985-04-12T23:20:30]",
        2,
    );
    ambiguous(
        "12/04/1985 at 23:20:30",
        &["1985-04-12T23:20:30", "1985-12-04T23:20:30"],
    );
    // It is no longer the EDTF that was typed.
    assert_eq!(
        notes("1985-04-12 at 23:20:30", Options::default()),
        [vec![]]
    );
    // N4: the sign of a year with a time after it is no separator.
    ok("12 January -0500 at 10:00:00", "-0500-01-12T10:00:00", 1);
    for input in [
        "12 April 1985 at 24:00:00",
        "12 April 1985 at 23:60:00",
        "12 April 1985 at 23:20:61",
        "12 April 1985 at 23:20:30 UTC+24:00",
        "12 April 1985 at 23:20:30 UTC+04:60",
        "12 April 1985 at 23:20:30 UTC-00:00",
        "31 April 1985 at 23:20:30",
        "31 April 1985 at 25:20:30",
    ] {
        refused(input, NoMatchReason::ImpossibleDate);
    }
    for input in [
        "1985 at 23:20:30",
        "12 April at 23:20:30",
        "the 1980s at 23:20:30",
        "1914-1918 at 23:20:30",
        "circa 12 April 1985 at 23:20:30",
        "1985-04-12~ at 23:20:30",
        "12 April 1985 at",
        "at 23:20:30",
        "23:20:30",
        "12 April 1985 at 23:20:30 at 23:20:30",
        "12 April 1985 at 9:20:30",
        "12 April 1985 at 23:20:30:10",
        "12 April 1985 at 23:20:30 CET",
        "12 April 1985 at 23:20:30 +04:30",
        "12 April 1985 at 23:20:30 UTC+4",
        "12 April 1985 at 23:20:30 UTC+04:3",
        "12 April 1985 at 23:20:30 UTC04",
        "12 April 1985 at 23:20:30 UTC -05:00",
        "12 April 1985 at 23:20:30 UTC\u{2013}05:00",
        "12 January-0500 at 10:00:00",
        "12 April 1985 UTC",
        "before 12 April 1985 at 23:20:30",
        "12 April 1985 at 23:20:30 to 13 April 1985",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N10: a clause is about the parts of the one date before it.
#[test]
fn a_clause_is_about_the_parts_of_the_date_before_it() {
    ok("1985, the year uncertain", "1985?", 1);
    ok("June 2004, the month approximate", "2004-~06", 2);
    ok("June, the month uncertain", "XXXX-?06", 2);
    ok("June, the year uncertain", "XXXX?-06", 2);
    ok("spring 2004, the year uncertain", "2004?-21", 2);
    ok("2004-06-11, the day approximate", "2004-06-~11", 2);
    ok("500 BC, the year uncertain", "-0499?", 1);
    ok(
        "11 June 2004, the day and month and year uncertain",
        "2004-06-11?",
        1,
    );
    // What is said of the whole is merged with it.
    ok("circa 11 June 2004, the day uncertain", "2004-06-?11~", 2);
    ok("2004-06-11~, the day uncertain", "2004-06-?11~", 2);
    ambiguous(
        "12/04/1985, the day uncertain",
        &["1985-04-?12", "1985-12-?04"],
    );
    // In a range it is that end's, with what the other end gives it.
    ok(
        "1914 to 11 June 2004, the day approximate",
        "1914/2004-06-~11",
        2,
    );
    ok(
        "11 June, the day approximate, to 12 July 2004",
        "2004-06-~11/2004-07-12",
        2,
    );
    ok("500, the year uncertain - 400 BC", "-0499?/-0399", 1);
    ok("500 - 400 BC, the year uncertain", "-0499/-0399?", 1);
    ok("1914-18, the year uncertain", "1914/1918?", 1);
    ambiguous("1914-21, the year uncertain", &["1914?-21", "1914/1921?"]);
    ok(
        "11 June 2004, the year and month uncertain or 1 July 2005",
        "[2004-06?-11,2005-07-01]",
        2,
    );
    ok(
        "since 11 June 2004, the day approximate",
        "2004-06-~11/..",
        2,
    );
    ok("12 January -0500, the day uncertain", "-0500-01-?12", 2);
    assert_eq!(
        notes("2004-06-11, the day approximate", Options::default()),
        [vec![]]
    );
    // Without a date and a comma before it, it is no clause.
    ok("the year uncertain 1985", "1985?", 1);
    ok("before, the year uncertain 1985", "[..1984?]", 2);
    refused(
        "31 June 2004, the day approximate",
        NoMatchReason::ImpossibleDate,
    );
    for input in [
        "11 June 2004 the day approximate",
        "11 June 2004, day approximate",
        "11 June 2004, the approximate",
        "11 June 2004, the day",
        "11 June 2004, the day and approximate",
        "11 June 2004, the day month approximate",
        "11 June 2004, the day and day uncertain",
        "1985, the month uncertain",
        "1985, the day uncertain",
        "spring 2004, the month uncertain",
        "1914-21, the month uncertain",
        "12 April 1985 at 23:20:30, the day uncertain",
        "early 19th century, the year uncertain",
        "the day approximate",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

/// N2: a library writes a year whose last digits are not known with a hyphen
/// for each of them.
#[test]
fn a_hyphen_for_an_unknown_digit_is_read() {
    ok("18--", "18XX", 1);
    // Three digits are a year, so a hyphen after them leaves it open too.
    ambiguous("185-", &["185X", "0185/.."]);
    ambiguous("185-?", &["185X?", "0185?/.."]);
    ambiguous("c.185-", &["185X~", "0185~/.."]);
    ambiguous("185- or 1860", &["[185X,1860]", "[0185/..,1860]"]);
    ok("185- to 1900", "185X/1900", 1);
    ok("185--", "185X/..", 1);
    ok("185\u{2013}", "0185/..", 1);
    ok("1---", "1XXX", 2);
    for hyphen in ['\u{2010}', '\u{2011}', '\u{2212}', '\u{fe63}', '\u{ff0d}'] {
        ok(&format!("18{hyphen}{hyphen}"), "18XX", 1);
    }
    // It is a year wherever a year is read.
    ok("18--?", "18XX?", 1);
    ok("circa 18--", "18XX~", 1);
    ok("18--(?)", "18XX?", 1);
    ok("18-- (?)", "18XX?", 1);
    for input in ["185-(?)", "185- (?)"] {
        ambiguous(input, &["185X?", "0185?/.."]);
    }
    // Year 0 is a year as any other is.
    ok("00--", "00XX", 1);
    ambiguous("000-", &["000X", "0000/.."]);
    ok("1018-10--(?)", "1018?/10XX?", 1);
    ok("an unknown month in ~18--", "18XX~-XX", 2);
    ambiguous("an unknown month in 185-", &["185X-XX", "0185-XX/.."]);
    ok("18--, the year uncertain", "18XX?", 1);
    ok("18--?, the year approximate", "18XX%", 1);
    ok("18-- to 1900", "18XX/1900", 1);
    ok("18---1900", "18XX/1900", 1);
    ok("185--1860", "185X/1860", 1);
    ok("185-?-1860", "185X?/1860", 1);
    ok("185- - 1860", "185X/1860", 1);
    ok("1850-185-", "1850/185X", 1);
    ok("1018-10--", "1018/10XX", 1);
    ok("1018-~10--", "1018/10XX~", 1);
    ok("18-- or 19--", "[18XX,19XX]", 2);
    ok("before 185-", "[..1849]", 2);
    ambiguous("18--/19--", &["18XX/19XX", "[18XX,19XX]"]);
    // The text is no EDTF, and nothing about it is a guess.
    assert_eq!(notes("18--", Options::default()), [vec![]]);
    // A number after the hyphen leaves it a range sign.
    ok("185-190", "0185/0190", 0);
    ok("185- 190", "0185/0190", 0);
    ok("190-185 BC", "-0189/-0184", 1);
    // Four digits are a whole year.
    ok("1900-", "1900/..", 1);
    ok("1900-05", "1900-05", 0);
    for input in [
        "1-85",
        "1-8-",
        "18\u{2013}\u{2013}",
        "18-",
        "18--5",
        "18--x",
        "-18--",
        "----",
        "18-- BC",
        // A year with an `X` is refused beside a month, a day, a season or an
        // era, and the open date is not reported without it.
        "June 18--",
        "spring 18--",
        "June 185-",
        "12 June 185-",
        "spring 185-",
        "AD 185-",
        "[18--]",
    ] {
        refused(input, NoMatchReason::OutOfGrammar);
    }
}

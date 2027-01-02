// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Edge-of-grammar inputs: each test pins a refusal or acceptance path that
//! the trap list does not reach — attached modifiers, malformed numerics,
//! range endpoints that must fail closed, and what the lexer cuts and folds.
//! Same N-decision authority as `traps.rs`.

#[path = "support/english.rs"]
pub mod english;
#[path = "support/outcome.rs"]
pub mod outcome;
#[path = "support/russian.rs"]
pub mod russian;

use core::time::Duration;
use std::{sync::mpsc, thread};

use edtf_normalize::{
    Century, NoMatchReason, Note, NumericOrder, Options, Outcome, normalize, normalize_with,
};
use english::{ambiguous, no_match};
use outcome::{assert_no_match, assert_normalized};
use russian::ru;

#[track_caller]
fn ok(input: &str, expected: &str) {
    assert_normalized(input, Options::default(), expected);
}

// ---------------------------------------------------------------------------
// Years and eras

#[test]
fn era_years_beyond_four_digits_take_the_y_form() {
    // N3: a number of any width is a year when an era is beside it.
    ok("10000 BC", "-9999");
    ok("June 10000 BC", "-9999-06");
    ok("10001 BC", "Y-10000");
    ok("20000 BC", "Y-19999");
    ok("spring 20000 BC", "Y-19999-21");
    ok("15 March 20000 BC", "Y-19999-03-15");
    ok("15/03/20000 BC", "Y-19999-03-15");
    ok("20000 June BC", "Y-19999-06");
    ok("10000 AD", "Y10000");
    ok("AD 12000", "Y12000");
    ok("100000 BC", "Y-99999");
    ok("June 600000 BC", "Y-599999-06");
    ok("15/03/100000 BC", "Y-99999-03-15");
    ok("100000 AD", "Y100000");
    // Its leading zeros add nothing, after year one or before it.
    ok("00500 AD", "0500");
    ok("00500 BC", "-0499");
    // Without an era nothing says that it is a year.
    no_match("20000");
    no_match("June 20000");
    no_match("100000");
    no_match("June 100000");
    no_match("100000/04");
    no_match("15/03/100000");
    no_match("100000s");
    no_match("100000th century");
    no_match("1914 - 100018");
}

/// D30: the last year of an era is the last one core holds.
#[test]
fn an_era_year_past_the_one_core_holds_is_refused() {
    ok("1000000000000000000 BC", "Y-999999999999999999");
    ok("999999999999999999 AD", "Y999999999999999999");
    no_match("1000000000000000001 BC");
    no_match("1000000000000000000 AD");
    // Nor is one that no integer here holds.
    no_match("100000000000000000000 BC");
    no_match("100000000000000000000 AD");
}

/// The era of a date that hyphens join is its last number's, and a part
/// with a solidus is no number (N3, N5).
#[test]
fn an_era_on_joined_numbers_is_on_the_last() {
    ok("9-1989 BC", "-1988-09");
    ok("1989-9 BC", "-1988-09");
    ok("1985-04-1 BC", "-1984-04-01");
    ok("1985-04 BC", "-1984-04");
    no_match("1989 BC-9");
    no_match("9-12/1989 BC");
}

#[test]
fn era_qualified_non_years_fail_closed() {
    no_match("19th BC"); // era after something that is not a plain year
}

/// Dropping noise words takes no stack for each: the caller supplies the
/// text, and its length must never abort the process.
#[test]
fn any_number_of_noise_words_is_dropped() {
    let many = 30_000;
    let after_a_modifier = format!("early {}19th century", "of ".repeat(many));
    ok(&after_a_modifier, "[1800..1829]");
    let before_an_era = format!("44 {}до н. э.", "г. ".repeat(many));
    assert_normalized(&before_an_era, ru(), "-0043");
}

/// Taking marks off takes no longer for each than for the first: whether an
/// interval holds the mark is asked once for all of them.
#[test]
fn any_number_of_marks_is_taken_off_in_bounded_time() {
    let many = 30_000;
    for marks in ["~".repeat(many), " ~".repeat(many)] {
        let answer = answer_in_time(format!("the 1914/1918{marks}"));
        assert!(
            matches!(&answer, Ok(Outcome::Normalized(n)) if n.edtf == "1914~/1918~"),
            "got {answer:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Roman numerals (Cyrillic lookalikes included, N15)

#[test]
fn cyrillic_lookalike_roman_numerals() {
    // A real Russian keyboard produces Cyrillic Х/І in "ХІХ век" (N15).
    assert_normalized("Х\u{456}Х век", ru(), "18XX");
    // л is L and с is C.
    assert_normalized("хл век", ru(), "39XX");
    assert_normalized("хс век", ru(), "89XX");
    // д and м stand for nothing: no numeral up to 99 holds a D or an M.
    no_match_because("см век", ru(), NoMatchReason::OutOfGrammar);
    no_match_because("дм век", ru(), NoMatchReason::OutOfGrammar);
}

#[test]
fn a_roman_numeral_is_read_by_its_form() {
    // The standard form, and the additive fours (N15).
    assert_normalized("XIX век", ru(), "18XX");
    assert_normalized("IIII век", ru(), "03XX");
    assert_normalized("XXXX век", ru(), "39XX");
    // The same letters in no numeral's form are not added up.
    for malformed in [
        "IVX век",
        "VX век",
        "IIX век",
        "VV век",
        "IC век",
        "XXXXX век",
        "ccccxd век",
        "ссссхд век",
    ] {
        no_match_because(malformed, ru(), NoMatchReason::OutOfGrammar);
    }
    // Nor alone, nor with the century's letter written onto them.
    assert_normalized("IXв", ru(), "08XX");
    no_match_because("IVX", ru(), NoMatchReason::OutOfGrammar);
    no_match_because("IVXв", ru(), NoMatchReason::OutOfGrammar);
}

#[test]
fn the_99th_century_is_the_last_one_read() {
    ok("99th century", "98XX");
    no_match("100th century");
}

// ---------------------------------------------------------------------------
// Decades and modifiers

#[test]
fn right_single_quote_marks_a_bare_decade() {
    // U+2019 is what word processors type for the apostrophe in "’80s".
    ambiguous("\u{2019}80s", &["188X", "198X"]);
}

#[test]
fn attached_approximate_prefix_requires_digits() {
    // "c" reads as circa only before a digit; "cat" is not "c. at".
    no_match("cat");
}

#[test]
fn decade_suffix_needs_digits_and_a_whole_decade() {
    no_match("abcs"); // suffix without digits
    no_match("185s"); // no whole decade
    no_match("18000s"); // no decade of a year of four digits or fewer
    ok("180s", "018X"); // a decade before the year 1000 (N6)
}

#[test]
fn attached_modifiers() {
    // "mid-1930s": attached single-word modifier, dropped over a decade (N1).
    ok("mid-1930s", "193X");
    // A dangling hyphen after the modifier is not an attached form.
    no_match("mid- 1930s");
}

#[test]
fn modifier_over_an_ambiguous_decade_keeps_both_readings() {
    // "early 1900s": the modifier is dropped (N1) but the decade/century
    // ambiguity (N6) survives.
    ambiguous("early 1900s", &["190X", "19XX"]);
}

/// N1: a part word before a year or a month is dropped wherever a date
/// stands, in an era, with a sign and as EDTF.
#[test]
fn a_part_word_is_dropped_before_any_year_or_month() {
    for (input, expected) in [
        ("early June", "XXXX-06"),
        ("early 6/1940", "1940-06"),
        ("early 500 BC", "-0499"),
        ("late June 500 BC", "-0499-06"),
        ("late 1850 - early 1860", "1850/1860"),
        ("early 500-400 BC", "-0499/-0399"),
        ("early June or July 1940", "[1940-06,1940-07]"),
        ("by the end of 1850", "[..1850]"),
        ("circa early 1850", "1850~"),
        ("early 1985-04", "1985-04"),
        ("early 198x", "198X"),
        ("early -0500", "-0500"),
        ("early -0500 June", "-0500-06"),
    ] {
        ok(input, expected);
        let notes = notes_of(input).expect("one reading");
        assert!(notes.contains(&Note::ModifierDropped), "{input:?}");
        assert!(!notes.contains(&Note::AlreadyValidEdtf), "{input:?}");
    }
    // The letter case is noted as it is without the word (N18).
    assert_eq!(
        notes_of("early 198x"),
        Ok(vec![Note::EdtfLettersNormalized, Note::ModifierDropped])
    );
    // The hyphen after a month is still a sign or a separator (N4).
    ambiguous("early June -0500", &["-0500-06", "0500-06/0500"]);
}

/// N1, N7: a day, a season and a period have no part, and a part has none.
#[test]
fn a_part_word_before_anything_else_is_refused() {
    for input in [
        "early 12 June 1940",
        "early 12/04/1985",
        "early 1985-04-12",
        "early spring",
        "early spring 1940",
        "early late 1850",
        "early 1930s BC",
        "early -0500 BC",
        // A half of a year is no third of one, and is never dropped.
        "first half of 19XX",
    ] {
        no_match(input);
    }
}

/// N1: a part word alone takes the whole period of the part beside it, and
/// nothing where that is no part of one.
#[test]
fn a_part_word_alone_takes_the_period_beside_it() {
    for (input, expected) in [
        ("early or mid June", "XXXX-06"),
        ("early or mid 1850 June", "1850-06"),
        ("early or mid-1850s", "185X"),
        ("early or mid 500 BC", "-0499"),
        ("early or late 1850 or later", "[1850,1850..]"),
        // The start of a range says it, however the range is written.
        ("18th or 19th century to 20th century", "[17XX,18XX/19XX]"),
        ("500 or 490 BC to 480 BC", "[-0499,-0489/-0479]"),
        (
            "early or late 18th to mid 19th century",
            "[1700..1729,17XX/18XX]",
        ),
        (
            "early or first to second half of the 19th century",
            "[1800..1829,18XX/18XX]",
        ),
        (
            "early or mid 5th to 4th century BC",
            "[-0499..-0470,-04XX/-03XX]",
        ),
        ("early or from mid 1850 to 1860", "[1850,1850/1860]"),
        ("early or mid 1850-60", "[1850,1850/1860]"),
        ("early or mid-1850 - 1860", "[1850,1850/1860]"),
        ("early or mid 1850 to 1860 or later", "[1850,1850..]"),
        (
            "early or before mid 19th to 20th century",
            "[1800..1829,..1799]",
        ),
    ] {
        ok(input, expected);
    }
    for input in [
        "early or 1850",
        "early or 1850 to late 1860",
        "early or late",
        "early or late 12 June 1940",
    ] {
        no_match(input);
    }
}

/// N7, N13: a season has no part, so after a part word the two digits are an
/// end year alone.
#[test]
fn a_part_word_leaves_no_sub_year_code_after_its_year() {
    for input in ["early 1914-21", "early 1914 - 21"] {
        ok(input, "1914/1921");
        assert_eq!(
            notes_of(input),
            Ok(vec![Note::ModifierDropped, Note::ElidedEndYear])
        );
    }
}

// ---------------------------------------------------------------------------
// Numeric tokens

#[test]
fn mixed_numeric_separators_fail_closed() {
    no_match("12/04-1985");
}

#[test]
fn impossible_on_both_numeric_readings_fails_closed() {
    // 13.13.1985: neither day-first nor month-first can place a 13th month.
    no_match("13.13.1985");
}

#[test]
fn equal_numeric_fields_are_order_irrelevant() {
    // Both orderings render the same date, so the order is irrelevant, not
    // two identical readings (N5).
    ok("04/04/1985", "1985-04-04");
    assert_eq!(
        notes_of("04/04/1985"),
        Ok(vec![Note::NumericOrderIrrelevant])
    );
}

#[test]
fn year_then_single_digit_month() {
    ok("1985/4", "1985-04");
}

#[test]
fn a_hyphen_joins_a_month_number_and_a_year_as_a_solidus_does() {
    // Either order reads, padded or not (N5).
    for input in ["9-1989", "09-1989", "1989-9", "9/1989"] {
        ok(input, "1989-09");
    }
    ok("11-1919", "1919-11");
    // One digit may be a shortened end year too (N4, N13), where it is later
    // than the start's last.
    ambiguous("1914-9", &["1914-09", "1914/1919"]);
    // 13 is no month, and a two-digit year has no known century.
    for input in ["13-1989", "9-89"] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
}

#[test]
fn hyphenated_year_pair_rejects_non_ranges() {
    no_match("1914-13"); // not a month, not a later elided year
    no_match("1914-100"); // three digits: neither a month nor an elided year
}

#[test]
fn a_hyphen_inside_an_iso_date_never_splits_a_range() {
    // ISO 8601-1 §3.2.6: in extended format the hyphen separates a date's
    // own components, so a date core reads is one unit (N4).
    ok("1000-01-01-1000", "1000-01-01/1000");
    ok("-1000-01-01-1000", "-1000-01-01/1000");
    ok("1985-04-1990", "1985-04/1990");
    ok("1985-04-12\u{2013}1986", "1985-04-12/1986");
    // A piece the splitter cuts keeps its case, so spacing changes no
    // note; a lower-case piece is still folded and says so.
    assert_eq!(normalize("XXXX-01-1985"), normalize("XXXX-01 - 1985"));
    assert_eq!(normalize("XXXX-1985"), normalize("XXXX - 1985"));
    assert!(
        notes_of("xxxx-01-1985")
            .expect("one reading")
            .contains(&Note::EdtfLettersNormalized)
    );
    ok("circa 1985-04-1990", "1985-04~/1990~"); // a unit starts after a space
    ok("1985 -1990", "1985/1990"); // a bare year is not a unit
    // `1985-4` is not ISO (core reads no one-digit month), so both hyphens
    // are candidates and both splits read: every reading, left to right.
    ambiguous("1985-4-1990", &["1985/1990-04", "1985-04/1990"]);
    // Unchanged by the unit rule.
    ok("1914-18", "1914/1918");
    ok("1985-21-1990", "1985-21/1990");
    ambiguous("12-04-1985", &["1985-04-12", "1985-12-04"]);
    ok("1985-04-12-1985-05", "1985-04-12/1985-05");
    ok("1985-1990", "1985/1990");
}

/// U+2010 and U+2212 are ISO's own hyphen and minus (ISO 8601-1 §3.2.1);
/// U+2011, U+FE63 and U+FF0D are Unicode's compatibility forms of the
/// hyphen (N4).
#[test]
fn every_hyphen_of_the_repertoire_reads_as_the_ascii_one() {
    ok("1985\u{2010}04", "1985-04");
    ok("1985\u{2010}04\u{2010}12", "1985-04-12");
    ok("\u{2212}1000", "-1000");
    ok("1914\u{2011}1918", "1914/1918");
    ok("1914\u{fe63}1918", "1914/1918");
    ok("1914\u{ff0d}1918", "1914/1918");
    // One character read, so one answer, notes included.
    for hyphen in ["\u{2010}", "\u{2011}", "\u{2212}", "\u{fe63}", "\u{ff0d}"] {
        for ascii in ["1985-04-12", "-1000", "1914-18", "1914-21", "9-1989"] {
            assert_eq!(
                normalize(&ascii.replace('-', hyphen)),
                normalize(ascii),
                "{ascii:?} written with {hyphen:?}"
            );
        }
    }
}

#[test]
fn full_width_digits_read_as_ascii_and_other_scripts_are_refused() {
    // U+FF11 U+FF19 U+FF11 U+FF14: Unicode maps each to its ASCII digit (N4).
    ok("\u{ff11}\u{ff19}\u{ff11}\u{ff14}", "1914");
    ok("\u{ff10}\u{ff12}\u{ff13}\u{ff15}", "0235");
    ok("\u{ff16}\u{ff17}\u{ff18}\u{ff19}", "6789");
    // Arabic-Indic digits: no supported language writes dates with them.
    no_match("\u{661}\u{669}\u{661}\u{664}");
}

/// A typographic dash is no ISO character, so it is a range sign and is
/// never inside a date (N4).
#[test]
fn a_typographic_dash_is_a_range_sign_and_never_inside_a_date() {
    for dash in DASHES {
        ok(&format!("1914{dash}1918"), "1914/1918");
        ok(&format!("1914{dash}18"), "1914/1918");
        ok(&format!("1000{dash}12 january 1914"), "1000/1914-01-12");
        ok(&format!("1985-04{dash}1990"), "1985-04/1990");
        ok(&format!("1985-04-12{dash}1986"), "1985-04-12/1986");
        // The month is reported beside a range reading, and never alone (N13).
        ambiguous(&format!("1911{dash}12"), &["1911-12", "1911/1912"]);
        no_match_because(
            &format!("1985{dash}04"),
            Options::default(),
            NoMatchReason::OutOfGrammar,
        );
    }
}

/// The four typographic dashes, U+2012 to U+2015 (N4).
const DASHES: [&str; 4] = ["\u{2012}", "\u{2013}", "\u{2014}", "\u{2015}"];

/// Assert that each dash in place of `{}` gives what ` - ` gives there, and
/// return that outcome.
#[track_caller]
fn dash_outcome(template: &str, opts: Options) -> Outcome {
    let spaced = normalize_with(&template.replace("{}", " - "), opts);
    for dash in DASHES {
        assert_eq!(
            normalize_with(&template.replace("{}", dash), opts),
            spaced,
            "{template:?} written with {dash:?}"
        );
    }
    spaced
}

/// A dash is refused wherever a spaced hyphen is: it is no date separator,
/// minus, joiner or suffix hyphen (N4).
#[track_caller]
fn refuses_a_dash(template: &str, opts: Options) {
    assert_eq!(
        dash_outcome(template, opts),
        Outcome::NoMatch {
            reason: NoMatchReason::OutOfGrammar
        },
        "input: {template:?}"
    );
}

#[test]
fn a_typographic_dash_is_no_date_separator() {
    for template in [
        "1985{}04{}12",
        "1985{}04{}1990",
        "before 1985{}12",
        "1914 or 1985{}12",
    ] {
        refuses_a_dash(template, Options::default());
    }
}

#[test]
fn a_typographic_dash_is_no_minus() {
    for template in ["{}1000", "{}1000{}1990"] {
        refuses_a_dash(template, Options::default());
    }
}

#[test]
fn a_typographic_dash_joins_no_word_or_number() {
    for template in ["9{}1989", "1989{}9", "12{}04{}1985", "mid{}1930s"] {
        refuses_a_dash(template, Options::default());
    }
}

#[test]
fn a_typographic_dash_opens_no_number_suffix() {
    for template in ["1980{}е", "в 1980{}х", "11{}й век", "1930{}1940{}е"] {
        refuses_a_dash(template, ru());
    }
    // Nor is "х" a suffix after a dash: it is the Roman ten, a range's end.
    assert!(
        matches!(dash_outcome("5{}х век", ru()), Outcome::Normalized(n) if n.edtf == "04XX/09XX")
    );
    // The suffix's own hyphen still binds after a dash that is a range sign.
    assert!(
        matches!(dash_outcome("1930{}1940-е", ru()), Outcome::Normalized(n) if n.edtf == "1930/194X")
    );
}

#[test]
fn a_typographic_dash_keeps_both_readings_of_a_collision() {
    // N13 reports both from the endpoint pairing, not from the sign.
    ambiguous("1914 - 21", &["1914-21", "1914/1921"]);
    assert_eq!(
        dash_outcome("1914{}21", Options::default()),
        normalize("from 1914 to 21")
    );
}

#[test]
fn season_range_collisions_cover_every_season_name() {
    // N13: 21-24 collide with the four season codes.
    ambiguous("1915-21", &["1915-21", "1915/1921"]);
    ambiguous("1915-22", &["1915-22", "1915/1922"]);
    ambiguous("1915-23", &["1915-23", "1915/1923"]);
    ambiguous("1915-24", &["1915-24", "1915/1924"]);
}

// ---------------------------------------------------------------------------
// Open-ended ranges, alternatives

#[test]
fn open_range_over_a_collision_reports_both_readings() {
    // "1914-21" is spring 1914 or the span 1914-1921 (N13). Strictly
    // before a season has no form, so "before" refuses the input (N14);
    // on or before reads both.
    no_match_because(
        "before 1914-21",
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
    ambiguous("no later than 1914-21", &["[..1914-21]", "[..1921]"]);
}

#[test]
fn open_ranges_take_a_span_by_its_near_edge() {
    // Before a span is before its start; after it is after its end (N8).
    ok("before 1914-1918", "[..1913]");
    ok("after 1914-1918", "[1919..]");
    ok("after 1914-18", "[1919..]");
    ok("until 1914-1918", "../1918");
    ok("since 1914-1918", "1914/..");
    ok("before june-july 1940", "[..1940-05]");
    ok("before 2nd century bc", "[..-0200]");
    ok("after 2nd century bc", "[-0099..]");
    ok("no later than 2nd century bc", "[..-0100]");
    ok("no earlier than 2nd century bc", "[-0199..]");
    ok("before 1st century bc", "[..-0100]");
    ok("after 1st century bc", "[0001..]");
    ok("before early 19th century", "[..1799]");
    assert!(
        !notes_of("before early 19th century")
            .expect("one reading")
            .contains(&Note::ModifierDropped)
    );
    ok("after late 19th century", "[1900..]");
    ok("before circa 1914-1918", "[..1913~]");
    ok("circa before 1917", "[..1916~]");
    // Both of N17's readings start in a season, which has no predecessor
    // (4.8.1), so strictly before refuses the input (N14).
    no_match("before winter 1941-42");
    // They end apart.
    ambiguous("until winter 1941-42", &["../1942-24", "../1942"]);
    for input in ["before after 1900", "before before 1900"] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    no_match_because(
        "after 1918-1914",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
    // Both readings of "1900s" start in 1900: one answer.
    ok("before 1900s", "[..1899]");
    ambiguous("after 1900s", &["[1910..]", "[2000..]"]);
}

#[test]
fn a_month_before_a_year_range_belongs_to_its_start() {
    // The month is never read into each year of the range (N8).
    ok("June 1980-1984", "1980-06/1984");
    ok("before June 1980-1984", "[..1980-05]");
}

#[test]
fn edtf_letters_read_in_either_case() {
    // EDTF notation is read in either letter case, as a whole input and as
    // a token inside a phrase (N18).
    ok("198x", "198X");
    assert_eq!(notes_of("198x"), Ok(vec![Note::EdtfLettersNormalized]));
    ok("y17e7", "Y17E7");
    ok("1985-04-12t10:00:00z", "1985-04-12T10:00:00Z");
    ok("198x/199x", "198X/199X");
    ok("[198x,1990]", "[198X,1990]");
    ok("198X", "198X");
    assert_eq!(notes_of("198X"), Ok(vec![Note::AlreadyValidEdtf]));
    // The case note is there exactly when the fold changed the text.
    ok("before 198x", "[..1979]");
    assert_eq!(
        notes_of("before 198x"),
        Ok(vec![Note::EdtfLettersNormalized, Note::BeforeAfter])
    );
    ok("before 198X", "[..1979]");
    assert_eq!(notes_of("before 198X"), Ok(vec![Note::BeforeAfter]));
    ok("until y17e7", "../Y17E7");
    ok("before 1985-xx", "[..1984-12]");
    ok("before -0500", "[..-0501]");
    // An unmasked date is its own unit, in its own year form; a step from
    // a Y-year is a Y-year (N8).
    ok("no later than y17e7", "[..Y17E7]");
    ok("no earlier than y17e7", "[Y17E7..]");
    ok("before y17e7", "[..Y169999999]");
    ok("after y17e7", "[Y170000001..]");
    ok("before circa y17e7", "[..Y169999999~]");
    ok("after y-17e7", "[Y-169999999..]");
    ok("198X or 1990", "[198X,1990]");
    ok("1985~ or 1990", "[1985~,1990]");
    ok("2004-06~-11 or 2005", "[2004-06~-11,2005]");
    ok("198x to 1995", "198X/1995");
    // No EDTF form says "before" a time of day.
    no_match_because(
        "before 1985-04-12t10:00:00",
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
    ambiguous("1900s", &["190X", "19XX"]);
    ok("c1860", "1860~");
    no_match_because("xix", Options::default(), NoMatchReason::OutOfGrammar);
    // A colliding sub-year token stays the range grammar's question (N13).
    no_match_because(
        "1915-21 to 1990",
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
}

#[test]
fn sub_year_codes_read_inside_a_phrase() {
    // A sub-year code with no elided reading is simply that date (N13).
    // A season has no predecessor or successor (4.8.1), so strictly before
    // or after one is refused; the other rows use the season itself (N8).
    ok("no later than 1985-21", "[..1985-21]");
    ok("since 1985-24", "1985-24/..");
    ok("1985-21 or 1990", "[1985-21,1990]");
    ok("1985-21 to 1990", "1985-21/1990");
    ok("1985-21 - 1990-22", "1985-21/1990-22");
    // A colliding token gives one set per reading as an alternative (N14).
    ambiguous("1914-21 or 1930", &["[1914-21,1930]", "[1914/1921,1930]"]);
    // It is refused as a range endpoint.
    for input in [
        "before 1985-21",
        "after 1985-24",
        "before 1914-21",
        "1915-21 to 1990",
        "1900 to 1915-21",
        "before 1985-42",
        "before 1985-13",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    // Two identical alternatives are one reading.
    ok("1863 or 1863", "1863");
}

#[test]
fn or_needs_an_expression_on_both_sides() {
    no_match("1863 or");
    no_match("or 1863");
}

#[test]
fn or_reports_each_reading_of_an_alternative() {
    // "1900s" is itself two readings: one set per combination (N14).
    ambiguous("1863 or 1900s", &["[1863,190X]", "[1863,19XX]"]);
}

#[test]
fn an_element_another_contains_is_kept() {
    // Only equal elements are written once (N14).
    ok("no later than 1914 or 1914", "[..1914,1914]");
}

// ---------------------------------------------------------------------------
// Two-sided ranges

/// N8: a range sign with nothing after it leaves one date open. After a
/// range, whose end is written, it says nothing.
#[test]
fn a_range_sign_with_no_end_after_it_leaves_one_date_open() {
    ok("1914 -", "1914/..");
    ok("1985-04-", "1985-04/..");
    ok("500 BC -", "-0499/..");
    ok("c1900-", "1900~/..");
    ok("1900-?", "1900?/..");
    ok("1900?-", "1900?/..");
    ok("19th century -", "18XX/..");
    ok("1850 or 1900-", "[1850,1900/..]");
    for input in ["1914-1918-", "1914/1918 -", "1914-21 -", "-", "1914 --"] {
        no_match(input);
    }
    // A hyphen written onto three digits stands for the fourth too (N2).
    ok("185 -", "0185/..");
    ok("185\u{2013}", "0185/..");
    ok("185 BC-", "-0184/..");
    ambiguous("185-", &["185X", "0185/.."]);
    no_match("June 185-");
    ambiguous("circa 185-", &["185X~", "0185~/.."]);
}

#[test]
fn bare_ordinal_left_endpoint_requires_a_century_right() {
    // The right side must be a century mask for "17-..." to inherit
    // century-ness; an ambiguous decade is not one.
    no_match("17-1900s");
}

#[test]
fn single_letter_roman_century_works_as_a_left_endpoint() {
    // A lone "х" is too weak to parse alone (N15) but inherits century-ness
    // from the right endpoint: X-XIX centuries.
    assert_normalized("х-х\u{456}х вв.", ru(), "09XX/18XX");
}

#[test]
fn ambiguous_left_endpoint_with_unparseable_right_fails_closed() {
    no_match("1900s-45");
}

#[test]
fn unparseable_endpoints_fail_closed() {
    no_match("abc-def");
}

#[test]
fn ambiguous_endpoint_ranges_keep_every_reading() {
    // Left ambiguous, right fixed.
    ambiguous("the 80s to 1990", &["188X/1990", "198X/1990"]);
    // Right ambiguous, left fixed.
    ambiguous("1750 to the 80s", &["1750/188X", "1750/198X"]);
}

#[test]
fn ambiguous_endpoint_with_one_reversed_reading_fails_closed() {
    // "the 80s to 1950": the 1980s reading is a reversed interval; a prose
    // error poisons the whole input rather than promoting the survivor (N14).
    assert!(matches!(
        normalize("the 80s to 1950"),
        Outcome::NoMatch { reason: _ }
    ));
}

#[test]
fn doubly_ambiguous_ranges_fail_closed() {
    // Every combination of two ambiguous endpoints is read; one of them
    // (198X to 189X) is reversed, which refuses the whole input (N14).
    no_match("the 80s to the 90s");
}

// ---------------------------------------------------------------------------
// Qualifiers and empty inputs

#[test]
fn spaced_trailing_question_mark() {
    ok("1860 ?", "1860?");
}

#[test]
fn a_lone_question_mark_is_not_a_date() {
    no_match("?");
}

#[test]
fn non_decade_years_with_a_decade_suffix_fail_closed() {
    no_match("1985s"); // only whole decades take the plural suffix
}

#[test]
fn no_era_has_a_year_zero() {
    no_match("0 AD");
    no_match("0 BC");
}

// ---------------------------------------------------------------------------
// Token-classifier extremes

#[test]
fn a_decade_suffix_without_digits_fails_closed() {
    no_match("s");
}

#[test]
fn numeric_field_widths_are_enforced() {
    no_match("32/04/1985"); // 32 can only be a day, and no month fits
    no_match("123/4/1985"); // three-digit first field
    no_match("12/345/1985"); // three-digit second field
    no_match("004.1985"); // three-digit month
    no_match("13.2008"); // 13 is not a month
    no_match("1914.1918"); // year pairs only elide across '-'
}

#[test]
fn top_level_collision_requires_digits_on_both_sides() {
    no_match("1985-2a");
}

/// "XX" is a Roman numeral in Russian, so 1985 to the 20th century would
/// read as a range: only a two-digit code can be an elided end (N13).
#[test]
fn an_unspecified_month_is_not_an_elided_range_in_russian() {
    assert_normalized("1985-XX", ru(), "1985-XX");
}

#[test]
fn sub_year_codes_that_cannot_elide_pass_through_as_edtf() {
    // 1985-21 reads only as spring 1985: 1921 < 1985 is no range (N13).
    ok("1985-21", "1985-21");
}

// ---------------------------------------------------------------------------
// Range word-splits and endpoint shapes

#[test]
fn range_words_need_both_sides() {
    // With no start before it, "to" is a period ending (N8).
    ok("to 1900", "../1900");
    no_match("1900 to");
    no_match("- 1914"); // leading hyphen leaves an empty left endpoint
}

#[test]
fn spaced_elision_only_collides_on_bare_year_left_endpoints() {
    // A month (or day) on the left kills the sub-year reading: only the
    // elided range survives (N13 scope).
    ok("may 1915 - 21", "1915-05/1921");
    ok("12 may 1915 - 21", "1915-05-12/1921");
}

#[test]
fn range_endpoints_refuse_interval_readings() {
    // "1915-21" as an endpoint offers a sub-year date AND a year range; the
    // range reading cannot nest inside another range, so the pair fails
    // closed rather than promoting the survivor (N14).
    no_match("1900 to 1915-21");
    no_match("1915-21 to 1990");
}

#[test]
fn a_season_needs_a_bare_successor_year_for_the_cross_year_reading() {
    // A month or day on the right endpoint forces the plain-range reading:
    // no one-season interpretation exists (N17 scope).
    ok("winter 1941 - may 1942", "1941-24/1942-05");
    ok("winter 1941 - 12 may 1942", "1941-24/1942-05-12");
    // A month is no season.
    ok("june 1941-42", "1941-06/1942");
}

/// Each end of N17's one season keeps what its own side says: a mark on the
/// end year is the whole end's.
#[test]
fn each_year_of_a_season_keeps_its_qualifier() {
    for (input, expected) in [
        (
            "winter 1941 - circa 1942",
            ["1941-24/1942-24~", "1941-24/1942~"],
        ),
        ("winter 1941~-42", ["1941-24~/1942-24", "1941-24~/1942"]),
        (
            "circa summer 1941-42",
            ["1941-22~/1942-22~", "1941-22~/1942~"],
        ),
    ] {
        ambiguous(input, &expected);
    }
}

// ---------------------------------------------------------------------------
// Decade-of-century phrasing

#[test]
fn decade_of_century_in_both_registers() {
    // Noise between decade and century, Roman century (N6/N15)…
    assert_normalized("60-е годы XIX века", ru(), "186X");
    // …and the Arabic-ordinal variant.
    assert_normalized("60-е 19 века", ru(), "186X");
}

#[test]
fn bare_decade_of_bare_roman_century() {
    // No noise words at all between decade and century.
    assert_normalized("60-е XIX", ru(), "186X");
}

#[test]
fn collision_check_needs_digits_in_the_year_too() {
    no_match("198a-21");
    // An attached qualifier is not a year digit: it scopes the whole input,
    // so both range endpoints carry it (N10, N13).
    ambiguous("c100-21", &["0100-21~", "0100~/0121~"]);
}

// ---------------------------------------------------------------------------
// Boundaries the mutation leg found unpinned (#297)

/// Assert a `NoMatch` outcome with exactly this reason.
#[track_caller]
fn no_match_because(input: &str, opts: Options, reason: NoMatchReason) {
    assert_eq!(
        normalize_with(input, opts),
        Outcome::NoMatch { reason },
        "input: {input:?}"
    );
}

/// The notes of a `Normalized` outcome.
///
/// # Errors
///
/// The input gave another outcome, which the text shows.
fn notes_of(input: &str) -> Result<Vec<Note>, String> {
    match normalize(input) {
        Outcome::Normalized(n) => Ok(n.notes),
        other @ (Outcome::Ambiguous(_) | Outcome::NoMatch { reason: _ }) => {
            Err(format!("{input:?} gave {other:?}"))
        }
    }
}

#[test]
fn no_match_reasons_cite_their_decisions() {
    assert_eq!(NoMatchReason::OutOfGrammar.decision(), "N11");
    assert_eq!(NoMatchReason::ExplicitNoDate.decision(), "N12");
    assert_eq!(NoMatchReason::ImpossibleDate.decision(), "N14");
}

#[test]
fn an_out_of_grammar_reason_is_named() {
    assert_eq!(NoMatchReason::OutOfGrammar.name(), "outOfGrammar");
}

#[test]
fn an_explicit_no_date_reason_is_named() {
    assert_eq!(NoMatchReason::ExplicitNoDate.name(), "explicitNoDate");
}

#[test]
fn an_impossible_date_reason_is_named() {
    assert_eq!(NoMatchReason::ImpossibleDate.name(), "impossibleDate");
}

#[test]
fn season_collision_readings_name_the_season() {
    // Each sub-year code in a NNNN-NN collision is named in its reading
    // (N13); a code past the four seasons gets the generic name.
    for (code, name) in [
        (21_u8, "spring"),
        (22, "summer"),
        (23, "autumn"),
        (24, "winter"),
        (25, "sub-year grouping"),
    ] {
        let input = format!("1914-{code}");
        let reading = format!("sub-year code {code} ({name})");
        let outcome = normalize(&input);
        assert!(
            matches!(&outcome, Outcome::Ambiguous(offered)
                if offered.interpretations.first().is_some_and(|i| i.reading == reading)),
            "expected {reading:?} first for {input:?}, got {outcome:?}"
        );
    }
}

#[test]
fn a_numeric_day_has_at_most_two_digits() {
    // A longer field is no month and no day, whatever its value (N5).
    no_match("1985/04/00012");
    no_match("1985/04/000012");
}

/// A shortened end year is two digits (N4), in every form of the range.
#[test]
fn a_shortened_end_year_is_two_digits() {
    ok("1914 - 18", "1914/1918");
    for input in [
        "1914 - 00018",
        "from 1914 to 00018",
        "1914-00018",
        "June 1914 - 00018",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    // Three digits are a year of their own, and this one is before 1914.
    no_match_because(
        "1914 - 018",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
}

/// A month and a day are one or two digits (N5), in every arm that reads
/// one.
#[test]
fn a_month_or_a_day_is_one_or_two_digits() {
    for input in [
        // Year first: the day, then the month.
        "1985/04/0012",
        "1985/04/00012",
        "1985/0004/12",
        "1985/004/12",
        // Year last, either field.
        "012/04/1985",
        "12/004/1985",
        "013/04/1985",
        "004/004/1985",
        // Month and year, and a day beside a month's name.
        "012 April 1985",
        "April 00012",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    ok("1985-4-1", "1985-04-01");
    ok("1985-04-12", "1985-04-12");
    ok("1985/04/12", "1985-04-12");
    ok("9-1989", "1989-09");
    // A field of three or four digits is a year, so these are ranges
    // (N4), which an earlier start leaves readable.
    ok("0001-04-0012", "0001-04/0012");
    ok("0001-04 - 0012", "0001-04/0012");
    // With a later start it is a reversed range, an impossible date (N14).
    for reversed in [
        "1985-04-0012",
        "1985-04-012",
        "1000-01-0001",
        "1985-0004-12",
    ] {
        no_match_because(reversed, Options::default(), NoMatchReason::ImpossibleDate);
    }
}

#[test]
fn subtractive_roman_numerals_reach_c_and_not_d_or_m() {
    // XC is the one place C has in a numeral up to 99, and D and M have
    // none (N15).
    assert_normalized("xc век", ru(), "89XX");
    no_match_because("ccccxd век", ru(), NoMatchReason::OutOfGrammar);
    no_match_because("dccccxm век", ru(), NoMatchReason::OutOfGrammar);
}

#[test]
fn bare_roman_century_is_only_for_roman_languages() {
    // English does not write centuries in Roman numerals (N15).
    no_match_because("xix", Options::default(), NoMatchReason::OutOfGrammar);
}

#[test]
fn out_of_range_numeric_fields_are_out_of_grammar() {
    // A month of 13 is not a field the grammar reads, so this is not an
    // impossible calendar date (N11, not N14).
    no_match_because(
        "1985/13/05",
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
}

#[test]
fn hyphenated_year_ranges_as_or_alternatives() {
    // An "or" side is read as a whole input, so the range grammar (full and
    // elided end year, N4) answers it (N14).
    ok("1914-1918 or 1920", "[1914/1918,1920]");
    ok("1914-18 or 1920", "[1914/1918,1920]");
}

#[test]
fn decade_of_a_bc_century_fails_closed() {
    // The decade-of-century reading (N6) is of a century after year zero, so
    // the era refuses it.
    no_match_because(
        "60-е годы XIX века до н. э.",
        ru(),
        NoMatchReason::OutOfGrammar,
    );
}

#[test]
fn bare_left_ordinal_needs_a_century_on_the_right() {
    // "17-19th centuries" inherits century-ness; "17-1850" has none to
    // inherit.
    no_match_because("17-1850", Options::default(), NoMatchReason::OutOfGrammar);
}

#[test]
fn elision_needs_an_ad_start() {
    // Any AD start elides; only a BC start refuses (N4).
    ok("100-18", "0100/0118");
    ok("0001-18", "0001/0018"); // year 1 is the first AD year
}

#[test]
fn distributed_endpoint_year_replaces_the_masked_note() {
    // The year-less endpoint inherits a year, so its MissingYearMasked note
    // gives way to EndpointYearDistributed (N16).
    assert_eq!(
        notes_of("june to july 1940"),
        Ok(vec![Note::EndpointYearDistributed])
    );
}

#[test]
fn a_typed_masked_year_inherits_like_a_prose_one() {
    // Year-less is the value's `XXXX` year, not a note: an EDTF atom typed
    // with one inherits the stated year as a prose month does (N9, N16).
    ok("from XXXX-01 to 1985", "1985-01/1985");
    ok("from 1985 to XXXX-03", "1985/1985-03");
    assert_eq!(
        notes_of("from XXXX-01 to 1985"),
        Ok(vec![Note::EndpointYearDistributed])
    );
    assert_eq!(normalize("XXXX-01 or 1985"), normalize("january or 1985"));
    // A bare `XXXX` is an unknown year, not a year-less date: it has
    // nothing for a stated year to scope (N9).
    ok("from XXXX to 1985", "XXXX/1985");
    ok("XXXX or 1985", "[XXXX,1985]");
    // Two year-less ends keep their masks, typed or prose (N16).
    ok("XXXX-01 to june", "XXXX-01/XXXX-06");
}

#[test]
fn qualifier_distribution_is_noted_only_for_qualified_intervals() {
    // N10's note marks a whole-expression qualifier spread over interval
    // endpoints: not an unqualified interval, not a qualified date.
    assert_eq!(notes_of("1914-1918"), Ok(vec![]));
    assert_eq!(notes_of("circa 1850"), Ok(vec![]));
    assert_eq!(
        notes_of("circa 1850 to 1860"),
        Ok(vec![Note::QualifierDistributed])
    );
}

#[test]
fn collision_check_needs_digits_in_both_halves() {
    // "+101" parses as a number but is not four ASCII digits: no N13
    // collision reading may be built from it.
    no_match_because("+101-21", Options::default(), NoMatchReason::OutOfGrammar);
}

// ---------------------------------------------------------------------------
// One reading grammar on every path (#312)

#[test]
fn or_sides_are_whole_readings() {
    // An alternative is anything a whole input could be, and "or" never
    // binds inside a range (N14).
    ok("1914-1914 or 1920", "[1914/1914,1920]");
    ok("1914 - 1918 or 1920", "[1914/1918,1920]");
    ok("before 1863 or 1864", "[..1862,1864]");
    ok("early 19th century or 1850", "[1800..1829,1850]");
    ok("1863 or 1864 or 1865", "[1863,1864,1865]");
    ok("1914-1918 or 1920", "[1914/1918,1920]");
    // A qualified century part keeps its part inside the set (N1), and a
    // qualifier of the whole list is on both its ends (N10).
    ok("1863 or circa early 19th century", "[1863,1800~..1829~]");
    ok("circa 1863 or early 19th century", "[1863~,1800~..1829~]");
    no_match_because(
        "1914-14 or 1920",
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
    // One impossible alternative refuses the list (N14).
    no_match_because(
        "1918-1914 or 1920",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
}

#[test]
fn alternatives_share_a_stated_year() {
    // A stated year scopes the year-less alternatives (N16).
    ok("June or July 1940", "[1940-06,1940-07]");
    ok("June 1940 or July", "[1940-06,1940-07]");
    ok("12 June or 13 July 1940", "[1940-06-12,1940-07-13]");
    let inheriting = notes_of("June or July 1940").expect("one reading");
    assert!(inheriting.contains(&Note::EndpointYearDistributed));
    assert!(!inheriting.contains(&Note::MissingYearMasked));
    // Agreeing stated years scope the year-less side together.
    ok(
        "June or July 1940 or August 1940",
        "[1940-06,1940-07,1940-08]",
    );
    // A bare year is a stated year like any other.
    ok("june or 1940", "[1940-06,1940]");
    ok("0957 or 12 january or 0957", "[0957,0957-01-12]");
    for input in [
        "June or July 1940 or August 1941",
        "June or 1940s",
        "1000 or 12 january or 0957",
        "1000 or 12 january OR,0957",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    ok("May or June", "[XXXX-05,XXXX-06]");
}

/// A year with fewer significant digits than its digits names a span of
/// years, so nothing that needs one year reads it as its estimate: a stated
/// year (N16), the start of a shortened range (N4) or the year after a
/// season's (N17).
#[test]
fn a_year_of_fewer_significant_digits_is_no_one_year() {
    for input in [
        "June or 1950S2",
        "June or 1950S1",
        "from June to 1950S2",
        "from 1950S2 to June",
        "1950S2 - 60",
        "1950S1 - 60",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    ok("winter 1941 - 1942S2", "1941-24/1942S2");
    // With every digit significant it is that year and no other.
    ok("June or 1950S4", "[1950-06,1950S4]");
    ok("1950S4 - 60", "1950S4/1960");
    ambiguous(
        "winter 1941 - 1942S4",
        &["1941-24/1942S4-24", "1941-24/1942S4"],
    );
    // A season is one of that year's too (N13).
    ambiguous("1915S4 - 21", &["1915S4-21", "1915S4/1921"]);
    // So a month and a day under it are of that year, and under fewer
    // digits of any: the first 31 December is that of 1900.
    ok("before 1950S2-12-31", "[..1900-12-30]");
}

/// A range is reversed by the days each side can be (D18), and refused as an
/// impossible date (N14), in every form.
#[test]
fn a_reversed_range_is_an_impossible_date() {
    for input in [
        "from 1950 to 1940",
        "1950-1940",
        "from 1950S2 to 1890",
        "from 195X to 1940",
        "1943 - winter 1941",
        "1942 - winter 1941",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::ImpossibleDate);
    }
    // Some year from 1900 to 1999 does not come after 1940.
    ok("from 1950S2 to 1940", "1950S2/1940");
    // A season can be any part of its year (D12).
    ok("autumn 1941 - spring 1941", "1941-23/1941-21");
}

#[test]
fn year_ranges_read_the_same_on_every_path() {
    // One endpoint pairing reads the unspaced, spaced and range-word forms
    // (N4).
    for input in ["0050-60", "0050 - 60", "from 0050 to 60"] {
        ok(input, "0050/0060");
    }
    for input in ["1914-1914", "1914 - 1914", "1914 to 1914"] {
        ok(input, "1914/1914");
    }
    for input in ["1 bc - 18", "44 bc to 18"] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    ok("0000-21", "0000-21");
    assert_eq!(notes_of("0000-21"), Ok(vec![Note::AlreadyValidEdtf]));
    ambiguous("0010-25", &["0010-25", "0010/0025"]);
}

// ---------------------------------------------------------------------------
// One reader for every part of a phrase (#360)

#[test]
fn trailing_qualifier_symbols_scope_the_whole_expression() {
    // `?`, `~` and `%` scope alike: a trailing symbol on a range or an "or"
    // list qualifies all of it (N10).
    ok("1868-1871?", "1868?/1871?");
    ok("1868-1871~", "1868~/1871~");
    ok("1868-1871%", "1868%/1871%");
    ok("1914 or 1985~", "[1914~,1985~]");
    // Valid EDTF carries its own qualifiers and passes through untouched.
    ok("1984?/2004~", "1984?/2004~");
    assert_eq!(notes_of("1984?/2004~"), Ok(vec![Note::AlreadyValidEdtf]));
}

#[test]
fn an_edtf_interval_keeps_its_own_marks_in_a_phrase() {
    // Where the interval reads as EDTF, a mark in it belongs to the
    // endpoint it is written on (N10, #526).
    ok("1914/1918~", "1914/1918~");
    ok("the 1914/1918~", "1914/1918~");
    ok("the ../1918~", "../1918~");
    ok("no earlier than 1914/1918~", "[1914..]");
    ok("before 1914/1918~", "[..1913]");
    ok("since 1914/1918~", "1914/..");
    ok("no earlier than 1914?/1918~", "[1914?..]");
    ok("1863 or 1914/1918~", "[1863,1914/1918~]");
    ok("1914/1918~ or 1863", "[1914/1918~,1863]");
    ok("on or after 191-~240", "[0191..]");
    ok("on or after 0191/0240~", "[0191..]");
    // It is noted as spread only where a qualifier outside it is.
    assert_eq!(notes_of("the 1914/1918~"), Ok(vec![]));
    ok("circa 1914/1918?", "1914~/1918%");
    ok("c.1914/1918?", "1914~/1918%");
    ok("the ~1914/1918", "1914~/1918");
}

#[test]
fn a_mark_follows_the_reading_of_its_word() {
    // The same word is EDTF after "the" and a prose range's end after
    // "June", marked or not (N10, #526).
    ok("June 1985-04/1990", "1985-06/1990-04");
    ok("June 1985-04/1990~", "1985-06~/1990-04~");
    ok("12 June 1985-04/1990?", "1985-06-12?/1990-04?");
    ok("the 1985-04/1990", "1985-04/1990");
    ok("the 1985-04/1990~", "1985-04/1990~");
    // The mark of the prose range is still the whole expression's.
    ok("1863 or June 1985-04/1990~", "[1863~,1985-06~/1990-04~]");
    ok("since June 1985-04/1990~", "1985-06~/..");
}

#[test]
fn a_qualifier_outside_an_interval_scopes_all_of_it() {
    // Prose keeps N10's rule: a trailing mark, or one that stands apart
    // from an EDTF interval, is the whole expression's.
    ok("1868-1871~", "1868~/1871~");
    ok("1863 or 1918~", "[1863~,1918~]");
    ok("circa 1914/1918", "1914~/1918~");
    ok("1914/1918 ~", "1914~/1918~");
    ok("the 2004-06-11~", "2004-06-11~");
}

#[test]
fn a_range_end_reads_as_it_reads_alone() {
    // Year inheritance (N16) runs on every combination, so XXXX never
    // leaks into a range that states its year (N9); a combination that
    // fails refuses the whole input (N14).
    no_match_because(
        "June - 12/04/1985",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
    let mut month_first = Options::default();
    month_first.numeric_order = Some(NumericOrder::MonthFirst);
    assert_normalized("June - 12/04/1985", month_first, "1985-06/1985-12-04");
    no_match("June - the 80s");
    let mut in_the_1900s = Options::default();
    in_the_1900s.default_century = Century::new(1900);
    assert_no_match("June - the 80s", in_the_1900s);
    // A range ambiguous on both sides reports every combination.
    ambiguous(
        "1800s to 1900s",
        &["180X/190X", "180X/19XX", "18XX/190X", "18XX/19XX"],
    );
    ok("early 1930s to late 1940s", "193X/194X");
}

#[test]
fn an_era_after_a_range_is_on_the_year_of_any_start() {
    ok("June 500 - 400 BC", "-0499-06/-0399");
    ok("500 June - 400 BC", "-0499-06/-0399");
    ok("15/03/50 - 14/03/44 BC", "-0049-03-15/-0043-03-14");
    ok("1985-04 to 1984-03 BC", "-1984-04/-1983-03");
    ok("3rd century - 100 BC", "-02XX/-0099");
    ok("150 - 3rd century AD", "0150/02XX");
    // A mark on the start is the start's, though "1500?" is EDTF alone.
    ok("1500?-1400 BC", "-1499?/-1399");
    ok("500-ca. 400 BC", "-0499/-0399~");
    // Before and after take the range (N8).
    ok("before 500-400 BC", "[..-0500]");
    // A sign states the start's era, wherever its year stands.
    ok("June -0500 - 400 BC", "-0500-06/-0399");
    ok("-1985/4 - 400 BC", "-1985-04/-0399");
}

#[test]
fn an_era_after_a_range_is_on_no_start_that_states_no_year() {
    // The end lends these its year, its era with it (N16).
    ok("January 12 - 5 BC", "-0004-01-12/-0004");
    ok("January 12 to March 15, 44 BC", "-0043-01-12/-0043-03-15");
    // Before a month a bare number may be a day, and is one of that month
    // where the month has a day (N16); 50 is none.
    ok("12-15 January 5 BC", "-0004-01-12/-0004-01-15");
    ok("12-15 January 50 AD", "0050-01-12/0050-01-15");
    for input in ["12 - June 5 BC", "12 or June 5 BC", "12 or June 50 AD"] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    ok("50-15 January 44 BC", "-0049/-0043-01-15");
    ok("12 or 13 January 5 BC", "[-0004-01-12,-0004-01-13]");
    ok("12 or 13 January 50 AD", "[0050-01-12,0050-01-13]");
    ok("January 12 or 5 BC", "[-0004-01-12,-0004]");
}

#[test]
fn a_day_alone_takes_the_month_nearest_to_it() {
    for (input, expected) in [
        // The next day's month, or the one that opens the days before.
        (
            "12 January or 13 or 14 February 1940",
            "[1940-01-12,1940-02-13,1940-02-14]",
        ),
        (
            "January 12 or 13 or February 2, 1940",
            "[1940-01-12,1940-01-13,1940-02-02]",
        ),
        ("12 or January 13, 1940", "[1940-01-12,1940-01-13]"),
        (
            "11 or 12 or January 13, 1940",
            "[1940-01-11,1940-01-12,1940-01-13]",
        ),
        // It is of that day's year too, where another item states another.
        (
            "12 or 13 January 1940 or 5 February 1941",
            "[1940-01-12,1940-01-13,1941-02-05]",
        ),
        (
            "5 February 1940 or 6 or 7 March 1941",
            "[1940-02-05,1941-03-06,1941-03-07]",
        ),
        // A day at either end of a range is one, and of the nearest month.
        (
            "12-13 or 15 January 1940",
            "[1940-01-12/1940-01-13,1940-01-15]",
        ),
        (
            "12 or 13-14 January 1940",
            "[1940-01-12,1940-01-13/1940-01-14]",
        ),
        (
            "12 or 13 January - 15 February 1940",
            "[1940-01-12,1940-01-13/1940-02-15]",
        ),
        (
            "January 30 - February 2 or 3, 1940",
            "[1940-01-30/1940-02-02,1940-02-03]",
        ),
        // What is written around a day stays around it (N8, N10).
        ("before 12 or 13 January 1940", "[..1940-01-11,1940-01-13]"),
        ("January 12 or circa 13, 1940", "[1940-01-12,1940-01-13~]"),
        (
            "12 or 13 January 1940 or later",
            "[1940-01-12,1940-01-13..]",
        ),
        ("12?-13 January 1940", "1940-01-12?/1940-01-13"),
        // Two digits that are a later year after a year stay one (N4).
        ("January 12, 1914 - 18", "1914-01-12/1918"),
    ] {
        ok(input, expected);
    }
    // No day of a month is next to these numbers.
    for input in [
        "12 or 1940 - 13 January 1941",
        "5 or 19th century or 13 January",
        "January 12 or 1940 or 13",
        "12 January 1940 or 13",
        // After a year a number may be one too, whatever follows it.
        "February 5 1710 or 11",
        "February 5, 1985 - 30",
        "January 12, 1940 and 13",
        "January 12, 1940 or 13 or 14",
        "January 12 or 13, 1940 or 14",
        "January 12, 5 BC or 13",
        "January 12, 1940 or 13 or February 5, 1941",
        "1940 or 13 or February 5, 1941",
        "12-13 spring 1940",
        "32 or 13 January 1940",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
}

#[test]
fn a_period_in_a_list_shares_its_year_as_a_date_does() {
    // Its era comes with the year, and is no day's (N3, N20).
    no_match_because(
        "April 31 - May 2 or 5 BC",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
    ok("12 January 5 or 4 BC", "[-0004-01-12,-0003]");
    ok(
        "June-July or September 500 BC",
        "[-0499-06/-0499-07,-0499-09]",
    );
    ok(
        "January 12-13 or 15, 5 BC",
        "[-0004-01-12/-0004-01-13,-0004-01-15]",
    );
    ok(
        "circa June-July or September 1940",
        "[1940-06~/1940-07~,1940-09~]",
    );
    // An open period takes a year on the end it has, and is in none itself.
    ok("since June or September 1940", "[1940-06/..,1940-09]");
    ok("June or since 1940", "[XXXX-06,1940/..]");
    // Ends typed as EDTF take it as they are written.
    ok("..XXXX-06/XXXX-07.. or 1940", "[..1940-06/1940-07..,1940]");
    // Two years, or one not fully specified, are none to take.
    for input in [
        "June-July 1940 or 1941 or August",
        "June-July or the 1940s",
        "June-July or 1940 or 1941",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    no_match_because(
        "28 February - 29 February or 1 March 1941",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
}

#[test]
fn a_day_alone_notes_the_year_it_takes() {
    for (input, takes) in [("12-13 January 1940", true), ("12-13 January", false)] {
        let noted = matches!(normalize(input), Outcome::Normalized(n)
            if n.notes.contains(&Note::EndpointYearDistributed));
        assert_eq!(noted, takes, "{input}");
    }
}

#[test]
fn an_era_after_a_list_is_on_each_alternative_that_takes_one() {
    // A mark is its alternative's, though "1500?" is EDTF alone.
    ok("1500? or 490 BC", "[-1499?,-0489]");
    ok("500 or 490 BC?", "[-0499?,-0489?]");
    // A sub-year code is EDTF's, so with an era it is a year (N13).
    ok("1985-30 or 400 BC", "[-1984/-0029,-0399]");
    // A symbol before such a code is the whole list's, where it opens it.
    ok("~1914-21 or 400 BC", "[-1913~/-0020~,-0399~]");
    ok("~1914-18 or 400 BC", "[-1913~/-0017~,-0399~]");
    ok("500 or ~1914-21 or 400 BC", "[-0499,-1913~/-0020~,-0399]");
    // A sign, an era or EDTF of its own leaves nothing to share.
    ok("-0500 or 400 BC", "[-0500,-0399]");
    ok("10 AD or 5 BC", "[0010,-0004]");
    ok("[1667,1668] or 400 BC", "[1667,1668,-0399]");
    // The end of a range says nothing for what stands before its start.
    ok("500 or 490 BC to 480", "[0500,-0489/0480]");
    ok("500 or 5th century BC to 480", "[0500,-04XX/0480]");
    // A decade has no reading before year one.
    ok("1860s or 490 BC", "[186X,-0489]");
    // An ordinal with its own era takes the century word alone.
    ok("3rd BC - 2nd century AD", "-02XX/01XX");
    // The shared era makes a short year one, which proves the order (N5).
    ok("13/4/44 or 5/6/43 BC", "[-0043-04-13,-0042-06-05]");
    ok("13/4/44 or AD 43", "[0044-04-13,0043]");
    ok("AD 43 or 13/4/44", "[0043,0044-04-13]");
    // After an era that opens the list too, a number beside a month may be a
    // day.
    ok("AD 500 June or 50", "[0500-06,0050]");
    no_match_because(
        "AD 500 June or 12",
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
    // An era inside the list is that alternative's.
    for input in ["40 or AD 50 or 60", "June AD 50 or 60"] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
    no_match_because(
        "510-08 or 400 BC",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
}

#[test]
fn an_end_opening_with_zero_is_a_shortened_year() {
    for input in [
        "100-08 BC",
        "510-08 BC",
        "from 510 to 08 BC",
        "June 510 - 08 BC",
        "15/03/510 - 08 BC",
        "12000-08 BC",
    ] {
        no_match_because(input, Options::default(), NoMatchReason::ImpossibleDate);
    }
    ok("510-8 BC", "-0509/-0007");
    ok("106-43 BC", "-0105/-0042");
    ok("510-10 BC", "-0509/-0009");
    ok("510-008 BC", "-0509/-0007");
    ok("99-08 BC", "-0098/-0007");
    ok("10-08 BC", "-0009/-0007");
    // A century is not one year, so nothing is shortened after it.
    ok("3rd century - 08 BC", "-02XX/-0007");
    ok("510 BC - 08 BC", "-0509/-0007");
}

#[test]
fn two_numbers_with_an_era_are_a_range_where_they_are_no_month_and_year() {
    ok("1985-4 BC", "-1984-04");
    ok("1985-04 BC", "-1984-04");
    // A sub-year code is EDTF's, so with an era it is a year, whether or not
    // it could be a shortened one (N13).
    ok("1914-21 BC", "-1913/-0020");
    ok("1985-30 BC", "-1984/-0029");
    ok("June 1985-30 BC", "-1984-06/-0029");
    ok("-1985-30 BC", "-1985/-0029");
    ok("1985-30", "1985-30");
}

#[test]
fn a_bc_century_that_is_a_mask_is_a_range_endpoint() {
    // A mask is one date, as an endpoint has to be (N1, N2).
    ok("5th century BC to 3rd century BC", "-04XX/-02XX");
    ok("2nd century BC to 2nd century AD", "-01XX/01XX");
    // A bare ordinal takes the century and the era of the right side.
    ok("3rd-2nd centuries BC", "-02XX/-01XX");
    no_match_because(
        "2nd-3rd centuries BC",
        Options::default(),
        NoMatchReason::ImpossibleDate,
    );
    // The 1st century BC is a set, and no set is an endpoint.
    for input in ["2nd century BC to 1st century BC", "2nd-1st centuries BC"] {
        no_match_because(input, Options::default(), NoMatchReason::OutOfGrammar);
    }
}

#[test]
fn any_edtf_value_is_an_alternative_and_a_span_an_operand() {
    // An EDTF token holds any value: an alternative may be one (N18); a span
    // is an operand by its near edge (N8).
    ok("1914 or 1985/1990", "[1914,1985/1990]");
    ok("1914 or [1667,1668]", "[1914,1667,1668]");
    ok("before 1985/1990", "[..1984]");
    ok("after 1985/1990", "[1991..]");
    // A one-element set of either kind is its element.
    ok("before [1667]", "[..1666]");
    ok("before {1667}", "[..1666]");
    // A set of several elements, an open interval or a datetime is no
    // before/after operand, and an interval is no range end.
    for input in [
        "before [1667,1668]",
        "before {1667,1668}",
        "before ../1985",
        "before 1985-04-12T23:20:30",
        "1985/1990 - 1995",
    ] {
        no_match(input);
    }
}

// ---------------------------------------------------------------------------
// Survivors of the weekly mutation run (#386)

/// Assert an Ambiguous outcome whose readings are described exactly so, in
/// order.
#[track_caller]
fn assert_readings(input: &str, expected: &[&str]) {
    let outcome = normalize(input);
    assert!(
        matches!(&outcome, Outcome::Ambiguous(offered)
            if offered
                .interpretations
                .iter()
                .map(|i| i.reading.as_str())
                .eq(expected.iter().copied())),
        "expected readings {expected:?} for {input:?}, got {outcome:?}"
    );
}

/// A range's ends are any date (D27): each is read before or after as an
/// interval's end is, its own qualifier carried through (N8). A time of day
/// has no unit to step by, and a typed value takes no qualifier (N18).
#[test]
fn a_range_of_any_dates_is_read_as_it_is_written() {
    ok("before [1800~..1829~]", "[..1799~]");
    ok("on or after [198X..1990]", "[1980..]");
    ok("after [1985..1990-05]", "[1990-06..]");
    ok("no later than [2001-21..2001-23]", "[..2001-23]");
    ok("before 1985..1990~", "[..1984]");
    ok("1914 or 1985~..1990", "[1914,1985~..1990]");
    ok(
        "1914 or ..1985-04-12T23:20:30",
        "[1914,..1985-04-12T23:20:30]",
    );
    for input in [
        "before [2001-21..2001-23]",
        "before [1985-04-12T23:20:30..1990]",
        "after [1985..1990-04-12T23:20:30]",
        "circa 1985~..1990",
    ] {
        no_match(input);
    }
}

#[test]
fn a_one_range_set_is_a_span_operand() {
    // A one-element set of either kind is its element; a range element is a
    // span, read by its near edge (N8).
    ok("before [1900..1910]", "[..1899]");
    ok("after [1900..1910]", "[1911..]");
    ok("before {1984..1986}", "[..1983]");
    ok("after {1984..1986}", "[1987..]");
}

#[test]
fn a_span_is_refused_only_by_a_year_less_end_its_row_reads() {
    // Each set row reads one end of a span; only a year-less end it reads
    // refuses the input, since `xxxx` has no unit of its own (N8).
    ok("xxxx to 1900", "XXXX/1900");
    ok("after xxxx to 1900", "[1901..]");
    no_match("no earlier than xxxx to 1900");
    no_match("before xxxx to 1900");
    ok("before 1900 to xxxx", "[..1899]");
    no_match("no later than 1900 to xxxx");
}

#[test]
fn alternatives_and_range_ends_keep_their_readings() {
    // A set's reading names its alternatives' readings (N14); a range's
    // names its ends' (N5).
    assert_readings("12/04/1985 or 1990", &["day-month-year", "month-day-year"]);
    assert_readings("12/04/1985 to 1990", &["day-month-year", "month-day-year"]);
    assert_readings(
        "12/04/1985 to 11/03/1990",
        &[
            "day-month-year to day-month-year",
            "month-day-year to month-day-year",
        ],
    );
    // A part that is the same in both orders takes each order of the part
    // beside it (N5).
    let same = "after 1/2/1985 to 5/5/1985";
    ok(same, "[1985-05-06..]");
    ambiguous(
        &format!("{same} or 6/2/1990"),
        &["[1985-05-06..,1990-02-06]", "[1985-05-06..,1990-06-02]"],
    );
}

#[test]
fn a_qualified_century_part_notes_its_part_and_its_qualifier() {
    // N1, N10: nothing of the part is dropped, and the qualifier is spread
    // over both ends, as over an interval's.
    assert_eq!(
        notes_of("ca. early 19th century"),
        Ok(vec![Note::CenturyPart, Note::QualifierDistributed])
    );
}

// ---------------------------------------------------------------------------
// More readings than can be listed (#491)

/// `count` texts such as "1000s" joined by "or", each a decade or a century:
/// two readings each (N6).
fn ambiguous_decades(count: usize) -> String {
    let decades: Vec<String> = (10_u32..)
        .take(count)
        .map(|century| format!("{century}00s"))
        .collect();
    decades.join(" or ")
}

#[track_caller]
fn too_many(input: &str, opts: Options) {
    no_match_because(input, opts, NoMatchReason::TooManyReadings);
}

#[test]
fn more_readings_than_can_be_listed_are_refused() {
    // Alternatives give a set per combination of their readings (N14), and
    // up to 64 combinations are listed (N19).
    let six = normalize(&ambiguous_decades(6));
    assert!(
        matches!(&six, Outcome::Ambiguous(offered) if offered.interpretations.len() == 64),
        "got {six:?}"
    );
    too_many(&ambiguous_decades(7), Options::default());
    // Nothing is built to find that out, so the refusal takes no time.
    let (answered, answer) = mpsc::channel();
    thread::spawn(move || {
        answered
            .send(normalize(&ambiguous_decades(40)))
            .expect("the test waits for the answer");
    });
    assert_eq!(
        answer.recv_timeout(Duration::from_secs(10)),
        Ok(Outcome::NoMatch {
            reason: NoMatchReason::TooManyReadings
        })
    );
    too_many(&["1914-9-1989"; 7].join(" or "), Options::default());
    // More combinations than a `usize` counts.
    too_many(&ambiguous_decades(70), Options::default());
    // A range ambiguous on both sides is far below the bound.
    ambiguous(
        "1800s - 1900s",
        &["180X/190X", "180X/19XX", "18XX/190X", "18XX/19XX"],
    );
    // All-numeric dates share one order (N5), so any number of them adds
    // two combinations at most.
    let dates = ["01/02/1985"; 40].join(" or ");
    ambiguous(&dates, &["1985-02-01", "1985-01-02"]);
    let with_five = format!("{dates} or {}", ambiguous_decades(5));
    assert!(
        matches!(&normalize(&with_five), Outcome::Ambiguous(offered)
            if offered.interpretations.len() == 64),
        "{with_five}"
    );
    too_many(
        &format!("{dates} or {}", ambiguous_decades(6)),
        Options::default(),
    );
}

#[test]
fn too_many_readings_is_the_whole_answer() {
    // Counted before any combination is read (N19), so an alternative that
    // is no calendar date, or years that disagree, do not name the refusal.
    let seven = ambiguous_decades(7);
    too_many(&format!("{seven} or 30 February 1985"), Options::default());
    too_many(&format!("{seven} or June"), Options::default());
    too_many(&format!("circa {seven}"), Options::default());
    // An alternative outside the grammar still is (N11).
    no_match_because(
        &format!("{seven} or nonsense"),
        Options::default(),
        NoMatchReason::OutOfGrammar,
    );
    // Every language is held, and an option that settles each part leaves
    // one combination.
    too_many(&["80-е"; 7].join(" или "), ru());
    let bare = "10s or 20s or 30s or 40s or 50s or 60s or 70s";
    too_many(bare, Options::default());
    let mut in_the_1900s = Options::default();
    in_the_1900s.default_century = Century::new(1900);
    assert_normalized(bare, in_the_1900s, "[191X,192X,193X,194X,195X,196X,197X]");
}

#[test]
fn a_list_with_a_period_is_counted_as_any_list_is() {
    // 65 periods of one reading each are one combination (N19).
    let periods: Vec<String> = (1900_u32..1965)
        .zip(1901_u32..)
        .map(|(start, end)| format!("{start}/{end}"))
        .collect();
    ok(&periods.join(" or "), &format!("[{}]", periods.join(",")));
    too_many(
        &format!("{} or 1914/1918", ambiguous_decades(7)),
        Options::default(),
    );
}

#[test]
fn readings_that_are_equal_count_once() {
    // "no earlier than winter 1941-42" starts in one winter under both of N17's
    // readings, so any number of them is one combination (N14, N19).
    ok(
        &["no earlier than winter 1941-42"; 7].join(" or "),
        "[1941-24..]",
    );
}

// ---------------------------------------------------------------------------
// One lexer decides every boundary (#410)

#[test]
fn a_nested_before_after_phrase_is_outside_the_grammar() {
    // The prose did not match, so what it names is never read (N8, N11),
    // whether that date exists or not.
    for nested in [
        "before before 31 February 1900",
        "after before 31 February 1900",
        "before until 31 February 1900",
        "until before 31 February 1900",
        "before before 1900",
    ] {
        no_match_because(nested, Options::default(), NoMatchReason::OutOfGrammar);
    }
    for nested in ["до до 31 февраля 1900", "до до 1900"] {
        no_match_because(nested, ru(), NoMatchReason::OutOfGrammar);
    }
    for (single, opts) in [
        ("before 31 February 1900", Options::default()),
        ("до 31 февраля 1900", ru()),
    ] {
        no_match_because(single, opts, NoMatchReason::ImpossibleDate);
    }
}

#[test]
fn a_folded_letter_is_noted_only_where_the_fold_changed_it() {
    // N18: what stands beside an EDTF token never changes its note.
    let folded = Note::EdtfLettersNormalized;
    for (input, edtf, notes) in [
        ("until 198X,", "../198X", vec![Note::BeforeAfter]),
        ("until 198X", "../198X", vec![Note::BeforeAfter]),
        ("c.198X", "198X~", vec![]),
        ("circa 198X", "198X~", vec![]),
        ("198X??", "198X?", vec![]),
        ("198X,", "198X", vec![Note::AlreadyValidEdtf]),
        ("1985-04~,", "1985-04~", vec![Note::AlreadyValidEdtf]),
        ("198x", "198X", vec![folded]),
        ("198x,", "198X", vec![folded]),
        ("until 198x", "../198X", vec![folded, Note::BeforeAfter]),
    ] {
        ok(input, edtf);
        assert_eq!(notes_of(input), Ok(notes), "{input}");
    }
}

#[test]
fn a_range_is_never_cut_inside_a_suffixed_number() {
    // "-х" is a decade suffix, and Cyrillic х is Roman ten as well (N15):
    // the hyphen binds the number before it (N4).
    for suffixed in ["5-х век", "10-х века", "80-х веков"] {
        no_match_because(suffixed, ru(), NoMatchReason::OutOfGrammar);
    }
    for range in ["5 - х век", "с 5 по х век", "V-х века", "5-X век"] {
        assert_normalized(range, ru(), "04XX/09XX");
    }
    assert_normalized("5-й век", ru(), "04XX");
    let decades = normalize_with("80-х", ru());
    assert!(
        matches!(&decades, Outcome::Ambiguous(a)
            if a.interpretations.iter().map(|i| i.edtf.as_str()).eq(["188X", "198X"])),
        "got {decades:?}"
    );
}

// ---------------------------------------------------------------------------
// Long inputs (#410)

/// `input`'s outcome, read on a thread of its own with the default stack: an
/// error unless it comes within ten seconds.
fn answer_in_time(input: String) -> Result<Outcome, mpsc::RecvTimeoutError> {
    let (answered, answer) = mpsc::channel();
    thread::spawn(move || answered.send(normalize(&input)).is_ok());
    answer.recv_timeout(Duration::from_secs(10))
}

/// The caller supplies the text, so its length must neither hold the caller
/// nor abort the process.
#[test]
fn a_long_input_is_read_in_bounded_time() {
    let out_of_grammar = Ok(Outcome::NoMatch {
        reason: NoMatchReason::OutOfGrammar,
    });
    let years: Vec<String> = (1000_u32..5096).map(|year| year.to_string()).collect();
    let listed = answer_in_time(years.join(" or "));
    let set = format!("[{}]", years.join(","));
    assert!(
        matches!(&listed, Ok(Outcome::Normalized(n)) if n.edtf == set),
        "got {listed:?}"
    );
    let parted = answer_in_time(format!("{} or 5096", years.join(", ")));
    let longer = format!("[{},5096]", years.join(","));
    assert!(
        matches!(&parted, Ok(Outcome::Normalized(n)) if n.edtf == longer),
        "got {parted:?}"
    );
    assert_eq!(answer_in_time(years.join(" - ")), out_of_grammar);
    // A before/after phrase opens a date or a range, never another phrase.
    let nested = format!("{}1900", "before ".repeat(6_000));
    assert_eq!(answer_in_time(nested), out_of_grammar);
}

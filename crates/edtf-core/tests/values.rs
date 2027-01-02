// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pinned enumeration semantics: every Clause 6 expansion example, the
//! §9.2.2 mask denotations, §4.4.3 sweeps, and the D24–D29 decisions
//! (docs/spec-notes.md).

use core::error::Error;

use edtf_core::{Edtf, ParseError, Unenumerable};

/// Enumerate `input` and render each value canonically.
///
/// # Errors
///
/// `input` is not EDTF, or denotes nothing that can be enumerated.
fn values_of(input: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let values = Edtf::parse(input)?.values()?;
    Ok(values.map(|value| value.to_string()).collect())
}

/// Assert that `input` enumerates to exactly `expected`, in order.
fn assert_values(input: &str, expected: &[&str]) {
    let rendered = values_of(input).map_err(|err| err.to_string());
    assert_eq!(
        rendered
            .as_ref()
            .map(|values| values.iter().map(String::as_str).collect()),
        Ok(expected.to_vec()),
        "values of {input:?}"
    );
}

/// Why `input` cannot be enumerated; `None` when it can.
///
/// # Errors
///
/// `input` is not EDTF.
fn unenumerable(input: &str) -> Result<Option<Unenumerable>, ParseError> {
    Ok(Edtf::parse(input)?.values().err())
}

// ------------------------------------------------------------- singletons

#[test]
fn concrete_expressions_yield_themselves_verbatim() {
    for input in [
        "1985",
        "1985-04",
        "1985-04-12",
        "1985-04-12?",
        "2004-06~-11",
        "-1985-04-12",
        "2001-21",
        "2001-34%",
        "Y170000002",
        "Y17E7",
        "1985-04-12T23:20:30Z",
        "-1985-04-12T23:20:30",
    ] {
        assert_values(input, &[input]);
    }
}

// ------------------------------------------------------------ set expansion

#[test]
fn clause_6_4_example_1_expands_exactly_as_the_spec_does() {
    assert_values(
        "{1667,1668,1670..1672}",
        &["1667", "1668", "1670", "1671", "1672"],
    );
}

#[test]
fn day_precision_range_expands_inclusively() {
    // §6.3 Example 8: 1984-10-10 through 1984-11-01, 23 days.
    let days = values_of("{1984-10-10..1984-11-01}").expect("a day range enumerates");
    assert_eq!(days.len(), 23);
    assert_eq!(days.first().map(String::as_str), Some("1984-10-10"));
    assert_eq!(days.get(21).map(String::as_str), Some("1984-10-31"));
    assert_eq!(days.last().map(String::as_str), Some("1984-11-01"));
}

#[test]
fn month_precision_range_crosses_year_boundary() {
    assert_values(
        "{1760-11..1761-02}",
        &["1760-11", "1760-12", "1761-01", "1761-02"],
    );
}

#[test]
fn day_precision_range_honours_leap_february() {
    assert_values(
        "{2000-02-28..2000-03-01}",
        &["2000-02-28", "2000-02-29", "2000-03-01"],
    );
    assert_values("{2001-02-28..2001-03-01}", &["2001-02-28", "2001-03-01"]);
}

#[test]
fn degenerate_range_yields_one_value() {
    assert_values("{1670..1670}", &["1670"]);
}

#[test]
fn one_member_sets_enumerate_their_candidates() {
    // §6.2: [] means one member applies; the members are the candidates.
    assert_values("[1667,1760-12]", &["1667", "1760-12"]);
    assert_values("[1670..1672]", &["1670", "1671", "1672"]);
}

#[test]
fn a_date_time_member_yields_itself() {
    assert_values(
        "[1985-04-12T23:20:30,1990]",
        &["1985-04-12T23:20:30", "1990"],
    );
}

#[test]
fn elements_enumerate_in_written_order_without_cross_element_dedup() {
    // 6.1: sets carry "no specified order" — written order is preserved,
    // and a value written twice is yielded twice (D29).
    assert_values("{1985,1960}", &["1985", "1960"]);
    assert_values("{1960,1959..1961}", &["1960", "1959", "1960", "1961"]);
}

#[test]
fn negative_year_range_crosses_year_zero() {
    // Astronomical numbering: -0001, 0000, 0001 are consecutive (D2).
    assert_values("{-0002..0001}", &["-0002", "-0001", "0000", "0001"]);
}

#[test]
fn y_prefixed_year_range_expands() {
    assert_values("{Y10000..Y10002}", &["Y10000", "Y10001", "Y10002"]);
}

#[test]
fn range_walk_crosses_the_9999_boundary_between_year_forms() {
    assert_values("{9999..Y10001}", &["9999", "Y10000", "Y10001"]);
}

// ------------------------------------------------------- mask completions

#[test]
fn masked_year_enumerates_its_decade() {
    let decade: Vec<String> = (1560_u16..=1569).map(|year| year.to_string()).collect();
    assert_eq!(values_of("156X").expect("a masked year enumerates"), decade);
}

/// D26: the years ascend, so the magnitudes fall, and `-0000` is none (D2).
#[test]
fn a_masked_negative_year_enumerates_ascending_to_minus_one() {
    assert_values(
        "-000X",
        &[
            "-0009", "-0008", "-0007", "-0006", "-0005", "-0004", "-0003", "-0002", "-0001",
        ],
    );
    let century: Vec<String> = (100_u16..=199)
        .rev()
        .map(|year| format!("-{year:04}"))
        .collect();
    assert_eq!(
        values_of("-01XX").expect("a masked negative year enumerates"),
        century
    );
}

#[test]
fn spec_9_2_2_example_6_february_or_december() {
    assert_values("1560-X2", &["1560-02", "1560-12"]);
}

#[test]
fn masked_month_with_day_31_keeps_only_valid_completions() {
    // D11/D26: only the 31-day months among 01–09 admit day 31.
    assert_values(
        "1985-0X-31",
        &[
            "1985-01-31",
            "1985-03-31",
            "1985-05-31",
            "1985-07-31",
            "1985-08-31",
        ],
    );
}

#[test]
fn masked_year_with_leap_day_keeps_only_leap_completions() {
    assert_values("196X-02-29", &["1960-02-29", "1964-02-29", "1968-02-29"]);
}

#[test]
fn masked_year_composes_with_season_codes() {
    // D22: seasons are ordinary year-month expressions; 200X-21 denotes
    // ten springs.
    let springs = values_of("200X-21").expect("a masked season enumerates");
    assert_eq!(springs.len(), 10);
    assert_eq!(springs.first().map(String::as_str), Some("2000-21"));
    assert_eq!(springs.last().map(String::as_str), Some("2009-21"));
    // A winter too is of the years its mask admits: none past the four-digit
    // form, and no year zero below a sign (D2).
    let winters = values_of("-000X-24").expect("a masked winter enumerates");
    assert_eq!(winters.len(), 9);
    assert_eq!(winters.last().map(String::as_str), Some("-0001-24"));
}

#[test]
fn fully_masked_date_streams_every_proleptic_gregorian_day() {
    // ~3.65M values: must stream lazily, never allocate the list.
    let days = Edtf::parse("XXXX-XX-XX")
        .expect("a fully masked date parses")
        .values()
        .expect("a fully masked date enumerates")
        .count();
    // 10000 years × 365 days + 2425 leap days (2500 − 100 + 25).
    assert_eq!(days, 3_652_425);
}

#[test]
fn qualifiers_copy_through_to_every_completion() {
    // D28: qualification never moves the value set (§8.4.2 NOTE); it is
    // copied onto each yielded value, component by component.
    let decade = values_of("156X~").expect("a qualified decade enumerates");
    assert_eq!(decade.first().map(String::as_str), Some("1560~"));
    assert_eq!(decade.last().map(String::as_str), Some("1569~"));
    let months = values_of("1985-XX?").expect("a qualified masked month enumerates");
    assert_eq!(months.len(), 12);
    assert_eq!(months.first().map(String::as_str), Some("1985-01?"));
    // Canonical form renders year-only qualification as a group marker
    // (§8.2.4): ?1985-XX completions spell as 1985?-MM.
    let year_qualified: Vec<String> = (1_u8..=12)
        .map(|month| format!("1985?-{month:02}"))
        .collect();
    assert_eq!(
        values_of("?1985-XX").expect("a masked month enumerates"),
        year_qualified
    );
}

// ------------------------------------------------------ significant digits

#[test]
fn significant_digit_year_sweeps_its_denoted_range() {
    // §4.4.3: 1950S2 denotes some year 1900–1999.
    let years = values_of("1950S2").expect("a significant-digit year enumerates");
    assert_eq!(years.len(), 100);
    assert_eq!(years.first().map(String::as_str), Some("1900"));
    assert_eq!(years.last().map(String::as_str), Some("1999"));
}

/// A date, or a date and time, under such a year has a value in each of its
/// years that has the day (D11, D26), and a negative year has none at zero.
#[test]
fn a_date_under_open_years_has_a_value_in_each() {
    assert_values(
        "-0009S3",
        &[
            "-0009", "-0008", "-0007", "-0006", "-0005", "-0004", "-0003", "-0002", "-0001",
        ],
    );
    assert_values("1900S3-02-29", &["1904-02-29", "1908-02-29"]);
    assert_values(
        "-0002S3-02-29T10:00:00",
        &["-0008-02-29T10:00:00", "-0004-02-29T10:00:00"],
    );
    assert_values("?1950S4-04", &["1950?-04"]);
    assert_values("Y12345-04-12", &["Y12345-04-12"]);
    assert_values(
        "Y12345-04..Y12345-06",
        &["Y12345-04", "Y12345-05", "Y12345-06"],
    );
    assert_values(
        "{Y12345-12..Y12346-02}",
        &["Y12345-12", "Y12346-01", "Y12346-02"],
    );
}

#[test]
fn full_precision_significant_year_is_a_single_value() {
    assert_values("1950S4", &["1950"]);
}

#[test]
fn big_year_significant_sweep_follows_d19() {
    // D19: Y171010000S3 denotes 171000000–171999999 (§4.4.3, not the
    // Annex A.6.3 Example 2 erratum).
    let mut years = Edtf::parse("Y171010000S3")
        .expect("a significant-digit Y-year parses")
        .values()
        .expect("a significant-digit Y-year enumerates")
        .map(|value| value.to_string());
    assert_eq!(years.next().as_deref(), Some("Y171000000"));
    assert_eq!(years.last().as_deref(), Some("Y171999999"));
}

// ------------------------------------------------------------ unenumerable

#[test]
fn intervals_are_not_enumerable() {
    // D24: Clause 10 has no enumeration language — an interval denotes one
    // continuous extent.
    for input in [
        "2004/2005",
        "1985-04-12/..",
        "/1985",
        "2004-06-01/2004-06-20",
        "{1985/1990,2000}",
        // The first element that cannot be enumerated names the reason.
        "[1985/1990,2000..]",
    ] {
        assert_eq!(
            unenumerable(input),
            Ok(Some(Unenumerable::Interval)),
            "{input}"
        );
    }
}

/// A range that stands alone expands as it does in a set: each `a..b` in
/// written order, ascending (D29).
#[test]
fn a_bare_range_expands_in_written_order() {
    assert_values("1670..1673", &["1670", "1671", "1672", "1673"]);
    assert_values("1680..1681,1670..1671", &["1680", "1681", "1670", "1671"]);
}

#[test]
fn unbounded_set_elements_are_not_enumerable() {
    // D25: §6.3 a–b are "indication", never "expansion".
    for input in [
        "{..1983-12-31}",
        "[1760-12..]",
        "{1667,1668,1984-11-05..}",
        "{..1983-12-31,1984-10-10..1984-11-01,1984-11-05..}",
        "..1984",
        "1984..",
        "1670..1673,1984..",
        "[2000..,1985/1990]",
    ] {
        assert_eq!(
            unenumerable(input),
            Ok(Some(Unenumerable::UnboundedSetElement)),
            "{input}"
        );
    }
}

// ------------------------------------------------ ranges that expand (D27)

/// Both ends of each are any date (6.3), and the standard expands none of
/// them: it gives a value between two single values of one precision alone.
#[test]
fn a_range_between_anything_but_two_single_values_is_not_enumerable() {
    for input in [
        "[1800~..1829~]",
        "[198X..1990]",
        "[2001-21..2001-23]",
        "[1985..1990-05]",
        "[1950S2..2000]",
        "[1950S2-04..1960-04]",
        "[1985-04-12T23:20:30..1985-04-13T01:00:00]",
        // One end is enough, whichever it is.
        "{1670?..1672}",
        "{1984-10-10..1984-11-01%}",
        "{1984-10-1X..1984-11-01}",
        "{1984..199X}",
        "{1984-10..1985-24}",
        "{1950..1960S4}",
        "{1985-04-12T23:20:30..1985-04-13}",
        "{1985-04-12..1985-04-13T01:00:00}",
        "{2004-02-01..2005}",
        "1985~..1990",
        // The first element that cannot be enumerated names the reason.
        "[1985~..1990,2000..]",
    ] {
        assert_eq!(
            unenumerable(input),
            Ok(Some(Unenumerable::RangeWithoutValues)),
            "{input}"
        );
    }
    assert_eq!(
        unenumerable("[2000..,1985~..1990]"),
        Ok(Some(Unenumerable::UnboundedSetElement))
    );
}

#[test]
fn unenumerable_reasons_display() {
    assert_eq!(
        unenumerable("2004/2005")
            .expect("the input parses")
            .expect("the input has no enumeration")
            .to_string(),
        "intervals denote an extent, not enumerable values"
    );
    assert_eq!(
        unenumerable("[1985..]")
            .expect("the input parses")
            .expect("the input has no enumeration")
            .to_string(),
        "'..'-open elements denote unbounded value sets"
    );
    assert_eq!(
        unenumerable("[1985..1990-05]")
            .expect("the input parses")
            .expect("the input has no enumeration")
            .to_string(),
        "range ends do not name single values of one precision"
    );
}

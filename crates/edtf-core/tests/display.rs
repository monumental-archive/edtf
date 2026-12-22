// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Canonical formatting tests: exact renderings plus the round-trip
//! property over every valid string in both fixture corpora.

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

use std::fs;

use edtf_core::{Edtf, ParseError};
use serde_json::Value;

/// The canonical form of `input`.
///
/// # Errors
///
/// `input` is not EDTF.
fn canon(input: &str) -> Result<String, ParseError> {
    Edtf::parse(input).map(|value| value.to_string())
}

#[test]
fn canonical_forms_stay_canonical() {
    // Already-preferred spellings render unchanged.
    for canonical in [
        "1985-04-12",
        "1985-04",
        "1985",
        "-1985",
        "Y170000002",
        "Y-17E7",
        "1950S2",
        "2001-21",
        "1985-04-12?",
        "1985~",
        "1985%",
        "2004-06~-11",
        "2004?-06-11",
        "2004-%06-11",
        "1985-04-XX",
        "156X-12-25",
        "1985-04-12T23:20:30Z",
        "1985-04-12T23:20:30+04:30",
        "1985-04-12T23:20:30+04",
        "1985-04-12/..",
        "../1985-04-12",
        "1986-04/",
        "/1985",
        "..2004-06-01/2004-06-20..",
        "{1960,1961-12}",
        "[1667,1760-12]",
        "[..1984]",
        "{1667,1668,1670..1672}",
    ] {
        assert_eq!(
            canon(canonical).as_deref(),
            Ok(canonical),
            "canonical form should be stable"
        );
    }
}

#[test]
fn preferred_form_normalization() {
    // ISO 8601-2 §8.2.4: complete > group > individual, no redundancy.
    assert_eq!(canon("?2004-?06-?11").as_deref(), Ok("2004-06-11?"));
    assert_eq!(canon("?2004-?06-11").as_deref(), Ok("2004-06?-11"));
    assert_eq!(canon("2004-06-11%").as_deref(), Ok("2004-06-11%"));
    // Group beats individual (8.2.4 Ex.2): year-only qual renders as `2004?-…`.
    assert_eq!(canon("?2004-06-~11").as_deref(), Ok("2004?-06-~11"));
    assert_eq!(canon("2004?-06-?11").as_deref(), Ok("2004?-06-?11")); // gap prevents grouping
}

#[test]
fn roundtrip_all_fixture_strings() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/legacy/edtf-conformance-corpus.json"
    );
    let json = fs::read_to_string(path).expect("the conformance corpus reads");
    let corpus: Value = serde_json::from_str(&json).expect("the conformance corpus is JSON");
    for section in ["level0", "level1", "level2"] {
        for case in corpus
            .get(section)
            .and_then(Value::as_array)
            .expect("section is an array")
        {
            let edtf = case
                .get("edtf")
                .and_then(Value::as_str)
                .expect("edtf field");
            let parsed = Edtf::parse(edtf).expect("a valid corpus case parses");
            let rendered = parsed.to_string();
            let reparsed = Edtf::parse(&rendered);
            assert_eq!(
                reparsed.as_ref().map(Edtf::level),
                Ok(parsed.level()),
                "level stable for {edtf:?} (rendered {rendered:?})"
            );
            assert_eq!(
                reparsed,
                Ok(parsed),
                "round-trip must preserve semantics for {edtf:?} (rendered {rendered:?})"
            );
        }
    }
}

#[test]
fn qualifier_groups_and_hour_only_shifts() {
    // Year and month share '?': one group marker, the day stays quiet.
    assert_eq!(canon("?2004-?06-11").as_deref(), Ok("2004-06?-11"));
    // Hour-only shifts stay hour-only; minuted shifts keep their minutes.
    assert_eq!(
        canon("1985-04-12T23:20:30+05").as_deref(),
        Ok("1985-04-12T23:20:30+05")
    );
    assert_eq!(
        canon("1985-04-12T23:20:30+05:30").as_deref(),
        Ok("1985-04-12T23:20:30+05:30")
    );
}

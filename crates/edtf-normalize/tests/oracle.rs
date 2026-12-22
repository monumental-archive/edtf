// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! python-edtf natural-language oracle corpus (issue #20, same ceremony as
//! the interop corpus of issue #12). Fixture:
//! tests/fixtures/natlang/python-edtf-natlang.json.
//!
//! Buckets: `agreements` are enforced to match python-edtf exactly;
//! `agreements_no_match` are `NoMatch` for both; `divergences` are enforced
//! against OUR documented output (each entry cites its N-decision and records
//! the python-edtf-ism we do not adopt); `not_adopted` are python-edtf's
//! substring-extraction and guessing behaviors, enforced as `NoMatch` (N11).

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

use edtf_core::Edtf;
use edtf_normalize::{Outcome, normalize};
use serde_json::Value;

/// The python-edtf corpus.
///
/// # Errors
///
/// The fixture is not JSON.
fn fixture() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/natlang/python-edtf-natlang.json"
    )))
}

/// The cases of one bucket, if the corpus has it.
fn entries<'corpus>(corpus: &'corpus Value, bucket: &str) -> Option<&'corpus Vec<Value>> {
    corpus.get(bucket)?.as_array()
}

/// The text of a case's `field`, if it has one.
fn text<'case>(case: &'case Value, field: &str) -> Option<&'case str> {
    case.get(field)?.as_str()
}

/// An outcome's kind as the corpus names it, with every reading it emits.
fn emitted(outcome: Outcome) -> (&'static str, Vec<(String, Edtf)>) {
    match outcome {
        Outcome::Normalized(n) => ("normalized", vec![(n.edtf, n.value)]),
        Outcome::Ambiguous(offered) => (
            "ambiguous",
            offered
                .interpretations
                .into_iter()
                .map(|i| (i.edtf, i.value))
                .collect(),
        ),
        Outcome::NoMatch { reason: _ } => ("no match", Vec::new()),
    }
}

#[test]
fn agreements_match_python_edtf() {
    let corpus = fixture().expect("the fixture is JSON");
    for case in entries(&corpus, "agreements").expect("agreements is an array") {
        let input = text(case, "input").expect("input");
        let expected = text(case, "edtf").expect("edtf");
        let outcome = normalize(input);
        assert!(
            matches!(&outcome, Outcome::Normalized(n) if n.edtf == expected),
            "agreement broken for {input:?}: expected Normalized({expected}), got {outcome:?}"
        );
    }
}

#[test]
fn shared_no_match_cases() {
    let corpus = fixture().expect("the fixture is JSON");
    for case in entries(&corpus, "agreements_no_match").expect("agreements_no_match is an array") {
        let input = text(case, "input").expect("input");
        assert!(
            matches!(normalize(input), Outcome::NoMatch { reason: _ }),
            "expected NoMatch for {input:?}"
        );
    }
}

#[test]
fn divergences_produce_our_documented_output() {
    let corpus = fixture().expect("the fixture is JSON");
    for case in entries(&corpus, "divergences").expect("divergences is an array") {
        let input = text(case, "input").expect("input");
        let kind = text(case, "ours_kind").expect("ours_kind");
        // Every divergence must cite its N-decision.
        assert!(
            text(case, "decision").is_some_and(|decision| decision.starts_with('N')),
            "divergence {input:?} must cite an N-decision"
        );
        // One reading is recorded as `ours`, several as
        // `ours_interpretations`.
        let ours: Vec<&str> = if kind == "ambiguous" {
            entries(case, "ours_interpretations")
                .expect("ours_interpretations")
                .iter()
                .map(|reading| reading.as_str().expect("interpretation string"))
                .collect()
        } else {
            vec![text(case, "ours").expect("ours")]
        };
        let (got_kind, readings) = emitted(normalize(input));
        let got: Vec<&str> = readings.iter().map(|reading| reading.0.as_str()).collect();
        assert_eq!(
            (got_kind, &got),
            (kind, &ours),
            "divergence drifted for {input:?}"
        );
        if kind == "normalized" {
            // The whole point of diverging: our output differs from theirs.
            let theirs = text(case, "theirs").expect("theirs");
            assert_ne!(got, [theirs], "{input:?} no longer diverges");
        }
    }
}

#[test]
fn not_adopted_behaviors_stay_no_match() {
    let corpus = fixture().expect("the fixture is JSON");
    for case in entries(&corpus, "not_adopted").expect("not_adopted is an array") {
        let input = text(case, "input").expect("input");
        assert!(
            text(case, "ism").is_some_and(|ism| !ism.is_empty()),
            "not_adopted {input:?} must document the ism"
        );
        assert!(
            matches!(normalize(input), Outcome::NoMatch { reason: _ }),
            "expected NoMatch for {input:?} (python-edtf: {:?})",
            text(case, "theirs")
        );
    }
}

#[test]
fn every_normalized_or_ambiguous_output_parses_in_core() {
    // Belt and braces over the whole corpus: anything we emit must parse.
    let corpus = fixture().expect("the fixture is JSON");
    for bucket in ["agreements", "divergences"] {
        for case in entries(&corpus, bucket).expect("the bucket is an array") {
            let input = text(case, "input").expect("input");
            let (_, readings) = emitted(normalize(input));
            for (edtf, value) in readings {
                assert_eq!(
                    Edtf::parse(&edtf),
                    Ok(value),
                    "{input:?} emitted {edtf:?}, which core must read as its value"
                );
            }
        }
    }
}

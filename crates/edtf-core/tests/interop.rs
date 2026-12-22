// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Interop cross-check against the test suites of the reference
//! implementations the ecosystem runs: edtf.js (`LoC`'s de facto reference)
//! and python-edtf. Rules, same as the `LoC` corpus: ISO 8601-2:2019 Annex A
//! wins on any disagreement; every divergence is a D-decision in
//! docs/spec-notes.md (D3, D5, D6, D15, D17, D21, D22); implementation
//! extensions are recorded as must-rejects, not adopted.

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

use std::{fs, io};

use edtf_core::Edtf;
use serde_json::Value;

/// The reference implementations' corpus.
///
/// # Errors
///
/// The file cannot be read or is not JSON.
fn corpus() -> io::Result<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/interop/reference-impl-corpus.json"
    );
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

/// The implementations a case comes from, joined for a failure message.
fn sources(case: &Value) -> String {
    case.get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("+")
}

/// Accepted by the reference implementations and by us: parse at the
/// ISO-derived level and survive a canonical round trip.
#[test]
fn shared_accepts_parse_at_iso_level_and_round_trip() {
    let corpus = corpus().expect("the interop corpus reads");
    for case in corpus
        .get("accepts")
        .and_then(Value::as_array)
        .expect("accepts is an array")
    {
        let edtf = case
            .get("edtf")
            .and_then(Value::as_str)
            .expect("edtf field");
        let want = case
            .get("our_level")
            .and_then(Value::as_u64)
            .expect("our_level field");
        let src = sources(case);

        let parsed = Edtf::parse(edtf);
        assert_eq!(
            parsed.as_ref().map(|value| u64::from(value.level())),
            Ok(want),
            "wrong level for interop example {edtf:?} ({src})"
        );
        let reparsed = parsed
            .clone()
            .and_then(|value| Edtf::parse(&value.to_string()));
        assert_eq!(reparsed, parsed, "round trip changed meaning for {edtf:?}");
    }
}

/// Rejected by the reference implementations and by ISO: stay rejected.
#[test]
fn shared_rejects_stay_rejected() {
    let corpus = corpus().expect("the interop corpus reads");
    for case in corpus
        .get("rejects")
        .and_then(Value::as_array)
        .expect("rejects is an array")
    {
        let edtf = case
            .get("edtf")
            .and_then(Value::as_str)
            .expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} should be rejected ({}, {})",
            sources(case),
            case.get("reason").and_then(Value::as_str).unwrap_or("")
        );
    }
}

/// Accepted by a reference implementation but not by ISO Annex A: each is a
/// named implementation-ism and must stay rejected here.
#[test]
fn implementation_isms_must_reject() {
    let corpus = corpus().expect("the interop corpus reads");
    for case in corpus
        .get("must_reject")
        .and_then(Value::as_array)
        .expect("must_reject is an array")
    {
        let edtf = case
            .get("edtf")
            .and_then(Value::as_str)
            .expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} is a {} extension and must be rejected: {}",
            sources(case),
            case.get("ism").and_then(Value::as_str).unwrap_or("")
        );
    }
}

/// Rejected by a reference implementation but accepted here with ISO
/// backing: the direct-evidence divergences, each tied to a D-decision.
#[test]
fn documented_divergences_parse_at_their_level() {
    let corpus = corpus().expect("the interop corpus reads");
    for case in corpus
        .get("we_accept_they_reject")
        .and_then(Value::as_array)
        .expect("we_accept_they_reject is an array")
    {
        let edtf = case
            .get("edtf")
            .and_then(Value::as_str)
            .expect("edtf field");
        let want = case
            .get("our_level")
            .and_then(Value::as_u64)
            .expect("our_level field");
        let decision = case.get("decision").and_then(Value::as_str).unwrap_or("");

        assert_eq!(
            Edtf::parse(edtf).map(|value| u64::from(value.level())),
            Ok(want),
            "wrong level for divergence case {edtf:?} ({decision})"
        );
    }
}

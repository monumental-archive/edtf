// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Interop cross-check against the test suites of the reference
//! implementations the ecosystem runs: edtf.js (`LoC`'s de facto reference)
//! and python-edtf. Rules, same as the `LoC` corpus: ISO 8601-2:2019 Annex A
//! wins on any disagreement; every divergence is a D-decision in
//! docs/spec-notes.md (D3, D5, D6, D17, D21, D22) or cites the clause that
//! decides it (ISO 8601-1 4.3.13, a time shift); implementation extensions
//! are recorded as must-rejects, not adopted.

#[path = "support/corpus.rs"]
pub mod corpus;

use corpus::{cases, fixture, text};
use edtf_core::Edtf;
use serde_json::Value;

/// The corpus this file checks, under `tests/fixtures`.
const CORPUS: &str = "interop/reference-impl-corpus.json";

/// The implementations a case comes from, joined for a failure message.
fn sources(case: &Value) -> String {
    cases(case, "sources")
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
    let corpus = fixture(CORPUS).expect("the interop corpus reads");
    for case in cases(&corpus, "accepts").expect("accepts is an array") {
        let edtf = text(case, "edtf").expect("edtf field");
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
    let corpus = fixture(CORPUS).expect("the interop corpus reads");
    for case in cases(&corpus, "rejects").expect("rejects is an array") {
        let edtf = text(case, "edtf").expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} should be rejected ({}, {})",
            sources(case),
            text(case, "reason").unwrap_or("")
        );
    }
}

/// Accepted by a reference implementation but not by ISO Annex A: each is a
/// named implementation-ism and must stay rejected here.
#[test]
fn implementation_isms_must_reject() {
    let corpus = fixture(CORPUS).expect("the interop corpus reads");
    for case in cases(&corpus, "must_reject").expect("must_reject is an array") {
        let edtf = text(case, "edtf").expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} is a {} extension and must be rejected: {}",
            sources(case),
            text(case, "ism").unwrap_or("")
        );
    }
}

/// Rejected by a reference implementation but accepted here with ISO
/// backing: the direct-evidence divergences, each tied to a D-decision or to
/// the clause that decides it.
#[test]
fn documented_divergences_parse_at_their_level() {
    let corpus = fixture(CORPUS).expect("the interop corpus reads");
    for case in cases(&corpus, "we_accept_they_reject").expect("we_accept_they_reject is an array")
    {
        let edtf = text(case, "edtf").expect("edtf field");
        let want = case
            .get("our_level")
            .and_then(Value::as_u64)
            .expect("our_level field");
        let decision = text(case, "decision").unwrap_or("");

        assert_eq!(
            Edtf::parse(edtf).map(|value| u64::from(value.level())),
            Ok(want),
            "wrong level for divergence case {edtf:?} ({decision})"
        );
    }
}

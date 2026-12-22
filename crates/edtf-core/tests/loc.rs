// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Interop cross-check against every example on the Library of Congress
//! EDTF specification page (loc.gov/standards/datetime) — the original that
//! the ISO 8601-2:2019 profile codifies. Where `LoC` and ISO disagree, ISO
//! Annex A wins; divergences are recorded in docs/spec-notes.md (D19, D20)
//! and as `our_level` overrides in the fixture.

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

#[path = "support/corpus.rs"]
pub mod corpus;

use corpus::{cases, fixture, text};
use edtf_core::Edtf;

/// The corpus this file checks, under `tests/fixtures`.
const CORPUS: &str = "loc/loc-edtf-examples.json";

#[test]
fn loc_examples_parse_at_their_level_and_round_trip() {
    let corpus = fixture(CORPUS).expect("the LoC corpus reads");
    for case in cases(&corpus, "examples").expect("examples is an array") {
        let edtf = text(case, "edtf").expect("edtf field");
        let feature = text(case, "feature").unwrap_or("");
        // ISO-derived level; falls back to LoC's own level when they agree.
        let want = ["our_level", "level"]
            .into_iter()
            .find_map(|field| case.get(field)?.as_u64())
            .expect("level field");

        let parsed = Edtf::parse(edtf);
        assert_eq!(
            parsed.as_ref().map(|value| u64::from(value.level())),
            Ok(want),
            "wrong level for LoC example {edtf:?} ({feature})"
        );
        let reparsed = parsed
            .clone()
            .and_then(|value| Edtf::parse(&value.to_string()));
        assert_eq!(reparsed, parsed, "round trip changed meaning for {edtf:?}");
    }
}

#[test]
fn loc_invalid_cases_reject() {
    let corpus = fixture(CORPUS).expect("the LoC corpus reads");
    for case in cases(&corpus, "invalid").expect("invalid is an array") {
        let edtf = text(case, "edtf").expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} should be rejected ({})",
            text(case, "feature").unwrap_or("")
        );
    }
}

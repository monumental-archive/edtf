// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Conformance tests against the legacy corpus (built from every ISO 8601-2
//! Annex A example + adversarial cases). The corpus is the cross-check
//! oracle; docs/spec-notes.md is the authority on any disagreement.

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

#[path = "support/corpus.rs"]
pub mod corpus;

use corpus::{cases, fixture, text};
use edtf_core::Edtf;

/// The corpus this file checks, under `tests/fixtures`.
const CORPUS: &str = "legacy/edtf-conformance-corpus.json";

#[test]
fn corpus_valid_cases_parse_at_expected_level() {
    let corpus = fixture(CORPUS).expect("the conformance corpus reads");
    for (section, want_level) in [("level0", 0_u8), ("level1", 1), ("level2", 2)] {
        for case in cases(&corpus, section).expect("section is an array") {
            let edtf = text(case, "edtf").expect("edtf field");
            assert_eq!(
                Edtf::parse(edtf).map(|parsed| parsed.level()),
                Ok(want_level),
                "{edtf:?} should be valid at {section} ({})",
                text(case, "note").unwrap_or("")
            );
        }
    }
}

#[test]
fn corpus_invalid_cases_reject() {
    let corpus = fixture(CORPUS).expect("the conformance corpus reads");
    for case in cases(&corpus, "invalid").expect("invalid is an array") {
        let edtf = text(case, "edtf").expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} should be rejected ({})",
            text(case, "note").unwrap_or("")
        );
    }
}

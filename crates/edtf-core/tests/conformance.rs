// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Conformance tests against the legacy corpus (built from every ISO 8601-2
//! Annex A example + adversarial cases). The corpus is the cross-check
//! oracle; docs/spec-notes.md is the authority on any disagreement.

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

use std::{fs, io};

use edtf_core::Edtf;
use serde_json::Value;

/// The legacy corpus.
///
/// # Errors
///
/// The file cannot be read or is not JSON.
fn corpus() -> io::Result<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/legacy/edtf-conformance-corpus.json"
    );
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[test]
fn corpus_valid_cases_parse_at_expected_level() {
    let corpus = corpus().expect("the conformance corpus reads");
    for (section, want_level) in [("level0", 0_u8), ("level1", 1), ("level2", 2)] {
        for case in corpus
            .get(section)
            .and_then(Value::as_array)
            .expect("section is an array")
        {
            let edtf = case
                .get("edtf")
                .and_then(Value::as_str)
                .expect("edtf field");
            assert_eq!(
                Edtf::parse(edtf).map(|parsed| parsed.level()),
                Ok(want_level),
                "{edtf:?} should be valid at {section} ({})",
                case.get("note").and_then(Value::as_str).unwrap_or("")
            );
        }
    }
}

#[test]
fn corpus_invalid_cases_reject() {
    let corpus = corpus().expect("the conformance corpus reads");
    for case in corpus
        .get("invalid")
        .and_then(Value::as_array)
        .expect("invalid is an array")
    {
        let edtf = case
            .get("edtf")
            .and_then(Value::as_str)
            .expect("edtf field");
        assert!(
            Edtf::parse(edtf).is_err(),
            "{edtf:?} should be rejected ({})",
            case.get("note").and_then(Value::as_str).unwrap_or("")
        );
    }
}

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

use std::{fs, io};

use edtf_core::Edtf;
use serde_json::Value;

/// The Library of Congress corpus.
///
/// # Errors
///
/// The file cannot be read or is not JSON.
fn corpus() -> io::Result<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/loc/loc-edtf-examples.json"
    );
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[test]
fn loc_examples_parse_at_their_level_and_round_trip() {
    let corpus = corpus().expect("the LoC corpus reads");
    for case in corpus
        .get("examples")
        .and_then(Value::as_array)
        .expect("examples is an array")
    {
        let edtf = case
            .get("edtf")
            .and_then(Value::as_str)
            .expect("edtf field");
        let feature = case.get("feature").and_then(Value::as_str).unwrap_or("");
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
    let corpus = corpus().expect("the LoC corpus reads");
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
            case.get("feature").and_then(Value::as_str).unwrap_or("")
        );
    }
}

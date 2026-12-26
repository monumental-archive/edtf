// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The record of the normaliser's outputs: what it reads, in each language,
//! from every natural-language input the fixtures define (#412).
//!
//! An output is public API (README, "Stability"), so a changed line of
//! `normalize.snapshot.jsonl` is a break. `normalize-refused.jsonl` is
//! checked the same way and promises nothing.
//!
//! Run with `EDTF_WRITE_OUTPUTS=1` and this test is also the writer.

extern crate alloc;

#[path = "../../edtf-core/tests/support/corpus.rs"]
pub mod corpus;
#[path = "../../edtf-core/tests/support/record.rs"]
pub mod record;
#[path = "../../edtf-core/tests/support/seeds.rs"]
pub mod seeds;

use alloc::collections::BTreeSet;
use std::path::Path;

use edtf_normalize::{Language, Note, Options, Outcome, normalize_with};
use record::{Generated, differences, repository, rewriting, write};
use seeds::prose_inputs;
use serde::Serialize;

/// Each language and the tag the wasm and CLI options give it.
const LANGUAGES: [(&str, Language); 2] = [("en", Language::English), ("ru", Language::Russian)];

/// The readings of one input in one language.
#[derive(Serialize)]
struct ReadLine<'input> {
    /// The language's tag.
    lang: &'static str,
    /// The prose.
    input: &'input str,
    /// One reading for a plain answer, several for an ambiguous one.
    out: Vec<Entry>,
}

/// One reading, as every surface prints it.
#[derive(Serialize)]
struct Entry {
    /// Its canonical EDTF.
    edtf: String,
    /// Its conformance level.
    level: u8,
    /// Which reading it is, printed only where there are several.
    #[serde(skip_serializing_if = "Option::is_none")]
    reading: Option<String>,
    /// Its notes, in order.
    notes: Vec<NoteCode>,
}

/// One note, as every surface prints it but for its message, which any
/// release may reword.
#[derive(Serialize)]
struct NoteCode {
    /// Its name.
    name: &'static str,
    /// The N-decision it cites, if any.
    decision: Option<&'static str>,
}

/// One input a language refuses.
#[derive(Serialize)]
struct RefusedLine<'input> {
    /// The language's tag.
    lang: &'static str,
    /// The prose.
    input: &'input str,
    /// The reason's name.
    reason: &'static str,
}

/// Notes as the record writes them, in their order.
fn note_codes(notes: &[Note]) -> Vec<NoteCode> {
    notes
        .iter()
        .map(|note| NoteCode {
            name: note.name(),
            decision: note.decision(),
        })
        .collect()
}

/// Both generated files, from `inputs`.
///
/// # Errors
///
/// A line does not serialise.
fn generated(inputs: &BTreeSet<String>) -> serde_json::Result<[Generated; 2]> {
    let mut read = Vec::new();
    let mut refused = Vec::new();
    for (lang, language) in LANGUAGES {
        let mut options = Options::default();
        options.language = language;
        for input in inputs {
            let out = match normalize_with(input, options) {
                Outcome::Normalized(only) => vec![Entry {
                    edtf: only.edtf,
                    level: only.value.level(),
                    reading: None,
                    notes: note_codes(&only.notes),
                }],
                Outcome::Ambiguous(offered) => offered
                    .interpretations
                    .into_iter()
                    .map(|one| Entry {
                        edtf: one.edtf,
                        level: one.value.level(),
                        reading: Some(one.reading),
                        notes: note_codes(&one.notes),
                    })
                    .collect(),
                Outcome::NoMatch { reason } => {
                    refused.push(RefusedLine {
                        lang,
                        input,
                        reason: reason.name(),
                    });
                    continue;
                }
            };
            read.push(ReadLine { lang, input, out });
        }
    }
    Ok([
        Generated::jsonl("tests/fixtures/outputs/normalize.snapshot.jsonl", read)?,
        Generated::jsonl("tests/fixtures/outputs/normalize-refused.jsonl", refused)?,
    ])
}

#[test]
fn the_committed_record_is_what_the_normaliser_returns() {
    let files = generated(&prose_inputs().expect("the fixture reads")).expect("the record builds");
    if rewriting() {
        write(&repository(), &files).expect("the record is writable");
    }
    let report = differences(&repository(), &files).expect("the record is readable");
    assert!(report.is_empty(), "{report}");
}

#[test]
fn a_fixture_input_with_no_line_fails_the_check() {
    let mut inputs = prose_inputs().expect("the fixture reads");
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("normalize-outputs-without-a-line");
    write(&root, &generated(&inputs).expect("the record builds"))
        .expect("the scratch record is writable");
    assert_eq!(
        differences(&root, &generated(&inputs).expect("the record builds"))
            .expect("the scratch record is readable"),
        ""
    );
    for (added, line) in [
        (
            "circa 1492",
            r#"+ {"lang":"en","input":"circa 1492","out":[{"edtf":"1492~","level":1,"notes":[]}]}"#,
        ),
        (
            "no idea",
            r#"+ {"lang":"en","input":"no idea","reason":"outOfGrammar"}"#,
        ),
    ] {
        assert!(
            inputs.insert(added.to_owned()),
            "{added} is a fixture input"
        );
        let report = differences(&root, &generated(&inputs).expect("the record builds"))
            .expect("the scratch record is readable");
        assert!(report.contains(line), "{report}");
    }
}

#[test]
fn an_added_input_rewrites_no_line() {
    let inputs = prose_inputs().expect("the fixture reads");
    let before = generated(&inputs).expect("the record builds");
    for added in ["circa 1492", "no idea"] {
        let mut more = inputs.clone();
        assert!(more.insert(added.to_owned()), "{added} is a fixture input");
        let after = generated(&more).expect("the record builds");
        assert_ne!(before, after, "{added} adds lines");
        for (old, new) in before.iter().zip(&after) {
            assert!(old.is_kept_by(new), "{added} rewrote a line");
        }
    }
}

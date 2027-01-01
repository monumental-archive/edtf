// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The parser is compared with the reference reader of ISO 8601-2:2019
//! Annex A (`edtf_oracle`) on texts drawn three ways: written by the reader
//! from each of its rules, those after a few edits, and any text at all. The
//! `roundtrip` fuzz target drives the same comparison.

#[path = "support/departures.rs"]
pub mod departures;

use departures::{DEPARTURES, observe};
use edtf_oracle::{Rule, characters, compare, rules, write};
use proptest::{collection::vec, prelude::*, sample::select, test_runner::TestCaseResult};

/// The parser and the reader agree on `text`, save where the parser is
/// known to depart.
///
/// # Errors
///
/// What they disagree on.
fn agree(text: &str) -> TestCaseResult {
    compare(&observe(text, &DEPARTURES)).map_err(TestCaseError::fail)
}

/// A rule of the reader, and the choices that write a text with it.
fn written() -> impl Strategy<Value = (&'static Rule, Vec<u8>)> {
    (
        select(rules().collect::<Vec<_>>()),
        vec(any::<u8>(), 0..256),
    )
}

/// An edit of a text: the place, how many characters go there, and the
/// character that comes, if one does.
type Edit = (prop::sample::Index, usize, Option<char>);

/// One to three edits over the characters of the grammar. Each takes a
/// character out, puts one in, or puts one for another.
fn edits() -> impl Strategy<Value = Vec<Edit>> {
    let character = select(characters().into_iter().collect::<Vec<_>>());
    let edit = (
        any::<prop::sample::Index>(),
        prop_oneof![Just((1, false)), Just((0, true)), Just((1, true)),],
        character,
    )
        .prop_map(|(place, (taken, puts), put)| (place, taken, puts.then_some(put)));
    vec(edit, 1..=3)
}

/// `text` after `edits`.
fn edited(text: &str, edits: &[Edit]) -> String {
    let mut characters: Vec<char> = text.chars().collect();
    for (at, taken, put) in edits {
        let start = at.index(characters.len().saturating_add(1));
        let end = start.saturating_add(*taken).min(characters.len());
        characters.splice(start..end, *put);
    }
    characters.into_iter().collect()
}

proptest! {
    #[test]
    fn parser_and_reader_agree_on_written_texts((rule, choices) in written()) {
        agree(&write(rule, &choices))?;
    }

    #[test]
    fn parser_and_reader_agree_on_edited_texts(
        (rule, choices) in written(),
        edits in edits(),
    ) {
        agree(&edited(&write(rule, &choices), &edits))?;
    }

    #[test]
    fn parser_and_reader_agree_on_any_text(text in any::<String>()) {
        agree(&text)?;
    }
}

/// An entry says what the parser answers today, and goes when that is what
/// the standard says: its witness is compared without any entry, where the
/// two disagree, and with its own alone, where they agree.
#[test]
fn every_departure_still_departs() {
    for departure in DEPARTURES {
        let (witness, issue) = (departure.witness, departure.issue);
        assert!(
            compare(&observe(witness, &[])).is_err(),
            "the parser and the reader agree on {witness:?}: take the entry of {issue} out"
        );
        assert_eq!(
            compare(&observe(witness, &[departure])),
            Ok(()),
            "the entry of {issue} does not say what the parser answers for {witness:?}"
        );
    }
}

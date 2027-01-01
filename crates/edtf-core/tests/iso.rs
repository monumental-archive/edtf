// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The parser is compared with the reference reader of ISO 8601-2:2019
//! Annex A (`edtf_oracle`) on ISO's own examples, which the reader's tests
//! hold it to, and on texts drawn three ways: written by the reader from each
//! of its rules, those after a few edits, and any text at all. The
//! `roundtrip` fuzz target drives the same comparison.

#[path = "support/corpus.rs"]
pub mod corpus;
#[path = "support/departures.rs"]
pub mod departures;

use corpus::{cases, fixture, text};
use departures::{DEPARTURES, observe};
use edtf_oracle::{Rule, characters, compare, rules, write};
use proptest::{collection::vec, prelude::*, sample::select, test_runner::TestCaseResult};

/// The parser and the reader agree on `drawn`, save where the parser is
/// known to depart.
///
/// # Errors
///
/// What they disagree on.
fn agree(drawn: &str) -> TestCaseResult {
    compare(&observe(drawn, &DEPARTURES)).map_err(TestCaseError::fail)
}

/// A rule of the reader, and the choices that write a text with it.
fn a_rule() -> impl Strategy<Value = (&'static Rule, Vec<u8>)> {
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

/// `written` after `edits`.
fn edited(written: &str, edits: &[Edit]) -> String {
    let mut characters: Vec<char> = written.chars().collect();
    for (at, taken, put) in edits {
        let start = at.index(characters.len().saturating_add(1));
        let end = start.saturating_add(*taken).min(characters.len());
        characters.splice(start..end, *put);
    }
    characters.into_iter().collect()
}

proptest! {
    #[test]
    fn parser_and_reader_agree_on_written_texts((rule, choices) in a_rule()) {
        agree(&write(rule, &choices))?;
    }

    #[test]
    fn parser_and_reader_agree_on_edited_texts(
        (rule, choices) in a_rule(),
        edits in edits(),
    ) {
        agree(&edited(&write(rule, &choices), &edits))?;
    }

    #[test]
    fn parser_and_reader_agree_on_any_text(drawn in any::<String>()) {
        agree(&drawn)?;
    }
}

/// Every example, those the profile leaves out among them.
#[test]
fn parser_and_reader_agree_on_every_example() {
    let examples = fixture("iso/examples.json").expect("the examples read");
    for list in ["examples", "excluded"] {
        for case in cases(&examples, list).expect("the fixture has the list") {
            let example = text(case, "edtf").expect("edtf field");
            assert_eq!(compare(&observe(example, &DEPARTURES)), Ok(()), "{list}");
        }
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

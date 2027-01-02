// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The record of the normaliser's outputs: what it reads from prose, and
//! under which options (#412, #525).
//!
//! The inputs are every row of every language's tables
//! ([`table_inputs`]), what no table yields
//! (`tests/fixtures/natlang/normalize-inputs.json`), and the python-edtf
//! corpus read in every language. The tables are private, so the check is a
//! module of the crate and not an integration test.
//!
//! An output is public API (README, "Stability"), so a changed line of
//! `normalize.snapshot.jsonl` is a break. `normalize-refused.jsonl` is
//! checked the same way and promises nothing.
//!
//! Run with `EDTF_WRITE_OUTPUTS=1` and this test is also the writer.

#[path = "../../edtf-core/tests/support/corpus.rs"]
pub mod corpus;
#[path = "../../edtf-core/tests/support/record.rs"]
pub mod record;
#[path = "../../edtf-core/tests/support/seeds.rs"]
pub mod seeds;

use alloc::{borrow::ToOwned as _, collections::BTreeSet, string::String, vec, vec::Vec};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::{
    Century, Language, NoMatchReason, Note, NumericOrder, Options, Outcome, normalize_with,
    properties::{LANGUAGES, RowInputs, table_inputs},
};
use corpus::{at, fixture};
use record::{Generated, differences, repository, rewriting, write};
use seeds::prose_inputs;

/// The tag the wasm and CLI options give a language.
const fn tag(language: Language) -> &'static str {
    match language {
        Language::English => "en",
        Language::Russian => "ru",
    }
}

/// The options of a line, by the wasm binding's names. An option at its
/// default is left out, and so is an `options` with none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choices {
    /// [`Options::numeric_order`].
    #[serde(skip_serializing_if = "Option::is_none")]
    numeric_order: Option<Order>,
    /// [`Options::default_century`], by its first year.
    #[serde(skip_serializing_if = "Option::is_none")]
    default_century: Option<u16>,
}

/// A [`NumericOrder`], by the wasm binding's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Order {
    /// `dayFirst`.
    DayFirst,
    /// `monthFirst`.
    MonthFirst,
}

/// One input of the record.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Input {
    /// The language it is read in.
    language: Language,
    /// The prose.
    prose: String,
    /// The options it is read under, but for the language.
    choices: Choices,
}

impl Input {
    /// `prose` in `language`, under the default options.
    fn plain(language: Language, prose: &str) -> Self {
        Self {
            language,
            prose: prose.to_owned(),
            choices: Choices::default(),
        }
    }

    /// What the normaliser returns for it.
    fn outcome(&self) -> Outcome {
        let options = Options {
            language: self.language,
            numeric_order: self.choices.numeric_order.map(|order| match order {
                Order::DayFirst => NumericOrder::DayFirst,
                Order::MonthFirst => NumericOrder::MonthFirst,
            }),
            default_century: self
                .choices
                .default_century
                .map(|year| Century::new(year).expect("the first year of a century")),
        };
        normalize_with(&self.prose, options)
    }
}

/// `normalize-inputs.json`.
#[derive(Deserialize)]
struct Listed {
    /// What no table yields.
    inputs: Vec<ListedInput>,
}

/// One input of `normalize-inputs.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListedInput {
    /// The language's tag.
    language: String,
    /// The prose.
    input: String,
    /// The options, where they are not the defaults.
    #[serde(default)]
    options: Choices,
}

/// Every input of the record.
///
/// # Errors
///
/// A fixture cannot be read or does not have its known shape.
fn inputs() -> io::Result<Vec<Input>> {
    let corpus = prose_inputs()?;
    let mut all = Vec::new();
    for language in LANGUAGES {
        all.extend(corpus.iter().map(|prose| Input::plain(language, prose)));
        for row in table_inputs(language) {
            all.extend(row.inputs.iter().map(|prose| Input::plain(language, prose)));
        }
    }
    let listed: Listed = serde_json::from_value(fixture("natlang/normalize-inputs.json")?)?;
    for one in listed.inputs {
        let language = LANGUAGES
            .into_iter()
            .find(|&language| tag(language) == one.language)
            .ok_or_else(|| io::Error::other(one.language))?;
        all.push(Input {
            language,
            prose: one.input,
            choices: one.options,
        });
    }
    Ok(all)
}

/// The readings of one input in one language.
#[derive(Serialize)]
struct ReadLine<'input> {
    /// The language's tag.
    lang: &'static str,
    /// The prose.
    input: &'input str,
    /// The options, printed only where one is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<Choices>,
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
    /// The options, printed only where one is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<Choices>,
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

/// The lines of the two files, for `inputs`.
fn lines(inputs: &[Input]) -> (Vec<ReadLine<'_>>, Vec<RefusedLine<'_>>) {
    let mut read = Vec::new();
    let mut refused = Vec::new();
    for one in inputs {
        let lang = tag(one.language);
        let input = one.prose.as_str();
        let options = (one.choices != Choices::default()).then_some(one.choices);
        let out = match one.outcome() {
            Outcome::Normalized(only) => vec![Entry {
                edtf: only.edtf,
                level: only.value.level(),
                reading: None,
                notes: note_codes(&only.notes),
            }],
            Outcome::Ambiguous(offered) => offered
                .interpretations
                .into_iter()
                .map(|reading| Entry {
                    edtf: reading.edtf,
                    level: reading.value.level(),
                    reading: Some(reading.reading),
                    notes: note_codes(&reading.notes),
                })
                .collect(),
            Outcome::NoMatch { reason } => {
                refused.push(RefusedLine {
                    lang,
                    input,
                    options,
                    reason: reason.name(),
                });
                continue;
            }
        };
        read.push(ReadLine {
            lang,
            input,
            options,
            out,
        });
    }
    (read, refused)
}

/// Both generated files, from `inputs`.
///
/// # Errors
///
/// A line does not serialise.
fn generated(inputs: &[Input]) -> serde_json::Result<[Generated; 2]> {
    let (read, refused) = lines(inputs);
    Ok([
        Generated::jsonl("tests/fixtures/outputs/normalize.snapshot.jsonl", read)?,
        Generated::jsonl("tests/fixtures/outputs/normalize-refused.jsonl", refused)?,
    ])
}

/// An input no fixture or table holds, and the line it adds.
const ADDED: [(&str, &str); 2] = [
    (
        "circa 1492",
        r#"+ {"lang":"en","input":"circa 1492","out":[{"edtf":"1492~","level":1,"notes":[]}]}"#,
    ),
    (
        "no idea",
        r#"+ {"lang":"en","input":"no idea","reason":"outOfGrammar"}"#,
    ),
];

#[test]
fn the_committed_record_is_what_the_normaliser_returns() {
    let files = generated(&inputs().expect("the fixtures read")).expect("the record builds");
    if rewriting() {
        write(&repository(), &files).expect("the record is writable");
    }
    let report = differences(&repository(), &files).expect("the record is readable");
    assert!(report.is_empty(), "{report}");
}

#[test]
fn an_input_with_no_line_fails_the_check() {
    for (added, line) in ADDED {
        let mut more = inputs().expect("the fixtures read");
        more.push(Input::plain(Language::English, added));
        let files = generated(&more).expect("the record builds");
        let report = differences(&repository(), &files).expect("the record is readable");
        assert!(report.contains(line), "{report}");
    }
}

#[test]
fn an_added_input_rewrites_no_line() {
    let inputs = inputs().expect("the fixtures read");
    let before = generated(&inputs).expect("the record builds");
    for (added, _) in ADDED {
        let mut more = inputs.clone();
        more.push(Input::plain(Language::English, added));
        let after = generated(&more).expect("the record builds");
        assert_ne!(before, after, "{added} adds lines");
        for (old, new) in before.iter().zip(&after) {
            assert!(old.is_kept_by(new), "{added} rewrote a line");
        }
    }
}

/// Every variant of an enum. The list is also an exhaustive match, so a new
/// variant does not compile until it is listed.
macro_rules! every {
    ($name:ident: $($variant:ident),+ $(,)?) => {{
        const _: fn($name) = |one| match one {
            $($name::$variant)|+ => (),
        };
        [$($name::$variant),+]
    }};
}

#[test]
fn every_note_is_in_the_record() {
    let inputs = inputs().expect("the fixtures read");
    let (read, _) = lines(&inputs);
    let recorded: BTreeSet<&str> = read
        .iter()
        .flat_map(|line| &line.out)
        .flat_map(|entry| &entry.notes)
        .map(|note| note.name)
        .collect();
    let every = every!(Note:
        AlreadyValidEdtf,
        CenturyPart,
        ModifierDropped,
        CenturyMask,
        BcCentury,
        AstronomicalYear,
        ElidedEndYear,
        NumericUnambiguous,
        NumericResolvedByOption,
        NumericResolvedByLocale,
        NumericOrderIrrelevant,
        NumericOrderAmbiguous,
        DecadeAmbiguity,
        DefaultCenturyApplied,
        SeasonCode,
        BeforeAfter,
        MissingYearMasked,
        QualifierDistributed,
        OrAlternatives,
        AndMembers,
        SeasonRangeCollision,
        RomanCentury,
        DecadeOfCentury,
        EndpointYearDistributed,
        CrossYearSeason,
        EdtfLettersNormalized,
        EraDistributed,
    );
    assert_eq!(recorded, every.map(Note::name).into());
}

#[test]
fn every_refusal_reason_is_in_the_record() {
    let inputs = inputs().expect("the fixtures read");
    let (_, refused) = lines(&inputs);
    let recorded: BTreeSet<&str> = refused.iter().map(|line| line.reason).collect();
    let every = every!(NoMatchReason:
        OutOfGrammar,
        ExplicitNoDate,
        ImpossibleDate,
        TooManyReadings,
    );
    assert_eq!(recorded, every.map(NoMatchReason::name).into());
}

#[test]
fn every_table_row_is_in_the_record() {
    let every = inputs().expect("the fixtures read");
    let (read, refused) = lines(&every);
    let undated = NoMatchReason::ExplicitNoDate.name();
    let recorded: BTreeSet<(&str, &str)> = read
        .iter()
        .map(|line| (line.lang, line.input))
        .chain(
            refused
                .iter()
                .filter(|line| line.reason == undated)
                .map(|line| (line.lang, line.input)),
        )
        .collect();
    let mut missing = Vec::new();
    for language in LANGUAGES {
        let lang = tag(language);
        for RowInputs { row, inputs } in table_inputs(language) {
            if inputs.is_empty() {
                missing.push(format!("{lang} {row:?} has no input"));
            }
            for input in &inputs {
                if !row.split(' ').all(|word| input.contains(word)) {
                    missing.push(format!("{lang} {row:?} is not in {input:?}"));
                }
                if !recorded.contains(&(lang, input)) {
                    missing.push(format!("{lang} {row:?}: {input:?} is not read"));
                }
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn every_option_is_in_the_record() {
    let inputs = inputs().expect("the fixtures read");
    let (read, _) = lines(&inputs);
    let set: Vec<Choices> = read.iter().filter_map(|line| line.options).collect();
    for order in [Order::DayFirst, Order::MonthFirst] {
        assert!(
            set.iter().any(|one| one.numeric_order == Some(order)),
            "{order:?}"
        );
    }
    assert!(set.iter().any(|one| one.default_century.is_some()));
}

/// The inputs `mise run audit:speed` times are a fixed sample of the
/// record's (#517), and the audit needs every release to read them.
#[test]
fn every_speed_input_is_a_recorded_input() {
    let inputs = inputs().expect("the fixtures read");
    let (read, _) = lines(&inputs);
    for language in LANGUAGES {
        let lang = tag(language);
        let recorded: BTreeSet<&str> = read
            .iter()
            .filter(|line| line.lang == lang && line.options.is_none())
            .map(|line| line.input)
            .collect();
        let path = repository().join(format!("tests/fixtures/speed/prose-{lang}.txt"));
        let sample = fs::read_to_string(&path)
            .map_err(at(&path))
            .expect("the sample reads");
        let timed: BTreeSet<&str> = sample.lines().collect();
        let unrecorded: Vec<&&str> = timed.difference(&recorded).collect();
        assert!(
            unrecorded.is_empty(),
            "{} holds inputs the record does not: {unrecorded:?}",
            path.display()
        );
    }
}

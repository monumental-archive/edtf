// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The record of core's outputs: what each function returns for every EDTF
//! string the fixtures define (#412) and for every qualification of a date
//! (#662).
//!
//! An output is public API (README, "Stability"), so a changed line of a
//! `*.snapshot.jsonl` file is a break. `core-refused.jsonl` is checked the
//! same way and promises nothing. The same run writes the extension's copy,
//! `crates/edtf-postgres/tests/outputs.sql`.
//!
//! Run with `EDTF_WRITE_OUTPUTS=1` and this test is also the writer.

extern crate alloc;

#[path = "support/corpus.rs"]
pub mod corpus;
#[path = "support/record.rs"]
pub mod record;
#[path = "support/seeds.rs"]
pub mod seeds;

use alloc::collections::BTreeSet;
use core::{error::Error, slice};
use std::path::Path;

use edtf_core::{Bound, BoundDate, Edtf, ParseError, Relation, ValueError, level};
use record::{Generated, differences, repository, rewriting, write};
use seeds::edtf_inputs;
use serde::Serialize;
use serde_json::Value;

/// What every accepted input is related to: each shape a bound can take.
const ANCHORS: [&str; 9] = [
    "1985",
    "1985-04",
    "1985-04-12",
    "198X",
    "1985~",
    "1984/1986",
    "1985/..",
    "[1984,1986]",
    "-0500",
];

/// One function's output for one accepted input.
#[derive(Serialize)]
struct OutputLine<'input> {
    /// The EDTF string.
    input: &'input str,
    /// `canonical`, `level`, `min` or `max`.
    #[serde(rename = "fn")]
    function: &'static str,
    /// What the function returned, a string, an integer or null.
    out: Value,
}

/// The relation of one accepted input to one anchor.
#[derive(Serialize)]
struct RelationLine<'input> {
    /// The accepted input.
    a: &'input str,
    /// The anchor.
    b: &'static str,
    /// What it returned.
    out: Modalities,
}

/// Each relation's modality, in the order wasm's `relation` prints them.
#[derive(Serialize)]
struct Modalities {
    /// Of [`Relation::Before`].
    before: &'static str,
    /// Of [`Relation::After`].
    after: &'static str,
    /// Of [`Relation::Overlaps`].
    overlaps: &'static str,
    /// Of [`Relation::Contains`].
    contains: &'static str,
    /// Of [`Relation::Within`].
    within: &'static str,
    /// Of [`Relation::Equal`].
    equal: &'static str,
}

/// One refused input.
#[derive(Serialize)]
struct RefusedLine<'input> {
    /// The string that is not EDTF.
    input: &'input str,
    /// Core's error text.
    error: String,
}

/// A bound as every surface prints it, `None` for an unknown one.
fn bound_text(bound: Bound) -> Option<String> {
    match bound {
        Bound::NegativeInfinity => Some(String::from("-infinity")),
        Bound::PositiveInfinity => Some(String::from("infinity")),
        Bound::Unknown => None,
        Bound::Date(day) => Some(day.to_string()),
    }
}

/// The four lines of one accepted input.
fn output_lines<'input>(input: &'input str, value: &Edtf) -> [OutputLine<'input>; 4] {
    let bounds = value.bounds();
    [
        ("canonical", Value::from(value.to_string())),
        ("level", Value::from(level(input))),
        ("min", Value::from(bound_text(bounds.earliest))),
        ("max", Value::from(bound_text(bounds.latest))),
    ]
    .map(|(function, out)| OutputLine {
        input,
        function,
        out,
    })
}

/// The line of one accepted input against each anchor.
///
/// # Errors
///
/// An anchor is not EDTF.
fn relation_lines<'input>(
    input: &'input str,
    value: &Edtf,
) -> Result<Vec<RelationLine<'input>>, ParseError> {
    ANCHORS
        .into_iter()
        .map(|anchor| {
            let relations = value.relation(&Edtf::parse(anchor)?);
            let word = |relation| relations.modality(relation).as_str();
            Ok(RelationLine {
                a: input,
                b: anchor,
                out: Modalities {
                    before: word(Relation::Before),
                    after: word(Relation::After),
                    overlaps: word(Relation::Overlaps),
                    contains: word(Relation::Contains),
                    within: word(Relation::Within),
                    equal: word(Relation::Equal),
                },
            })
        })
        .collect()
}

/// `text` as an SQL string literal.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The days Postgres's `date` holds, and how it spells a bound.
struct PostgresDates {
    /// 4714-11-24 BC.
    first: BoundDate,
    /// 5874897-12-31.
    last: BoundDate,
}

impl PostgresDates {
    /// The range Postgres documents.
    ///
    /// # Errors
    ///
    /// Core refuses one of the two days.
    fn new() -> Result<Self, ValueError> {
        Ok(Self {
            first: BoundDate::new(-4713, 11, 24)?,
            last: BoundDate::new(5_874_897, 12, 31)?,
        })
    }

    /// The text of `bound` cast to `date` and back, or `None` for NULL.
    /// Written from the year, month and day, so it shares nothing with the
    /// extension, which converts a day count.
    fn text(&self, bound: Bound) -> Option<String> {
        let day = match bound {
            Bound::Unknown => return None,
            Bound::NegativeInfinity => return Some(String::from("-infinity")),
            Bound::PositiveInfinity => return Some(String::from("infinity")),
            Bound::Date(day) => day,
        };
        Some(if day < self.first {
            String::from("-infinity")
        } else if day > self.last {
            String::from("infinity")
        } else if day.year() <= 0 {
            // Astronomical year 0 is 1 BC.
            let year = day.year().abs_diff(1);
            format!("{year:04}-{:02}-{:02} BC", day.month(), day.day())
        } else {
            format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day())
        })
    }

    /// The condition that `function` returns `bound` for the SQL literal
    /// `input`.
    fn condition(&self, function: &str, input: &str, bound: Bound) -> String {
        self.text(bound).map_or_else(
            || format!("{function}({input}) IS NULL"),
            |text| format!("{function}({input})::text = {}", quoted(&text)),
        )
    }

    /// The assertion that the extension returns core's outputs for `input`.
    fn assertion(&self, input: &str, value: &Edtf) -> String {
        let literal = quoted(input);
        let bounds = value.bounds();
        let conditions = [
            format!("edtf_valid({literal})"),
            format!("edtf_canonical({literal}) = {}", quoted(&value.to_string())),
            level(input).map_or_else(
                || format!("edtf_level({literal}) IS NULL"),
                |level| format!("edtf_level({literal}) = {level}"),
            ),
            self.condition("edtf_min", &literal, bounds.earliest),
            self.condition("edtf_max", &literal, bounds.latest),
        ];
        format!(
            "    ASSERT {},\n        {literal};\n",
            conditions.join("\n        AND ")
        )
    }
}

/// Every generated file, from `inputs`.
///
/// # Errors
///
/// An anchor or an end of Postgres's range is refused, or a line does not
/// serialise.
fn generated(inputs: &BTreeSet<String>) -> Result<[Generated; 4], Box<dyn Error>> {
    let mut outputs = Vec::new();
    let mut relations = Vec::new();
    let mut refused = Vec::new();
    let mut accepted_sql = Vec::new();
    let mut refused_sql = Vec::new();
    let dates = PostgresDates::new()?;
    for input in inputs {
        match Edtf::parse(input) {
            Ok(value) => {
                outputs.extend(output_lines(input, &value));
                relations.extend(relation_lines(input, &value)?);
                accepted_sql.push(dates.assertion(input, &value));
            }
            Err(error) => {
                refused.push(RefusedLine {
                    input,
                    error: error.to_string(),
                });
                let literal = quoted(input);
                refused_sql.push(format!(
                    "    ASSERT NOT edtf_valid({literal}), {literal};\n"
                ));
            }
        }
    }
    Ok([
        Generated::jsonl("tests/fixtures/outputs/core.snapshot.jsonl", outputs)?,
        Generated::jsonl("tests/fixtures/outputs/relation.snapshot.jsonl", relations)?,
        Generated::jsonl("tests/fixtures/outputs/core-refused.jsonl", refused)?,
        Generated::new(
            "crates/edtf-postgres/tests/outputs.sql",
            format!(
                "-- Generated by crates/edtf-core/tests/outputs.rs from the outputs\n\
                 -- record: do not edit. EDTF_WRITE_OUTPUTS=1 rewrites it.\n\
                 --\n\
                 -- One ASSERT an input, its message the input. The extension's\n\
                 -- shared_corpus runs this file after corpus.sql, which says why asserts\n\
                 -- are turned on by a function call.\n\
                 SELECT set_config('plpgsql.check_asserts', 'on', false);\n\
                 \n\
                 DO $outputs$\n\
                 BEGIN\n\
                 {}\n{}\
                 END\n\
                 $outputs$;\n",
                accepted_sql.concat(),
                refused_sql.concat(),
            ),
        ),
    ])
}

#[test]
fn the_committed_record_is_what_core_returns() {
    let files = generated(&edtf_inputs().expect("the fixtures read")).expect("the record builds");
    if rewriting() {
        write(&repository(), &files).expect("the record is writable");
    }
    let report = differences(&repository(), &files).expect("the record is readable");
    assert!(report.is_empty(), "{report}");
}

#[test]
fn every_rule_of_the_reader_is_in_the_record() {
    let inputs = edtf_inputs().expect("the fixtures read");
    let readings: Vec<_> = inputs
        .iter()
        .filter(|input| Edtf::parse(input).is_ok())
        .filter_map(|input| edtf_oracle::read(input))
        .collect();
    let unused: Vec<_> = edtf_oracle::rules()
        .filter(|rule| {
            readings
                .iter()
                .all(|reading| reading.read_by(rule).next().is_none())
        })
        .map(|rule| rule.name)
        .collect();
    assert!(
        unused.is_empty(),
        "no accepted input of the record uses {unused:?}"
    );
}

#[test]
fn a_fixture_input_with_no_line_fails_the_check() {
    let mut inputs = edtf_inputs().expect("the fixtures read");
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("outputs-without-a-line");
    write(&root, &generated(&inputs).expect("the record builds"))
        .expect("the scratch record is writable");
    assert_eq!(
        differences(&root, &generated(&inputs).expect("the record builds"))
            .expect("the scratch record is readable"),
        ""
    );
    for (added, line) in [
        (
            "1492-10-12",
            r#"+ {"input":"1492-10-12","fn":"canonical","out":"1492-10-12"}"#,
        ),
        (
            "1492-02-30",
            r#"+ {"input":"1492-02-30","error":"invalid EDTF at offset 8: day is out of range for the month"}"#,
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
    let inputs = edtf_inputs().expect("the fixtures read");
    let before = generated(&inputs).expect("the record builds");
    for added in ["1492-10-12", "1492-02-30"] {
        let mut more = inputs.clone();
        assert!(more.insert(added.to_owned()), "{added} is a fixture input");
        let after = generated(&more).expect("the record builds");
        assert_ne!(before, after, "{added} adds lines");
        for (old, new) in before.iter().zip(&after) {
            assert!(old.is_kept_by(new), "{added} rewrote a line");
        }
    }
}

#[test]
fn a_changed_or_moved_line_fails_the_check() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("outputs-changed");
    let file = |text: &str| Generated::new("record", text.to_owned());
    write(&root, &[file("one\ntwo\n")]).expect("the scratch record is writable");
    for (text, finding) in [
        ("one\nother\n", "\n- two\n+ other\nremedy: "),
        (
            "two\none\n",
            "\nthe same lines, in another order or number\nremedy: ",
        ),
    ] {
        let made = file(text);
        let report =
            differences(&root, slice::from_ref(&made)).expect("the scratch record is readable");
        assert!(report.contains(finding), "{report}");
        assert!(!file("one\ntwo\n").is_kept_by(&made), "{text:?}");
    }
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The reader answers for ISO's own examples what the standard says of them:
//! `tests/fixtures/iso/examples.json`.

extern crate alloc;

use alloc::collections::BTreeSet;
use std::{fs, io, path::Path};

use edtf_oracle::{Ground, Rule, read, rules};
use serde_json::Value;

/// Every entry of A.4, A.5 and A.6, and the clause it cites.
const ENTRIES: [(&str, &str); 41] = [
    ("A.4.2", "8601-1 5.2.2.1 b"),
    ("A.4.2", "8601-1 5.2.2.2 a"),
    ("A.4.2", "8601-1 5.2.2.2 b"),
    ("A.4.3", "a"),
    ("A.4.3", "b"),
    ("A.4.3", "c"),
    ("A.4.3", "d"),
    ("A.4.4", "8601-1 5.5.1 a"),
    ("A.5.2", "4.7.2"),
    ("A.5.2", "4.4.1.2 a"),
    ("A.5.3", "4.8.3 a"),
    ("A.5.4", "8.4.1 a"),
    ("A.5.4", "8.4.2 a"),
    ("A.5.4", "8.4.2 b"),
    ("A.5.5", "9.2.1.1 a"),
    ("A.5.5", "9.2.1.1 b"),
    ("A.5.5", "9.2.1.2 a"),
    ("A.5.5", "9.2.1.2 c 1"),
    ("A.5.5", "9.2.1.2 c 2"),
    ("A.5.6", "10.2 a"),
    ("A.5.6", "10.2 b"),
    ("A.5.6", "10.2 c"),
    ("A.5.6", "10.2 d"),
    ("A.5.6", "10.3.2"),
    ("A.6.2", "4.7.3"),
    ("A.6.3", "4.7.4 a"),
    ("A.6.3", "4.7.4 b"),
    ("A.6.3", "4.7.4 c"),
    ("A.6.4", "4.8.3 b"),
    ("A.6.5", "6.1"),
    ("A.6.5", "6.2"),
    ("A.6.5", "6.3 a"),
    ("A.6.5", "6.3 b"),
    ("A.6.5", "6.3 c"),
    ("A.6.5", "6.3 d"),
    ("A.6.6", "8.4.4 b"),
    ("A.6.6", "8.4.4 c"),
    ("A.6.6", "8.4.5"),
    ("A.6.6", "10.3.3"),
    ("A.6.6", "10.6"),
    ("A.6.7", "9.2.2"),
];

/// A row of the fixture.
struct Row {
    /// The example.
    edtf: String,
    /// The clause that prints it.
    clause: String,
    /// The level of an example that is EDTF.
    level: Option<u64>,
    /// The name of the rule that reads it, or the ground it is refused on.
    reason: String,
}

/// The rows of the fixture under `list`, whose reason is in `reason`.
///
/// # Errors
///
/// The fixture cannot be read or does not have its known shape.
fn rows(list: &str, reason: &str) -> io::Result<Vec<Row>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/iso/examples.json");
    let fixture: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let row = |case: &Value| {
        let text = |field| Some(case.get(field)?.as_str()?.to_owned());
        Some(Row {
            edtf: text("edtf")?,
            clause: text("clause")?,
            level: case.get("level").and_then(Value::as_u64),
            reason: text(reason)?,
        })
    };
    fixture
        .get(list)
        .and_then(Value::as_array)
        .and_then(|cases| cases.iter().map(row).collect())
        .ok_or_else(|| io::Error::other(format!("no list {list} of examples with a {reason}")))
}

/// The entry of Annex A a rule is of, if it is of one.
const fn entry(rule: &Rule) -> Option<(&'static str, &'static str)> {
    match rule.ground {
        Ground::Annex { entry, clause } => Some((entry, clause)),
        Ground::Clause(_) | Ground::Decision(_) => None,
    }
}

#[test]
fn every_annex_a_entry_has_a_rule_and_an_example() {
    let entries = BTreeSet::from(ENTRIES);
    let ruled: BTreeSet<_> = rules().filter_map(entry).collect();
    assert_eq!(ruled, entries, "the entries the rules are of");
    // The example is the entry's own: Annex A prints it there.
    let mut shown = BTreeSet::new();
    for row in rows("examples", "rule").expect("the fixture reads") {
        let own = rules()
            .filter(|rule| rule.name == row.reason)
            .filter_map(entry)
            .filter(|(of, _)| *of == row.clause);
        shown.extend(own);
    }
    assert_eq!(shown, entries, "the entries Annex A's examples are of");
}

#[test]
fn every_example_is_read_by_its_clause() {
    for row in rows("examples", "rule").expect("the fixture reads") {
        let reading = read(&row.edtf).expect(&row.edtf);
        let level = Some(u64::from(reading.level()));
        assert_eq!(level, row.level, "the level of {:?}", row.edtf);
        let rule = rules()
            .find(|rule| rule.name == row.reason)
            .expect(&row.reason);
        assert!(
            reading.read_by(rule).next().is_some(),
            "{:?} is not read by {}: {reading:?}",
            row.edtf,
            row.reason
        );
    }
}

#[test]
fn every_excluded_example_is_refused() {
    for row in rows("excluded", "ground").expect("the fixture reads") {
        let reading = read(&row.edtf);
        assert!(
            reading.is_none(),
            "{:?} of {} is read, though {}",
            row.edtf,
            row.clause,
            row.reason
        );
    }
}

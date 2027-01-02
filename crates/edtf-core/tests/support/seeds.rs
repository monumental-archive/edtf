// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The seeds of the fuzz corpus and the inputs of the outputs record.
//!
//! They are what the fixtures define, and every qualification of a date. The
//! including module declares `corpus` beside this one, and its crate
//! `extern crate alloc`.

use alloc::{borrow::ToOwned as _, collections::BTreeSet, format, string::String, vec};
use std::io;

use serde_json::Value;

use super::corpus::{cases, fixture, text};

/// Every case's `field` in the named lists of a corpus.
///
/// # Errors
///
/// A list is missing, or one of its cases has no such text.
fn listed(corpus: &Value, lists: &[&str], field: &str) -> io::Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    for list in lists {
        let listed = cases(corpus, list)
            .ok_or_else(|| io::Error::other(format!("the corpus has no {list} array")))?;
        for case in listed {
            let value = text(case, field)
                .ok_or_else(|| io::Error::other(format!("a {list} case has no {field} text")))?;
            found.insert(value.to_owned());
        }
    }
    Ok(found)
}

/// The kept strings, under `tests/fixtures`: a sorted list, which says nothing
/// of what each one means or whether it is EDTF.
const KEPT: &str = "inputs/edtf-strings.json";

/// Every kept string and every one of the Library of Congress fixture, EDTF or
/// not.
///
/// # Errors
///
/// A fixture cannot be read or does not have its known shape.
pub fn edtf_strings() -> io::Result<BTreeSet<String>> {
    let mut found: BTreeSet<String> = serde_json::from_value(fixture(KEPT)?)
        .map_err(|err| io::Error::other(format!("{KEPT}: {err}")))?;
    let loc = fixture("loc/loc-edtf-examples.json")?;
    found.extend(listed(&loc, &["examples", "invalid"], "edtf")?);
    Ok(found)
}

/// Every example of ISO 8601 that is EDTF.
///
/// # Errors
///
/// The examples cannot be read or do not have their known shape.
fn iso_examples() -> io::Result<BTreeSet<String>> {
    listed(&fixture("iso/examples.json")?, &["examples"], "edtf")
}

/// Every qualification of a year, a year and month, and a complete date:
/// each component with nothing, `?`, `~` or `%` at its left, as ISO 8601-2
/// 8.4.5 writes a mark that is for its component alone.
///
/// Each meaning is written in this one way, whatever its canonical form is.
fn qualifications() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut dates = vec![String::new()];
    for (separator, digits) in [("", "2004"), ("-", "06"), ("-", "11")] {
        dates = dates
            .iter()
            .flat_map(|date| {
                ["", "?", "~", "%"].map(|mark| format!("{date}{separator}{mark}{digits}"))
            })
            .collect();
        found.extend(dates.iter().cloned());
    }
    found
}

/// Every input of core's outputs record, and every EDTF seed of the fuzz
/// corpus: [`edtf_strings`], ISO's own examples and every qualification of a
/// date.
///
/// # Errors
///
/// A fixture cannot be read or does not have its known shape.
pub fn edtf_inputs() -> io::Result<BTreeSet<String>> {
    let mut found = edtf_strings()?;
    found.extend(iso_examples()?);
    found.extend(qualifications());
    Ok(found)
}

/// Every input of the natural-language corpus, read or refused.
///
/// # Errors
///
/// The natural-language corpus cannot be read or lacks a list.
pub fn prose_inputs() -> io::Result<BTreeSet<String>> {
    let natlang = fixture("natlang/python-edtf-natlang.json")?;
    let lists = [
        "agreements",
        "agreements_no_match",
        "divergences",
        "not_adopted",
    ];
    listed(&natlang, &lists, "input")
}

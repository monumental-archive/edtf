// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The inputs the fixtures define: the seeds of the fuzz corpus and the
//! inputs of the outputs record. The including module declares `corpus`
//! beside this one, and its crate `extern crate alloc`.

use alloc::{borrow::ToOwned as _, collections::BTreeSet, string::String};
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

/// Every EDTF string of the legacy and Library of Congress fixtures, valid or
/// not.
///
/// # Errors
///
/// A fixture cannot be read or does not have its known shape.
pub fn edtf_strings() -> io::Result<BTreeSet<String>> {
    let conformance = fixture("legacy/edtf-conformance-corpus.json")?;
    let sections = conformance
        .as_object()
        .ok_or_else(|| io::Error::other("the conformance corpus is not an object"))?;
    // Non-array values are metadata keys, not case lists.
    let mut found: BTreeSet<String> = sections
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|case| text(case, "edtf"))
        .map(str::to_owned)
        .collect();

    let golden = fixture("legacy/edtf-golden.json")?;
    let snapshots = golden
        .as_object()
        .ok_or_else(|| io::Error::other("the golden snapshot is not an object"))?;
    found.extend(snapshots.keys().cloned());

    let loc = fixture("loc/loc-edtf-examples.json")?;
    found.extend(listed(&loc, &["examples", "invalid"], "edtf")?);
    Ok(found)
}

/// Every example of ISO 8601 that is EDTF. They are seeds of the fuzz corpus
/// and no input of the outputs record.
///
/// # Errors
///
/// The examples cannot be read or do not have their known shape.
pub fn iso_examples() -> io::Result<BTreeSet<String>> {
    listed(&fixture("iso/examples.json")?, &["examples"], "edtf")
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

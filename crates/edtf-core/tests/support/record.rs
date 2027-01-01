// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The outputs record: generated files that are committed, so that a
//! changed output is a changed line. The including module declares `corpus`
//! beside this one, and its crate `extern crate alloc`.

use alloc::{collections::BTreeSet, string::String, vec::Vec};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use super::corpus::at;

/// The command that rewrites the record, quoted in every failure.
const REMEDY: &str = "EDTF_WRITE_OUTPUTS=1 MISE_ENV=rust mise x -- cargo nextest run \
                      -p edtf-core -p edtf-normalize -E 'binary(outputs) + test(outputs::)'";

/// One generated file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    /// Its path from the repository root.
    path: &'static str,
    /// Its whole text.
    text: String,
}

impl Generated {
    /// The file at `path`, from the repository root, holding `text`.
    #[must_use = "this writes no file: `write` does, once it is given this one"]
    pub const fn new(path: &'static str, text: String) -> Self {
        Self { path, text }
    }

    /// A file of JSON objects, one a line, sorted.
    ///
    /// # Errors
    ///
    /// A line does not serialise.
    pub fn jsonl<I>(path: &'static str, lines: I) -> serde_json::Result<Self>
    where
        I: IntoIterator<Item: Serialize>,
    {
        let sorted = lines
            .into_iter()
            .map(|line| {
                let mut json = serde_json::to_string(&line)?;
                json.push('\n');
                Ok(json)
            })
            .collect::<serde_json::Result<BTreeSet<String>>>()?;
        Ok(Self::new(path, sorted.into_iter().collect()))
    }

    /// Whether every line of `self` stands in `later`, unchanged and in the
    /// same order.
    #[must_use = "a line that `later` lost is told by the `false` alone: nothing is asserted here"]
    pub fn is_kept_by(&self, later: &Self) -> bool {
        let mut lines = later.text.lines();
        self.text
            .lines()
            .all(|line| lines.any(|candidate| candidate == line))
    }

    /// How the file at `path` differs from this text, or `None` if it does
    /// not: `-` a line only the file holds, `+` one only this build makes.
    fn difference(&self, path: &Path) -> io::Result<Option<String>> {
        let held = match fs::read_to_string(path) {
            Ok(held) => held,
            Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(at(path)(err)),
        };
        if held == self.text {
            return Ok(None);
        }
        let before: BTreeSet<&str> = held.lines().collect();
        let after: BTreeSet<&str> = self.text.lines().collect();
        let mut report = format!("{} differs from this build's outputs:", self.path);
        for line in before.difference(&after) {
            report.push_str("\n- ");
            report.push_str(line);
        }
        for line in after.difference(&before) {
            report.push_str("\n+ ");
            report.push_str(line);
        }
        if before == after {
            report.push_str("\nthe same lines, in another order or number");
        }
        Ok(Some(report))
    }
}

/// The repository's root, where the committed record lives.
#[must_use = "this only joins the path: nothing is opened at it"]
pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Whether this run rewrites the record: `EDTF_WRITE_OUTPUTS=1`.
#[must_use = "this only reads the variable: the record is rewritten by `write`"]
pub fn rewriting() -> bool {
    env::var_os("EDTF_WRITE_OUTPUTS").is_some_and(|value| value == "1")
}

/// Write each file under `root`.
///
/// # Errors
///
/// A file or its directory cannot be written.
pub fn write(root: &Path, files: &[Generated]) -> io::Result<()> {
    for file in files {
        let path = root.join(file.path);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(at(dir))?;
        }
        fs::write(&path, &file.text).map_err(at(&path))?;
    }
    Ok(())
}

/// Hold the files under `root` to what this build makes. The verdict is
/// the text: empty when they agree, else every differing line and the
/// command that rewrites them.
///
/// # Errors
///
/// A file that exists cannot be read.
pub fn differences(root: &Path, files: &[Generated]) -> io::Result<String> {
    let mut reports = Vec::new();
    for file in files {
        reports.extend(file.difference(&root.join(file.path))?);
    }
    if !reports.is_empty() {
        reports.push(format!("remedy: {REMEDY}"));
    }
    Ok(reports.join("\n"))
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! How this crate's tests read the JSON corpora under `tests/fixtures`.

use std::{fs, io, path::Path};

use serde_json::Value;

/// Names `path` in an I/O error, which does not carry it itself.
pub(crate) fn at(path: &Path) -> impl Fn(io::Error) -> io::Error + use<'_> {
    move |err| io::Error::new(err.kind(), format!("{}: {err}", path.display()))
}

/// The corpus at `name`, a path under the repository's `tests/fixtures`.
///
/// # Errors
///
/// The file cannot be read or is not JSON; the error names it.
pub(crate) fn fixture(name: &str) -> io::Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name);
    let json = fs::read_to_string(&path).map_err(at(&path))?;
    serde_json::from_str(&json).map_err(|err| at(&path)(err.into()))
}

/// The cases listed under `list`, if the corpus has that list.
pub(crate) fn cases<'corpus>(corpus: &'corpus Value, list: &str) -> Option<&'corpus [Value]> {
    Some(corpus.get(list)?.as_array()?)
}

/// The text of a case's `field`, if it has one.
pub(crate) fn text<'case>(case: &'case Value, field: &str) -> Option<&'case str> {
    case.get(field)?.as_str()
}

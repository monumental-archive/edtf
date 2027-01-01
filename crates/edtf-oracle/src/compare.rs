// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The comparison of a parser with the reader: one pure check over what both
//! answered, which every engine that draws texts drives.

use alloc::{format, string::String};

/// What the parser and the reader answered for one text.
///
/// The reader's two answers are given, and not read here: a parser with known
/// departures is compared with what they make of the reader's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "the code that observes a parser builds one, and a field added has to be observed"
)]
pub struct Observation<'text> {
    /// The text.
    pub text: &'text str,
    /// The level of the text by the reader; `None` where it is refused.
    pub expected: Option<u8>,
    /// What the parser answered; `None` where it refused the text.
    pub parsed: Option<Accepted>,
}

/// What a parser answered for a text it accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "the code that observes a parser builds one, and a field added has to be observed"
)]
pub struct Accepted {
    /// The parser's level of the text.
    pub level: u8,
    /// The value's canonical form.
    pub canonical: String,
    /// The parser's level of the value.
    pub value_level: u8,
    /// The level of the canonical form by the reader; `None` where it is
    /// refused.
    pub expected_value_level: Option<u8>,
}

/// Compare the parser with the reader on one text: both accept it or both
/// refuse it, and where they accept it, the text and the value's canonical
/// form are each of one level.
///
/// # Errors
///
/// The first of those that does not hold, in words that name the text.
pub fn compare(seen: &Observation<'_>) -> Result<(), String> {
    let text = seen.text;
    let (level, accepted) = match (seen.expected, &seen.parsed) {
        (None, None) => return Ok(()),
        (Some(level), None) => {
            return Err(format!(
                "the parser refuses {text:?}, which Annex A reads at level {level}"
            ));
        }
        (None, Some(_)) => {
            return Err(format!(
                "the parser accepts {text:?}, which Annex A does not read"
            ));
        }
        (Some(level), Some(accepted)) => (level, accepted),
    };
    if accepted.level != level {
        return Err(format!(
            "the parser gives {text:?} level {}, and Annex A level {level}",
            accepted.level
        ));
    }
    if Some(accepted.value_level) != accepted.expected_value_level {
        return Err(format!(
            "the parser gives the value of {text:?} level {}, and Annex A gives its canonical form {:?} level {:?}",
            accepted.value_level, accepted.canonical, accepted.expected_value_level
        ));
    }
    Ok(())
}

/// [`compare`], for an engine whose failure is a panic.
///
/// # Panics
///
/// When the parser and the reader disagree.
pub fn check(seen: &Observation<'_>) {
    let verdict = compare(seen);
    assert!(verdict.is_ok(), "{}", verdict.err().unwrap_or_default());
}

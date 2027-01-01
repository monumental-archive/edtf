// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The summary of an outcome: what every surface prints for it.
//!
//! The CLI's `normalize` command and the wasm `normalize` export both
//! print this one [`Summary`], as they both print core's
//! [`edtf_core::Summary`] for a parsed expression. The words come from
//! [`NoMatchReason`] and [`Note`], which own them.
//!
//! [`NoMatchReason`]: crate::NoMatchReason

use alloc::{string::String, vec::Vec};

use crate::{Interpretation, Note, Outcome};

/// What a surface prints for one normalized input. Semantics and the
/// N-decision ids: `docs/normalize-notes.md`.
///
/// Built by [`Outcome::summary`]. Under the `serde` feature it serialises
/// to the JSON object the CLI's `normalize` command and the wasm
/// `normalize` export print, with these field names and the variant named
/// by `kind`: `"normalized"` | `"ambiguous"` | `"noMatch"`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(feature = "serde", serde(tag = "kind", rename_all = "camelCase"))]
#[non_exhaustive]
pub enum Summary {
    /// One deterministic answer.
    Normalized {
        /// Canonical EDTF, guaranteed valid.
        edtf: String,
        /// Its conformance level (0, 1 or 2).
        level: u8,
        /// Why the output looks the way it does.
        notes: Vec<NoteSummary>,
    },
    /// More than one plausible reading; the form should ask, not pick.
    Ambiguous {
        /// Every plausible reading, in table order.
        interpretations: Vec<InterpretationSummary>,
    },
    /// No answer.
    NoMatch {
        /// Why nothing was produced: [`NoMatchReason::name`].
        ///
        /// [`NoMatchReason::name`]: crate::NoMatchReason::name
        reason: &'static str,
        /// The governing N-decision: [`NoMatchReason::decision`].
        ///
        /// [`NoMatchReason::decision`]: crate::NoMatchReason::decision
        decision: &'static str,
    },
}

/// One reading of an ambiguous input.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[non_exhaustive]
pub struct InterpretationSummary {
    /// Canonical EDTF for this reading.
    pub edtf: String,
    /// Its conformance level (0, 1 or 2).
    pub level: u8,
    /// Which reading this is ("day-month-year", "century (19XX)", …).
    pub reading: String,
    /// Why this reading exists.
    pub notes: Vec<NoteSummary>,
}

/// One note: its name, the governing N-decision (or null) and a
/// human-readable message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[non_exhaustive]
pub struct NoteSummary {
    /// The note's stable code, e.g. "bcCentury": [`Note::name`].
    pub name: &'static str,
    /// N-decision id in `docs/normalize-notes.md`, e.g. "N3":
    /// [`Note::decision`].
    pub decision: Option<&'static str>,
    /// Short explanation of the mapping, which any release may reword:
    /// [`Note::message`].
    pub message: &'static str,
}

impl Outcome {
    /// The [`Summary`] of this outcome: what a surface prints for it.
    #[must_use = "this only gathers what a surface prints: nothing is printed here"]
    pub fn summary(&self) -> Summary {
        match self {
            Self::Normalized(normalized) => Summary::Normalized {
                edtf: normalized.edtf.clone(),
                level: normalized.value.level(),
                notes: note_summaries(&normalized.notes),
            },
            Self::Ambiguous(ambiguous) => Summary::Ambiguous {
                interpretations: ambiguous
                    .interpretations
                    .iter()
                    .map(interpretation_summary)
                    .collect(),
            },
            Self::NoMatch { reason } => Summary::NoMatch {
                reason: reason.name(),
                decision: reason.decision(),
            },
        }
    }
}

/// One reading as a surface prints it.
fn interpretation_summary(interpretation: &Interpretation) -> InterpretationSummary {
    InterpretationSummary {
        edtf: interpretation.edtf.clone(),
        level: interpretation.value.level(),
        reading: interpretation.reading.clone(),
        notes: note_summaries(&interpretation.notes),
    }
}

/// Notes as a surface prints them, in their order.
fn note_summaries(notes: &[Note]) -> Vec<NoteSummary> {
    notes
        .iter()
        .map(|note| NoteSummary {
            name: note.name(),
            decision: note.decision(),
            message: note.message(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::{NoMatchReason, normalize};

    /// The note a summary holds for `note`.
    fn noted(note: Note) -> NoteSummary {
        NoteSummary {
            name: note.name(),
            decision: note.decision(),
            message: note.message(),
        }
    }

    #[test]
    fn a_summary_holds_what_the_outcome_does() {
        assert_eq!(
            normalize("the 19th century").summary(),
            Summary::Normalized {
                edtf: String::from("18XX"),
                level: 1,
                notes: vec![noted(Note::CenturyMask)],
            }
        );
        assert_eq!(
            normalize("12/04/1985").summary(),
            Summary::Ambiguous {
                interpretations: vec![
                    InterpretationSummary {
                        edtf: String::from("1985-04-12"),
                        level: 0,
                        reading: String::from("day-month-year"),
                        notes: vec![noted(Note::NumericOrderAmbiguous)],
                    },
                    InterpretationSummary {
                        edtf: String::from("1985-12-04"),
                        level: 0,
                        reading: String::from("month-day-year"),
                        notes: vec![noted(Note::NumericOrderAmbiguous)],
                    },
                ],
            }
        );
        assert_eq!(
            normalize("unknown").summary(),
            Summary::NoMatch {
                reason: NoMatchReason::ExplicitNoDate.name(),
                decision: NoMatchReason::ExplicitNoDate.decision(),
            }
        );
    }

    /// The JSON both surfaces print, byte for byte.
    #[cfg(feature = "serde")]
    #[test]
    fn a_summary_serialises_to_the_json_the_surfaces_print() {
        for (input, json) in [
            (
                "1985~",
                r#"{"kind":"normalized","edtf":"1985~","level":1,"notes":[{"name":"alreadyValidEdtf","decision":null,"message":"input was already valid EDTF; canonicalized"}]}"#,
            ),
            (
                "12/04/1985",
                r#"{"kind":"ambiguous","interpretations":[{"edtf":"1985-04-12","level":0,"reading":"day-month-year","notes":[{"name":"numericOrderAmbiguous","decision":"N5","message":"day/month order unknowable from the input"}]},{"edtf":"1985-12-04","level":0,"reading":"month-day-year","notes":[{"name":"numericOrderAmbiguous","decision":"N5","message":"day/month order unknowable from the input"}]}]}"#,
            ),
            (
                "no idea",
                r#"{"kind":"noMatch","reason":"outOfGrammar","decision":"N11"}"#,
            ),
        ] {
            let printed = serde_json::to_string(&normalize(input).summary());
            assert_eq!(printed.expect("a summary serialises"), json, "{input}");
        }
    }
}

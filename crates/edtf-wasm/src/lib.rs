// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! WebAssembly bindings for [`edtf_core`] — the same validator the database
//! runs, compiled for JavaScript. The app imports this in place of edtf.js.
//!
//! Exported API (JS names):
//! - `isValid(input)` → `boolean`
//! - `level(input)` → `0 | 1 | 2 | -1` (-1 = invalid)
//! - `canonical(input)` → `string | undefined` (spec-preferred form)
//! - `parse(input)` → JSON string of a [`Summary`] or `undefined`
//! - `relation(a, b)` → JSON string of a [`RelationSummary`] or `undefined`
//! - `normalize(input, options?)` → JSON string of a [`NormalizeSummary`]
//!   (always returns; `{"kind":"noMatch"}` when the prose is outside the
//!   grammar). `options` is a JSON string: `{"language": "en"|"ru",
//!   "numericOrder": "dayFirst"|"monthFirst", "defaultCentury": 1900}` — all
//!   fields optional.

use edtf_core::{Edtf, Relation, Summary};
use edtf_normalize::{Century, Language, NumericOrder, Options, Outcome, normalize_with};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;

/// Build the [`Summary`] for an input, if it is valid EDTF.
#[must_use]
pub fn summarize(input: &str) -> Option<Summary> {
    Some(Edtf::parse(input).ok()?.summary())
}

/// The JSON shape `relation` returns.
///
/// The modality of each of the six coarsened Allen relations between the
/// two inputs, each `"impossible" | "possible" | "definite"`. Semantics:
/// `docs/spec-notes.md` D23 (possible-completions over bounds regions;
/// Unknown bounds are possible-everything, never definite).
#[derive(Debug, Serialize)]
#[non_exhaustive]
pub struct RelationSummary {
    /// A ends before B starts.
    pub before: &'static str,
    /// A starts after B ends.
    pub after: &'static str,
    /// Partial overlap on opposite sides.
    pub overlaps: &'static str,
    /// B lies within A without being equal.
    pub contains: &'static str,
    /// A lies within B without being equal.
    pub within: &'static str,
    /// A and B cover exactly the same days.
    pub equal: &'static str,
}

/// Build the [`RelationSummary`] for two inputs, if both are valid EDTF.
#[must_use]
pub fn relate(a: &str, b: &str) -> Option<RelationSummary> {
    let rel = Edtf::parse(a).ok()?.relation(&Edtf::parse(b).ok()?);
    let m = |r: Relation| rel.modality(r).as_str();
    Some(RelationSummary {
        before: m(Relation::Before),
        after: m(Relation::After),
        overlaps: m(Relation::Overlaps),
        contains: m(Relation::Contains),
        within: m(Relation::Within),
        equal: m(Relation::Equal),
    })
}

/// The JSON shape `normalize` returns, discriminated by `kind`:
/// `"normalized"` | `"ambiguous"` | `"noMatch"`. Semantics and the N-decision
/// ids inside notes: `docs/normalize-notes.md`.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum NormalizeSummary {
    /// One deterministic answer.
    #[serde(rename_all = "camelCase")]
    Normalized {
        /// Canonical EDTF, guaranteed valid.
        edtf: String,
        /// Its conformance level (0, 1 or 2).
        level: u8,
        /// Why the output looks the way it does.
        notes: Vec<NoteJson>,
    },
    /// More than one plausible reading; the form should ask, not pick.
    #[serde(rename_all = "camelCase")]
    Ambiguous {
        /// Every plausible reading, in table order.
        interpretations: Vec<InterpretationJson>,
    },
    /// No answer; `reason` is the triage discriminator:
    /// `"outOfGrammar"` (N11) | `"explicitNoDate"` (N12) |
    /// `"impossibleDate"` (N14) | `"tooManyReadings"` (N19).
    #[serde(rename_all = "camelCase")]
    NoMatch {
        /// Why nothing was produced.
        reason: &'static str,
        /// The governing N-decision in docs/normalize-notes.md.
        decision: &'static str,
    },
}

/// One note: the governing N-decision (or null) and a human-readable message.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NoteJson {
    /// N-decision id in docs/normalize-notes.md, e.g. "N3".
    pub decision: Option<&'static str>,
    /// Short explanation of the mapping.
    pub message: &'static str,
}

/// One reading of an ambiguous input.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct InterpretationJson {
    /// Canonical EDTF for this reading.
    pub edtf: String,
    /// Its conformance level.
    pub level: u8,
    /// Which reading this is ("day-month-year", "century (19XX)", …).
    pub reading: String,
    /// Why this reading exists.
    pub notes: Vec<NoteJson>,
}

/// JSON options accepted by `normalize` (all fields optional). Unknown keys
/// are rejected, matching the invalid-value behavior — a typo'd option must
/// never silently fall back to defaults.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct NormalizeOptionsJson {
    /// BCP-47-ish language tag selecting the table set ("en", "ru").
    language: Option<String>,
    /// How to read an ambiguous all-numeric date: `"dayFirst"` or
    /// `"monthFirst"` (N5).
    numeric_order: Option<String>,
    /// Century that resolves a bare decade ("the 80s"), named by its
    /// first year: a multiple of 100 from 0 to 9900, e.g. `1900` (N6).
    default_century: Option<u16>,
}

/// Decode the caller's JSON options object into normaliser [`Options`].
fn parse_options(options: Option<&str>) -> Option<Options> {
    let Some(raw) = options.filter(|s| !s.trim().is_empty()) else {
        return Some(Options::default());
    };
    let parsed: NormalizeOptionsJson = serde_json::from_str(raw).ok()?;
    let language = match parsed.language.as_deref() {
        None | Some("en") => Language::English,
        Some("ru") => Language::Russian,
        Some(_) => return None,
    };
    let numeric_order = match parsed.numeric_order.as_deref() {
        None => None,
        Some("dayFirst") => Some(NumericOrder::DayFirst),
        Some("monthFirst") => Some(NumericOrder::MonthFirst),
        Some(_) => return None,
    };
    // A value `Century` refuses is an option error (undefined to JS),
    // never a fabricated noMatch for in-grammar prose.
    let default_century = match parsed.default_century {
        None => None,
        Some(first_year) => Some(Century::new(first_year)?),
    };
    let mut resolved = Options::default();
    resolved.language = language;
    resolved.numeric_order = numeric_order;
    resolved.default_century = default_century;
    Some(resolved)
}

/// Render the normaliser's notes as the JSON surface's note objects.
fn notes_json(notes: &[edtf_normalize::Note]) -> Vec<NoteJson> {
    notes
        .iter()
        .map(|n| NoteJson {
            decision: n.decision(),
            message: n.message(),
        })
        .collect()
}

/// Build the [`NormalizeSummary`] for an input. `None` only for invalid
/// options JSON.
#[must_use]
pub fn normalize_summary(input: &str, options: Option<&str>) -> Option<NormalizeSummary> {
    let opts = parse_options(options)?;
    Some(match normalize_with(input, opts) {
        Outcome::Normalized(n) => NormalizeSummary::Normalized {
            level: n.value.level(),
            notes: notes_json(&n.notes),
            edtf: n.edtf,
        },
        Outcome::Ambiguous(a) => NormalizeSummary::Ambiguous {
            interpretations: a
                .interpretations
                .into_iter()
                .map(|i| InterpretationJson {
                    edtf: i.edtf,
                    level: i.value.level(),
                    reading: i.reading,
                    notes: notes_json(&i.notes),
                })
                .collect(),
        },
        Outcome::NoMatch { reason } => NormalizeSummary::NoMatch {
            reason: reason.name(),
            decision: reason.decision(),
        },
    })
}

/// Deterministic prose-date normalization ("1980s" → 198X) as a JSON string.
///
/// Always returns a value for valid options (a `noMatch` object with a
/// `reason` when nothing can be produced); `undefined` only for invalid
/// options — malformed JSON, unknown keys, or out-of-domain values. An
/// empty/whitespace options string means defaults. See [`NormalizeSummary`]
/// for the object shape.
#[wasm_bindgen]
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen passes JS strings owned, not as Option<&str>"
)]
pub fn normalize(input: &str, options: Option<String>) -> Option<String> {
    let summary = normalize_summary(input, options.as_deref())?;
    serde_json::to_string(&summary).ok()
}

/// True if `input` is valid EDTF (levels 0–2).
#[wasm_bindgen(js_name = isValid)]
#[must_use]
pub fn is_valid(input: &str) -> bool {
    edtf_core::is_valid(input)
}

/// Minimum conformance level of `input`: 0, 1 or 2; -1 if invalid.
#[wasm_bindgen]
pub fn level(input: &str) -> i32 {
    edtf_core::level(input).map_or(-1, i32::from)
}

/// The canonical (spec-preferred) form of `input`, or `undefined` if invalid.
#[wasm_bindgen]
#[must_use]
pub fn canonical(input: &str) -> Option<String> {
    Some(Edtf::parse(input).ok()?.to_string())
}

/// Full parse summary as a JSON string, or `undefined` if invalid.
/// See [`Summary`] for the object shape.
#[wasm_bindgen]
#[must_use]
pub fn parse(input: &str) -> Option<String> {
    let summary = summarize(input)?;
    serde_json::to_string(&summary).ok()
}

/// Three-valued temporal relation between `a` and `b` as a JSON string, or
/// `undefined` if either input is invalid. See [`RelationSummary`] for the
/// object shape.
#[wasm_bindgen]
#[must_use]
pub fn relation(a: &str, b: &str) -> Option<String> {
    serde_json::to_string(&relate(a, b)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_shape() {
        let s = summarize("2004-06~-11").expect("valid EDTF");
        assert_eq!(s.canonical, "2004-06~-11");
        assert_eq!(s.level, 2);
        assert_eq!(s.kind, "date");
        assert_eq!(s.precision, Some("day"));
        assert_eq!(s.earliest.as_deref(), Some("2004-06-11"));
        assert_eq!(s.latest.as_deref(), Some("2004-06-11"));
        assert!(s.approximate);
        assert!(!s.uncertain);
        assert!(!s.unspecified);
    }

    #[test]
    fn open_interval_summary() {
        let s = summarize("1985-04-12/..").expect("valid EDTF");
        assert_eq!(s.kind, "interval");
        assert_eq!(s.earliest.as_deref(), Some("1985-04-12"));
        assert_eq!(s.latest.as_deref(), Some("infinity"));
    }

    #[test]
    fn unknown_bound_is_null() {
        let s = summarize("1986-04/").expect("valid EDTF");
        assert_eq!(s.latest, None);
    }

    #[test]
    fn invalid_yields_none() {
        assert!(summarize("1985-02-30").is_none());
        assert_eq!(level("1985-02-30"), -1_i32);
        assert!(is_valid("1985-04-12"));
    }

    #[test]
    fn relation_shape() {
        let r = relate("1985~", "199X").expect("valid EDTF");
        assert_eq!(r.before, "definite");
        assert_eq!(r.after, "impossible");
        assert_eq!(r.equal, "impossible");
        let j = relation("198X", "1985").expect("valid EDTF");
        assert_eq!(
            j,
            "{\"before\":\"possible\",\"after\":\"possible\",\
                \"overlaps\":\"possible\",\"contains\":\"possible\",\
                \"within\":\"possible\",\"equal\":\"possible\"}"
        );
        assert!(relation("junk", "1985").is_none());
        assert!(relation("1985", "junk").is_none());
    }

    #[test]
    fn normalize_shapes() {
        let normalized = normalize("circa 1920", None).expect("valid options");
        assert!(
            normalized.contains("\"kind\":\"normalized\""),
            "{normalized}"
        );
        assert!(normalized.contains("\"edtf\":\"1920~\""), "{normalized}");
        assert!(normalized.contains("\"level\":1"), "{normalized}");

        let ambiguous = normalize("12/04/1985", None).expect("valid options");
        assert!(ambiguous.contains("\"kind\":\"ambiguous\""), "{ambiguous}");
        assert!(ambiguous.contains("\"1985-04-12\""), "{ambiguous}");
        assert!(ambiguous.contains("\"1985-12-04\""), "{ambiguous}");
        assert!(ambiguous.contains("\"decision\":\"N5\""), "{ambiguous}");

        let out_of_grammar = normalize("no idea", None).expect("valid options");
        assert_eq!(
            out_of_grammar,
            "{\"kind\":\"noMatch\",\"reason\":\"outOfGrammar\",\"decision\":\"N11\"}"
        );
        let no_date = normalize("unknown", None).expect("valid options");
        assert!(
            no_date.contains("\"reason\":\"explicitNoDate\""),
            "{no_date}"
        );
        assert!(no_date.contains("\"decision\":\"N12\""), "{no_date}");
        let impossible = normalize("30/02/1985", None).expect("valid options");
        assert!(
            impossible.contains("\"reason\":\"impossibleDate\""),
            "{impossible}"
        );
    }

    #[test]
    fn normalize_names_too_many_readings() {
        let seven = ["01/02/1985"; 7].join(" or ");
        assert_eq!(
            normalize(&seven, None).as_deref(),
            Some("{\"kind\":\"noMatch\",\"reason\":\"tooManyReadings\",\"decision\":\"N19\"}")
        );
    }

    #[test]
    fn normalize_options() {
        let ru = Some(String::from("{\"language\":\"ru\"}"));
        let russian = normalize("около 1920 г.", ru).expect("valid options");
        assert!(russian.contains("\"edtf\":\"1920~\""), "{russian}");

        let df = Some(String::from("{\"numericOrder\":\"dayFirst\"}"));
        let day_first = normalize("12/04/1985", df).expect("valid options");
        assert!(day_first.contains("\"kind\":\"normalized\""), "{day_first}");
        assert!(day_first.contains("\"edtf\":\"1985-04-12\""), "{day_first}");

        let dc = Some(String::from("{\"defaultCentury\":1900}"));
        let decade = normalize("the 80s", dc).expect("valid options");
        assert!(decade.contains("\"edtf\":\"198X\""), "{decade}");

        assert!(normalize("1985", Some(String::from("{\"language\":\"tlh\"}"))).is_none());
        assert!(normalize("1985", Some(String::from("not json"))).is_none());
        // A typo'd KEY must be an option error, not a silent default (a
        // misspelled "lang" would otherwise silently run English tables).
        assert!(normalize("около 1920", Some(String::from("{\"lang\":\"ru\"}"))).is_none());
    }

    #[test]
    fn summary_kinds_and_precisions() {
        let open_start = summarize("../1985").expect("valid EDTF");
        assert_eq!(open_start.earliest.as_deref(), Some("-infinity"));
        let datetime = summarize("1985-04-12T10:00:00Z").expect("valid EDTF");
        assert_eq!(datetime.kind, "datetime");
        assert_eq!(datetime.precision, Some("day"));
        let set = summarize("[1985,1987]").expect("valid EDTF");
        assert_eq!(set.kind, "set");
        assert_eq!(set.precision, None);
        for (input, precision) in [
            ("1985", "year"),
            ("1985-04", "month"),
            ("2001-21", "season"),
        ] {
            assert_eq!(
                summarize(input).expect("valid EDTF").precision,
                Some(precision)
            );
        }
    }

    #[test]
    fn month_first_option_and_invalid_order() {
        let mf = Some(String::from("{\"numericOrder\":\"monthFirst\"}"));
        let j = normalize("12/04/1985", mf).expect("valid options");
        assert!(j.contains("\"edtf\":\"1985-12-04\""), "{j}");
        // An out-of-domain value is an option error, never a noMatch.
        let bad = Some(String::from("{\"numericOrder\":\"yearFirst\"}"));
        assert!(normalize("12/04/1985", bad).is_none());
    }

    #[test]
    fn canonical_form() {
        assert_eq!(canonical("?2004-?06-?11").as_deref(), Some("2004-06-11?"));
        assert!(canonical("1985-02-30").is_none());
    }

    #[test]
    fn json_is_camel_case() {
        let j = parse("1985").expect("valid EDTF");
        assert!(j.contains("\"canonical\":\"1985\""));
        assert!(!j.contains("\"level\":1"), "1985 is level 0: {j}");
        assert!(j.contains("\"level\":0"));
    }

    #[test]
    fn valid_input_has_level_and_validity() {
        // A valid input reports its own level, never the invalid -1, and an
        // invalid one is not valid: each side of both exports is asserted.
        assert_eq!(level("1985"), 0_i32);
        assert_eq!(level("1985~"), 1_i32);
        assert_eq!(level("2004-06~-11"), 2_i32);
        assert!(!is_valid("1985-02-30"));
        assert!(!is_valid("junk"));
    }

    #[test]
    fn default_century_refuses_what_is_not_a_century() {
        // Only a century's first year is an option; anything else is an
        // option error, never a noMatch and never another century.
        for first_year in [0_u16, 1900, 9900] {
            let ok = Some(format!("{{\"defaultCentury\":{first_year}}}"));
            assert!(normalize("the 80s", ok).is_some(), "{first_year}");
        }
        for not_a_century in [1950_u16, 9999, 10000, 12000] {
            let bad = Some(format!("{{\"defaultCentury\":{not_a_century}}}"));
            assert!(normalize("the 80s", bad).is_none(), "{not_a_century}");
        }
    }
}

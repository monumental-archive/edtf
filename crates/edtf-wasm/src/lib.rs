// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! WebAssembly bindings for [`edtf_core`] — the same validator the database
//! runs, compiled for JavaScript. The app imports this in place of edtf.js.
//!
//! Exported API (JS names):
//! - `isValid(input)` → `boolean`
//! - `level(input)` → `0 | 1 | 2 | -1` (-1 = invalid), of the text given
//! - `canonical(input)` → `string | undefined` (spec-preferred form)
//! - `parse(input)` → JSON string of a [`Summary`] or `undefined`
//! - `relation(a, b)` → JSON string of a [`RelationSummary`] or `undefined`
//! - `normalize(input, options?)` → JSON string of an
//!   [`edtf_normalize::Summary`] (always returns; `{"kind":"noMatch"}` when
//!   the prose is outside the grammar). `options` is the text of a JSON
//!   object: `{"language": "en"|"ru", "numericOrder":
//!   "dayFirst"|"monthFirst", "defaultCentury": 1900}` — all fields
//!   optional, and a key whose value is `null` is a key not given. Any
//!   JSON that is not an object, an array or a bare `null` included, is an
//!   option error, and the result is `undefined`.
//!
//! What an export returns for an input an earlier release accepted is
//! public API: changing one is a major version ([Stability]).
//!
//! [Stability]: https://github.com/monumental-archive/edtf#stability

use core::fmt;

use edtf_core::{Edtf, Relation, Summary};
use edtf_normalize::{Century, Language, NumericOrder, Options, normalize_with};
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;

/// Build the [`Summary`] for an input, if it is valid EDTF.
#[must_use = "an input that is not EDTF is told by the `None` alone"]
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
#[must_use = "an input that is not EDTF is told by the `None` alone"]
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

/// The fields of the options object, all optional.
///
/// Read through [`OptionsObject`], since a derived reader takes an array
/// too. Unknown keys are rejected, matching the invalid-value behavior — a
/// typo'd option must never silently fall back to defaults.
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

/// The options document: a JSON object, and no other JSON value.
struct OptionsObject(NormalizeOptionsJson);

impl<'de> Deserialize<'de> for OptionsObject {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(OptionsObjectVisitor)
    }
}

/// Takes a map alone, and leaves its keys to [`NormalizeOptionsJson`].
struct OptionsObjectVisitor;

impl<'de> Visitor<'de> for OptionsObjectVisitor {
    type Value = OptionsObject;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object of options")
    }

    fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        NormalizeOptionsJson::deserialize(MapAccessDeserializer::new(map)).map(OptionsObject)
    }
}

/// Decode the caller's JSON options object into normaliser [`Options`].
fn parse_options(options: Option<&str>) -> Option<Options> {
    let Some(raw) = options.filter(|s| !s.trim().is_empty()) else {
        return Some(Options::default());
    };
    let OptionsObject(parsed) = serde_json::from_str(raw).ok()?;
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

/// Build the normaliser's [`Summary`](edtf_normalize::Summary) for an
/// input. `None` only for invalid options JSON.
#[must_use = "options that are refused are told by the `None` alone"]
pub fn normalize_summary(input: &str, options: Option<&str>) -> Option<edtf_normalize::Summary> {
    Some(normalize_with(input, parse_options(options)?).summary())
}

/// Deterministic prose-date normalization ("1980s" → 198X) as a JSON string.
///
/// Always returns a value for valid options (a `noMatch` object with a
/// `reason` when nothing can be produced); `undefined` only for invalid
/// options. They are a JSON object: malformed JSON, JSON that is not an
/// object (an array, a string, a number, `true`, `false`, `null`), unknown
/// or repeated keys and out-of-domain values are option errors. A key whose
/// value is `null` is a key not given, and an empty/whitespace options
/// string means defaults. See [`edtf_normalize::Summary`] for the object
/// shape.
#[wasm_bindgen]
#[must_use = "options that are refused are told by the `None` alone"]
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
#[must_use = "an input that is not EDTF is told by the `false` alone"]
pub fn is_valid(input: &str) -> bool {
    edtf_core::is_valid(input)
}

/// The conformance level of the text `input`: 0, 1 or 2; -1 if invalid.
///
/// It is the highest level among the features the text uses, as written. The
/// `level` that `parse` prints is of the value, which is that of its
/// canonical form: `?1985` is level 2, and its value, `1985?`, level 1.
#[wasm_bindgen]
#[must_use = "an input that is not EDTF is told by the `-1` alone"]
pub fn level(input: &str) -> i32 {
    edtf_core::level(input).map_or(-1, i32::from)
}

/// The canonical (spec-preferred) form of `input`, or `undefined` if invalid.
#[wasm_bindgen]
#[must_use = "the input stays as it is: its canonical form, or that it has none, is returned"]
pub fn canonical(input: &str) -> Option<String> {
    Some(Edtf::parse(input).ok()?.to_string())
}

/// Full parse summary as a JSON string, or `undefined` if invalid.
/// See [`Summary`] for the object shape.
#[wasm_bindgen]
#[must_use = "an input that is not EDTF is told by the `None` alone"]
pub fn parse(input: &str) -> Option<String> {
    let summary = summarize(input)?;
    serde_json::to_string(&summary).ok()
}

/// Three-valued temporal relation between `a` and `b` as a JSON string, or
/// `undefined` if either input is invalid. See [`RelationSummary`] for the
/// object shape.
#[wasm_bindgen]
#[must_use = "an input that is not EDTF is told by the `None` alone"]
pub fn relation(a: &str, b: &str) -> Option<String> {
    serde_json::to_string(&relate(a, b)?).ok()
}

#[cfg(test)]
mod tests {
    use edtf_normalize::NoteSummary;
    use serde_json::{Value, json};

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
        assert!(
            ambiguous.contains("{\"name\":\"numericOrderAmbiguous\",\"decision\":\"N5\""),
            "{ambiguous}"
        );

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
    fn normalize_options_are_a_json_object() {
        let read = |options: &str| normalize("12/04/1985", Some(options.to_owned()));
        for not_an_object in [
            "[\"ru\",\"dayFirst\",1900]",
            "[\"ru\"]",
            "[null,\"monthFirst\"]",
            "[]",
            "\"ru\"",
            "1900",
            "true",
            "false",
            "null",
        ] {
            assert_eq!(read(not_an_object), None, "{not_an_object}");
        }
        for object in [
            " {\"numericOrder\":\"monthFirst\",\"language\":\"ru\"} ",
            // A key whose value is null is a key not given.
            "{\"numericOrder\":\"monthFirst\",\"defaultCentury\":null}",
        ] {
            let month_first = read(object).expect("valid options");
            assert!(
                month_first.contains("\"edtf\":\"1985-12-04\""),
                "{object}: {month_first}"
            );
        }
        // Which of two equal keys is meant is not ours to guess.
        assert_eq!(read("{\"language\":\"en\",\"language\":\"ru\"}"), None);
    }

    #[test]
    fn options_reader_names_what_it_expects() {
        let error = serde_json::from_str::<OptionsObject>("[]")
            .err()
            .expect("an array is refused");
        assert_eq!(
            error.to_string(),
            "invalid type: sequence, expected a JSON object of options at line 1 column 0"
        );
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
        // The level is of the text, and the summary's of its value.
        assert_eq!(level("?1985"), 2_i32);
        assert_eq!(summarize("?1985").map(|summary| summary.level), Some(1));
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

    /// Every line of a file of the outputs record.
    fn record(text: &str) -> Vec<Value> {
        text.lines()
            .map(|line| serde_json::from_str(line).expect("a line is JSON"))
            .collect()
    }

    /// The text of a line's `field`.
    fn field<'line>(line: &'line Value, field: &str) -> &'line str {
        line.get(field)
            .and_then(Value::as_str)
            .expect("the field is text")
    }

    #[test]
    fn summaries_agree_with_the_outputs_record() {
        for line in record(include_str!(
            "../../../tests/fixtures/outputs/core.snapshot.jsonl"
        )) {
            let summary = summarize(field(&line, "input")).expect("valid EDTF");
            let out = match field(&line, "fn") {
                "canonical" => Some(Value::from(summary.canonical)),
                "level" => Some(Value::from(level(field(&line, "input")))),
                "min" => Some(Value::from(summary.earliest)),
                "max" => Some(Value::from(summary.latest)),
                // A function this test does not read agrees with no line, one
                // whose `out` is null included.
                _ => None,
            };
            assert_eq!(out.as_ref(), line.get("out"), "{line}");
        }
        for line in record(include_str!(
            "../../../tests/fixtures/outputs/core-refused.jsonl"
        )) {
            assert_eq!(summarize(field(&line, "input")), None, "{line}");
        }
    }

    #[test]
    fn relations_agree_with_the_outputs_record() {
        for line in record(include_str!(
            "../../../tests/fixtures/outputs/relation.snapshot.jsonl"
        )) {
            let related = relate(field(&line, "a"), field(&line, "b")).expect("valid EDTF");
            let out = serde_json::to_value(related).expect("a relation serialises");
            assert_eq!(Some(&out), line.get("out"), "{line}");
        }
    }

    /// Printed notes as the record holds them: without the message, which
    /// any release may reword.
    fn codes(notes: &[NoteSummary]) -> Vec<Value> {
        notes
            .iter()
            .map(|note| json!({ "name": note.name, "decision": note.decision }))
            .collect()
    }

    #[test]
    fn normalised_prose_agrees_with_the_outputs_record() {
        let read = record(include_str!(
            "../../../tests/fixtures/outputs/normalize.snapshot.jsonl"
        ));
        let refused = record(include_str!(
            "../../../tests/fixtures/outputs/normalize-refused.jsonl"
        ));
        for line in read.iter().chain(&refused) {
            let mut chosen = line
                .get("options")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            chosen.insert("language".to_owned(), Value::from(field(line, "lang")));
            let options = Value::from(chosen).to_string();
            let summary = normalize_summary(field(line, "input"), Some(&options));
            let (key, printed) = match summary.expect("valid options") {
                edtf_normalize::Summary::Normalized { edtf, level, notes } => (
                    "out",
                    json!([{ "edtf": edtf, "level": level, "notes": codes(&notes) }]),
                ),
                edtf_normalize::Summary::Ambiguous { interpretations } => (
                    "out",
                    interpretations
                        .iter()
                        .map(|one| {
                            json!({
                                "edtf": one.edtf,
                                "level": one.level,
                                "reading": one.reading,
                                "notes": codes(&one.notes),
                            })
                        })
                        .collect(),
                ),
                edtf_normalize::Summary::NoMatch {
                    reason,
                    decision: _,
                } => ("reason", Value::from(reason)),
                // The summary gained a kind the record does not hold.
                _ => ("out", Value::Null),
            };
            assert_eq!(Some(&printed), line.get(key), "{line}");
        }
    }
}

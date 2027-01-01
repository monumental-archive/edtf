// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the binding adds to `edtf-core` and `edtf-normalize`, for any
//! strings and any options document a JavaScript caller can pass (#564).
//!
//! The crates below the binding are searched by their own properties, so
//! each rule here takes their answer as given and holds the export to it.
//! An options document is generated together with what it means, so no rule
//! reads one.

extern crate alloc;

#[path = "../../edtf-core/tests/support/corpus.rs"]
pub mod corpus;
#[path = "../../edtf-core/tests/support/seeds.rs"]
pub mod seeds;

use alloc::collections::BTreeSet;

use edtf_core::{Edtf, Relation};
use edtf_normalize::{Century, Language, NumericOrder, Options, normalize_with};
use proptest::{
    array::{uniform2, uniform3},
    collection::vec,
    option,
    prelude::*,
    sample::{Index, select},
};
use seeds::{edtf_strings, prose_inputs};
use serde_json::{Map, Value};

// ------------------------------------------------------------- strings

/// Any text at all, control characters included.
fn any_text() -> impl Strategy<Value = String> {
    vec(any::<char>(), 0..32).prop_map(String::from_iter)
}

/// One of the fixtures' strings, or any text.
fn listed_or_text(listed: BTreeSet<String>) -> impl Strategy<Value = String> {
    prop_oneof![3 => select(Vec::from_iter(listed)), 1 => any_text()]
}

/// Prose whose reading an option decides: an all-numeric date, a bare
/// decade, and words one language alone has.
fn decided_by_an_option() -> impl Strategy<Value = String> {
    prop_oneof![
        (1_u8..=12, 1_u8..=12, 1000_u16..=2100)
            .prop_map(|(first, second, year)| format!("{first:02}/{second:02}/{year}")),
        (1_u8..=9).prop_map(|decade| format!("the {decade}0s")),
        (1_u8..=9).prop_map(|decade| format!("{decade}0-е годы")),
        (1000_u16..=2100).prop_map(|year| format!("около {year} г.")),
    ]
}

/// Anything a caller may ask `normalize` to read.
fn prose(listed: BTreeSet<String>) -> impl Strategy<Value = String> {
    prop_oneof![decided_by_an_option(), listed_or_text(listed)]
}

// ----------------------------------------------------- options documents

/// An `options` argument, and what it means.
#[derive(Debug, Clone)]
struct Document {
    /// What the caller passes.
    text: Option<String>,
    /// The options it names, or `None` where it has to be refused.
    means: Option<Options>,
}

/// One key of an options object, and its value.
type Member = (String, Value);

/// The keys an options object may have, in the order the crate declares
/// its fields.
const KEYS: [&str; 3] = ["language", "numericOrder", "defaultCentury"];

/// A value for each of [`KEYS`], in its order, beside the options the
/// three name.
type Choices = (
    (&'static str, Language),
    (&'static str, NumericOrder),
    Century,
);

/// Every value of each key's domain.
fn choices() -> impl Strategy<Value = Choices> {
    (
        select(vec![("en", Language::English), ("ru", Language::Russian)]),
        select(vec![
            ("dayFirst", NumericOrder::DayFirst),
            ("monthFirst", NumericOrder::MonthFirst),
        ]),
        select(Vec::from_iter((0..=u16::MAX).filter_map(Century::new))),
    )
}

/// The JSON value each of [`KEYS`] has for `choices`, in its order.
fn values((language, order, century): Choices) -> [Value; 3] {
    [
        language.0.into(),
        order.0.into(),
        century.first_year().into(),
    ]
}

/// How an object gives one of [`KEYS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// It leaves the key out.
    Absent,
    /// It gives `null`, which means what leaving the key out does.
    Null,
    /// It gives a value of the key's domain.
    Chosen,
}

/// How an object gives each of [`KEYS`], in its order.
fn given() -> impl Strategy<Value = [Given; 3]> {
    uniform3(select(vec![Given::Absent, Given::Null, Given::Chosen]))
}

/// The members of an object that gives `choices` as `given` says.
fn members(choices: Choices, given: [Given; 3]) -> Vec<Member> {
    KEYS.into_iter()
        .zip(values(choices))
        .zip(given)
        .filter_map(|((key, value), how)| match how {
            Given::Absent => None,
            Given::Null => Some((key.to_owned(), Value::Null)),
            Given::Chosen => Some((key.to_owned(), value)),
        })
        .collect()
}

/// The options that object means.
fn meaning((language, order, century): Choices, given: [Given; 3]) -> Options {
    let [has_language, has_order, has_century] = given.map(|how| how == Given::Chosen);
    let mut options = Options::default();
    if has_language {
        options.language = language.1;
    }
    options.numeric_order = has_order.then_some(order.1);
    options.default_century = has_century.then_some(century);
    options
}

/// The text of an object. A map would lose an order and a repeated key.
fn object(members: &[Member]) -> String {
    let written: Vec<String> = members
        .iter()
        .map(|(key, value)| format!("{}:{value}", Value::from(key.as_str())))
        .collect();
    format!("{{{}}}", written.join(","))
}

/// The text of an object with `members` in any order.
fn shuffled(members: Vec<Member>) -> impl Strategy<Value = String> {
    Just(members)
        .prop_shuffle()
        .prop_map(|ordered| object(&ordered))
}

/// A valid object, and the options it means.
fn valid_object() -> impl Strategy<Value = (String, Options)> {
    (choices(), given()).prop_flat_map(|(choices, given)| {
        (
            shuffled(members(choices, given)),
            Just(meaning(choices, given)),
        )
    })
}

/// Any JSON value but an array or an object.
fn scalar() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        any_text().prop_map(Value::from),
    ]
}

/// Any JSON value.
fn json() -> impl Strategy<Value = Value> {
    scalar().prop_recursive(2, 8, 4, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..4).prop_map(Value::from),
            vec((any_text(), inner), 0..4)
                .prop_map(|members| Value::Object(Map::from_iter(members))),
        ]
    })
}

/// JSON that is not an object. One array holds a valid object's values in
/// field order, `null` where it has none.
fn not_an_object() -> impl Strategy<Value = String> {
    let all_three = uniform3(select(vec![Given::Null, Given::Chosen]));
    let positional = (choices(), all_three).prop_map(|(choices, given)| {
        members(choices, given)
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Value>()
    });
    prop_oneof![
        positional,
        vec(json(), 0..4).prop_map(Value::from),
        scalar(),
    ]
    .prop_map(|value| value.to_string())
}

/// An object with a key it does not know beside valid ones.
fn unknown_key() -> impl Strategy<Value = String> {
    let unknown = prop_oneof![
        select(vec![
            "lang",
            "Language",
            "numeric_order",
            "default_century",
            ""
        ])
        .prop_map(str::to_owned),
        any_text(),
    ]
    .prop_filter("a key it knows", |key| !KEYS.contains(&key.as_str()));
    (choices(), given(), unknown, json()).prop_flat_map(|(choices, given, key, value)| {
        let mut all = members(choices, given);
        all.push((key, value));
        shuffled(all)
    })
}

/// An object that gives one key twice, the same value or another.
fn repeated_key() -> impl Strategy<Value = String> {
    let twice = uniform2(select(vec![Given::Null, Given::Chosen]));
    (choices(), choices(), given(), twice, any::<Index>()).prop_flat_map(
        |(first, second, mut how, [once, again], repeated)| {
            *repeated.get_mut(&mut how) = once;
            let mut all = members(first, how);
            all.push(repeated.get(&members(second, [again; 3])).clone());
            shuffled(all)
        },
    )
}

/// A value outside the domain of `key`, one of [`KEYS`].
fn foreign_value(key: &'static str) -> impl Strategy<Value = Value> {
    let is_foreign = move |value: &Value| match key {
        "language" => value != "en" && value != "ru",
        "numericOrder" => value != "dayFirst" && value != "monthFirst",
        _ => value
            .as_u64()
            .and_then(|year| u16::try_from(year).ok())
            .and_then(Century::new)
            .is_none(),
    };
    prop_oneof![any::<u16>().prop_map(Value::from), json()]
        .prop_filter("a value the key takes", move |value| {
            !value.is_null() && is_foreign(value)
        })
}

/// An object with one value outside its key's domain.
fn foreign_member() -> impl Strategy<Value = String> {
    let foreign = select(KEYS.to_vec()).prop_flat_map(|key| (Just(key), foreign_value(key)));
    (choices(), given(), foreign).prop_flat_map(|(choices, given, (key, value))| {
        let mut all = members(choices, given);
        all.retain(|(valid, _)| valid != key);
        all.push((key.to_owned(), value));
        shuffled(all)
    })
}

/// Text that is not JSON: a valid object cut short or given twice, and any
/// text no JSON reader takes.
fn not_json() -> impl Strategy<Value = String> {
    prop_oneof![
        valid_object().prop_map(|(text, _)| text.trim_end_matches('}').to_owned()),
        valid_object().prop_map(|(text, _)| text.repeat(2)),
        any_text().prop_filter("blank, or JSON", |text| {
            !text.trim().is_empty() && serde_json::from_str::<Value>(text).is_err()
        }),
    ]
}

/// The space JSON allows around a value.
fn space() -> impl Strategy<Value = String> {
    "[ \t\r\n]{0,3}"
}

/// Any options document, and no document.
fn document() -> impl Strategy<Value = Document> {
    let refused = prop_oneof![
        not_an_object(),
        unknown_key(),
        repeated_key(),
        foreign_member(),
        not_json(),
    ];
    let written = prop_oneof![
        valid_object().prop_map(|(text, options)| (text, Some(options))),
        refused.prop_map(|text| (text, None)),
    ];
    prop_oneof![
        8 => (space(), written, space()).prop_map(|(before, (text, means), after)| Document {
            text: Some(format!("{before}{text}{after}")),
            means,
        }),
        1 => option::of(r"\s{0,4}").prop_map(|text| Document {
            text,
            means: Some(Options::default()),
        }),
    ]
}

// --------------------------------------------------------------- rules

/// The six relations, by the names the binding gives them.
const RELATIONS: [(&str, Relation); 6] = [
    ("before", Relation::Before),
    ("after", Relation::After),
    ("overlaps", Relation::Overlaps),
    ("contains", Relation::Contains),
    ("within", Relation::Within),
    ("equal", Relation::Equal),
];

proptest! {
    /// `isValid` is whether the input parses.
    #[test]
    fn is_valid_is_whether_the_input_parses(
        input in listed_or_text(edtf_strings().expect("the fixtures are read")),
    ) {
        prop_assert_eq!(edtf_wasm::is_valid(&input), Edtf::parse(&input).is_ok());
    }

    /// `level` is the parsed value's, and -1 where there is none.
    #[test]
    fn level_is_the_values_or_minus_one(
        input in listed_or_text(edtf_strings().expect("the fixtures are read")),
    ) {
        let level = Edtf::parse(&input).map_or(-1_i32, |value| i32::from(value.level()));
        prop_assert_eq!(edtf_wasm::level(&input), level);
    }

    /// `canonical` is the parsed value's canonical form.
    #[test]
    fn canonical_is_the_values_form(
        input in listed_or_text(edtf_strings().expect("the fixtures are read")),
    ) {
        let form = Edtf::parse(&input).ok().map(|value| value.to_string());
        prop_assert_eq!(edtf_wasm::canonical(&input), form);
    }

    /// `parse` is the JSON of the parsed value's summary.
    #[test]
    fn parse_is_the_json_of_the_summary(
        input in listed_or_text(edtf_strings().expect("the fixtures are read")),
    ) {
        let json = Edtf::parse(&input).ok().map(|value| {
            serde_json::to_string(&value.summary()).expect("a summary serialises")
        });
        prop_assert_eq!(edtf_wasm::parse(&input), json);
    }

    /// `relation` is an object of exactly the six relations, each the
    /// modality core gives it, and nothing where either side does not parse.
    #[test]
    fn relation_is_the_six_modalities(
        [a, b] in uniform2(listed_or_text(edtf_strings().expect("the fixtures are read"))),
    ) {
        let modalities = Edtf::parse(&a).ok().zip(Edtf::parse(&b).ok()).map(|(first, second)| {
            let related = first.relation(&second);
            RELATIONS
                .into_iter()
                .map(|(name, relation)| (name, related.modality(relation).as_str()))
                .collect::<Value>()
        });
        let returned = edtf_wasm::relation(&a, &b)
            .map(|json| serde_json::from_str::<Value>(&json).expect("the binding returns JSON"));
        prop_assert_eq!(returned, modalities);
    }

    /// `normalize` is the JSON of the normaliser's summary under the
    /// options the document means, and nothing for a document it refuses,
    /// whatever the input.
    #[test]
    fn normalize_reads_under_the_options_the_document_means(
        input in prose(prose_inputs().expect("the fixtures are read")),
        document in document(),
    ) {
        let json = document.means.map(|options| {
            serde_json::to_string(&normalize_with(&input, options).summary())
                .expect("a summary serialises")
        });
        prop_assert_eq!(edtf_wasm::normalize(&input, document.text), json);
    }
}

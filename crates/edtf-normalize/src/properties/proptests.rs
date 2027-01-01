// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The proptest engine over the language tables.
//!
//! Atoms come from every row of every language's tables, composed by the
//! tables' range pairs, "or" words and before/after phrases; the
//! constructive properties moved here from `tests/props.rs`.

extern crate std;

use core::ops::RangeInclusive;

use alloc::{collections::BTreeSet, format, string::String, vec, vec::Vec};

use edtf_core::{Edtf, SetElement, SetKind};
use proptest::{
    collection::vec,
    prelude::*,
    sample::{Index, select},
    strategy::Union,
};

use super::*;
use crate::{normalize, tables::Lang};

fn en() -> Options {
    options(Language::English)
}

fn ru() -> Options {
    options(Language::Russian)
}

fn read(strings: &[&str]) -> Answer {
    Answer::Read(strings.iter().copied().map(String::from).collect())
}

// -----------------------------------------------------------------------
// Generators: atoms from every row of a language's tables

/// Years an atom states.
const YEARS: RangeInclusive<u32> = 1000..=2100;

/// `n` (1-39) as a Roman numeral.
fn roman(n: u32) -> String {
    let mut out = String::new();
    let mut left = n;
    for (value, letters) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while let Some(rest) = left.checked_sub(value) {
            out.push_str(letters);
            left = rest;
        }
    }
    out
}

fn language() -> impl Strategy<Value = Language> {
    select(LANGUAGES.to_vec())
}

/// One atom: a row of the language's month, season, ordinal, era,
/// decade or century table, with the numbers it needs; or a plain
/// year or an all-numeric date, which the options read.
fn atom(language: Language) -> BoxedStrategy<String> {
    let lang: &'static Lang = lang_for(language);
    let months = select(lang.months.to_vec());
    let centuries = select(lang.century_words.to_vec());
    let mut kinds: Vec<BoxedStrategy<String>> = vec![
        (months.clone(), YEARS)
            .prop_map(|((month, _), y)| format!("{month} {y}"))
            .boxed(),
        (1_u8..=28, months.clone(), YEARS)
            .prop_map(|(day, (month, _), y)| format!("{day} {month} {y}"))
            .boxed(),
        months.prop_map(|(month, _)| String::from(month)).boxed(),
        (select(lang.seasons.to_vec()), YEARS)
            .prop_map(|((season, _), y)| format!("{season} {y}"))
            .boxed(),
        (
            1_u32..=21,
            select(lang.ordinal_suffixes.to_vec()),
            centuries.clone(),
        )
            .prop_map(|(n, suffix, word)| format!("{n}{suffix} {word}"))
            .boxed(),
        (1_u32..=21, centuries.clone())
            .prop_map(|(n, word)| format!("{n} {word}"))
            .boxed(),
        (1_u32..=3000, select(lang.eras.to_vec()))
            .prop_map(|(y, (era, _))| format!("{y} {}", era.join(" ")))
            .boxed(),
        (100_u32..=209, select(lang.decade_suffixes.to_vec()))
            .prop_map(|(decade, suffix)| format!("{decade}0{suffix}"))
            .boxed(),
        (1_u32..=9, select(lang.decade_suffixes.to_vec()))
            .prop_map(|(decade, suffix)| format!("{decade}0{suffix}"))
            .boxed(),
        (
            select(lang.modifiers.to_vec()),
            1_u32..=21,
            select(lang.ordinal_suffixes.to_vec()),
            centuries.clone(),
        )
            .prop_map(|((part, _), n, suffix, word)| {
                format!("{} {n}{suffix} {word}", part.join(" "))
            })
            .boxed(),
        YEARS.prop_map(|y| format!("{y}")).boxed(),
        (1_u32..=28, 1_u32..=12, YEARS, select(vec!['/', '.']))
            .prop_map(|(day, month, y, sep)| format!("{day}{sep}{month}{sep}{y}"))
            .boxed(),
    ];
    if !lang.ordinal_words.is_empty() {
        kinds.push(
            (select(lang.ordinal_words.to_vec()), centuries.clone())
                .prop_map(|((word, _), century)| format!("{word} {century}"))
                .boxed(),
        );
    }
    if lang.roman_centuries {
        kinds.push(
            (1_u32..=21, centuries)
                .prop_map(|(n, word)| format!("{} {word}", roman(n)))
                .boxed(),
        );
    }
    Union::new(kinds).boxed()
}

/// `operand` as it stands, and with each qualifier of the language at one
/// of its edges: a word before it, a word after it, or a symbol.
fn marked(operand: &str, language: Language) -> Vec<String> {
    let lang: &'static Lang = lang_for(language);
    let mut all = vec![String::from(operand)];
    for word in lang.approx_leading.iter().chain(lang.uncertain_leading) {
        all.push(format!("{word} {operand}"));
    }
    for word in lang.approx_trailing.iter().chain(lang.uncertain_trailing) {
        all.push(format!("{operand} {word}"));
    }
    for symbol in ['?', '~', '%'] {
        all.push(format!("{operand}{symbol}"));
    }
    all
}

/// An atom, or the EDTF an atom or a before/after form of it emits,
/// given back as input: an EDTF token is an atom too (N18).
fn atom_or_edtf(language: Language) -> BoxedStrategy<String> {
    (atom(language), 0_usize..3)
        .prop_map(move |(atom, kind)| {
            let source = match kind {
                0 => return atom,
                1 => atom,
                _ => open_forms(&atom, language)
                    .into_iter()
                    .next()
                    .unwrap_or(atom),
            };
            let emitted = Answer::of(&normalize_with(&source, options(language))).strings();
            emitted.into_iter().next().unwrap_or(source)
        })
        .boxed()
}

/// A language and two of its atoms.
fn pair() -> impl Strategy<Value = (Language, String, String)> {
    language().prop_flat_map(|lang| (Just(lang), atom_or_edtf(lang), atom_or_edtf(lang)))
}

/// A language and one of its phrases: an atom, or two atoms composed by
/// a range form, an "or" form, or a before/after form.
fn phrase() -> impl Strategy<Value = (Language, String)> {
    pair().prop_flat_map(|(lang, left, right)| {
        let mut all = vec![left.clone()];
        all.extend(range_forms(&left, &right, lang));
        all.extend(or_forms(&left, &right, lang));
        all.extend(open_forms(&left, lang));
        (Just(lang), select(all))
    })
}

/// A phrase under one of the option combinations of its language.
fn optioned() -> impl Strategy<Value = (Options, String)> {
    (phrase(), any::<bool>(), 0_usize..3).prop_map(|((language, input), century, order)| {
        let numeric_order = [
            None,
            Some(NumericOrder::DayFirst),
            Some(NumericOrder::MonthFirst),
        ];
        let options = Options {
            language,
            numeric_order: numeric_order.get(order).copied().flatten(),
            default_century: if century { Century::new(1900) } else { None },
        };
        (options, input)
    })
}

/// A language and two lists of dates in it.
///
/// Most dates state one of two years or none, so stated years agree in some
/// lists and disagree in others.
fn lists() -> impl Strategy<Value = (Language, String, String)> {
    (language(), YEARS, YEARS).prop_flat_map(|(language, one, other)| {
        let lang: &'static Lang = lang_for(language);
        let months = || select(lang.months.to_vec()).prop_map(|(month, _)| month);
        let years = || prop_oneof![3 => Just(one), 1 => Just(other)];
        let date = prop_oneof![
            3 => months().prop_map(String::from),
            3 => (1_u8..=31, months()).prop_map(|(day, month)| format!("{day} {month}")),
            1 => (1_u8..=12).prop_map(|month| format!("XXXX-{month:02}")),
            3 => years().prop_map(|year| format!("{year}")),
            3 => (months(), years()).prop_map(|(month, year)| format!("{month} {year}")),
            1 => atom_or_edtf(language),
        ];
        let list = || {
            (vec(date.clone(), 1..=3), select(lang.or_words.to_vec()))
                .prop_map(|(dates, word)| dates.join(&format!(" {word} ")))
        };
        (Just(language), list(), list())
    })
}

/// A language and letters of its Roman numerals: a numeral, or any one to
/// ten of the letters, each in either case and in Latin or a lookalike.
fn roman_letters() -> impl Strategy<Value = (Language, String)> {
    let any_letters = vec(select(vec!['I', 'V', 'X', 'L', 'C']), 1..=10)
        .prop_map(|letters| letters.into_iter().collect::<String>());
    let numeral = select(roman_numerals()).prop_map(|(_, numeral)| numeral);
    (
        language(),
        prop_oneof![any_letters, numeral],
        vec((any::<bool>(), any::<bool>()), 10),
    )
        .prop_map(|(language, letters, typing)| {
            let rows = lang_for(language).roman_letters;
            let typed = letters
                .chars()
                .zip(typing)
                .map(|(latin, (lookalike, capital))| {
                    let small = latin.to_ascii_lowercase();
                    let letter = rows
                        .iter()
                        .find(|row| lookalike && row.1 == small)
                        .map_or(small, |row| row.0);
                    if capital {
                        letter.to_uppercase().collect()
                    } else {
                        String::from(letter)
                    }
                })
                .collect();
            (language, typed)
        })
}

// -----------------------------------------------------------------------
// The rules, driven by proptest

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn range_forms_agree((lang, left, right) in pair()) {
        if let Some(forms) = observe_range_forms(&left, &right, lang) {
            check_range_forms_agree(&forms);
        }
    }

    #[test]
    fn or_composes((lang, left, right) in pair()) {
        if let Some(observation) = observe_or(&left, &right, lang) {
            check_or_composes(&observation);
        }
    }

    #[test]
    fn before_and_after_compose(
        (lang, left, right) in pair(), span in any::<bool>(), mark in any::<Index>()
    ) {
        let operand = if span {
            range_forms(&left, &right, lang).into_iter().next().unwrap_or(left)
        } else {
            left
        };
        let marks = marked(&operand, lang);
        if let Some(observation) = observe_open(mark.get(&marks), lang) {
            check_open_composes(&observation);
        }
    }

    #[test]
    fn case_never_changes_an_answer((options, input) in optioned()) {
        check_case(&observe_case(&input, options));
    }

    #[test]
    fn emitted_strings_reread_as_themselves((options, input) in optioned()) {
        check_idempotent(&observe_reread(&input, options));
    }

    #[test]
    fn whitespace_never_changes_an_answer((options, input) in optioned()) {
        check_whitespace(&observe_whitespace(&input, options));
    }

    #[test]
    fn options_change_only_what_they_resolve(
        (lang, input) in phrase(),
        first_year in select((0_u16..=9900).step_by(100).collect::<Vec<_>>()),
    ) {
        if let Some(century) = Century::new(first_year) {
            check_options(&observe_options(&input, lang, century));
        }
    }

    #[test]
    fn no_masked_year_beside_a_stated_one((options, input) in optioned()) {
        check_no_masked_year(&observe_values(&input, options));
    }

    #[test]
    fn readings_are_honest((options, input) in optioned()) {
        check_honest(&observe_honest(&input, options));
    }

    #[test]
    fn roman_letters_are_a_century_exactly_when_a_numeral((lang, letters) in roman_letters()) {
        if let Some(observation) = observe_roman(&letters, lang) {
            check_roman(&observation);
        }
    }

    #[test]
    fn alternatives_share_a_stated_year((lang, left, right) in lists()) {
        if let Some(observation) = observe_shared_year(&left, &right, lang) {
            check_shared_year(&observation);
        }
    }
}

// -----------------------------------------------------------------------
// Constructive properties, moved from tests/props.rs: build the prose
// from a known date and expect the exact EDTF.

/// The one EDTF string `input` normalises to under `opts`.
fn assert_normalized(input: &str, expected: &str, opts: Options) {
    assert_eq!(
        Answer::of(&normalize_with(input, opts)),
        read(&[expected]),
        "input: {input:?}"
    );
    check_honest(&observe_honest(input, opts));
}

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const MONTHS_RU: [&str; 12] = [
    "\u{44f}\u{43d}\u{432}\u{430}\u{440}\u{44f}",
    "\u{444}\u{435}\u{432}\u{440}\u{430}\u{43b}\u{44f}",
    "\u{43c}\u{430}\u{440}\u{442}\u{430}",
    "\u{430}\u{43f}\u{440}\u{435}\u{43b}\u{44f}",
    "\u{43c}\u{430}\u{44f}",
    "\u{438}\u{44e}\u{43d}\u{44f}",
    "\u{438}\u{44e}\u{43b}\u{44f}",
    "\u{430}\u{432}\u{433}\u{443}\u{441}\u{442}\u{430}",
    "\u{441}\u{435}\u{43d}\u{442}\u{44f}\u{431}\u{440}\u{44f}",
    "\u{43e}\u{43a}\u{442}\u{44f}\u{431}\u{440}\u{44f}",
    "\u{43d}\u{43e}\u{44f}\u{431}\u{440}\u{44f}",
    "\u{434}\u{435}\u{43a}\u{430}\u{431}\u{440}\u{44f}",
];

/// Each month's number, English name and Russian genitive.
fn months() -> Vec<(u8, &'static str, &'static str)> {
    (1_u8..)
        .zip(MONTHS_EN)
        .zip(MONTHS_RU)
        .map(|((number, english), russian)| (number, english, russian))
        .collect()
}

proptest! {
    #[test]
    fn plain_years_round_trip(year in 100_u16..=9999) {
        assert_normalized(&format!("{year}"), &format!("{year:04}"), en());
    }

    #[test]
    fn circa_years(year in 100_u16..=9999) {
        let expected = format!("{year:04}~");
        assert_normalized(&format!("circa {year}"), &expected, en());
        assert_normalized(&format!("\u{43e}\u{43a}\u{43e}\u{43b}\u{43e} {year}"), &expected, ru());
    }

    #[test]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "a year from 2 has a predecessor in u16"
    )]
    fn bc_years_use_astronomical_numbering(year in 2_u16..=9999) {
        // N3: year b BC = astronomical -(b-1).
        let expected = format!("-{:04}", year - 1);
        assert_normalized(&format!("{year} BC"), &expected, en());
        assert_normalized(&format!("{year} \u{434}\u{43e} \u{43d}. \u{44d}."), &expected, ru());
    }

    #[test]
    fn decades_mask_the_final_digit(century in 10_u8..=99, decade in 1_u8..=9) {
        // Decade 0 is left out: '..00s' forms are deliberately ambiguous (N6).
        let expected = format!("{century}{decade}X");
        assert_normalized(&format!("{century}{decade}0s"), &expected, en());
        assert_normalized(&format!("{century}{decade}0-\u{435}"), &expected, ru());
    }

    #[test]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "an ordinal from 2 has a predecessor in u8"
    )]
    fn centuries_are_off_by_one(ordinal in 2_u8..=20) {
        // N2: the nth century masks as (n-1)XX.
        let expected = format!("{:02}XX", ordinal - 1);
        assert_normalized(&format!("{ordinal}th century"), &expected, en());
        assert_normalized(&format!("{ordinal} \u{432}\u{435}\u{43a}"), &expected, ru());
    }

    #[test]
    fn month_year_forms(
        year in 1000_u16..=9999, (number, english, russian) in select(months())
    ) {
        let expected = format!("{year:04}-{number:02}");
        assert_normalized(&format!("{english} {year}"), &expected, en());
        assert_normalized(&format!("{russian} {year} \u{433}\u{43e}\u{434}\u{430}"), &expected, ru());
    }

    #[test]
    fn unambiguous_numeric_dates(
        year in 1000_u16..=9999, month in 1_u8..=12, day in 13_u8..=28
    ) {
        // A day over 12 proves the order; up to 28 it is valid in every
        // month (N5).
        let expected = format!("{year:04}-{month:02}-{day:02}");
        assert_normalized(&format!("{day}/{month}/{year}"), &expected, en());
        assert_normalized(&format!("{day}.{month}.{year}"), &expected, ru());
    }

    #[test]
    fn ambiguous_numeric_dates_always_report_both(
        year in 1000_u16..=9999, first in 1_u8..=12, second in 1_u8..=12
    ) {
        prop_assume!(first != second);
        let input = format!("{first}/{second}/{year}");
        assert_eq!(
            Answer::of(&normalize(&input)),
            read(&[
                &format!("{year:04}-{second:02}-{first:02}"),
                &format!("{year:04}-{first:02}-{second:02}"),
            ]),
            "{input:?}"
        );
    }

    #[test]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "a four-digit year and a span of 500 fit u16"
    )]
    fn year_ranges(start in 1000_u16..=9998, span in 1_u16..=500) {
        let end = (start + span).min(9999);
        let expected = format!("{start:04}/{end:04}");
        assert_normalized(&format!("from {start} to {end}"), &expected, en());
        assert_normalized(&format!("\u{441} {start} \u{43f}\u{43e} {end}"), &expected, ru());
    }

    #[test]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "a year from 1000 to 9998 has both neighbours in u16"
    )]
    fn before_after_exclude_the_year(year in 1000_u16..=9998) {
        // N8: strictly before and after are one-of sets that exclude the
        // year; "until" and "since" are periods that reach it.
        let before = format!("[..{:04}]", year - 1);
        let after = format!("[{:04}..]", year + 1);
        assert_normalized(&format!("before {year}"), &before, en());
        assert_normalized(&format!("after {year}"), &after, en());
        assert_normalized(&format!("until {year}"), &format!("../{year:04}"), en());
        assert_normalized(&format!("since {year}"), &format!("{year:04}/.."), en());
        assert_normalized(&format!("\u{434}\u{43e} {year}"), &before, ru());
        assert_normalized(&format!("\u{43f}\u{43e}\u{441}\u{43b}\u{435} {year}"), &after, ru());
    }

    #[test]
    fn every_numeric_outcome_is_honest(
        year in 1000_u16..=9999, month in 1_u8..=12, day in 1_u8..=31
    ) {
        // Over arbitrary numeric input, valid or not (February 30 and
        // friends fail closed).
        check_honest(&observe_honest(&format!("{day}/{month}/{year}"), en()));
    }
}

/// The years a one-of range `[a..b]` spans; `None` when `input` does not
/// normalise to one such range.
fn one_of_range(input: &str) -> Option<(i64, i64)> {
    let Outcome::Normalized(reading) = normalize(input) else {
        return None;
    };
    let Edtf::Set(set) = reading.value else {
        return None;
    };
    match (set.kind(), set.elements()) {
        (SetKind::OneMember, &[SetElement::Range(range)]) => {
            Some((range.start().year().value()?, range.end().year().value()?))
        }
        _ => None,
    }
}

/// N1 over N2: every century's parts partition ISO's century.
///
/// For every century 2 to 20, early, mid and late, and first half and
/// second half, each cover (n-1)00 to (n-1)99 (ISO 8601-1 3.1.2.23),
/// exactly and without overlap, as one-of ranges (ISO 8601-2 6.2, 6.3 c).
#[test]
fn century_parts_partition_the_century() {
    for n in 2_i64..=20 {
        let first = (n - 1) * 100;
        let last = first + 99;
        for parts in [
            &["early", "mid", "late"][..],
            &["first half of the", "second half of the"],
        ] {
            let mut next = first;
            for part in parts {
                let phrase = format!("{part} {n}th century");
                let (start, end) = one_of_range(&phrase)
                    .ok_or_else(|| normalize(&phrase))
                    .expect("a century part is one one-of range");
                assert_eq!(start, next, "{phrase} starts where the last part ended");
                assert!(end >= start, "{phrase}");
                next = end + 1;
            }
            assert_eq!(next - 1, last, "the {n}th century's parts end at {last}");
        }
    }
}

/// `letters` followed by "век", as the reading of a Roman century: its EDTF.
fn roman_century(letters: &str) -> Option<String> {
    let input = format!("{letters} \u{432}\u{435}\u{43a}");
    let Outcome::Normalized(century) = normalize_with(&input, ru()) else {
        return None;
    };
    century
        .notes
        .contains(&Note::RomanCentury)
        .then_some(century.edtf)
}

/// N15: every form of every numeral, however it is typed.
#[test]
fn each_of_the_143_roman_forms_reads_as_its_century() {
    let numerals = roman_numerals();
    let forms: BTreeSet<&str> = numerals.iter().map(|(_, form)| form.as_str()).collect();
    assert_eq!((numerals.len(), forms.len()), (143, 143));
    for (value, form) in &numerals {
        let expected = Some(format!("{:02}XX", value - 1));
        let cyrillic: String = form
            .chars()
            .map(|letter| match letter {
                'I' => '\u{406}',
                'X' => '\u{425}',
                'L' => '\u{41b}',
                'C' => '\u{421}',
                other => other,
            })
            .collect();
        for typed in [
            form.clone(),
            form.to_lowercase(),
            cyrillic.to_lowercase(),
            cyrillic,
        ] {
            assert_eq!(roman_century(&typed), expected, "{typed:?}");
        }
    }
}

#[test]
fn roman_numerals_are_written() {
    assert_eq!(roman(19), "XIX");
    assert_eq!(roman(4), "IV");
    assert_eq!(roman(21), "XXI");
}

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

use edtf_core::{Bound, Edtf, Qualifier, RangeItem, SetElement, SetKind};
use proptest::{
    collection::vec,
    option,
    prelude::*,
    sample::{Index, select},
    strategy::Union,
};

use super::{planted::read, *};
use crate::tables::Lang;

// -----------------------------------------------------------------------
// Generators: atoms from every row of a language's tables

/// EDTF's qualification symbols.
const SYMBOLS: [char; 3] = ['?', '~', '%'];

/// Years an atom states.
const YEARS: RangeInclusive<u32> = 1000..=2100;

/// The last year before year one that core holds (D30).
const LAST_BC: i64 = 1_000_000_000_000_000_000;

/// Dates one unit from where a year changes its form, ±9999 (N8), one of each
/// precision on each side.
const EDGES: [&str; 12] = [
    "9999",
    "9999-12",
    "9999-12-31",
    "Y10000",
    "Y10000-01",
    "Y10000-01-01",
    "-9999",
    "-9999-01",
    "-9999-01-01",
    "Y-10000",
    "Y-10000-12",
    "Y-10000-12-31",
];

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

/// The options a caller can give: any language, no numeric order or either
/// one, and no default century or any of the hundred. Every field is named, so
/// an option added to [`Options`] does not compile until it is drawn here.
///
/// The first and the last century are drawn more often than another: a date
/// stepped out of one of them leaves the years 0 to 9999.
fn any_options() -> impl Strategy<Value = Options> {
    let centuries: Vec<Century> = (0..=9900).step_by(100).filter_map(Century::new).collect();
    let ends: Vec<Century> = centuries
        .first()
        .into_iter()
        .chain(centuries.last())
        .copied()
        .collect();
    (
        select(LANGUAGES.to_vec()),
        option::of(select(vec![
            NumericOrder::DayFirst,
            NumericOrder::MonthFirst,
        ])),
        option::of(prop_oneof![1 => select(ends), 2 => select(centuries)]),
    )
        .prop_map(|(language, numeric_order, default_century)| Options {
            language,
            numeric_order,
            default_century,
        })
}

/// `options` for English prose.
fn en(options: Options) -> Options {
    Options {
        language: Language::English,
        ..options
    }
}

/// `options` for Russian prose.
fn ru(options: Options) -> Options {
    Options {
        language: Language::Russian,
        ..options
    }
}

/// A date with a symbol before it, in EDTF or in words, and an EDTF date with a
/// symbol on one part.
fn marked_dates(lang: &'static Lang) -> [BoxedStrategy<String>; 2] {
    let months = select(lang.months.to_vec());
    [
        (
            select(SYMBOLS.to_vec()),
            months,
            YEARS,
            1_u8..=12,
            1_u8..=28,
        )
            .prop_flat_map(|(mark, (name, _), y, month, day)| {
                select(vec![
                    format!("{mark}{y}"),
                    format!("{mark}{y}-{month:02}"),
                    format!("{mark}{y}-{month:02}-{day:02}"),
                    format!("{mark}{name} {y}"),
                    format!("{mark}{day} {name} {y}"),
                ])
            })
            .boxed(),
        (select(SYMBOLS.to_vec()), YEARS, 1_u8..=12, 1_u8..=28)
            .prop_flat_map(|(mark, y, month, day)| {
                select(vec![
                    format!("{y}{mark}-{month:02}"),
                    format!("{y}-{mark}{month:02}"),
                    format!("{y}{mark}-{month:02}-{day:02}"),
                    format!("{y}-{month:02}{mark}-{day:02}"),
                    format!("{y}-{mark}{month:02}-{day:02}"),
                    format!("{y}-{month:02}-{mark}{day:02}"),
                ])
            })
            .boxed(),
    ]
}

/// One atom: a row of the language's month, part of a year, ordinal, era,
/// decade or century table, with the numbers it needs, a year with a sign
/// among them; or a plain year, one with a hyphen for each unknown digit, an
/// all-numeric date, one of [`EDGES`], a date with a symbol before it or a date
/// with a symbol on one part.
///
/// An atom that an option reads is drawn more often where that option is set:
/// a bare decade under a default century, an all-numeric date under a numeric
/// order. No other atom can tell what the option is.
fn atom(options: Options) -> BoxedStrategy<String> {
    let lang: &'static Lang = lang_for(options.language);
    let months = select(lang.months.to_vec());
    let centuries = select(lang.century_words.to_vec());
    let mut kinds: Vec<BoxedStrategy<String>> = vec![
        (months.clone(), YEARS)
            .prop_map(|((month, _), y)| format!("{month} {y}"))
            .boxed(),
        (1_u8..=28, months.clone(), YEARS)
            .prop_map(|(day, (month, _), y)| format!("{day} {month} {y}"))
            .boxed(),
        (months.clone(), YEARS)
            .prop_map(|((month, _), y)| format!("{month} -{y}"))
            .boxed(),
        (months, YEARS)
            .prop_map(|((month, _), y)| format!("-{y} {month}"))
            .boxed(),
        select(named_parts(lang)).boxed(),
        (select(parts_of_year(lang.groupings, lang.modifiers)), YEARS)
            .prop_map(|((part, _), y)| format!("{} {y}", part.join(" ")))
            .boxed(),
        timed_day(options.language).boxed(),
        doubted_date(options.language).boxed(),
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
        (1_u8..=28)
            .prop_flat_map(move |day| {
                (
                    select(year_forms(options.language, day)),
                    prop_oneof![
                        6 => 1_i64..=3000,
                        1 => 9990_i64..=99_999,
                        1 => 100_000..=LAST_BC,
                    ],
                    select(lang.eras.to_vec()),
                )
            })
            .prop_filter_map("no text", move |(form, year, era)| {
                let texts = era_texts(&form, year, &era, lang);
                (!texts.is_empty()).then(|| select(texts))
            })
            .prop_flat_map(|texts| texts)
            .boxed(),
        (100_u32..=209, select(lang.decade_suffixes.to_vec()))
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
        library_year().boxed(),
        select(EDGES.to_vec()).prop_map(String::from).boxed(),
    ];
    kinds.extend(marked_dates(lang));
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
    let decade = (1_u32..=9, select(lang.decade_suffixes.to_vec()))
        .prop_map(|(decade, suffix)| format!("{decade}0{suffix}"))
        .boxed();
    let numeric = (1_u32..=28, 1_u32..=12, YEARS, select(vec!['/', '.']))
        .prop_map(|(day, month, y, sep)| format!("{day}{sep}{month}{sep}{y}"))
        .boxed();
    let read_by = |is_set: bool| if is_set { 6 } else { 1 };
    Union::new_weighted(
        kinds
            .into_iter()
            .map(|kind| (1, kind))
            .chain([
                (read_by(options.default_century.is_some()), decade),
                (read_by(options.numeric_order.is_some()), numeric),
            ])
            .collect(),
    )
    .boxed()
}

/// A year of one to three known digits and a hyphen for each of the others, as
/// a library writes it (N2).
fn library_year() -> impl Strategy<Value = String> {
    (YEARS, 1_usize..=3).prop_map(|(year, known)| {
        let digits: String = format!("{year}").chars().take(known).collect();
        format!("{digits:-<4}")
    })
}

/// `operand` as it stands, and with each qualifier of the language at one
/// of its edges: a word before it, a word after it, or a symbol on either side.
fn marked(operand: &str, language: Language) -> Vec<String> {
    let lang: &'static Lang = lang_for(language);
    let mut all = vec![String::from(operand)];
    for word in lang.approx_leading.iter().chain(lang.uncertain_leading) {
        all.push(format!("{word} {operand}"));
    }
    for word in lang.approx_trailing.iter().chain(lang.uncertain_trailing) {
        all.push(format!("{operand} {word}"));
    }
    for symbol in SYMBOLS {
        all.extend([
            format!("{symbol}{operand}"),
            format!("{symbol} {operand}"),
            format!("{operand}{symbol}"),
        ]);
    }
    all
}

/// An atom, or the EDTF an atom or a before/after form of it emits,
/// given back as input: an EDTF token is an atom too (N18), and so is a year
/// of which nothing is stated, which no row emits. The brackets of
/// a set of range notation are taken off as often as they are kept, which
/// leaves a range that stands alone. An atom is never a period, a date and
/// time or a set that holds an interval, so each is drawn beside them.
fn atom_or_edtf(options: Options) -> BoxedStrategy<String> {
    let emitted = (atom(options), 0_usize..3, any::<bool>()).prop_map(move |(atom, kind, bare)| {
        let source = match kind {
            0 => return atom,
            1 => atom,
            _ => open_forms(&atom, options.language)
                .into_iter()
                .next()
                .unwrap_or(atom),
        };
        let emitted = Answer::of(&normalize_with(&source, options)).strings();
        let text = emitted.into_iter().next().unwrap_or(source);
        bare.then(|| bare_range(&text)).flatten().unwrap_or(text)
    });
    let words = if options.language == Language::English {
        worded_date().prop_map(|(phrase, _)| phrase).boxed()
    } else {
        atom(options)
    };
    prop_oneof![
        12 => emitted,
        2 => words,
        2 => period(options.language),
        1 => date_time(),
        1 => interval_set(),
        1 => Just(String::from("XXXX")),
    ]
    .boxed()
}

/// A period: two years in a range form, a year under a phrase that states an
/// open period, or an EDTF interval, its ends dated, open or unknown.
fn period(language: Language) -> impl Strategy<Value = String> {
    (YEARS, YEARS).prop_flat_map(move |(one, other)| {
        let (start, end) = (format!("{}", one.min(other)), format!("{}", one.max(other)));
        let mut all = range_forms(&start, &end, language);
        all.extend(
            lang_for(language)
                .open_phrases
                .iter()
                .filter(|(_, open)| matches!(open, Open::Until | Open::Since | Open::From))
                .map(|(phrase, _)| format!("{} {start}", phrase.join(" "))),
        );
        all.extend([
            format!("{start}/{end}"),
            format!("../{end}"),
            format!("{start}/.."),
            format!("/{end}"),
            format!("{start}/"),
        ]);
        select(all)
    })
}

/// A date with a time of day, local, in UTC or at a shift from it.
fn date_time() -> impl Strategy<Value = String> {
    (
        (YEARS, 1_u8..=12, 1_u8..=28),
        (0_u8..=23, 0_u8..=59, 0_u8..=59),
        select(vec!["", "Z", "-04", "+04:30"]),
    )
        .prop_map(|((year, month, day), (hour, minute, second), shift)| {
            format!("{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{shift}")
        })
}

/// The part of a year `code` in `year`, in each way the language writes it:
/// each name of the part before the year, with each "of" and without, and
/// after it (N7).
fn grouping_forms(code: u8, year: &str, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    parts_of_year(lang.groupings, lang.modifiers)
        .iter()
        .filter(|row| row.1 == code)
        .flat_map(|(row, _)| {
            let name = row.join(" ");
            let of_year = lang.of_words.iter().map(|of| format!("{name} {of} {year}"));
            [format!("{name} {year}"), format!("{year} {name}")]
                .into_iter()
                .chain(of_year)
                .collect::<Vec<String>>()
        })
        .collect()
}

/// `day` at the time `clock`, with each "at" of the language and without.
///
/// `shift` is the time's shift from UTC as EDTF writes it, "Z" for none. A
/// time with one is written after each name of UTC, so a language with no such
/// name writes none (N21).
fn time_forms(day: &str, clock: &str, shift: Option<&str>, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    let zones: Vec<String> = shift.map_or_else(
        || vec![String::new()],
        |written| {
            let offset = written.trim_start_matches('Z');
            let names = lang.utc_words.iter();
            names.map(|utc| format!(" {utc}{offset}")).collect()
        },
    );
    zones
        .iter()
        .flat_map(|zone| {
            let after_at = lang.at_words.iter().map(|at| format!("{day} {at} {clock}"));
            after_at
                .chain([format!("{day} {clock}")])
                .map(move |text| format!("{text}{zone}"))
        })
        .collect()
}

/// `date` with `clauses` after it, each naming its parts and what is said of
/// them (N10); `None` where the language writes no such clause.
fn doubt_form(
    date: &str,
    clauses: &[(Vec<Unit>, Qualifier)],
    language: Language,
) -> Option<String> {
    let lang = lang_for(language);
    let clause = |(parts, qualifier): &(Vec<Unit>, Qualifier)| {
        let word = |part: &Unit| lang.units.iter().find(|row| row.1 == *part);
        let units: Vec<&str> = parts
            .iter()
            .map(|part| word(part).map(|row| row.0))
            .collect::<Option<_>>()?;
        let listed = units.join(&format!(" {} ", lang.and_words.first()?));
        let (said, _) = lang.doubts.iter().find(|row| row.1 == *qualifier)?;
        let article = lang.articles.first()?;
        Some(format!(", {article} {listed} {}", said.join(" ")))
    };
    let written: String = clauses.iter().map(clause).collect::<Option<_>>()?;
    Some(format!("{date}{written}"))
}

/// A day of a month of the language, the day first or the year, or in digits, and
/// its EDTF.
fn written_day(language: Language) -> impl Strategy<Value = [String; 2]> {
    let months = select(lang_for(language).months.to_vec());
    (YEARS, months, 1_u8..=28).prop_flat_map(|(year, (name, month), day)| {
        let edtf = format!("{year}-{month:02}-{day:02}");
        let texts = vec![
            edtf.clone(),
            format!("{day} {name} {year}"),
            format!("{year} {name} {day}"),
        ];
        select(texts).prop_map(move |text| [text, edtf.clone()])
    })
}

/// A time of day, and its shift from UTC where it has one, as EDTF writes
/// each: every clock time, and every shift of hours, or of hours and minutes,
/// but for the "-00" and "-00:00" that are none (D3).
fn time_of_day() -> impl Strategy<Value = (String, Option<String>)> {
    let clock = (0_u8..=23, 0_u8..=59, 0_u8..=59)
        .prop_map(|(hour, minute, second)| format!("{hour:02}:{minute:02}:{second:02}"));
    let shift = (select(vec!['+', '-']), 0_u8..=23, option::of(0_u8..=59)).prop_map(
        |(drawn, hours, minutes)| {
            let sign = if hours == 0 && minutes.unwrap_or(0) == 0 {
                '+'
            } else {
                drawn
            };
            let past = minutes
                .map(|minute| format!(":{minute:02}"))
                .unwrap_or_default();
            format!("{sign}{hours:02}{past}")
        },
    );
    (
        clock,
        option::of(prop_oneof![1 => Just(String::from("Z")), 3 => shift]),
    )
}

/// A day and its time as prose, where the language writes the time.
fn timed_day(language: Language) -> impl Strategy<Value = String> {
    (written_day(language), time_of_day()).prop_flat_map(move |([day, _], (clock, shift))| {
        let mut forms = time_forms(&day, &clock, shift.as_deref(), language);
        forms.extend(time_forms(&day, &clock, None, language));
        select(forms)
    })
}

/// A qualifier that says something.
fn qualifier() -> impl Strategy<Value = Qualifier> {
    select(vec![(true, false), (false, true), (true, true)]).prop_map(|(uncertain, approximate)| {
        Qualifier {
            uncertain,
            approximate,
        }
    })
}

/// Clauses about some of `parts`, in any order, each part in one of them: a
/// clause for each, or one for all that the same is said of.
fn clauses(parts: Vec<Unit>) -> impl Strategy<Value = Vec<(Vec<Unit>, Qualifier)>> {
    let count = parts.len();
    let qualifiers = vec(option::of(qualifier()), count);
    (Just(parts).prop_shuffle(), qualifiers, any::<bool>()).prop_map(|(shuffled, said, apart)| {
        let mut all: Vec<(Vec<Unit>, Qualifier)> = Vec::new();
        for (part, qualifier) in shuffled.into_iter().zip(said) {
            let Some(own) = qualifier else { continue };
            match all.iter_mut().find(|clause| !apart && clause.1 == own) {
                Some(clause) => clause.0.push(part),
                None => all.push((vec![part], own)),
            }
        }
        all
    })
}

/// A date of a year, a month or a day with clauses about its parts, where the
/// language writes them, and without.
fn doubted_date(language: Language) -> impl Strategy<Value = String> {
    let parts = vec![Unit::Year, Unit::Month, Unit::Day];
    (written_day(language), clauses(parts))
        .prop_map(move |([day, _], said)| doubt_form(&day, &said, language).unwrap_or(day))
}

/// A set of either kind that holds an interval, alone or beside a year.
fn interval_set() -> impl Strategy<Value = String> {
    (YEARS, YEARS, option::of(YEARS), any::<bool>()).prop_map(|(one, other, beside, all)| {
        let (open, close) = if all { ('{', '}') } else { ('[', ']') };
        let year = beside.map(|year| format!(",{year}")).unwrap_or_default();
        format!("{open}{}/{}{year}{close}", one.min(other), one.max(other))
    })
}

/// The range a one-of set of range notation holds, without its brackets.
fn bare_range(set: &str) -> Option<String> {
    let items = set.strip_prefix('[')?.strip_suffix(']')?;
    matches!(Edtf::parse(items), Ok(Edtf::Range(_))).then(|| String::from(items))
}

/// Options and two atoms of their language.
fn pair() -> impl Strategy<Value = (Options, String, String)> {
    any_options()
        .prop_flat_map(|options| (Just(options), atom_or_edtf(options), atom_or_edtf(options)))
}

/// Two all-numeric dates, the second in the year of the first or soon after.
/// One number of each is a month and the other a day every month has, either
/// way round, so each date reads in one order at least.
fn numeric_dates() -> impl Strategy<Value = [NumericDate; 2]> {
    let date = || {
        (
            1_u8..=12,
            1_u8..=28,
            any::<bool>(),
            select(vec!['/', '.', '-']),
        )
    };
    (plain_year(), 0_u16..=2, date(), date()).prop_map(|((year, _), gap, left, right)| {
        [(left, year), (right, year.saturating_add(gap).min(9999))].map(
            |((month, day, day_first, separator), stated)| {
                let (first, second) = if day_first {
                    (day, month)
                } else {
                    (month, day)
                };
                NumericDate {
                    first,
                    second,
                    year: stated,
                    separator,
                }
            },
        )
    })
}

/// Options and a phrase of their language: an atom, or two atoms composed by
/// a range form or a list, or one in a before/after form or a phrase written
/// around a date.
fn phrase() -> impl Strategy<Value = (Options, String)> {
    pair().prop_flat_map(|(options, left, right)| {
        let mut all = vec![left.clone()];
        all.extend(range_forms(&left, &right, options.language));
        all.extend(or_forms(&left, &right, options.language));
        all.extend(and_forms(&left, &right, options.language));
        all.extend(open_forms(&left, options.language));
        all.extend(framed_forms(&left, options.language));
        (Just(options), select(all))
    })
}

/// Options and the items of a list of three or four: whole dates and periods,
/// or items that write something once for all of them.
fn parted_items() -> impl Strategy<Value = (Options, Vec<String>)> {
    let once = |items: Vec<SharedItem>| items.into_iter().map(|item| item.once).collect();
    prop_oneof![
        3 => any_options().prop_flat_map(|options| {
            (Just(options), vec(atom_or_edtf(options), 3..=4))
        }),
        1 => shared_items().prop_map(move |(options, items)| (options, once(items))),
        1 => shared_days().prop_map(move |(options, items, _)| (options, once(items))),
    ]
}

/// Options and two lists of dates and periods in their language.
///
/// Most dates state one of two years or none, so stated years agree in some
/// lists and disagree in others. Some state theirs with significant digits:
/// all four, which is that year, or fewer, which is not one year (N16). A
/// period states no year, one year after its end or on both ends, or two.
fn lists() -> impl Strategy<Value = (Options, String, String)> {
    (any_options(), YEARS, YEARS).prop_flat_map(|(options, one, other)| {
        let lang: &'static Lang = lang_for(options.language);
        let months = || select(lang.months.to_vec()).prop_map(|(month, _)| month);
        let names = || select(named_parts(lang));
        let years = || prop_oneof![3 => Just(one), 1 => Just(other)];
        let date = prop_oneof![
            3 => names(),
            3 => (1_u8..=31, months()).prop_map(|(day, month)| format!("{day} {month}")),
            1 => (1_u8..=12).prop_map(|month| format!("XXXX-{month:02}")),
            3 => years().prop_map(|year| format!("{year}")),
            1 => (years(), 1_u8..=4).prop_map(|(year, digits)| format!("{year}S{digits}")),
            3 => (names(), years()).prop_map(|(name, year)| format!("{name} {year}")),
            2 => (names(), names(), option::of(years()), any::<bool>()).prop_flat_map(
                move |(start, end, year, twice)| {
                    let stated = year.map(|stated| format!(" {stated}")).unwrap_or_default();
                    let from = if twice { format!("{start}{stated}") } else { start };
                    select(range_forms(&from, &format!("{end}{stated}"), options.language))
                },
            ),
            1 => select(range_forms(
                &format!("{}", one.min(other)),
                &format!("{}", one.max(other)),
                options.language,
            )),
            1 => atom_or_edtf(options),
        ];
        let list = || {
            (vec(date.clone(), 1..=3), select(lang.or_words.to_vec()))
                .prop_map(|(dates, word)| dates.join(&format!(" {word} ")))
        };
        (Just(options), list(), list())
    })
}

/// A date that ends with its `unit`, as English writes it and as EDTF does.
fn unit_date(unit: Unit) -> impl Strategy<Value = [String; 2]> {
    (YEARS, select(months()), 1_u8..=28).prop_map(move |(year, (number, month, _), day)| match unit
    {
        Unit::Day => [
            format!("{day} {month} {year}"),
            format!("{year}-{number:02}-{day:02}"),
        ],
        Unit::Month => [format!("{month} {year}"), format!("{year}-{number:02}")],
        Unit::Year => [format!("{year}"), format!("{year}")],
    })
}

/// A year, a month or a day.
fn units() -> impl Strategy<Value = Unit> {
    select(vec![Unit::Year, Unit::Month, Unit::Day])
}

/// Two dates of one precision, the earlier first, as [`unit_date`] writes
/// them, with that precision.
fn unit_dates() -> impl Strategy<Value = (Unit, [[String; 2]; 2])> {
    units().prop_flat_map(|unit| {
        (Just(unit), unit_date(unit), unit_date(unit)).prop_map(|(named, one, other)| {
            // Dates of one precision sort as their EDTF does.
            let ends = if one[1] <= other[1] {
                [one, other]
            } else {
                [other, one]
            };
            (named, ends)
        })
    })
}

/// "Some year from `start` to `end`", once per row of each table it is made
/// of: the set of `kind` over the dates of `unit` between the two (N8).
fn unit_range_forms(kind: SetKind, unit: Unit, [start, end]: [&str; 2]) -> Vec<String> {
    let lang: &'static Lang = lang_for(Language::English);
    unit_templates(lang.quantifiers, lang.units)
        .into_iter()
        .filter(|template| template.kind == kind && template.unit == unit)
        .flat_map(|template| {
            lang.unit_ranges
                .iter()
                .map(move |(lead, sep)| format!("{} {lead} {start} {sep} {end}", template.phrase))
        })
        .collect()
}

/// A phrase for a range of units, and its EDTF in a set of `kind`.
fn unit_range(kind: SetKind) -> impl Strategy<Value = [String; 2]> {
    unit_dates().prop_flat_map(move |(unit, [[start, first], [end, last]])| {
        let value = match kind {
            SetKind::OneMember => format!("[{first}..{last}]"),
            SetKind::AllMembers => format!("{{{first}..{last}}}"),
        };
        select(unit_range_forms(kind, unit, [&start, &end]))
            .prop_map(move |form| [form, value.clone()])
    })
}

/// A phrase for a range of units with one open side, and its EDTF.
fn open_unit_range() -> impl Strategy<Value = [String; 2]> {
    let lang: &'static Lang = lang_for(Language::English);
    let every: Vec<UnitTemplate> = unit_templates(lang.quantifiers, lang.units)
        .into_iter()
        .filter(|template| template.kind == SetKind::AllMembers)
        .collect();
    (select(lang.unit_opens), select(every)).prop_flat_map(|((frame, side), template)| {
        let UnitTemplate {
            phrase,
            kind: _,
            unit,
        } = template;
        unit_date(unit).prop_map(move |[prose, edtf]| {
            let value = match side {
                UnitOpen::Before => format!("{{..{edtf}}}"),
                UnitOpen::After => format!("{{{edtf}..}}"),
            };
            [format!("{phrase} {}", in_frame(frame, &prose)), value]
        })
    })
}

/// A phrase for an interval with an unknown end, and its EDTF.
fn unknown_end() -> impl Strategy<Value = [String; 2]> {
    let rows = lang_for(Language::English).unknown_ends;
    (select(rows), units().prop_flat_map(unit_date)).prop_map(|((frame, end), [prose, edtf])| {
        let value = match end {
            UnknownEnd::Start => format!("/{edtf}"),
            UnknownEnd::End => format!("{edtf}/"),
        };
        [in_frame(frame, &prose), value]
    })
}

/// `number` in groups of three digits with a comma between them (N3).
fn grouped(number: u64) -> String {
    let digits = format!("{number}");
    let mut text = String::new();
    for (left, digit) in (1..=digits.len()).rev().zip(digits.chars()) {
        text.push(digit);
        if left > 1 && left % 3 == 1 {
            text.push(',');
        }
    }
    text
}

/// `number` as it is written and, where the language does so, with commas
/// between its groups of digits (N3).
fn numbers(number: u64, lang: &Lang) -> Vec<String> {
    let commas = (lang.groups_digits && number >= 1000).then(|| grouped(number));
    iter::once(format!("{number}")).chain(commas).collect()
}

/// An astronomical year in every way the language writes it where the text
/// around it says that it is a year: with each era before year one, or in four
/// digits or more from year zero on (N3).
fn year_texts(year: i64, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    if let Some(back) = 1_u64
        .checked_add_signed(year.saturating_neg())
        .filter(|_| year < 1)
    {
        let bare = (year == 0).then(|| String::from("0000"));
        let eras = lang.eras.iter().filter(|(_, era)| era.bc);
        let in_eras = eras.flat_map(|(row, _)| {
            let era = row.join(" ");
            numbers(back, lang)
                .into_iter()
                .map(move |number| format!("{number} {era}"))
        });
        return bare.into_iter().chain(in_eras).collect();
    }
    if year <= 9999 {
        return vec![format!("{year:04}")];
    }
    numbers(year.unsigned_abs(), lang)
}

/// An astronomical year after each of the language's words for a year, which
/// one of more than four digits needs (N3).
fn named_year_forms(year: i64, language: Language) -> Vec<String> {
    let texts = year_texts(year, language);
    unit_names(Unit::Year, lang_for(language))
        .flat_map(|name| texts.iter().map(move |text| format!("{name} {text}")))
        .collect()
}

/// A year of each size, before year one and after it, and year zero, which has
/// a text with an era and one without.
fn any_year() -> impl Strategy<Value = i64> {
    prop_oneof![
        1 => Just(0),
        3 => -9999_i64..=9999,
        1 => 10_000..LAST_BC,
        1 => (10_000..LAST_BC).prop_map(i64::saturating_neg),
    ]
}

/// A year from 0 to 9999 and its text without an era: four digits, or three
/// where they hold it (N3). Year zero and the years that three digits hold are
/// drawn more often than their number gives.
fn plain_year() -> impl Strategy<Value = (u16, String)> {
    prop_oneof![1 => Just(0), 2 => 1_u16..=999, 5 => 1000_u16..=9999].prop_flat_map(|year| {
        let three = (year < 1000).then(|| format!("{year:03}"));
        let texts: Vec<String> = iter::once(format!("{year:04}")).chain(three).collect();
        (Just(year), select(texts))
    })
}

/// The date that `edtf` is.
fn date_of(edtf: &str) -> Date {
    let value = Edtf::parse(edtf).expect("the text is EDTF");
    let date = match value {
        Edtf::Date(date) => Some(date),
        Edtf::DateTime(_) | Edtf::Interval(_) | Edtf::Set(_) | Edtf::Range(_) => None,
    };
    date.expect("the EDTF is a date")
}

/// A phrase for `date`: one of `forms`, as it stands or after a word that says
/// it is approximate.
fn worded(forms: Vec<String>, date: Date) -> BoxedStrategy<(String, Edtf)> {
    let words = lang_for(Language::English).approx_leading;
    (select(forms), option::of(select(words)))
        .prop_map(move |(form, word)| {
            let qualifier = Qualifier {
                approximate: word.is_some(),
                uncertain: false,
            };
            let phrase = word.map(|said| format!("{said} {form}")).unwrap_or(form);
            (phrase, Edtf::Date(date.qualified(qualifier)))
        })
        .boxed()
}

/// A decade, a century or a millennium by its years, in four digits or without
/// the zeros that open them (N2).
fn worded_group() -> impl Strategy<Value = (String, Edtf)> {
    let shared = prop_oneof!["[0-9]", "[0-9]{2}", "[0-9]{3}"];
    (shared, any::<bool>()).prop_flat_map(|(digits, padded)| {
        let year = |text: String| {
            let number: u16 = text.parse().expect("four digits are a number");
            if padded { text } else { format!("{number}") }
        };
        let ends = [format!("{digits:0<4}"), format!("{digits:9<4}")].map(year);
        let forms = year_group_forms([&ends[0], &ends[1]], digits.len(), Language::English);
        worded(forms, date_of(&format!("{digits:X<4}")))
    })
}

/// A date whose year, month or day is unknown, in a year or a month of one
/// (N9).
fn worded_unknown() -> impl Strategy<Value = (String, Edtf)> {
    let open = DateField::new([None, None]).expect("no digit is wrong");
    let part = select(vec![Unit::Month, Unit::Day]);
    let in_year = (any_year(), part).prop_flat_map(move |(year, unit)| {
        let day = (unit == Unit::Day).then_some(open);
        let stated = Year::from_value(year).expect("core holds the year");
        let date = Date::new(stated, Some(open), day).expect("some month has a day");
        let whole = select(named_year_forms(year, Language::English));
        whole.prop_flat_map(move |text| worded(unknown_forms(unit, &text, Language::English), date))
    });
    let years = prop_oneof![1 => Just(0), 7 => -9999_i64..=9999];
    // After a month, a number with a comma may be a day and a year.
    let in_month = (years, select(months())).prop_flat_map(move |(year, (number, name, _))| {
        let stated = Year::from_value(year).expect("core holds the year");
        let month = DateField::from_value(number).expect("a month has two digits");
        let date = Date::new(stated, Some(month), Some(open)).expect("every month has a day");
        let texts = year_texts(year, Language::English)
            .into_iter()
            .filter(|text| !text.contains(','));
        select(texts.collect::<Vec<String>>()).prop_flat_map(move |text| {
            worded(
                unknown_forms(Unit::Day, &format!("{name} {text}"), Language::English),
                date,
            )
        })
    });
    let unknown = date_of("XXXX");
    prop_oneof![
        4 => in_year,
        4 => in_month,
        1 => worded(unknown_forms(Unit::Year, "", Language::English), unknown),
    ]
}

/// A year beyond four digits, by its name (N3).
fn worded_long_year() -> impl Strategy<Value = (String, Edtf)> {
    any_year()
        .prop_filter("four digits are a year without a name", |year| {
            year.unsigned_abs() > 9999
        })
        .prop_flat_map(|year| {
            let stated = Year::from_value(year).expect("core holds the year");
            let date = Date::new(stated, None, None).expect("a year is a date");
            worded(named_year_forms(year, Language::English), date)
        })
}

/// A year with each count of significant digits it can have, by the years the
/// count leaves it (N6).
fn worded_estimate() -> impl Strategy<Value = (String, Edtf)> {
    (any_year(), any::<Index>()).prop_flat_map(|(estimate, count)| {
        let stated = Year::from_value(estimate).expect("core holds the year");
        let every: Vec<Year> = (1..)
            .map_while(|digits| stated.with_significant_digits(digits).ok())
            .collect();
        let date = Date::new(*count.get(&every), None, None).expect("a year is a date");
        let (first, last) = years_of(&Edtf::Date(date)).expect("a year has bounds");
        let texts = |year| select(year_texts(year, Language::English));
        (texts(first), texts(last), texts(estimate)).prop_flat_map(move |(start, end, year)| {
            worded(
                estimate_forms([&start, &end], &year, Language::English),
                date,
            )
        })
    })
}

/// A date of a kind that only words of its own state, and its value.
fn worded_date() -> impl Strategy<Value = (String, Edtf)> {
    prop_oneof![
        worded_group(),
        worded_unknown(),
        worded_long_year(),
        worded_estimate(),
    ]
}

/// A side of a list joined by "and", and its EDTF: a date, a period, its end
/// known or not, or a range of units that makes a set of all its members.
fn member() -> impl Strategy<Value = [String; 2]> {
    prop_oneof![
        3 => units().prop_flat_map(unit_date),
        1 => unit_dates().prop_flat_map(|(_, [[start, first], [end, last]])| {
            let forms = range_forms(&start, &end, Language::English);
            // An unspaced hyphen can join digits into one date (N4).
            let words: Vec<String> =
                forms.into_iter().filter(|form| form.contains(" to ") || form.contains(" and ")).collect();
            select(words).prop_map(move |form| [form, format!("{first}/{last}")])
        }),
        1 => unit_range(SetKind::AllMembers),
        1 => open_unit_range(),
        1 => unknown_end(),
    ]
}

/// A phrase that is a one-of set, so no side of a list joined by "and": a
/// range of units, before or after a year, a part of a century or EDTF.
fn one_of_set() -> impl Strategy<Value = String> {
    prop_oneof![
        unit_range(SetKind::OneMember).prop_map(|[phrase, _]| phrase),
        (
            YEARS,
            select(vec!["before {}", "after {}", "{} or later", "[{},2200]"])
        )
            .prop_map(|(year, form)| form.replace("{}", &format!("{year}"))),
        (1_u32..=21).prop_map(|n| format!("early {n}th century")),
    ]
}

/// An ordinal of the language: a number, a suffixed one, a word or a Roman
/// numeral.
fn ordinal(lang: &'static Lang) -> BoxedStrategy<String> {
    let numbers = (1_u32..=21).flat_map(|n| {
        let suffixes = lang.ordinal_suffixes.iter().copied().chain([""]);
        suffixes.map(move |suffix| format!("{n}{suffix}"))
    });
    let words = lang
        .ordinal_words
        .iter()
        .map(|(word, _)| String::from(*word));
    let romans = (1_u32..=21).filter(|_| lang.roman_centuries).map(roman);
    let all: Vec<String> = numbers.chain(words).chain(romans).collect();
    // A suffix that a decade has too says what the numbers beside it are, so it
    // is drawn more often than another.
    let shared: Vec<String> = all
        .iter()
        .filter(|n| decade_form(n, lang).is_some())
        .cloned()
        .collect();
    if shared.is_empty() {
        return select(all).boxed();
    }
    prop_oneof![2 => select(all), 1 => select(shared)].boxed()
}

/// The digits and the suffix of `number`, which has a decade suffix; `None`
/// where it has none.
fn decade_form<'text>(number: &'text str, lang: &Lang) -> Option<(&'text str, &'text str)> {
    let suffix = number.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = number.strip_suffix(suffix)?;
    lang.decade_suffixes
        .contains(&suffix)
        .then_some((digits, suffix))
}

/// Two to four items that end with a decade and its century. Each other is a
/// decade, which leaves its century to the last, one of a century of its own,
/// or a year. Each decade has a suffix of its own, and a year marker or an "of",
/// with its article or without, may stand after it.
fn decades(lang: &'static Lang) -> impl Strategy<Value = Vec<SharedItem>> {
    let century = move || {
        let markers: Vec<String> = lang
            .noise_trailing
            .iter()
            .map(|marker| format!(" {marker}"))
            .chain(lang.of_words.iter().flat_map(|of| {
                let articles = lang.articles.iter();
                let with_article = articles.map(move |article| format!(" {of} {article}"));
                with_article.chain([format!(" {of}")])
            }))
            .chain([String::new()])
            .collect();
        (
            select(markers),
            ordinal(lang),
            select(lang.century_words.to_vec()),
        )
            .prop_map(|(marker, n, word)| format!("{marker} {n} {word}"))
    };
    century().prop_flat_map(move |last| {
        let decade = || {
            (1_u8..=9, select(lang.decade_suffixes.to_vec()))
                .prop_map(|(tens, suffix)| format!("{tens}0{suffix}"))
        };
        let shortened = decade().prop_map(move |once| SharedItem {
            once: once.clone(),
            whole: format!("{once}{last}"),
        });
        let own = (decade(), century())
            .prop_map(|(tens, other)| SharedItem::full(format!("{tens}{other}")));
        let year = bare_year(100).prop_map(SharedItem::full);
        let other = prop_oneof![3 => shortened.clone(), 1 => own, 1 => year];
        let end = shortened.prop_map(|item| SharedItem::full(item.whole));
        (vec(other, 1..=3), end).prop_map(|(mut items, last_item)| {
            items.push(last_item);
            items
        })
    })
}

/// A year as an era may stand beside it, of `least` or more.
fn bare_year(least: i64) -> impl Strategy<Value = String> {
    prop_oneof![least..=999, 1000_i64..=9999, 10_000..=LAST_BC].prop_map(|year| format!("{year}"))
}

/// `rest` after the part word `part`, if there is one.
fn of_part(part: Option<&[&str]>, rest: &str) -> String {
    part.map_or_else(
        || String::from(rest),
        |row| format!("{} {rest}", row.join(" ")),
    )
}

/// Every part word of the language beside the part `said` of `period`, which it
/// leaves to that one: "early" of "early or mid 19th century", and "first" of
/// "first or second half of the 19th century".
fn shortened_parts(lang: &Lang, said: &[&str], period: &str) -> Vec<SharedItem> {
    let of_row = |(row, _): &(&'static [&'static str], _)| {
        let head = match *row {
            [head, tail @ ..] if !tail.is_empty() && said.ends_with(tail) => {
                Some(String::from(*head))
            }
            _ => None,
        };
        let whole = of_part(Some(row), period);
        [Some(row.join(" ")), head]
            .into_iter()
            .flatten()
            .map(move |once| SharedItem {
                once,
                whole: whole.clone(),
            })
    };
    lang.modifiers.iter().flat_map(of_row).collect()
}

/// Two to four parts of one decade, year or month, which the last alone names,
/// and among them items that state another year.
fn parts_of_a_period(lang: &'static Lang) -> impl Strategy<Value = Vec<SharedItem>> {
    let periods = prop_oneof![
        (1_u32..=209, select(lang.decade_suffixes.to_vec()))
            .prop_map(|(decade, suffix)| format!("{decade}0{suffix}")),
        bare_year(100),
        (select(lang.months.to_vec()), bare_year(100))
            .prop_map(|((month, _), year)| format!("{month} {year}")),
    ];
    (select(lang.modifiers.to_vec()), periods).prop_flat_map(move |((said, _), period)| {
        let last = SharedItem::full(of_part(Some(said), &period));
        let item = prop_oneof![
            3 => select(shortened_parts(lang, said, &period)),
            1 => YEARS.prop_map(|year| SharedItem::full(format!("{year}"))),
        ];
        vec(item, 1..=3).prop_map(move |mut items| {
            items.push(last.clone());
            items
        })
    })
}

/// Options and two to four days of one month, which is written once: after the
/// last day ("12 or 13 January 1940") or before the first ("January 12 or 13,
/// 1940"). A year, where there is one, is written after the last day, or before
/// the month that opens ("1940 January 12 or 13"). The third value says whether it
/// is after the last day, where an era may follow it.
///
/// A day with a decade suffix is one of them, in any case, where the day with the
/// month has one too ("10-х" beside "11-е января"); beside another day it is a
/// decade (N2, N6), so it is drawn without its suffix.
fn shared_days() -> impl Strategy<Value = (Options, Vec<SharedItem>, bool)> {
    any_options().prop_flat_map(|options| {
        let lang: &'static Lang = lang_for(options.language);
        let suffixes: BTreeSet<&str> = lang
            .ordinal_suffixes
            .iter()
            .chain(lang.decade_suffixes)
            .copied()
            .chain([""])
            .collect();
        let of_a_day = |suffix: &&str| suffix.is_empty() || lang.ordinal_suffixes.contains(suffix);
        let named_suffixes: Vec<&str> = suffixes.iter().copied().filter(of_a_day).collect();
        let days = (1_u32..=31, select(suffixes.into_iter().collect::<Vec<_>>()));
        (
            vec(days, 2..=4),
            select(named_suffixes),
            select(lang.months.to_vec()),
            prop_oneof![
                1 => Just((String::new(), String::new())),
                1 => bare_year(1).prop_map(|year| (String::new(), format!(", {year}"))),
                1 => bare_year(100).prop_map(|year| (format!("{year} "), String::new())),
            ],
            any::<bool>(),
        )
            .prop_map(
                move |(written, suffix, (month, _), (led, stated), may_open)| {
                    let end = written.len().saturating_sub(1);
                    let opens = may_open || !led.is_empty();
                    let has_month = if opens { 0 } else { end };
                    let is_decade = |own: &str| lang.decade_suffixes.contains(&own);
                    let items = written.iter().enumerate().map(|(at, &(number, own))| {
                        // Each day as it is written, and as it is with its month.
                        let (short, full) = if at == has_month {
                            (suffix, suffix)
                        } else if !is_decade(own) {
                            (own, own)
                        } else if is_decade(suffix) {
                            (own, suffix)
                        } else {
                            ("", "")
                        };
                        let day = format!("{number}{short}");
                        let named = if opens {
                            format!("{led}{month} {number}{full}")
                        } else {
                            format!("{number}{full} {month}")
                        };
                        let once = if at == has_month { &named } else { &day };
                        let after = if at == end { &stated } else { "" };
                        SharedItem {
                            once: format!("{once}{after}"),
                            whole: format!("{named}{stated}"),
                        }
                    });
                    (options, items.collect(), !stated.is_empty())
                },
            )
    })
}

/// Options and two to four items of a range or a list, without an era.
///
/// The last is a year, a decade with its century ([`decades`]) or a century, or
/// a part of one. Each other is a year, a century or a part of one, which may
/// leave its century word to the last, and
/// its ordinal too where it is a part beside a part. Or all are parts of one
/// shorter period ([`parts_of_a_period`]). A bare year of one or two digits is
/// drawn beside no century, where it would be an ordinal. An ordinal that says
/// something else without its century word keeps it: a decade beside a last item
/// without a decade suffix ("10-е" beside "XIX век", N6), and "first" beside
/// "second half".
fn shared_items() -> impl Strategy<Value = (Options, Vec<SharedItem>)> {
    any_options().prop_flat_map(|options| {
        let lang: &'static Lang = lang_for(options.language);
        let parts = || {
            option::of(select(
                lang.modifiers
                    .iter()
                    .map(|(row, _)| *row)
                    .collect::<Vec<_>>(),
            ))
        };
        let century = move || (parts(), ordinal(lang), select(lang.century_words.to_vec()));
        let full = SharedItem::full;
        let whole = move || {
            century().prop_map(move |(part, n, word)| {
                SharedItem::full(of_part(part, &format!("{n} {word}")))
            })
        };
        let years = (
            vec(
                prop_oneof![3 => bare_year(1).prop_map(SharedItem::full), 1 => whole()],
                1..=3,
            ),
            bare_year(1),
        )
            .prop_map(move |(mut items, last)| {
                items.push(SharedItem::full(last));
                items
            });
        let centuries = century().prop_flat_map(move |(last_part, last, last_word)| {
            let end = format!("{last} {last_word}");
            let whole_end = full(of_part(last_part, &end));
            let last_suffix = decade_form(&last, lang).map(|(_, suffix)| String::from(suffix));
            let is_half = move |n: &str| {
                lang.modifiers.iter().any(|(row, _)| {
                    matches!(row, [head, tail @ ..] if *head == n && !tail.is_empty()
                        && last_part.is_some_and(|said| said.ends_with(tail)))
                })
            };
            let in_form = (1_u32..=21, select(lang.decade_suffixes.to_vec()))
                .prop_map(|(n, suffix)| format!("{n}{suffix}"));
            let number = prop_oneof![2 => ordinal(lang), 1 => in_form];
            let shortened = (parts(), number).prop_map(move |(part, n)| {
                // Beside an ordinal with a decade suffix, a number with another
                // is that ordinal's form. Beside any other it is no ordinal.
                let (whole_number, is_decade) = match (decade_form(&n, lang), &last_suffix) {
                    (Some((digits, _)), Some(suffix)) => (format!("{digits}{suffix}"), false),
                    (Some((digits, suffix)), None) if !lang.ordinal_suffixes.contains(&suffix) => {
                        (digits.into(), true)
                    }
                    (Some((digits, _)), None) => (n.clone(), digits.ends_with('0')),
                    (None, _) => (n.clone(), false),
                };
                let spelled_out = of_part(part, &format!("{whole_number} {last_word}"));
                if is_half(&n) || is_decade {
                    return full(spelled_out);
                }
                SharedItem {
                    once: of_part(part, &n),
                    whole: spelled_out,
                }
            });
            let mut kinds = vec![
                shortened.boxed(),
                whole().boxed(),
                bare_year(100).prop_map(SharedItem::full).boxed(),
            ];
            if let Some(said) = last_part {
                kinds.push(select(shortened_parts(lang, said, &end)).boxed());
            }
            (vec(Union::new(kinds), 1..=3), Just(whole_end)).prop_map(|(mut items, end_item)| {
                items.push(end_item);
                items
            })
        });
        (
            Just(options),
            prop_oneof![1 => years, 2 => centuries, 1 => decades(lang), 1 => parts_of_a_period(lang)],
        )
    })
}

/// Options and a list whose ranges share a period: one to three parts of it, and
/// after them a range that starts with a part of it, which alone names it
/// ([`parts_before_a_range`]), or ranges that end with a part of it among items
/// that state another year, and after them a part that names it
/// ([`ranges_before_a_part`]).
fn parts_and_ranges() -> impl Strategy<Value = (Options, Vec<SharedItem>)> {
    prop_oneof![parts_before_a_range(), ranges_before_a_part()]
}

/// Options and one to three items before a part of a year, which alone names
/// it: a range from a month to another part of it ("from january to 1st
/// half"), a part or another year.
fn ranges_before_a_part() -> impl Strategy<Value = (Options, Vec<SharedItem>)> {
    any_options().prop_flat_map(|options| {
        let lang: &'static Lang = lang_for(options.language);
        (select(lang.modifiers.to_vec()), YEARS).prop_flat_map(move |((said, _), year)| {
            let period = format!("{year}");
            let parts = shortened_parts(lang, said, &period);
            let range = (
                select(lang.months.to_vec()),
                select(parts.clone()),
                select(range_templates(lang.range_pairs)),
            )
                .prop_map(|((month, _), part, [before, between])| SharedItem {
                    once: format!("{before}{month}{between}{}", part.once),
                    whole: format!("{before}{month}{between}{}", part.whole),
                });
            let item = prop_oneof![
                3 => range,
                1 => select(parts),
                1 => YEARS.prop_map(|other| SharedItem::full(format!("{other}"))),
            ];
            let last = SharedItem::full(of_part(Some(said), &period));
            (Just(options), vec(item, 1..=3), Just(last)).prop_map(|(drawn, mut items, closing)| {
                items.push(closing);
                (drawn, items)
            })
        })
    })
}

/// Options, one to three parts of a period, and after them a range that starts
/// with a part of that period, which alone names it.
///
/// The period is a century, a decade, a year or a month, and the range ends
/// with another of its kind. A range of centuries may leave the century word to
/// its end, or the whole period where that end is a part of it too.
fn parts_before_a_range() -> impl Strategy<Value = (Options, Vec<SharedItem>)> {
    any_options().prop_flat_map(|options| {
        let lang: &'static Lang = lang_for(options.language);
        let unshortened = |start: String, end: String| (start.clone(), start, end);
        // A decade (N6) and "first" of "first half" are no ordinal alone.
        let is_ordinal = |number: &String| {
            decade_form(number, lang).is_none()
                && !lang
                    .modifiers
                    .iter()
                    .any(|(row, _)| row.len() > 1 && row.starts_with(&[number.as_str()]))
        };
        let centuries = (
            ordinal(lang).prop_filter("an ordinal", is_ordinal),
            ordinal(lang),
            select(lang.century_words.to_vec()),
        )
            .prop_map(|(from, to, word)| {
                (
                    from.clone(),
                    format!("{from} {word}"),
                    format!("{to} {word}"),
                )
            });
        let decades = (
            100_u32..=209,
            100_u32..=209,
            select(lang.decade_suffixes.to_vec()),
        )
            .prop_map(move |(from, to, suffix)| {
                unshortened(format!("{from}0{suffix}"), format!("{to}0{suffix}"))
            });
        let years = (YEARS, YEARS)
            .prop_map(move |(from, to)| unshortened(format!("{from}"), format!("{to}")));
        let months =
            (select(lang.months.to_vec()), YEARS, YEARS).prop_map(move |((month, _), from, to)| {
                unshortened(format!("{month} {from}"), format!("{month} {to}"))
            });
        let periods = prop_oneof![3 => centuries, 1 => decades, 1 => years, 1 => months];
        let part = || select(lang.modifiers.to_vec()).prop_map(|(row, _)| row);
        let ranges = select(range_templates(lang.range_pairs));
        (part(), option::of(part()), periods, ranges, any::<bool>()).prop_flat_map(
            move |(said, last_part, (short, period, end), [before, between], within)| {
                let start = of_part(Some(said), &period);
                // "mid to late 19th century", or ends of two periods.
                let of_one = within && last_part.is_some();
                let last = of_part(last_part, if of_one { &period } else { &end });
                let once = if of_one {
                    said.join(" ")
                } else {
                    of_part(Some(said), &short)
                };
                let range = SharedItem {
                    once: format!("{before}{once}{between}{last}"),
                    whole: format!("{before}{start}{between}{last}"),
                };
                let parts = vec(select(shortened_parts(lang, said, &period)), 1..=3);
                (Just(options), parts, Just(range)).prop_map(|(drawn, mut items, closing)| {
                    items.push(closing);
                    (drawn, items)
                })
            },
        )
    })
}

/// Options and letters of their language's Roman numerals: a numeral, or any one to
/// ten of the letters, each in either case and in Latin or a lookalike.
fn roman_letters() -> impl Strategy<Value = (Options, String)> {
    let any_letters = vec(select(vec!['I', 'V', 'X', 'L', 'C']), 1..=10)
        .prop_map(|letters| letters.into_iter().collect::<String>());
    let numeral = select(roman_numerals()).prop_map(|(_, numeral)| numeral);
    (
        any_options(),
        prop_oneof![any_letters, numeral],
        vec((any::<bool>(), any::<bool>()), 10),
    )
        .prop_map(|(options, letters, typing)| {
            let rows = lang_for(options.language).roman_letters;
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
            (options, typed)
        })
}

// -----------------------------------------------------------------------
// The rules, driven by proptest

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn range_forms_agree((options, left, right) in pair()) {
        if let Some(forms) = observe_range_forms(&left, &right, options) {
            check_range_forms_agree(&forms);
        }
    }

    #[test]
    fn or_composes((options, left, right) in pair()) {
        if let Some(observation) = observe_or(&left, &right, options) {
            check_or_composes(&observation);
        }
    }

    #[test]
    fn before_and_after_compose(
        (options, left, right) in pair(), span in any::<bool>(), mark in any::<Index>()
    ) {
        let operand = if span {
            range_forms(&left, &right, options.language).into_iter().next().unwrap_or(left)
        } else {
            left
        };
        let marks = marked(&operand, options.language);
        if let Some(observation) = observe_open(mark.get(&marks), options) {
            check_open_composes(&observation);
        }
    }

    #[test]
    fn a_range_that_is_still_running_is_open((options, start, _) in pair()) {
        observe_open_end(&start, options).iter().for_each(check_phrase);
    }

    #[test]
    fn two_bounds_are_the_range_between(
        (options, one, other) in pair(), rows in any::<[u8; 2]>()
    ) {
        if let Some(observation) = observe_between([&one, &other], rows.map(usize::from), options) {
            check_between(&observation);
        }
    }

    #[test]
    fn case_never_changes_an_answer((options, input) in phrase()) {
        check_case(&observe_case(&input, options));
    }

    #[test]
    fn emitted_strings_reread_as_themselves((options, input) in phrase()) {
        check_idempotent(&observe_reread(&input, options));
    }

    #[test]
    fn whitespace_never_changes_an_answer((options, input) in phrase()) {
        check_whitespace(&observe_whitespace(&input, options));
    }

    #[test]
    fn options_change_only_what_they_resolve((options, input) in phrase()) {
        check_options(&observe_options(&input, options));
    }

    #[test]
    fn no_masked_year_beside_a_stated_one((options, input) in phrase()) {
        check_no_masked_year(&observe_values(&input, options));
    }

    #[test]
    fn readings_are_honest((options, input) in phrase()) {
        check_honest(&observe_honest(&input, options));
    }

    #[test]
    fn roman_letters_are_a_century_exactly_when_a_numeral((options, letters) in roman_letters()) {
        if let Some(observation) = observe_roman(&letters, options) {
            check_roman(&observation);
        }
    }

    #[test]
    fn an_era_belongs_to_the_year(
        (options, form) in (any_options(), 1_u8..=28).prop_flat_map(|(options, day)| {
            (Just(options), select(year_forms(options.language, day)))
        }),
        year in prop_oneof![1_i64..=9999, 10_000_i64..=999_999, 1_000_000..=LAST_BC]
    ) {
        check_era(&observe_era(&form, year, options));
    }

    #[test]
    fn a_hyphen_that_touches_a_year_is_its_sign(
        (options, form) in (any_options(), 1_u8..=28).prop_flat_map(|(options, day)| {
            (Just(options), select(year_forms(options.language, day)))
        }),
        year in 1_u16..=9999
    ) {
        if let Some(observation) = observe_signed_year(&form, year, options) {
            check_signed_year(&observation);
        }
    }

    /// The two pairs that hold year zero are drawn more often than another.
    #[test]
    fn a_season_of_two_adjacent_years_has_its_readings(
        (options, season) in any_options().prop_flat_map(|options| {
            let lang = lang_for(options.language);
            let parts = parts_of_year(lang.groupings, lang.modifiers);
            (Just(options), select(parts))
        }),
        year in prop_oneof![1 => -1_i16..=0, 7 => -9999_i16..=9998]
    ) {
        let observation = observe_cross_year_season(&season, year, options);
        check_cross_year_season(&observation.expect("both years are written"));
    }

    #[test]
    fn one_text_has_one_numeric_order(options in any_options(), [left, right] in numeric_dates()) {
        check_one_order(&observe_one_order(left, right, options));
    }

    /// Every code, in every form, whole and with each qualifier (N7).
    #[test]
    fn a_part_of_a_year_is_its_value(
        options in any_options(),
        (code, year, form) in (21_u8..=41, plain_year()).prop_flat_map(|(code, (year, text))| {
            let forms = grouping_forms(code, &text, Language::English);
            (Just(code), Just(year), select(forms))
        }),
        (lead, mark) in select(vec![("", ""), ("circa ", "~"), ("possibly ", "?"), ("", "%")])
    ) {
        let trail = if lead.is_empty() { mark } else { "" };
        let value = Edtf::parse(&format!("{year:04}-{code}{mark}")).expect("the part is EDTF");
        check_phrase(&observe_phrase(&format!("{lead}{form}{trail}"), &value, en(options)));
    }

    #[test]
    fn a_day_and_its_time_are_their_value(
        options in any_options(),
        [day, edtf] in written_day(Language::English),
        (clock, shift) in time_of_day()
    ) {
        let written = shift.clone().unwrap_or_default();
        let value = Edtf::parse(&format!("{edtf}T{clock}{written}")).expect("the two are EDTF");
        for form in time_forms(&day, &clock, shift.as_deref(), Language::English) {
            check_phrase(&observe_phrase(&form, &value, en(options)));
        }
    }

    /// Each part of a date has its own qualifier, or none (N10).
    #[test]
    fn a_date_with_doubt_about_its_parts_is_its_value(
        options in any_options(),
        ([text, edtf], said) in units().prop_flat_map(|unit| {
            let parts = match unit {
                Unit::Day => vec![Unit::Year, Unit::Month, Unit::Day],
                Unit::Month => vec![Unit::Year, Unit::Month],
                Unit::Year => vec![Unit::Year],
            };
            (unit_date(unit), clauses(parts))
        })
    ) {
        let of = |part| {
            let about = said.iter().find(|(parts, _)| parts.contains(&part));
            about.map(|clause| clause.1).unwrap_or_default()
        };
        let Ok(Edtf::Date(date)) = Edtf::parse(&edtf) else {
            return Err(TestCaseError::fail("the date is EDTF"));
        };
        let field = |held: Option<DateField>, part| held.map(|one| one.with_qualifier(of(part)));
        let marked = Date::new(
            date.year().with_qualifier(of(Unit::Year)),
            field(date.month(), Unit::Month),
            field(date.day(), Unit::Day),
        );
        let phrase = doubt_form(&text, &said, Language::English).expect("English writes clauses");
        let value = Edtf::Date(marked.expect("a qualifier moves no date"));
        check_phrase(&observe_phrase(&phrase, &value, en(options)));
    }

    #[test]
    fn a_range_and_an_unknown_end_are_their_values(
        options in any_options(),
        [phrase, edtf] in prop_oneof![
            unit_range(SetKind::OneMember),
            unit_range(SetKind::AllMembers),
            open_unit_range(),
            unknown_end(),
        ]
    ) {
        let value = Edtf::parse(&edtf).expect("the value is EDTF");
        check_phrase(&observe_phrase(&phrase, &value, en(options)));
    }

    #[test]
    fn a_date_in_words_is_its_value(options in any_options(), (phrase, value) in worded_date()) {
        check_phrase(&observe_phrase(&phrase, &value, en(options)));
    }

    #[test]
    fn a_list_joined_by_and_is_the_set_of_its_members(
        options in any_options(), members in vec(member(), 2..=4)
    ) {
        let values = members.iter().map(|[_, edtf]| Edtf::parse(edtf).expect("the member is EDTF"));
        let held: Vec<SetElement> = values
            .filter_map(|value| members_of(SetKind::AllMembers, value))
            .flatten()
            .collect();
        let value = set_of(SetKind::AllMembers, held).expect("the members make a set");
        let phrases: Vec<String> = members.into_iter().map(|[phrase, _]| phrase).collect();
        for word in lang_for(Language::English).and_words {
            let phrase = phrases.join(&format!(" {word} "));
            check_phrase(&observe_phrase(&phrase, &value, en(options)));
        }
    }

    #[test]
    fn a_list_joined_by_and_holds_no_one_of_set(
        options in any_options(),
        members in vec(member(), 1..=3),
        one_of in one_of_set(),
        at in any::<Index>()
    ) {
        let mut phrases: Vec<String> = members.into_iter().map(|[phrase, _]| phrase).collect();
        phrases.insert(at.index(phrases.len().saturating_add(1)), one_of);
        for word in lang_for(Language::English).and_words {
            let phrase = phrases.join(&format!(" {word} "));
            check_phrase(&observe_no_value(&phrase, en(options)));
        }
    }

    #[test]
    fn a_solidus_is_a_range_sign_and_an_or(
        (options, left, right) in pair(), phrase in 0_usize..64
    ) {
        if let Some(observation) = observe_solidus(&left, &right, phrase, options) {
            check_solidus(&observation);
        }
    }

    #[test]
    fn a_shortened_end_year_reads_by_its_digits(
        options in any_options(),
        start in 1_u16..=9999,
        end in prop_oneof![
            (0_u8..=9).prop_map(|digit| format!("{digit}")),
            (0_u8..=99).prop_map(|digits| format!("{digits:02}")),
        ]
    ) {
        let observed = observe_shortened_end(start, &end, options);
        check_shortened_end(&observed.expect("the end is a number"));
    }

    #[test]
    fn each_part_of_a_colliding_date_has_its_ends_qualifiers(
        options in any_options(),
        start in 1_u16..=9999,
        end in prop_oneof![1_u8..=12, 21_u8..=41],
        marks in any::<[Index; 2]>()
    ) {
        let texts = [format!("{start:04}"), format!("{end:02}")];
        let [year, number] = texts.map(|text| marked(&text, options.language));
        let [of_year, of_number] = marks;
        check_marked_end(&observe_marked_end(of_year.get(&year), of_number.get(&number), options));
    }

    #[test]
    fn a_date_with_its_year_first_is_the_date(
        (options, month, year) in any_options().prop_flat_map(|options| {
            let lang: &'static Lang = lang_for(options.language);
            let in_era = (1_i64..=9999, select(lang.eras.to_vec()))
                .prop_map(|(year, (era, _))| format!("{year} {}", era.join(" ")));
            let year = prop_oneof![YEARS.prop_map(|year| format!("{year}")), in_era];
            (Just(options), select(lang.months.to_vec()), year)
        }),
        day in 1_u8..=31
    ) {
        check_year_first(&observe_year_first(day, month.0, &year, options));
    }

    #[test]
    fn a_symbol_in_round_brackets_is_the_bare_one((options, input) in phrase()) {
        check_bracketed_symbol(&observe_bracketed_symbol(&input, options));
    }

    #[test]
    fn a_comma_parts_a_list_as_its_word_does((options, items) in parted_items()) {
        if let Some(observed) = observe_parted(&items, options) {
            check_parted(&observed);
        }
    }

    #[test]
    fn alternatives_share_a_stated_year((options, left, right) in lists()) {
        if let Some(observation) = observe_shared_year(&left, &right, options) {
            check_shared_year(&observation);
        }
    }
}

// A case reads every range form and list of a language, and with every era
// phrase or before/after phrase, so fewer are drawn.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_hyphen_for_each_unknown_digit_reads_as_its_mask(
        options in any_options(),
        year in 0_u16..=9999,
        hyphens in vec(select(HYPHENS.to_vec()), 1..=3),
        other in 0_u16..=9999,
        day in 1_u8..=28,
        mark in any::<Index>()
    ) {
        let known: String = format!("{year:04}").chars().skip(hyphens.len()).collect();
        let masked = format!("{known}{}", "X".repeat(hyphens.len()));
        let left_open = (hyphens.len() == 1).then(|| format!("{known} -"));
        let hyphenated: String = known.chars().chain(hyphens).collect();
        let in_mark = |text: &String| mark.get(&marked(text, options.language)).clone();
        let observed = observe_hyphenated_year(
            HyphenatedYear {
                masked: &in_mark(&masked),
                hyphenated: &in_mark(&hyphenated),
                left_open: left_open.as_ref().map(in_mark).as_deref(),
            },
            &format!("{other:04}"),
            day,
            options,
        );
        for observation in &observed {
            check_phrase(observation);
        }
    }

    #[test]
    fn what_is_written_once_is_every_items((options, items) in shared_items()) {
        check_written_once(&observe_written_once(&items, options));
        check_written_once(&observe_shared_era(&items, options));
    }

    #[test]
    fn what_the_start_of_a_last_range_says_is_every_items(
        (options, items) in parts_and_ranges()
    ) {
        check_written_once(&once_in_lists(&items, options));
    }

    #[test]
    fn a_month_written_once_is_every_days((options, items, dated) in shared_days()) {
        check_written_once(&observe_written_once(&items, options));
        // An era is a year's: after a day alone it would make that a year.
        if dated {
            check_written_once(&observe_shared_era(&items, options));
        }
    }
}

// -----------------------------------------------------------------------
// Constructive properties, moved from tests/props.rs: build the prose
// from a known date and expect the exact EDTF, which no option changes but
// where the property says so.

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
    fn plain_years_round_trip(options in any_options(), (year, text) in plain_year()) {
        assert_normalized(&text, &format!("{year:04}"), options);
    }

    #[test]
    fn circa_years(options in any_options(), (year, text) in plain_year()) {
        let expected = format!("{year:04}~");
        assert_normalized(&format!("circa {text}"), &expected, en(options));
        assert_normalized(&format!("\u{43e}\u{43a}\u{43e}\u{43b}\u{43e} {text}"), &expected, ru(options));
    }

    #[test]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "a year from 2 has a predecessor in u16"
    )]
    fn bc_years_use_astronomical_numbering(options in any_options(), year in 2_u16..=9999) {
        // N3: year b BC = astronomical -(b-1).
        let expected = format!("-{:04}", year - 1);
        assert_normalized(&format!("{year} BC"), &expected, en(options));
        assert_normalized(&format!("{year} \u{434}\u{43e} \u{43d}. \u{44d}."), &expected, ru(options));
    }

    #[test]
    fn decades_mask_the_final_digit(options in any_options(), century in 10_u8..=99, decade in 1_u8..=9) {
        // Decade 0 is left out: '..00s' forms are deliberately ambiguous (N6).
        let expected = format!("{century}{decade}X");
        assert_normalized(&format!("{century}{decade}0s"), &expected, en(options));
        assert_normalized(&format!("{century}{decade}0-\u{435}"), &expected, ru(options));
    }

    #[test]
    fn bare_decades_take_the_default_century(options in any_options(), decade in 1_u8..=9) {
        // N6: in the century the caller names, or else in either recent one.
        let expected = options.default_century.map_or_else(
            || read(&[&format!("18{decade}X"), &format!("19{decade}X")]),
            |century| read(&[&format!("{:02}{decade}X", century.first_year() / 100)]),
        );
        for (input, read_under) in [
            (format!("the {decade}0s"), en(options)),
            (format!("{decade}0-\u{435} \u{433}\u{43e}\u{434}\u{44b}"), ru(options)),
        ] {
            assert_eq!(Answer::of(&normalize_with(&input, read_under)), expected, "{input:?}");
        }
    }

    #[test]
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "an ordinal from 2 has a predecessor in u8"
    )]
    fn centuries_are_off_by_one(options in any_options(), ordinal in 2_u8..=20) {
        // N2: the nth century masks as (n-1)XX.
        let expected = format!("{:02}XX", ordinal - 1);
        assert_normalized(&format!("{ordinal}th century"), &expected, en(options));
        assert_normalized(&format!("{ordinal} \u{432}\u{435}\u{43a}"), &expected, ru(options));
    }

    #[test]
    fn month_year_forms(
        options in any_options(),
        (year, text) in plain_year(), (number, english, russian) in select(months())
    ) {
        let expected = format!("{year:04}-{number:02}");
        assert_normalized(&format!("{english} {text}"), &expected, en(options));
        assert_normalized(&format!("{russian} {text} \u{433}\u{43e}\u{434}\u{430}"), &expected, ru(options));
    }

    #[test]
    fn unambiguous_numeric_dates(
        options in any_options(),
        (year, _) in plain_year(), month in 1_u8..=12, day in 13_u8..=28
    ) {
        // A day over 12 proves the order; up to 28 it is valid in every
        // month. A year has four digits there (N5).
        let expected = format!("{year:04}-{month:02}-{day:02}");
        assert_normalized(&format!("{day}/{month}/{year:04}"), &expected, en(options));
        assert_normalized(&format!("{day}.{month}.{year:04}"), &expected, ru(options));
    }

    #[test]
    fn ambiguous_numeric_dates_report_both_unless_an_order_is_given(
        options in any_options(),
        (year, _) in plain_year(), first in 1_u8..=12, second in 1_u8..=12
    ) {
        prop_assume!(first != second);
        let input = format!("{first}/{second}/{year:04}");
        let day_first = format!("{year:04}-{second:02}-{first:02}");
        let month_first = format!("{year:04}-{first:02}-{second:02}");
        let expected = match options.numeric_order {
            None => read(&[&day_first, &month_first]),
            Some(NumericOrder::DayFirst) => read(&[&day_first]),
            Some(NumericOrder::MonthFirst) => read(&[&month_first]),
        };
        assert_eq!(Answer::of(&normalize_with(&input, en(options))), expected, "{input:?}");
    }

    #[test]
    fn year_ranges(options in any_options(), mut ends in [plain_year(), plain_year()]) {
        ends.sort();
        let [(start, from), (end, to)] = ends;
        let expected = format!("{start:04}/{end:04}");
        assert_normalized(&format!("from {from} to {to}"), &expected, en(options));
        assert_normalized(&format!("\u{441} {from} \u{43f}\u{43e} {to}"), &expected, ru(options));
    }

    #[test]
    fn before_after_exclude_the_year(options in any_options(), (year, text) in plain_year()) {
        // N8: strictly before and after are one-of sets that exclude the
        // year; "until" and "since" are periods that reach it.
        let beside = |step| {
            let neighbour = Year::from_value(i64::from(year).saturating_add(step));
            let stated = neighbour.expect("core holds the year");
            Date::new(stated, None, None).expect("a year is a date")
        };
        let before = format!("[..{}]", beside(-1));
        let after = format!("[{}..]", beside(1));
        assert_normalized(&format!("before {text}"), &before, en(options));
        assert_normalized(&format!("after {text}"), &after, en(options));
        assert_normalized(&format!("until {text}"), &format!("../{year:04}"), en(options));
        assert_normalized(&format!("since {text}"), &format!("{year:04}/.."), en(options));
        assert_normalized(&format!("\u{434}\u{43e} {text}"), &before, ru(options));
        assert_normalized(&format!("\u{43f}\u{43e}\u{441}\u{43b}\u{435} {text}"), &after, ru(options));
    }

    #[test]
    fn every_numeric_outcome_is_honest(
        options in any_options(),
        (year, _) in plain_year(), month in 1_u8..=12, day in 1_u8..=31
    ) {
        // Over arbitrary numeric input, valid or not (February 30 and
        // friends fail closed).
        check_honest(&observe_honest(&format!("{day}/{month}/{year:04}"), options));
    }
}

/// The years a one-of range `[a..b]` spans; `None` when `outcome` is not one
/// such range.
fn one_of_range(outcome: &Outcome) -> Option<(i64, i64)> {
    let Outcome::Normalized(reading) = outcome else {
        return None;
    };
    let Edtf::Set(set) = &reading.value else {
        return None;
    };
    match (set.kind(), set.elements()) {
        (SetKind::OneMember, &[SetElement::Range(RangeItem::Between(range))]) => {
            let (first, last) = (range.start().date(), range.end().date());
            Some((first.year().exact()?, last.year().exact()?))
        }
        _ => None,
    }
}

/// A year as EDTF writes it: four digits, after its sign before year zero.
fn four_digits(year: i64) -> String {
    let sign = if year < 0 { "-" } else { "" };
    format!("{sign}{:04}", year.unsigned_abs())
}

/// The EDTF of a century read from a Roman numeral; `None` for any other
/// outcome.
fn roman_century(outcome: Outcome) -> Option<String> {
    let Outcome::Normalized(century) = outcome else {
        return None;
    };
    century
        .notes
        .contains(&Note::RomanCentury)
        .then_some(century.edtf)
}

/// `numeral`, in Latin capitals, in the Cyrillic capitals that look like it.
fn cyrillic(numeral: &str) -> String {
    numeral
        .chars()
        .map(|letter| match letter {
            'I' => '\u{406}',
            'X' => '\u{425}',
            'L' => '\u{41b}',
            'C' => '\u{421}',
            other => other,
        })
        .collect()
}

/// The first and last year `value` can be; `None` when an end is no day.
fn years_of(value: &Edtf) -> Option<(i64, i64)> {
    let bounds = value.bounds();
    match (bounds.earliest, bounds.latest) {
        (Bound::Date(first), Bound::Date(last)) => Some((first.year(), last.year())),
        _ => None,
    }
}

// Each of these reads its whole domain in one case, so a case is drawn for
// the options alone.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// N1 over N2: every century's parts partition ISO's century.
    ///
    /// For every century 1 to 99 on the side of year zero that is drawn,
    /// early, mid and late, the two halves, and the four quarters each cover the
    /// century's hundred years (ISO 8601-1 3.1.2.23, 8601-2 4.4.1.8), exactly
    /// and without overlap, as one-of ranges (ISO 8601-2 6.2, 6.3 c). A
    /// qualified part is that range with the qualifier on both ends (N10).
    #[test]
    fn century_parts_partition_the_century(
        options in any_options(),
        before_year_zero in any::<bool>(),
        (lead, trail, mark) in select(vec![
            ("circa ", "", '~'),
            ("", " maybe", '?'),
            ("", "~", '~'),
            ("", "?", '?'),
            ("", "%", '%'),
        ])
    ) {
        for (n, hundreds) in (1_u8..=99).zip((0_i64..).step_by(100)) {
            let (era, first) = if before_year_zero {
                (" BC", (-99_i64).saturating_sub(hundreds))
            } else {
                ("", hundreds)
            };
            for parts in [
                &["early", "mid", "late"][..],
                &["first half of the", "second half of the"],
                &[
                    "first quarter of the",
                    "second quarter of the",
                    "third quarter of the",
                    "last quarter of the",
                ],
            ] {
                let mut years = Vec::new();
                for part in parts {
                    let phrase = format!("{part} {n}th century{era}");
                    let outcome = normalize_with(&phrase, en(options));
                    let (start, end) = one_of_range(&outcome)
                        .ok_or(outcome)
                        .expect("a century part is one one-of range");
                    assert!(start <= end, "{phrase}");
                    years.extend(start..=end);
                    let qualified = format!("{lead}{phrase}{trail}");
                    let [from, to] = [start, end].map(four_digits);
                    assert_normalized(&qualified, &format!("[{from}{mark}..{to}{mark}]"), en(options));
                }
                let century: Vec<i64> = (first..).take(100).collect();
                assert_eq!(years, century, "{parts:?} of the {n}th century{era}");
            }
        }
    }

    /// N2: the nth century BC is the hundred years from -(100n - 1) to
    /// -(100n - 100) (ISO 8601-2 4.4.1.8).
    ///
    /// For every century 2 to 99 it is the mask that holds them, and the 1st,
    /// which ends at the year 0000, is the one-of range of its years.
    #[test]
    fn bc_centuries_count_back_from_year_zero(options in any_options()) {
        for (n, last) in (1_u8..=99).zip((-9800_i64..=0).rev().step_by(100)) {
            let years = last.checked_sub(99).map(|first| (first, last));
            let expected = if n == 1 {
                String::from("[-0099..0000]")
            } else {
                format!("-{:02}XX", n.saturating_sub(1))
            };
            for (input, read_under) in [
                (format!("{n}th century BC"), en(options)),
                (format!("{n} \u{432}\u{435}\u{43a} \u{434}\u{43e} \u{43d}. \u{44d}."), ru(options)),
            ] {
                assert_normalized(&input, &expected, read_under);
            }
            let value = Edtf::parse(&expected).expect("the expected century is EDTF");
            assert_eq!(years_of(&value), years, "the {n}th century BC");
        }
    }

    /// N15: every form of every numeral, however it is typed.
    #[test]
    fn each_of_the_143_roman_forms_reads_as_its_century(options in any_options()) {
        let numerals = roman_numerals();
        let forms: BTreeSet<&str> = numerals.iter().map(|(_, form)| form.as_str()).collect();
        assert_eq!((numerals.len(), forms.len()), (143, 143));
        for (value, form) in &numerals {
            let expected = Some(format!("{:02}XX", value.saturating_sub(1)));
            for typed in [
                form.clone(),
                form.to_lowercase(),
                cyrillic(form).to_lowercase(),
                cyrillic(form),
            ] {
                let input = format!("{typed} \u{432}\u{435}\u{43a}");
                let century = roman_century(normalize_with(&input, ru(options)));
                assert_eq!(century, expected, "{typed:?}");
            }
        }
    }
}

#[test]
fn roman_numerals_are_written() {
    assert_eq!(roman(19), "XIX");
    assert_eq!(roman(4), "IV");
    assert_eq!(roman(21), "XXI");
}

#[test]
fn a_year_is_written_in_each_way() {
    let english = Language::English;
    for (number, text) in [
        (1, "1"),
        (999, "999"),
        (1000, "1,000"),
        (12_500, "12,500"),
        (170_000_000, "170,000,000"),
    ] {
        assert_eq!(grouped(number), text);
    }
    assert_eq!(year_texts(44, english), ["0044"]);
    assert_eq!(year_texts(9999, english), ["9999"]);
    assert_eq!(year_texts(10_000, english), ["10000", "10,000"]);
    assert_eq!(year_texts(0, english), ["0000", "1 bce", "1 bc"]);
    assert_eq!(
        year_texts(-999, english),
        ["1000 bce", "1,000 bce", "1000 bc", "1,000 bc"]
    );
    assert_eq!(
        named_year_forms(12_500, english),
        ["year 12500", "year 12,500"]
    );
    let russian = Language::Russian;
    assert_eq!(year_texts(12_500, russian), ["12500"]);
    assert_eq!(named_year_forms(12_500, russian), Vec::<String>::new());
}

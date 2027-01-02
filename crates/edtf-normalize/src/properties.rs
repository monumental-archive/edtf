// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The normaliser's general rules, each asserted once (#368).
//!
//! Each rule is two functions: an *observation* (`observe_*`) that calls
//! the normaliser and records what it returned, and a *check* (`check_*`)
//! that is pure and asserts over the record. The proptest generators in
//! this module's tests and the `normalize` fuzz target drive the same
//! checks, and each assertion of each check is itself tested with one
//! fabricated bad observation.
//!
//! Compositions are built from the language tables: every range pair, "or"
//! and "and" word, before/after phrase and phrase around a date of every
//! language in [`LANGUAGES`], so a new row or a new language is covered
//! without a new test.
//!
//! No rule has options of its own. An observation takes the [`Options`] it
//! runs under, and both engines draw them: every language, numeric order and
//! default century a caller can give (#558).
//!
//! The rules, as `docs/normalize-notes.md` states them:
//!
//! 1. Range forms agree ([`check_range_forms_agree`]).
//! 2. "Or" composes where every alternative reads alone, states its year and
//!    takes no era of another, or is refused
//!    exactly when the alternatives' readings combine in more ways than can
//!    be listed ([`check_or_composes`], N14, N19).
//! 3. Before and after compose: a form gives exactly what its row's meaning
//!    gives over the operand's readings, each qualifier on the part of the
//!    date the reading has it on, and is refused where that has no form over
//!    any of them. A period starts or ends at the operand's own start or end,
//!    as written, and no form states a year where the end it reads states none
//!    ([`check_open_composes`], N8, N14).
//! 4. Letter case never changes an answer ([`check_case`], N18).
//! 5. Every emitted string re-reads as itself ([`check_idempotent`], N13).
//! 6. Whitespace never changes an answer ([`check_whitespace`]).
//! 7. An option changes only what it resolves, or a refusal for an
//!    impossible date or for too many readings, whatever the other options
//!    are ([`check_options`], N5, N6).
//! 8. No masked year beside a stated one ([`check_no_masked_year`], N9).
//! 9. Readings are honest ([`check_honest`]).
//! 10. Letters beside a century word are a century exactly when they are a
//!     Roman numeral by its form ([`check_roman`], N15).
//! 11. Alternatives without a year, dates and periods, take the one the others
//!     state, and the list is refused when those do not state one year
//!     ([`check_shared_year`], N16).
//! 12. An era belongs to the year of any date: each date form with an era
//!     is that form's date in the year the era gives ([`check_era`], N3).
//! 13. A hyphen that touches a year is its minus sign beside what it is as a
//!     range separator, which it is not after a comma: after a date's other words it gives the date in the
//!     negative year and the range, and before them that date alone
//!     ([`check_signed_year`], N4).
//! 14. A winter or a summer of two adjacent years, or the one of a hemisphere
//!     that lies there, is one season across the turn of the year, or that
//!     season of the first year through the second; any other part of a year is
//!     the second alone ([`check_cross_year_season`], N17).
//! 15. What a range or a list writes once reads as if every item had it: an
//!     era, the word "century", the period after a part word, the century of a
//!     decade, and the month and the year of a day ([`check_written_once`], N1,
//!     N2, N6, N16, N20).
//! 16. One text has one numeric order: two all-numeric dates joined by a
//!     range sign or "or" are both read day first or both month first, in
//!     every reading ([`check_one_order`], N5).
//! 17. A phrase written for a value has one reading, and it is the value
//!     ([`check_phrase`]): a list joined by "and" is the set of all its
//!     members (N14), a range of units is that range in the set its first
//!     word names (N8), an interval whose end is said to be unknown has that
//!     end empty (N4), a part of a year is its code in that year (N7), a day
//!     with a time of day is the two (N21), and a date with clauses about its
//!     parts is that date with each part's own qualifier (N10). So are the words
//!     for a decade, a century and a millennium by their years (N2), for a date
//!     with an unknown part (N9), for a year beyond four digits (N3) and for a
//!     year with significant digits (N6), and for a range that is still running,
//!     in every form of a range ([`observe_open_end`], N8). A list joined
//!     by "and" with a side that is a one-of set has no value, and is refused
//!     (N14).
//! 18. A solidus between two items is a range sign and an "or": it gives what
//!     each gives, the range first ([`check_solidus`], N4).
//! 19. A shortened end year names the year its digits say, in every form, and
//!     the month or the sub-year code it may be is reported beside it
//!     ([`check_shortened_end`], N4, N13). Each part of that date has the
//!     qualifiers of the end it is in the range ([`check_marked_end`], N10).
//! 20. A date written with its year first, then its month's name and its day, is
//!     the date with its day first ([`check_year_first`], N5).
//! 21. A qualification symbol in round brackets is the symbol as a word of its
//!     own ([`check_bracketed_symbol`], N10).
//! 22. A lower bound and an upper bound joined by "and", in either order, are
//!     the range from the one to the other, or an impossible date where that
//!     is none ([`check_between`], N8, N14).
//! 23. A year with a hyphen for each unknown digit reads as the year with an
//!     `X` for each, wherever a year is read, and, where it has three known
//!     digits, then as that year left open ([`check_phrase`] over
//!     [`observe_hyphenated_year`], N2).
//! 24. A comma or a semicolon parts the items of a list as its word does: with
//!     the word before the last item alone the text is the list with the word
//!     between every two, and with no word it is that list for "or", then for
//!     "and" ([`check_parted`], N14).

use core::iter;

use alloc::{
    format,
    string::{String, ToString as _},
    vec,
    vec::Vec,
};

use edtf_core::{
    Date, DateField, Edtf, Interval, IntervalEndpoint, Qualifier, RangeItem, RangeOperand, Set,
    SetElement, SetKind, Year, YearKind,
};

use crate::{
    Century, Language, NoMatchReason, Note, NumericOrder, Options, Outcome,
    engine::{MAX_COMBINATIONS, has_month, is_number, list_sides, proved_order, states_era},
    lexer::{
        DASHES, Form, HYPHENS, Kind, Stops, Token, edtf, ends_with_a_fourth_place, is_beside_comma,
        lex, words,
    },
    normalize_with,
    tables::{Era, Frame, Lang, Open, Span, Unit, UnitOpen, UnknownEnd, lang_for},
};

#[cfg(test)]
#[path = "../../edtf-core/tests/support/normalize_options.rs"]
pub mod normalize_options;
#[cfg(test)]
mod proptests;

/// Every language the normaliser has tables for.
pub const LANGUAGES: [Language; 2] = [Language::English, Language::Russian];

/// Where `language` stands in [`LANGUAGES`]. The match is exhaustive, so a
/// new language does not compile until it is listed there.
#[must_use = "this only looks up the place, and has no other effect"]
pub const fn position(language: Language) -> usize {
    match language {
        Language::English => 0,
        Language::Russian => 1,
    }
}

/// What an outcome says, without its notes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Answer {
    /// The readings' EDTF strings in order: one for `Normalized`.
    Read(Vec<String>),
    /// `NoMatch`, with its reason.
    Refused(NoMatchReason),
}

impl Answer {
    /// The answer an outcome gives.
    #[must_use = "this only copies the answer out: it is compared with nothing here"]
    pub fn of(outcome: &Outcome) -> Self {
        match outcome.clone() {
            Outcome::Normalized(normalized) => Self::Read(vec![normalized.edtf]),
            Outcome::Ambiguous(ambiguous) => Self::Read(
                ambiguous
                    .interpretations
                    .into_iter()
                    .map(|interpretation| interpretation.edtf)
                    .collect(),
            ),
            Outcome::NoMatch { reason } => Self::Refused(reason),
        }
    }

    /// The EDTF strings read: none for a refusal.
    #[must_use = "this takes the answer, so dropping the strings loses them"]
    pub fn strings(self) -> Vec<String> {
        match self {
            Self::Read(strings) => strings,
            Self::Refused(_) => Vec::new(),
        }
    }
}

/// Inputs that were read, each with the answer it gave.
pub type Forms = Vec<(String, Answer)>;

/// The options a caller names: a language's tag, a numeric order's name and
/// the first year of a default century, as the wasm binding takes them.
///
/// `None` where one of them is no such name; a test holds that the fuzz
/// target draws none. The target's options come from here, since outside this
/// crate [`Options`] has no struct literal to name every field in: an option
/// added there does not compile here until it is a parameter, nor in the
/// target until it is drawn.
#[must_use = "options change no reading until the normaliser is given them with a text"]
pub fn named_options(
    language: &str,
    numeric_order: Option<&str>,
    default_century: Option<u16>,
) -> Option<Options> {
    Some(Options {
        language: match language {
            "en" => Language::English,
            "ru" => Language::Russian,
            _ => return None,
        },
        numeric_order: match numeric_order {
            None => None,
            Some("dayFirst") => Some(NumericOrder::DayFirst),
            Some("monthFirst") => Some(NumericOrder::MonthFirst),
            Some(_) => return None,
        },
        default_century: match default_century {
            None => None,
            Some(first_year) => Some(Century::new(first_year)?),
        },
    })
}

/// Each reading of an outcome: its value and its notes.
fn readings(outcome: &Outcome) -> Vec<(Edtf, Vec<Note>)> {
    match outcome.clone() {
        Outcome::Normalized(normalized) => vec![(normalized.value, normalized.notes)],
        Outcome::Ambiguous(ambiguous) => ambiguous
            .interpretations
            .into_iter()
            .map(|interpretation| (interpretation.value, interpretation.notes))
            .collect(),
        Outcome::NoMatch { reason: _ } => Vec::new(),
    }
}

/// Read every input under `options`.
fn observe_all(inputs: Vec<String>, options: Options) -> Forms {
    inputs
        .into_iter()
        .map(|input| {
            let answer = Answer::of(&normalize_with(&input, options));
            (input, answer)
        })
        .collect()
}

/// The readings of `input` that are one date. A month in digits may be a
/// shortened end year too, whose readings are two years (N13).
fn read_dates(input: &str, options: Options) -> Answer {
    let outcome = normalize_with(input, options);
    if let Outcome::NoMatch { reason } = outcome {
        return Answer::Refused(reason);
    }
    let dates = readings(&outcome)
        .into_iter()
        .filter_map(|(value, _)| matches!(value, Edtf::Date(_)).then(|| value.to_string()));
    Answer::Read(dates.collect())
}

/// Whether an EDTF string carries no qualifier.
fn unqualified(edtf: &str) -> bool {
    !edtf.contains(['?', '~', '%'])
}

/// Whether a date's year is `XXXX` (N9). `-XXXX` states its sign.
const fn year_less(date: &Date) -> bool {
    matches!(
        date.year().kind(),
        YearKind::Standard {
            negative: false,
            digits: [None, None, None, None],
        }
    )
}

/// Whether a date is N9's year-less date: a month or season under an `XXXX`
/// year.
const fn month_without_year(date: &Date) -> bool {
    year_less(date) && date.month().is_some()
}

/// The date an interval endpoint carries, if any.
const fn endpoint_date(endpoint: IntervalEndpoint) -> Option<Date> {
    match endpoint {
        IntervalEndpoint::Date(date)
        | IntervalEndpoint::OnOrBefore(date)
        | IntervalEndpoint::OnOrAfter(date) => Some(date),
        IntervalEndpoint::Open | IntervalEndpoint::Unknown => None,
    }
}

// ---------------------------------------------------------------------------
// Compositions, from the language tables

/// What the language's range forms write before their left side and between
/// their sides: each range pair, and each range sign, unspaced and spaced.
fn range_templates(pairs: &[(Option<&str>, &str)]) -> Vec<[String; 2]> {
    let mut templates: Vec<[String; 2]> = pairs
        .iter()
        .map(|&(lead, sep)| {
            let before = lead.map(|word| format!("{word} ")).unwrap_or_default();
            [before, format!(" {sep} ")]
        })
        .collect();
    for sign in HYPHENS.into_iter().chain(DASHES) {
        templates.push([String::new(), format!("{sign}")]);
        templates.push([String::new(), format!(" {sign} ")]);
    }
    templates
}

/// Every two-sided range form of `left` and `right`: each range pair of the
/// language, and each range sign, unspaced and spaced.
#[must_use = "this only writes the forms: none is read by the normaliser here"]
pub fn range_forms(left: &str, right: &str, language: Language) -> Vec<String> {
    range_templates(lang_for(language).range_pairs)
        .into_iter()
        .map(|[before, between]| format!("{before}{left}{between}{right}"))
        .collect()
}

/// "`left` or `right`", or "`left` and `right`", with `word` between them.
fn list_form(left: &str, word: &str, right: &str) -> String {
    format!("{left} {word} {right}")
}

/// "`left` or `right`", once per "or" word of the language.
#[must_use = "this only writes the forms: none is read by the normaliser here"]
pub fn or_forms(left: &str, right: &str, language: Language) -> Vec<String> {
    lang_for(language)
        .or_words
        .iter()
        .map(|word| list_form(left, word, right))
        .collect()
}

/// "`left` and `right`", once per "and" word of the language.
#[must_use = "this only writes the forms: none is read by the normaliser here"]
pub fn and_forms(left: &str, right: &str, language: Language) -> Vec<String> {
    lang_for(language)
        .and_words
        .iter()
        .map(|word| list_form(left, word, right))
        .collect()
}

/// What stands before a range of units ("some year"): the words, and what they
/// mean.
#[derive(Debug, Clone)]
struct UnitTemplate {
    /// The two words.
    phrase: String,
    /// The set the first makes.
    kind: SetKind,
    /// What the second names.
    unit: Unit,
}

/// Each word of `quantifiers` with each of `units` (N8).
fn unit_templates(quantifiers: &[(&str, SetKind)], units: &[(&str, Unit)]) -> Vec<UnitTemplate> {
    quantifiers
        .iter()
        .flat_map(|&(quantifier, kind)| {
            units.iter().map(move |&(name, unit)| UnitTemplate {
                phrase: format!("{quantifier} {name}"),
                kind,
                unit,
            })
        })
        .collect()
}

/// One before/after phrase of a language: a row, or a range sign with nothing
/// after it.
struct OpenTemplate {
    /// The phrase's words.
    phrase: String,
    /// What stands before the operand and after it, the spaces beside it
    /// included.
    around: [String; 2],
    /// What the phrase means.
    meaning: Open,
    /// What stands around a reading in the phrase its answers are held to: its
    /// own, when it is read before its operand, and a spaced hyphen, when it is
    /// a range sign. For any other, the first phrase of the same meaning that is
    /// read before ("on or after"): held to itself, a row with the wrong meaning
    /// would pass. `None` where the language has no such phrase.
    held_to: Option<[String; 2]>,
}

impl OpenTemplate {
    /// What the form of `operand` is pasted from.
    fn parts<'text>(&'text self, operand: &'text str) -> [&'text str; 3] {
        let [before, after] = &self.around;
        [before, operand, after]
    }

    /// Whether the form of `operand` is its phrase and the operand, each with
    /// its own tokens ([`keeps_tokens`]).
    ///
    /// A phrase written onto its operand ("pre-1850") is one token only there. A
    /// hyphen written onto three digits is a year's last digit too ("185-",
    /// "AD 185-"), which rule 23 holds. A phrase after an operand may end one that the operand
    /// opens ("from 1985" before "onwards"), which is a row of its own.
    fn keeps_tokens(&self, operand: &str, lang: &Lang) -> bool {
        let [before, _] = &self.around;
        let own = tokens_of(&[operand], lang);
        if before.ends_with('-') {
            let text = self.parts(operand).concat();
            let form = tokens_of(&[&text], lang);
            return form
                .split_first()
                .is_some_and(|(_, rest)| same_tokens(rest, &own));
        }
        let ends_frame = lang.open_frames.iter().any(|(frame, _)| {
            let opens = |token: &Token<'_>| token.is_row(frame.before, Stops::EndIgnored);
            before.is_empty() && self.phrase == frame.after.join(" ") && own.iter().any(opens)
        });
        let text = self.parts(operand).concat();
        let is_another = ends_frame || ends_with_a_fourth_place(&lex(&text, lang));
        !is_another
            && keeps_tokens(&self.parts(operand), lang)
            && !parts_a_sign(&self.parts(operand), lang)
    }
}

/// Every before/after row of a language: the phrases read before their
/// operand, then those read after it and those read around it (N8).
fn open_templates(
    phrases: &[(&[&str], Open)],
    postfixes: &[(&[&str], Open)],
    frames: &[(Frame, Open)],
) -> Vec<OpenTemplate> {
    let leading = |row: &[&str]| {
        let words = row.join(" ");
        let space = if words.ends_with('-') { "" } else { " " };
        [format!("{words}{space}"), String::new()]
    };
    let like = |meaning| {
        let mut rows = phrases.iter();
        rows.find(|phrase| phrase.1 == meaning)
            .map(|phrase| leading(phrase.0))
    };
    let before = phrases.iter().map(|&(row, meaning)| OpenTemplate {
        phrase: row.join(" "),
        around: leading(row),
        meaning,
        held_to: Some(leading(row)),
    });
    let after = postfixes.iter().map(|&(row, meaning)| OpenTemplate {
        phrase: row.join(" "),
        around: [String::new(), format!(" {}", row.join(" "))],
        meaning,
        held_to: like(meaning),
    });
    let on_both_sides = frames.iter().map(|&(frame, meaning)| OpenTemplate {
        phrase: frame_row(frame),
        around: [
            format!("{} ", frame.before.join(" ")),
            format!(" {}", frame.after.join(" ")),
        ],
        meaning,
        held_to: like(meaning),
    });
    before.chain(after).chain(on_both_sides).collect()
}

/// Each range sign after an operand with nothing after it, unspaced and spaced
/// (N8).
fn unended_templates() -> Vec<OpenTemplate> {
    HYPHENS
        .into_iter()
        .chain(DASHES)
        .flat_map(|sign| {
            ["", " "].map(|space| OpenTemplate {
                phrase: String::from(sign),
                around: [String::new(), format!("{space}{sign}")],
                meaning: Open::From,
                held_to: Some([String::new(), String::from(" -")]),
            })
        })
        .collect()
}

/// Every before/after phrase of the language.
fn every_open_template(lang: &Lang) -> Vec<OpenTemplate> {
    let mut all = open_templates(lang.open_phrases, lang.open_postfixes, lang.open_frames);
    all.extend(unended_templates());
    all
}

/// `operand` with each before/after phrase of the language.
#[must_use = "this only writes the forms: none is read by the normaliser here"]
pub fn open_forms(operand: &str, language: Language) -> Vec<String> {
    every_open_template(lang_for(language))
        .into_iter()
        .map(|template| template.parts(operand).concat())
        .collect()
}

/// One row of a language's tables, and the inputs built from it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RowInputs {
    /// The words of the row, each of which every input holds.
    pub row: String,
    /// The inputs: the row, with fixed digits and other rows of the language.
    pub inputs: Vec<String>,
}

/// Each of `rows` with the inputs `forms` builds from it.
fn row_inputs<Row>(
    rows: impl IntoIterator<Item = Row>,
    forms: impl Fn(&str) -> Vec<String>,
) -> Vec<RowInputs>
where
    Row: Into<String>,
{
    rows.into_iter()
        .map(|given| {
            let row = given.into();
            let inputs = forms(&row);
            RowInputs { row, inputs }
        })
        .collect()
}

/// XIX, XLV and XC, which between them hold every Roman digit, with each
/// letter the lookalike `letters` has for it (N15).
fn lookalike_numerals(letters: &[(char, char)]) -> Vec<String> {
    let every = roman_numerals();
    [19, 45, 90]
        .into_iter()
        // The subtractive form of a number is the last one listed.
        .filter_map(|number| every.iter().rfind(|numeral| numeral.0 == number))
        .map(|(_, capitals)| {
            let latin = capitals.to_lowercase();
            letters.iter().fold(latin, |typed, &(lookalike, letter)| {
                typed.replace(letter, &String::from(lookalike))
            })
        })
        .collect()
}

/// EDTF with each lookalike letter in the place of the letter it stands for
/// (N18).
fn letter_inputs(letters: &[(char, char)]) -> Vec<RowInputs> {
    letters
        .iter()
        .map(|&(lookalike, letter)| {
            let row = String::from(lookalike);
            let inputs = ["198X", "Y17E7", "1985-04-12T23:20:30Z"]
                .into_iter()
                .filter(|edtf| edtf.contains(letter))
                .map(|edtf| edtf.replace(letter, &row))
                .collect();
            RowInputs { row, inputs }
        })
        .collect()
}

/// Each ordinal suffix, with a century it is written in: an English one after
/// a number it goes with, a Russian one before a noun it agrees with. The last
/// suffix is feminine, and no century with a feminine noun reads (#525).
const SUFFIXED_CENTURIES: [(&str, &str); 10] = [
    ("st", "21st century"),
    ("nd", "22nd century"),
    ("rd", "23rd century"),
    ("th", "19th century"),
    ("-\u{439}", "19-\u{439} \u{432}\u{435}\u{43a}"),
    (
        "-\u{433}\u{43e}",
        "19-\u{433}\u{43e} \u{432}\u{435}\u{43a}\u{430}",
    ),
    ("-\u{43c}", "19-\u{43c} \u{432}\u{435}\u{43a}\u{435}"),
    (
        "-\u{43e}\u{43c}",
        "19-\u{43e}\u{43c} \u{432}\u{435}\u{43a}\u{435}",
    ),
    (
        "-\u{435}",
        "19-\u{435} \u{441}\u{442}\u{43e}\u{43b}\u{435}\u{442}\u{438}\u{435}",
    ),
    ("-\u{44f}", "19-\u{44f} \u{432}\u{435}\u{43a}"),
];

/// The century [`SUFFIXED_CENTURIES`] writes `suffix` in; none for a suffix
/// it does not name.
fn suffixed_centuries(suffix: &str) -> Vec<String> {
    SUFFIXED_CENTURIES
        .iter()
        .filter(|&&(known, _)| known == suffix)
        .map(|&(_, input)| input.into())
        .collect()
}

/// A year with each era phrase, in each place the phrase may stand (N3).
fn era_inputs(eras: &[(&[&str], Era)]) -> Vec<RowInputs> {
    eras.iter()
        .map(|&(words, era)| {
            let row = words.join(" ");
            let after = format!("500 {row}");
            let before = era.leads.then(|| format!("{row} 500"));
            let inputs = iter::once(after).chain(before).collect();
            RowInputs { row, inputs }
        })
        .collect()
}

/// The language's words for `unit`.
fn unit_names(unit: Unit, lang: &Lang) -> impl Iterator<Item = &'static str> {
    let units = lang.units.iter().filter(move |row| row.1 == unit);
    units.map(|row| row.0)
}

/// "Decade `first` to `last`" for the years that share their first `shared`
/// digits, by each name and each range sign the language has for it (N2).
fn year_group_forms([first, last]: [&str; 2], shared: usize, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    let bare = range_templates(lang.range_pairs)
        .into_iter()
        .filter(|[before, _]| before.is_empty());
    let signs: Vec<String> = bare.map(|[_, between]| between).collect();
    lang.year_groups
        .iter()
        .filter(|row| row.1 == shared)
        .flat_map(|(name, _)| {
            signs
                .iter()
                .map(move |sign| format!("{name} {first}{sign}{last}"))
        })
        .collect()
}

/// "An unknown `unit` in `whole`", with each noise word of the language that may
/// stand between them, or with none; a year is part of nothing (N9).
fn unknown_forms(unit: Unit, whole: &str, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    let mut forms = Vec::new();
    for phrase in lang.unknown_phrases {
        for name in unit_names(unit, lang) {
            let opened = format!("{} {name}", phrase.join(" "));
            if !whole.is_empty() {
                forms.extend(
                    lang.noise_leading
                        .iter()
                        .map(|noise| format!("{opened} {noise} {whole}")),
                );
            }
            forms.push(format!("{opened} {whole}").trim_end().into());
        }
    }
    forms
}

/// "Some year from `start` to `end`, estimated to be `estimate`", once per row
/// of each table it is made of (N6).
fn estimate_forms(ends: [&str; 2], estimate: &str, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    let [start, end] = ends;
    let mut forms = Vec::new();
    for template in unit_templates(lang.quantifiers, lang.units) {
        if (template.kind, template.unit) != (SetKind::OneMember, Unit::Year) {
            continue;
        }
        for (lead, sep) in lang.unit_ranges {
            let range = format!("{} {lead} {start} {sep} {end}", template.phrase);
            let rows = lang.estimate_phrases.iter();
            forms.extend(rows.map(|row| format!("{range}, {} {estimate}", row.join(" "))));
        }
    }
    forms
}

/// Two years, two months or two days, in order.
const fn unit_sample(unit: Unit) -> [&'static str; 2] {
    match unit {
        Unit::Year => ["1670", "1673"],
        Unit::Month => ["1985-04", "1985-06"],
        Unit::Day => ["1985-04-12", "1985-04-15"],
    }
}

/// A range of each unit, in each set, with each of `ranges` (N8).
fn unit_inputs(
    quantifiers: &[(&str, SetKind)],
    units: &[(&str, Unit)],
    ranges: &[(&str, &str)],
) -> Vec<RowInputs> {
    unit_templates(quantifiers, units)
        .into_iter()
        .flat_map(
            |UnitTemplate {
                 phrase,
                 kind: _,
                 unit,
             }| {
                let [start, end] = unit_sample(unit);
                ranges.iter().map(move |(lead, sep)| RowInputs {
                    row: format!("{phrase} {lead} {sep}"),
                    inputs: vec![format!("{phrase} {lead} {start} {sep} {end}")],
                })
            },
        )
        .collect()
}

/// `date` inside the phrase `frame`.
fn in_frame(Frame { before, after }: Frame, date: &str) -> String {
    let words = [before, &[date], after].concat();
    words.join(" ")
}

/// Each phrase written around `date`: a range of units open on one side, in
/// the set that takes one (N8), and an interval with an unknown end (N4).
#[must_use = "this only writes the forms: none is read by the normaliser here"]
pub fn framed_forms(date: &str, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    let opens = unit_templates(lang.quantifiers, lang.units)
        .into_iter()
        .filter(|template| template.kind == SetKind::AllMembers)
        .flat_map(
            |UnitTemplate {
                 phrase,
                 kind: _,
                 unit: _,
             }| {
                lang.unit_opens
                    .iter()
                    .map(move |&(frame, _)| format!("{phrase} {}", in_frame(frame, date)))
            },
        );
    let unknown = lang
        .unknown_ends
        .iter()
        .map(|&(frame, _)| in_frame(frame, date));
    opens.chain(unknown).collect()
}

/// The words of a phrase written around a date, as one row.
fn frame_row(Frame { before, after }: Frame) -> String {
    [before, after].concat().join(" ")
}

/// A range of each unit open on each side (N8), and an interval with each
/// unknown end (N4).
fn framed_inputs(
    templates: Vec<UnitTemplate>,
    opens: &[(Frame, UnitOpen)],
    unknown_ends: &[(Frame, UnknownEnd)],
) -> Vec<RowInputs> {
    let unknown = unknown_ends.iter().map(|&(frame, _)| RowInputs {
        row: frame_row(frame),
        inputs: vec![in_frame(frame, "1985")],
    });
    templates
        .into_iter()
        .filter(|template| template.kind == SetKind::AllMembers)
        .flat_map(
            |UnitTemplate {
                 phrase,
                 kind: _,
                 unit,
             }| {
                let [date, _] = unit_sample(unit);
                opens.iter().map(move |&(frame, _)| RowInputs {
                    row: format!("{phrase} {}", frame_row(frame)),
                    inputs: vec![format!("{phrase} {}", in_frame(frame, date))],
                })
            },
        )
        .chain(unknown)
        .collect()
}

/// A year with each before/after phrase of `rows`, and with each range sign after
/// it (N8).
fn open_inputs(rows: Vec<OpenTemplate>) -> Vec<RowInputs> {
    rows.into_iter()
        .chain(unended_templates())
        .map(|template| {
            let inputs = vec![template.parts("1985").concat()];
            let row = template.phrase;
            RowInputs { row, inputs }
        })
        .collect()
}

/// Two years with each range pair and each range sign, and a year before each of
/// `ends` with each range pair and a hyphen, unspaced and spaced (N8).
fn range_inputs(pairs: &[(Option<&str>, &str)], ends: &[&[&str]]) -> Vec<RowInputs> {
    let templates = range_templates(pairs);
    let open = row_inputs(ends.iter().map(|row| row.join(" ")), |end| {
        templates
            .iter()
            .take(pairs.len().saturating_add(2))
            .map(|[before, between]| format!("{before}1985{between}{end}"))
            .collect()
    });
    let closed = templates.iter().map(|[before, between]| RowInputs {
        row: [before.trim(), between.trim()].join(" ").trim().into(),
        inputs: vec![format!("{before}1914{between}1920")],
    });
    closed.chain(open).collect()
}

/// Every part of a year, with a year and without (N7), and a day, a month, a part
/// of a year and a decade with each of `of_words` after them (N5, N6): the decade
/// has the suffix `decade`, and its century the word `century`.
fn part_inputs(
    months: &[(&str, u8)],
    named: &[(&[&str], u8)],
    of_words: &[&str],
    [decade, century]: [&str; 2],
) -> Vec<RowInputs> {
    let parts = row_inputs(named.iter().map(|row| row.0.join(" ")), |part| {
        vec![format!("{part} 1985"), part.into()]
    });
    let of_rows = row_inputs(of_words.iter().copied(), |of| {
        let day = months.iter().take(1);
        let part = named.iter().take(1);
        day.flat_map(|(month, _)| {
            [
                format!("12 {of} {month} 1985"),
                format!("{month} {of} 1985"),
                format!("12 {month} {of} 1985"),
            ]
        })
        .chain(part.map(|(row, _)| format!("{} {of} 1985", row.join(" "))))
        .chain([format!("80{decade} {of} 19 {century}")])
        .collect()
    });
    [parts, of_rows].concat()
}

/// A time of day after each of `at_words`, and before each of `utc_words` with
/// each form of a shift (N21).
fn time_inputs(at_words: &[&str], utc_words: &[&str]) -> Vec<RowInputs> {
    let at_rows = row_inputs(at_words.iter().copied(), |at| {
        vec![format!("1985-04-12 {at} 23:20:30")]
    });
    let utc_rows = row_inputs(utc_words.iter().copied(), |utc| {
        ["", "+04:30", "-05"]
            .map(|shift| format!("1985-04-12 23:20:30 {utc}{shift}"))
            .into()
    });
    [at_rows, utc_rows].concat()
}

/// Every unit with every row of `doubts`, in a clause after each of `articles`
/// (N10).
fn doubt_inputs(
    articles: &[&str],
    units: &[(&str, Unit)],
    doubts: &[(&[&str], Qualifier)],
) -> Vec<RowInputs> {
    let clause = |article, unit, said: &[&str]| format!("{article} {unit} {}", said.join(" "));
    articles
        .iter()
        .flat_map(|article| units.iter().map(move |(unit, _)| (article, unit)))
        .flat_map(|(article, unit)| {
            doubts
                .iter()
                .map(move |(said, _)| clause(article, unit, said))
        })
        .map(|row| RowInputs {
            row: row.clone(),
            inputs: vec![format!("1985-04-12, {row}")],
        })
        .collect()
}

/// A run of years by each of its names, with each range sign (N2).
fn year_group_inputs(groups: &[(&str, usize)], language: Language) -> Vec<RowInputs> {
    groups
        .iter()
        .map(|&(name, shared)| {
            let last = match shared {
                1 => "1999",
                2 => "1099",
                _ => "1009",
            };
            RowInputs {
                row: name.into(),
                inputs: year_group_forms(["1000", last], shared, language),
            }
        })
        .collect()
}

/// A year after each word of `leading`, and before each of `trailing`.
fn edge_inputs(leading: [&[&str]; 3], trailing: [&[&str]; 3]) -> Vec<RowInputs> {
    let before = row_inputs(leading.concat(), |word| vec![format!("{word} 1985")]);
    let after = row_inputs(trailing.concat(), |word| vec![format!("1985 {word}")]);
    [before, after].concat()
}

/// Each lookalike letter in the numeral of a century, before `century` (N15).
fn roman_inputs(letters: &[(char, char)], century: &str) -> Vec<RowInputs> {
    row_inputs(letters.iter().map(|row| row.0), |letter| {
        lookalike_numerals(letters)
            .into_iter()
            .filter(|numeral| numeral.contains(letter))
            .map(|numeral| format!("{numeral} {century}"))
            .collect()
    })
}

/// A year with commas between its groups of digits, where `written` says that
/// the language does so (N3).
fn grouped_inputs(written: bool) -> Vec<RowInputs> {
    row_inputs(written.then_some("year 170,000,000"), |year| {
        vec![year.into()]
    })
}

/// A date with each of its parts unknown, by each phrase for it (N9).
fn unknown_inputs(phrases: &[&[&str]], language: Language) -> Vec<RowInputs> {
    row_inputs(phrases.iter().map(|row| row.join(" ")), |phrase| {
        [
            (Unit::Year, ""),
            (Unit::Month, "1985"),
            (Unit::Day, "1985"),
            (Unit::Day, "1985-04"),
        ]
        .into_iter()
        .filter_map(|(unit, whole)| {
            let mut forms = unknown_forms(unit, whole, language).into_iter();
            forms.rfind(|form| form.starts_with(phrase))
        })
        .collect()
    })
}

/// A year with an estimate, by each phrase for it (N6).
fn estimate_inputs(phrases: &[&[&str]], language: Language) -> Vec<RowInputs> {
    row_inputs(phrases.iter().map(|row| row.join(" ")), |phrase| {
        let mut forms = estimate_forms(["1900", "1999"], "1950", language);
        forms.retain(|form| form.contains(phrase));
        forms
    })
}

/// Inputs from every row of every table of `language`, at least one a row,
/// and one from every range sign. The language reads each, but for an
/// explicit "no date" (N12).
///
/// `Lang` is taken apart with every field named, so a table added to it does
/// not compile until it has inputs here.
#[must_use = "this only writes the inputs: none is read by the normaliser here"]
pub fn table_inputs(language: Language) -> Vec<RowInputs> {
    let lang = lang_for(language);
    let Lang {
        months,
        groupings,
        of_words,
        at_words,
        utc_words,
        articles,
        doubts,
        ordinal_words,
        ordinal_suffixes,
        approx_leading,
        approx_attached,
        uncertain_leading,
        approx_trailing,
        uncertain_trailing,
        noise_leading,
        noise_trailing,
        explicit_no_date,
        eras,
        century_words,
        decade_suffixes,
        modifiers,
        open_phrases,
        open_postfixes,
        open_frames,
        or_words,
        and_words,
        units,
        quantifiers,
        unit_ranges,
        unit_opens,
        unknown_ends,
        year_groups,
        unknown_phrases,
        estimate_phrases,
        groups_digits,
        range_pairs,
        open_ends,
        roman_centuries,
        edtf_letters,
        roman_letters,
        implied_numeric_order,
    } = *lang;
    let century = century_words.first().copied().unwrap_or_default();
    let decade = decade_suffixes.first().copied().unwrap_or_default();
    let ordinal = |word: &str| vec![format!("{word} {century}")];
    [
        row_inputs(months.iter().map(|row| row.0), |month| {
            vec![format!("{month} 1985"), format!("12 {month} 1985")]
        }),
        part_inputs(
            months,
            &parts_of_year(groupings, modifiers),
            of_words,
            [decade, century],
        ),
        time_inputs(at_words, utc_words),
        doubt_inputs(articles, units, doubts),
        row_inputs(ordinal_words.iter().map(|row| row.0), ordinal),
        row_inputs(ordinal_suffixes.iter().copied(), suffixed_centuries),
        edge_inputs(
            [approx_leading, uncertain_leading, noise_leading],
            [approx_trailing, uncertain_trailing, noise_trailing],
        ),
        row_inputs(approx_attached.iter().copied(), |prefix| {
            vec![format!("{prefix}1985"), format!("{prefix}1980{decade}")]
        }),
        row_inputs(explicit_no_date.iter().map(|row| row.join(" ")), |phrase| {
            vec![phrase.into()]
        }),
        era_inputs(eras),
        row_inputs(century_words.iter().copied(), |word| {
            vec![format!("19 {word}")]
        }),
        row_inputs(decade_suffixes.iter().copied(), |suffix| {
            vec![format!("1980{suffix}"), format!("80{suffix}")]
        }),
        row_inputs(modifiers.iter().map(|row| row.0.join(" ")), |part| {
            vec![format!("{part} 19 {century}")]
        }),
        row_inputs(roman_centuries.then_some("XIX"), ordinal),
        roman_inputs(roman_letters, century),
        row_inputs(implied_numeric_order.map(|_| "12.04.1985"), |date| {
            vec![date.into()]
        }),
        letter_inputs(edtf_letters),
        row_inputs([or_words, and_words].concat(), |word| {
            vec![list_form("1914", word, "1920")]
        }),
        open_inputs(open_templates(open_phrases, open_postfixes, open_frames)),
        range_inputs(range_pairs, open_ends),
        unit_inputs(quantifiers, units, unit_ranges),
        framed_inputs(unit_templates(quantifiers, units), unit_opens, unknown_ends),
        year_group_inputs(year_groups, language),
        unknown_inputs(unknown_phrases, language),
        estimate_inputs(estimate_phrases, language),
        grouped_inputs(groups_digits),
    ]
    .concat()
}

/// How a date form finds its year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum YearPlace {
    /// It is a word of its own: "15 March 1985", "1985 June".
    Word,
    /// It is the last of three numbers: "15/03/1985".
    LastNumber,
    /// Its four digits alone tell it from the other numbers: "1985/03/15",
    /// "3/1985".
    FourDigits,
}

/// A date form the engine builds with a year: the text on each side of it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct YearForm {
    /// What stands before the year, the space between them included.
    pub before: String,
    /// How the year is found.
    pub place: YearPlace,
    /// What stands after the year, the space between them included.
    pub after: String,
}

impl YearForm {
    /// The form with `year` in the place of its year.
    #[must_use = "this only writes the form: the normaliser does not read it here"]
    pub fn with(&self, year: &str) -> String {
        format!("{}{year}{}", self.before, self.after)
    }
}

/// Every row that names a part of a year, and its sub-year code: those that
/// name nothing else, and the halves and quarters among the part words (N7).
fn parts_of_year<'table>(
    groupings: &[(&'table [&'table str], u8)],
    modifiers: &[(&'table [&'table str], Span)],
) -> Vec<(&'table [&'table str], u8)> {
    let coded = modifiers
        .iter()
        .filter_map(|&(row, span)| Some((row, span.sub_year_code()?)));
    groupings.iter().copied().chain(coded).collect()
}

/// The name of each month and of each part of a year.
fn named_parts(lang: &Lang) -> Vec<String> {
    let months = lang.months.iter().map(|row| row.0.into());
    let parts = parts_of_year(lang.groupings, lang.modifiers)
        .into_iter()
        .map(|row| row.0.join(" "));
    months.chain(parts).collect()
}

/// The one list of the date forms the engine builds with a year, on the
/// `day`th of a month.
///
/// They are the year alone, beside each month and part of a year of the
/// language, beside each month and a day, under an unknown part, and in digits
/// alone.
///
/// An arm of the engine that reads a year has its forms here, and every rule
/// over the year of a date takes them from here.
#[must_use = "this only writes the forms: none is read by the normaliser here"]
pub fn year_forms(language: Language, day: u8) -> Vec<YearForm> {
    let lang = lang_for(language);
    let form = |before: String, place, after: String| YearForm {
        before,
        place,
        after,
    };
    let word = |before, after| form(before, YearPlace::Word, after);
    let mut forms = vec![word(String::new(), String::new())];
    for name in named_parts(lang) {
        forms.push(word(format!("{name} "), String::new()));
        forms.push(word(String::new(), format!(" {name}")));
    }
    for &of in lang.of_words {
        for (part, _) in parts_of_year(lang.groupings, lang.modifiers) {
            forms.push(word(format!("{} {of} ", part.join(" ")), String::new()));
        }
        for (month, _) in lang.months {
            forms.push(word(format!("{month} {of} "), String::new()));
            for before_month in [format!("{day} "), format!("{day} {of} ")] {
                let day_of_month = format!("{before_month}{month} ");
                forms.push(word(format!("{day_of_month}{of} "), String::new()));
            }
            forms.push(word(format!("{day} {of} {month} "), String::new()));
        }
    }
    let ordinals = lang.ordinal_suffixes.iter().copied();
    for (suffix, &(month, _)) in iter::once("").chain(ordinals).cycle().zip(lang.months) {
        forms.push(word(format!("{day}{suffix} {month} "), String::new()));
        forms.push(word(format!("{month} {day}{suffix}, "), String::new()));
        forms.push(word(String::new(), format!(" {month} {day}{suffix}")));
    }
    // A part of the date that is unknown, in the year or in a month of it.
    for part in [Unit::Month, Unit::Day] {
        let opened = unknown_forms(part, "", language);
        forms.extend(
            opened
                .iter()
                .map(|phrase| word(format!("{phrase} "), String::new())),
        );
        let months = lang.months.iter().filter(|_| part == Unit::Day);
        for (phrase, &(month, _)) in opened.iter().cycle().zip(months) {
            forms.push(word(format!("{phrase} {month} "), String::new()));
        }
    }
    for sign in ["/", ".", "-"] {
        let last = format!("{day}{sign}03{sign}");
        forms.push(form(last, YearPlace::LastNumber, String::new()));
        for month in ["3", "03"] {
            let before = format!("{month}{sign}");
            forms.push(form(before, YearPlace::FourDigits, String::new()));
            for after in [
                format!("{sign}{month}"),
                format!("{sign}{month}{sign}{day}"),
            ] {
                forms.push(form(String::new(), YearPlace::FourDigits, after));
            }
        }
    }
    forms
}

/// How loosely a word of a composition binds, tightest first: "or" lists
/// before/after phrases (N14), and a before/after phrase takes a range (N8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    /// A range word, or a hyphen that is a range candidate (N4).
    Range,
    /// A before/after phrase.
    Open,
    /// An "or" word, or a semicolon. An "and" that joins a list is told by
    /// [`lists_members`], and a comma that parts one by [`parts_at_commas`].
    Alternative,
}

/// The level of a word, if it composes. One EDTF value does not, whatever
/// hyphens it holds ("-0044"). A word of two tables has the tighter level:
/// Russian "до" ends a range and says "before". A year of three digits and one
/// hyphen is left open too, with a mark or without ("185-", "185-?", N2).
fn level(word: &[Token<'_>], lang: &Lang) -> Option<Level> {
    let holds = |row: &[&str], stops| matches!(word, [token] if token.is_row(row, stops));
    let ranges = |&(lead, sep): &(Option<&str>, &str)| {
        lead.into_iter()
            .chain([sep])
            .any(|end| holds(&[end], Stops::Kept))
    };
    let written = edtf(word);
    let hyphens = word.iter().filter(|token| token.is_hyphen()).count();
    if hyphens == 1 && written.is_some_and(|year| year.form == Form::Hyphens) {
        Some(Level::Open)
    } else if written.is_some() {
        None
    } else if word.iter().any(Token::is_hyphen) || lang.range_pairs.iter().any(ranges) {
        Some(Level::Range)
    } else if lang
        .open_phrases
        .iter()
        .chain(lang.open_postfixes)
        .any(|&(row, _)| holds(row, Stops::EndIgnored))
    {
        Some(Level::Open)
    } else {
        let alternative = lang.or_words.iter().any(|&or| holds(&[or], Stops::Kept));
        (alternative || word.iter().any(Token::is_semicolon)).then_some(Level::Alternative)
    }
}

/// Whether `text` lists the members of a set: an "and" in it joins two sides,
/// and is not the second word of a range (N14).
fn lists_members(text: &str, lang: &Lang) -> bool {
    list_sides(&lex(text, lang), lang.and_words, lang).len() > 1
}

/// Whether `input` is outside the grammar, which an impossible date is not.
fn is_unread(input: &str, options: Options) -> bool {
    Answer::of(&normalize_with(input, options)) == Answer::Refused(NoMatchReason::OutOfGrammar)
}

/// Whether `text` is a list that only its commas part: it reads, and with a
/// space for each of them it does not (N14). The comma before a clause about a
/// date's parts is the clause's (N10).
fn parts_at_commas(text: &str, options: Options) -> bool {
    let tokens = lex(text, lang_for(options.language));
    let mut spaced = String::new();
    let mut before_clause = false;
    for token in tokens.iter().rev() {
        let parts = token.may_part() && !before_clause;
        spaced.insert_str(0, if parts { " " } else { token.typed });
        if !token.is_blank() {
            before_clause = matches!(
                token.kind,
                Kind::Doubt {
                    parts: _,
                    qualifier: _
                }
            );
        }
    }
    spaced != text && is_unread(&spaced, options) && !is_unread(text, options)
}

/// Whether every word of `part` binds more tightly than `template`, so that
/// a form at that level takes it whole. An "and" that joins the members of a
/// set binds as an "or" does, and so does a comma that parts a list.
fn binds_within(part: &str, template: Level, options: Options) -> bool {
    let lang = lang_for(options.language);
    if lists_members(part, lang) || parts_at_commas(part, options) {
        return false;
    }
    words(&lex(part, lang))
        .filter_map(|word| level(word, lang))
        .all(|level| level < template)
}

/// The tokens of `parts`, each lexed by itself, without the white space
/// between them: pasting parts together never changes it.
fn tokens_of<'text>(parts: &[&'text str], lang: &Lang) -> Vec<Token<'text>> {
    parts
        .iter()
        .flat_map(|part| lex(part, lang))
        .filter(|token| token.kind != Kind::Space)
        .collect()
}

/// Whether the text `parts` make, pasted together, has a comma of one beside a
/// hyphen of another, across which that is no range sign (N14): "1985," and "-".
fn parts_a_sign(parts: &[&str], lang: &Lang) -> bool {
    let signs = |text: &str| {
        let tokens = lex(text, lang);
        let beside =
            |&(at, token): &(usize, &Token<'_>)| token.is_hyphen() && is_beside_comma(&tokens, at);
        (0..).zip(&tokens).filter(beside).count()
    };
    signs(&parts.concat()) > parts.iter().map(|part| signs(part)).sum()
}

/// Whether the text `parts` make, pasted together, has the parts' own
/// tokens. A text that lexes otherwise is another text: "1985" and "XX"
/// around a hyphen write one date.
fn keeps_tokens(parts: &[&str], lang: &Lang) -> bool {
    let text = parts.concat();
    same_tokens(&tokens_of(&[&text], lang), &tokens_of(parts, lang))
}

/// Whether the lexer decided the same of `left` and `right`, token by token.
fn same_tokens(left: &[Token<'_>], right: &[Token<'_>]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(one, other)| one.reads_as(other))
}

/// Assert every form gave the first form's answer.
///
/// # Panics
///
/// When two forms disagree.
fn check_agree(rule: &str, forms: &[(String, Answer)]) {
    if let Some(first) = forms.first() {
        for form in forms {
            assert_eq!(
                form.1, first.1,
                "{rule}: {:?} gives {:?}, {:?} gives {:?}",
                form.0, form.1, first.0, first.1
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Range forms agree

/// What `input` reads alone as, when that is one unqualified reading.
fn one_reading(input: &str, options: Options) -> Option<Edtf> {
    match normalize_with(input, options) {
        Outcome::Normalized(normalized) => {
            unqualified(&normalized.edtf).then_some(normalized.value)
        }
        Outcome::Ambiguous(_) | Outcome::NoMatch { reason: _ } => None,
    }
}

/// The date `input` reads alone as, when that is its one unqualified reading.
fn one_date(input: &str, options: Options) -> Option<Date> {
    match one_reading(input, options)? {
        Edtf::Date(date) => Some(date),
        Edtf::DateTime(_) | Edtf::Interval(_) | Edtf::Set(_) | Edtf::Range(_) => None,
    }
}

/// Whether a hyphen makes `text` one word that is a date in digits: a month
/// number and a year of four digits ("1985-4 BC", N5), and no range.
fn is_joined_date(text: &str, options: Options) -> bool {
    let tokens = lex(text, lang_for(options.language));
    words(&tokens).nth(1).is_none() && one_date(text, options).is_some()
}

/// `options` as they stand for each of `parts` once they are one text: one
/// for each numeric order the text may be in, and the same one twice where
/// something settles it (N5).
///
/// A part read alone under them is read as it is in the text. `None` where two
/// parts prove opposite orders, which no text has.
fn in_one_text(parts: &[&str], options: Options) -> Option<[Options; 2]> {
    let lang = lang_for(options.language);
    let proofs: Vec<NumericOrder> = parts
        .iter()
        .filter_map(|part| proved_order(&lex(part, lang), lang))
        .collect();
    let proved = proofs.first().copied();
    if proofs.iter().any(|&order| Some(order) != proved) {
        return None;
    }
    let only = proved
        .or(options.numeric_order)
        .or(lang.implied_numeric_order);
    Some(
        [NumericOrder::DayFirst, NumericOrder::MonthFirst].map(|order| Options {
            numeric_order: Some(only.unwrap_or(order)),
            ..options
        }),
    )
}

/// What `read` gives under each of `orders`, where that is the same.
fn in_either_order<T>(orders: [Options; 2], read: impl Fn(Options) -> Option<T>) -> Option<T>
where
    T: PartialEq,
{
    let [one, other] = orders.map(read);
    one.filter(|read_in_one| other.as_ref() == Some(read_in_one))
}

/// Every range form of `left` and `right` that is the same text as its parts:
/// an unspaced hyphen before "06-02-1972" can write "1972-06-02" (N4).
fn whole_range_forms(left: &str, right: &str, lang: &Lang) -> Vec<String> {
    range_templates(lang.range_pairs)
        .into_iter()
        .filter(|[before, between]| {
            let parts = [before, left, between, right];
            keeps_tokens(&parts, lang) && !parts_a_sign(&parts, lang)
        })
        .map(|[before, between]| format!("{before}{left}{between}{right}"))
        .collect()
}

/// Every range form of `left` and `right` that is the same text as its
/// parts ([`keeps_tokens`]) and no one date ([`is_joined_date`]), read.
///
/// `None` unless each side reads alone as one unqualified date and holds no
/// range candidate or looser word.
#[must_use = "an observation asserts nothing until `check_range_forms_agree` is given it"]
pub fn observe_range_forms(left: &str, right: &str, options: Options) -> Option<Forms> {
    let lang = lang_for(options.language);
    [left, right]
        .into_iter()
        .all(|side| binds_within(side, Level::Range, options) && one_date(side, options).is_some())
        .then(|| {
            let mut forms = whole_range_forms(left, right, lang);
            forms.retain(|text| !is_joined_date(text, options));
            observe_all(forms, options)
        })
}

/// Rule 1: every range form of two dates that keeps their tokens gives the
/// same outcome.
///
/// # Panics
///
/// When two forms disagree.
pub fn check_range_forms_agree(forms: &[(String, Answer)]) {
    check_agree("range forms disagree", forms);
}

// ---------------------------------------------------------------------------
// 2. "Or" composes (N14)

/// What "A or B" was expected to give, and what each form gave.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OrObservation {
    /// The one-of set of A's and B's elements in written order, each
    /// written once; one date, date and time or interval alone is itself.
    pub expected: String,
    /// How many ways the readings of A's and B's alternatives combine.
    pub combinations: usize,
    /// Each "or" form, read.
    pub forms: Forms,
}

/// The elements a set of `kind` holding `value` would take: none for a set of
/// the other kind, which it cannot hold.
fn members_of(kind: SetKind, value: Edtf) -> Option<Vec<SetElement>> {
    match value {
        Edtf::Date(date) => Some(vec![SetElement::Date(date)]),
        Edtf::DateTime(date_time) => Some(vec![SetElement::DateTime(date_time)]),
        Edtf::Interval(interval) => Some(vec![SetElement::Interval(interval)]),
        Edtf::Set(set) if set.kind() == kind => Some(set.elements().to_vec()),
        Edtf::Range(range) => Some(
            range
                .items()
                .iter()
                .copied()
                .map(SetElement::Range)
                .collect(),
        ),
        Edtf::Set(_) => None,
    }
}

/// Whether `value` is a year-less date, or a period with no year at either end
/// (N16).
fn lacks_year(value: &Edtf) -> bool {
    match value {
        Edtf::Date(date) => month_without_year(date),
        Edtf::Interval(period) => {
            let ends = [period.start(), period.end()].map(endpoint_date);
            ends.iter().flatten().all(month_without_year)
        }
        Edtf::DateTime(_) | Edtf::Set(_) | Edtf::Range(_) => false,
    }
}

/// The elements a one-of set holding `value` would take ([`members_of`]).
fn elements(value: Edtf) -> Option<Vec<SetElement>> {
    members_of(SetKind::OneMember, value)
}

/// Whether a reading of `alternative` alone holds N9's year-less date, a
/// month or season under `XXXX`, or a period of such dates.
fn leaves_year_out(alternative: &str, options: Options) -> bool {
    readings(&normalize_with(alternative, options))
        .into_iter()
        .filter_map(|(value, _)| elements(value))
        .flatten()
        .any(|element| {
            if let SetElement::Interval(period) = element {
                lacks_year(&Edtf::Interval(period))
            } else {
                element_date(&element).is_some_and(|date| month_without_year(&date))
            }
        })
}

/// Whether an alternative that states a year or a century and no era stands
/// before one that states an era, which may be its era too (N20).
fn may_take_an_era(listed: &[String], options: Options) -> bool {
    let lang = lang_for(options.language);
    let has_era = |alternative: &String| {
        lex(alternative, lang)
            .iter()
            .any(|token| states_era(token, lang))
    };
    listed
        .iter()
        .skip_while(|alternative| has_era(alternative) || leaves_year_out(alternative, options))
        .any(has_era)
}

/// Whether an alternative with a number that has a decade suffix stands beside
/// one that has one too, before it with a century, or with a month on either
/// side: that one may say what the first is (N2, N6, N16).
fn may_take_a_form(listed: &[String], options: Options) -> bool {
    let lang = lang_for(options.language);
    let texts: Vec<Vec<Token<'_>>> = listed.iter().map(|text| lex(text, lang)).collect();
    let in_form = |text: &Vec<Token<'_>>| text.iter().any(Token::has_decade_suffix);
    let has_century = |text: &Vec<Token<'_>>| {
        let is_word = |token: &Token<'_>| lang.century_words.contains(&token.word());
        text.iter().any(is_word)
    };
    let has_month_name = |text: &Vec<Token<'_>>| {
        let is_month = |token: &Token<'_>| {
            let mut names = lang.months.iter().map(|month| month.0);
            names.any(|name| token.is(name, Stops::EndIgnored))
        };
        text.iter().any(is_month)
    };
    let formed: Vec<&Vec<Token<'_>>> = texts.iter().filter(|text| in_form(text)).collect();
    formed.iter().skip(1).any(|text| has_century(text))
        || (formed.len() > 1 && formed.iter().any(|text| has_month_name(text)))
}

/// Whether an alternative that ends with a part word, or with the head of one
/// ("first" beside "second half"), stands before one that opens with a part
/// word and its period, which may be the first's too (N1).
///
/// A range sign ends a period: "first half to July 1163" opens with none.
fn may_take_a_period(listed: &[String], options: Options) -> bool {
    let lang = lang_for(options.language);
    let texts: Vec<Vec<Token<'_>>> = listed.iter().map(|text| lex(text, lang)).collect();
    let row_of = |token: &Token<'_>| {
        let mut rows = lang.modifiers.iter().map(|part| part.0);
        rows.find(|row| token.is_row(row, Stops::EndIgnored))
    };
    let ends_with_part = |text: &Vec<Token<'_>>| {
        let last = text.iter().rev().find(|token| !token.is_blank());
        last.is_some_and(|token| {
            let is_head =
                |row: &[&str]| matches!(row, [head, _, ..] if token.is(head, Stops::EndIgnored));
            row_of(token).is_some() || lang.modifiers.iter().any(|part| is_head(part.0))
        })
    };
    let dated = |token: &Token<'_>| is_number(token, lang) || has_month(token, lang);
    let is_sign = |token: &Token<'_>| {
        let is_word = |pair: &(Option<&str>, &str)| token.is(pair.1, Stops::Kept);
        token.is_hyphen() || lang.range_pairs.iter().any(is_word)
    };
    let opens_with_period = |text: &Vec<Token<'_>>| {
        let Some(at) = text
            .iter()
            .position(|token| row_of(token).is_some() || dated(token))
        else {
            return false;
        };
        let Some((part, after)) = text.get(at..).and_then(<[Token<'_>]>::split_first) else {
            return false;
        };
        let mut rest = after.iter().peekable();
        // One word is written onto its period with a hyphen: "mid-1850".
        if !matches!(part.kind, Kind::Phrase(_)) {
            rest.next_if(|token| token.is_hyphen());
        }
        let period = rest.find(|token| dated(token) || is_sign(token));
        row_of(part).is_some() && period.is_some_and(dated)
    };
    texts
        .iter()
        .skip_while(|text| !ends_with_part(text))
        .skip(1)
        .any(opens_with_period)
}

/// What a list of `elements` that makes a set of `kind` is: each written once,
/// in order, and one date, date and time or interval alone as itself (N14).
fn set_of(kind: SetKind, elements: Vec<SetElement>) -> Option<Edtf> {
    let mut distinct: Vec<SetElement> = Vec::new();
    for element in elements {
        if !distinct.contains(&element) {
            distinct.push(element);
        }
    }
    Some(match *distinct.as_slice() {
        [SetElement::Date(date)] => Edtf::Date(date),
        [SetElement::DateTime(date_time)] => Edtf::DateTime(date_time),
        [SetElement::Interval(interval)] => Edtf::Interval(interval),
        _ => Edtf::Set(Set::new(kind, distinct).ok()?),
    })
}

/// The EDTF of "one of `elements`" (N14).
fn one_of(elements: Vec<SetElement>) -> Option<String> {
    set_of(SetKind::OneMember, elements).map(|value| value.to_string())
}

/// The one date a set element names that a stated year could scope. An
/// interval has two ([`lacks_year`]), and a span between two ends and a datetime
/// neither give nor take a year (N16), so they have none.
const fn element_date(element: &SetElement) -> Option<Date> {
    match *element {
        SetElement::Date(date)
        | SetElement::Range(
            RangeItem::OnOrBefore(RangeOperand::Date(date))
            | RangeItem::OnOrAfter(RangeOperand::Date(date)),
        ) => Some(date),
        SetElement::DateTime(_) | SetElement::Interval(_) | SetElement::Range(_) | _ => None,
    }
}

/// The alternatives `text` lists: its words cut at every "or" word of the
/// language.
fn alternatives(text: &str, language: Language) -> Vec<String> {
    let lang = lang_for(language);
    let tokens = lex(text, lang);
    let listed: Vec<&[Token<'_>]> = words(&tokens).collect();
    listed
        .split(|word| level(word, lang) == Some(Level::Alternative))
        .map(|side| {
            side.iter()
                .map(|word| word.iter().map(|token| token.typed).collect::<String>())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// How many ways the readings of `listed` combine in one text: the product of
/// the readings each gives alone (N14), in each numeric order the text may be
/// in (N5). A combination that is the same in both orders counts once.
fn combinations(listed: &[String], orders: [Options; 2]) -> usize {
    let each: Vec<[Vec<String>; 2]> = listed
        .iter()
        .map(|alone| orders.map(|options| Answer::of(&normalize_with(alone, options)).strings()))
        .collect();
    let product = |count: fn(&[Vec<String>; 2]) -> usize| {
        each.iter().map(count).fold(1, usize::saturating_mul)
    };
    let shared = product(|[one, other]| one.iter().filter(|edtf| other.contains(edtf)).count());
    product(|[one, _]| one.len())
        .saturating_add(product(|[_, other]| other.len()))
        .saturating_sub(shared)
}

/// Every form of a range from `start` to each word for an end that is still
/// running, read, with the open interval it should be (N8).
///
/// Nothing unless `start` reads alone as one unqualified date and holds no range
/// candidate or looser word.
#[must_use = "an observation asserts nothing until `check_phrase` is given it"]
pub fn observe_open_end(start: &str, options: Options) -> Vec<PhraseObservation> {
    let lang = lang_for(options.language);
    let date = one_date(start, options).filter(|_| binds_within(start, Level::Range, options));
    let value = date.and_then(|one| {
        Interval::new(IntervalEndpoint::Date(one), IntervalEndpoint::Open)
            .ok()
            .map(Edtf::Interval)
    });
    let ends = lang.open_ends.iter().map(|row| row.join(" "));
    let forms: Vec<String> = ends
        .flat_map(|end| whole_range_forms(start, &end, lang))
        .collect();
    value.map_or_else(Vec::new, |open| {
        let observe = |form: &String| observe_phrase(form, &open, options);
        forms.iter().map(observe).collect()
    })
}

/// Every "or" form of `left` and `right`, read, with the set they should
/// give.
///
/// `None` unless each reads alone, in the numeric order the two settle
/// together (N5), as one reading a one-of set can hold, and every alternative
/// of both, as written, reads alone, states its year and takes no era of
/// another: what it takes from the rest of its list rule 15 holds. None is a
/// list joined by "and", which "or" refuses (N14).
///
/// A side can read as a set of dated dates and still hold an alternative
/// without a year: "12 January or 0957" is `[0957-01-12,0957]`. What such an
/// alternative takes depends on the whole list, which rule 11 holds.
#[must_use = "an observation asserts nothing until `check_or_composes` is given it"]
pub fn observe_or(left: &str, right: &str, options: Options) -> Option<OrObservation> {
    let sides = [left, right];
    let listed: Vec<String> = sides
        .into_iter()
        .flat_map(|side| alternatives(side, options.language))
        .collect();
    let lang = lang_for(options.language);
    let depends_on_the_list = |alternative: &String| {
        let alone = Answer::of(&normalize_with(alternative, options));
        alone.strings().is_empty() || leaves_year_out(alternative, options)
    };
    if listed
        .iter()
        .any(|alternative| depends_on_the_list(alternative) || lists_members(alternative, lang))
        || may_take_an_era(&listed, options)
        || may_take_a_form(&listed, options)
    {
        return None;
    }
    let orders = in_one_text(&sides, options)?;
    let expected = in_either_order(orders, |under| {
        let held: Option<Vec<Vec<SetElement>>> = sides
            .into_iter()
            .map(|side| elements(one_reading(side, under)?))
            .collect();
        one_of(held?.concat())
    })?;
    Some(OrObservation {
        expected,
        combinations: combinations(&listed, orders),
        forms: observe_all(or_forms(left, right, options.language), options),
    })
}

/// Rule 2: "A or B" is the one-of set of A's and B's elements (N14).
///
/// A and B may be lists themselves. Each can have one reading while their
/// alternatives' readings combine in more ways than can be listed; then,
/// and only then, the form is refused for it (N19).
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_or_composes(observation: &OrObservation) {
    let expected = if observation.combinations > MAX_COMBINATIONS {
        Answer::Refused(NoMatchReason::TooManyReadings)
    } else {
        Answer::Read(vec![observation.expected.clone()])
    };
    for form in &observation.forms {
        assert_eq!(
            form.1, expected,
            "\"or\" does not compose: {:?} gives {:?}",
            form.0, form.1
        );
    }
}

// ---------------------------------------------------------------------------
// 3. Before and after compose (N8)

/// One before/after form of an operand: what it gave, and what a phrase of
/// its meaning gives over each of the operand's readings, given back as its
/// EDTF string.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpenForm {
    /// The form: `phrase operand`, or `operand phrase`.
    pub input: String,
    /// What it gave.
    pub answer: Answer,
    /// The answers `phrase reading` should give for the phrase the row is held
    /// to (its own, when it is read before its operand), over the operand's
    /// readings in order, each distinct one once ([`over_reading`]).
    pub over_readings: Vec<Answer>,
    /// What the ends of those readings alone settle ([`settled`]); `None`
    /// where the row counts from a day of a stated year.
    pub settled: Option<Answer>,
}

/// Whether `edtf`, given back as text under `options`, reads as itself alone.
fn reads_as_itself(edtf: &str, options: Options) -> bool {
    Answer::of(&normalize_with(edtf, options)) == Answer::Read(vec![String::from(edtf)])
}

/// The first and last date of a reading that is one date or one span, a set's
/// one element among them; `None` for any other, which is no operand (N8).
fn ends(reading: &Edtf) -> Option<[Date; 2]> {
    let between = |item: &RangeItem| match item {
        RangeItem::Between(range) => match (range.start(), range.end()) {
            (RangeOperand::Date(start), RangeOperand::Date(end)) => Some([start, end]),
            _ => None,
        },
        RangeItem::OnOrBefore(_) | RangeItem::OnOrAfter(_) => None,
    };
    let dated = |interval: &Interval| match (interval.start(), interval.end()) {
        (IntervalEndpoint::Date(start), IntervalEndpoint::Date(end)) => Some([start, end]),
        _ => None,
    };
    match reading {
        Edtf::Date(date) => Some([*date; 2]),
        Edtf::DateTime(_) => None,
        Edtf::Interval(interval) => dated(interval),
        Edtf::Range(range) => match range.items() {
            [item] => between(item),
            _ => None,
        },
        Edtf::Set(set) => match set.elements() {
            [SetElement::Date(date)] => Some([*date; 2]),
            [SetElement::Interval(interval)] => dated(interval),
            [SetElement::Range(item)] => between(item),
            _ => None,
        },
    }
}

/// Whether a reading is a period: an interval, alone or as the one element of a
/// set.
fn is_period(reading: &Edtf) -> bool {
    match reading {
        Edtf::Interval(_) => true,
        Edtf::Set(set) => matches!(set.elements(), [SetElement::Interval(_)]),
        Edtf::Date(_) | Edtf::DateTime(_) | Edtf::Range(_) => false,
    }
}

/// Whether `given`, the readings of a text, keep the end that a range has: each
/// is a date or a span between two.
fn keep_the_end(given: &[Edtf]) -> bool {
    !given.is_empty() && given.iter().all(|reading| ends(reading).is_some())
}

/// What the ends of an operand's readings alone settle of a row's answer: a
/// period is from the start, or to the end, as written; and a row that counts
/// from a day is refused where the end it reads states no year (N8). "from" is
/// refused before a period. `None` where a row that counts from a day reads a
/// stated year in every reading.
fn settled(meaning: Open, readings: &[Edtf]) -> Option<Answer> {
    let refused = Answer::Refused(NoMatchReason::OutOfGrammar);
    let Some(spans) = readings.iter().map(ends).collect::<Option<Vec<_>>>() else {
        return Some(refused);
    };
    let periods = |period: fn([Date; 2]) -> String| {
        let mut distinct: Vec<String> = Vec::new();
        for span in &spans {
            let text = period(*span);
            if !distinct.contains(&text) {
                distinct.push(text);
            }
        }
        Some(Answer::Read(distinct))
    };
    match meaning {
        // The end of a range is written, so nothing leaves it open.
        Open::From if readings.iter().any(is_period) => Some(refused),
        Open::Since | Open::From => periods(|[start, _]| format!("{start}/..")),
        Open::Until => periods(|[_, end]| format!("../{end}")),
        Open::Before | Open::OnOrAfter => spans
            .iter()
            .any(|[start, _]| year_less(start))
            .then_some(refused),
        Open::After | Open::OnOrBefore => spans
            .iter()
            .any(|[_, end]| year_less(end))
            .then_some(refused),
    }
}

/// `date` with each part under the qualifier that part of `like` has; `None`
/// where `like` lacks a part of it.
fn marked_as(date: Date, like: Date) -> Option<Date> {
    let field = |part: Option<DateField>, held: Option<DateField>| {
        part.map(|value| Some(value.with_qualifier(held?.qualifier())))
            .map_or(Some(None), |marked| marked.map(Some))
    };
    let year = date.year().with_qualifier(like.year().qualifier());
    let month = field(date.month(), like.month())?;
    Date::new(year, month, field(date.day(), like.day())?).ok()
}

/// What the phrase `before` … `after`, whose meaning is `meaning`, should give
/// over `reading`, a reading of an operand and its EDTF string.
///
/// A row that counts from a day is asked over the reading without its
/// qualifiers, and each is then put on the part of the answer it is on in the
/// end the row reads (N8). So a phrase that moves one fails, though it moves it
/// over every text alike. Any other row is asked over the reading as it is, and
/// so is one where the bare text is a colliding code (N13).
fn over_reading(
    [before, after]: &[String; 2],
    meaning: Open,
    (reading, edtf): (&Edtf, &str),
    options: Options,
) -> Answer {
    let over = |text: &str| Answer::of(&normalize_with(&format!("{before}{text}{after}"), options));
    let marked = || {
        let [start, end] = ends(reading)?;
        let (like, [open, close]) = match meaning {
            Open::Before => (start, ["[..", "]"]),
            Open::OnOrBefore => (end, ["[..", "]"]),
            Open::After => (end, ["[", "..]"]),
            Open::OnOrAfter => (start, ["[", "..]"]),
            Open::Since | Open::From | Open::Until => return None,
        };
        let bare = edtf.replace(['?', '~', '%'], "");
        if !reads_as_itself(&bare, options) {
            return None;
        }
        let Answer::Read(texts) = over(&bare) else {
            return None;
        };
        let mark = |text: &String| {
            let unit = text.strip_prefix(open)?.strip_suffix(close)?;
            let Edtf::Date(date) = Edtf::parse(unit).ok()? else {
                return None;
            };
            Some(format!("{open}{}{close}", marked_as(date, like)?))
        };
        // An answer that takes no marks stays bare, and so fails the rule.
        let marked = texts
            .iter()
            .map(|text| mark(text).unwrap_or_else(|| text.clone()));
        Some(Answer::Read(marked.collect()))
    };
    marked().unwrap_or_else(|| over(edtf))
}

/// Every before/after form of `operand`, read: one for each row of the
/// language that keeps the tokens.
///
/// Each form that keeps its parts' tokens ([`keeps_tokens`]) carries the
/// answers its meaning gives over the operand's readings, and what their ends
/// settle ([`settled`]). `None` when the operand holds a before/after phrase
/// or a looser word, when it has no reading, or when a reading of it does not
/// read back as itself alone. The rule gives those readings to a phrase as
/// text, and the phrase would read such a text two ways: `1914-21` is a
/// season and a shortened range both (N13), which rule 5 holds.
#[must_use = "an observation asserts nothing until `check_open_composes` is given it"]
pub fn observe_open(operand: &str, options: Options) -> Option<Vec<OpenForm>> {
    let lang = lang_for(options.language);
    let outcome = normalize_with(operand, options);
    let alone = Answer::of(&outcome).strings();
    if alone.is_empty()
        || !binds_within(operand, Level::Open, options)
        || !alone.iter().all(|edtf| reads_as_itself(edtf, options))
    {
        return None;
    }
    let values: Vec<Edtf> = readings(&outcome)
        .into_iter()
        .map(|(value, _)| value)
        .collect();
    let forms = every_open_template(lang)
        .into_iter()
        .filter(|template| template.keeps_tokens(operand, lang))
        .filter_map(|template| {
            let held_to = template.held_to.as_ref()?;
            let mut answers: Vec<Answer> = Vec::new();
            for (value, edtf) in values.iter().zip(&alone) {
                let answer = over_reading(held_to, template.meaning, (value, edtf), options);
                if !answers.contains(&answer) {
                    answers.push(answer);
                }
            }
            let input = template.parts(operand).concat();
            let given = normalize_with(&input, options);
            let answer = Answer::of(&given);
            let given_values: Vec<Edtf> = readings(&given)
                .into_iter()
                .map(|(value, _)| value)
                .collect();
            // "from" before a period can open that range: "from 1914 to 1918".
            // A mark before its start is then the start's alone ("from circa
            // 1914 to 1918"), so the range is told by the end it keeps.
            let is_range = template.meaning == Open::From
                && values.iter().any(is_period)
                && keep_the_end(&given_values);
            (!is_range).then_some(OpenForm {
                input,
                answer,
                over_readings: answers,
                settled: settled(template.meaning, &values),
            })
        })
        .collect();
    Some(forms)
}

/// The one answer that `answers`, one for each reading of an operand, make:
/// the first refusal among them, since a reading with no form refuses the
/// input (N14), or else every string they read, in order.
fn together(answers: &[Answer]) -> Answer {
    answers
        .iter()
        .find(|answer| matches!(answer, Answer::Refused(_)))
        .cloned()
        .unwrap_or_else(|| {
            Answer::Read(answers.iter().cloned().flat_map(Answer::strings).collect())
        })
}

/// Rule 3: each before/after form gives exactly what its meaning gives over
/// the operand's readings, in order, and is refused where that has no form
/// over any of them.
///
/// What the ends of the readings settle is held by itself, since a phrase is
/// wrong over the text of a reading wherever it is wrong over the operand.
///
/// # Panics
///
/// When a form gives anything else, or is not what the ends settle.
pub fn check_open_composes(forms: &[OpenForm]) {
    for form in forms {
        assert!(
            form.answer == together(&form.over_readings),
            "before/after does not compose: {:?} gives {:?}, not {:?}",
            form.input,
            form.answer,
            form.over_readings
        );
        assert!(
            form.settled
                .as_ref()
                .is_none_or(|settled| form.answer == *settled),
            "before/after does not take the end as written: {:?} gives {:?}, not {:?}",
            form.input,
            form.answer,
            form.settled
        );
    }
}

// ---------------------------------------------------------------------------
// 4. Case (N18)

/// `input` as typed, upper-cased and lower-cased, read.
#[must_use = "an observation asserts nothing until `check_case` is given it"]
pub fn observe_case(input: &str, options: Options) -> Forms {
    observe_all(
        vec![
            String::from(input),
            input.to_uppercase(),
            input.to_lowercase(),
        ],
        options,
    )
}

/// Rule 4: letter case never changes an answer.
///
/// # Panics
///
/// When two cases disagree.
pub fn check_case(forms: &[(String, Answer)]) {
    check_agree("case changes the answer", forms);
}

// ---------------------------------------------------------------------------
// 5. Idempotence (N13)

/// One emitted string, given back as input in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Reread {
    /// The EDTF string the normaliser emitted.
    pub emitted: String,
    /// The language it was given back in.
    pub language: Language,
    /// What it gave.
    pub answer: Answer,
    /// Whether that answer is an N13 sub-year collision.
    pub collision: bool,
}

/// `emitted`, given back as input under `options` in every language.
fn rereads(emitted: &str, options: Options) -> [Reread; 2] {
    LANGUAGES.map(|language| {
        let outcome = normalize_with(
            emitted,
            Options {
                language,
                ..options
            },
        );
        Reread {
            emitted: String::from(emitted),
            language,
            answer: Answer::of(&outcome),
            collision: readings(&outcome)
                .into_iter()
                .any(|(_, notes)| notes.contains(&Note::SeasonRangeCollision)),
        }
    })
}

/// Every string `input` emits under `options`, given back as input under them
/// in every language.
#[must_use = "an observation asserts nothing until `check_idempotent` is given it"]
pub fn observe_reread(input: &str, options: Options) -> Vec<Reread> {
    Answer::of(&normalize_with(input, options))
        .strings()
        .into_iter()
        .flat_map(|emitted| rereads(&emitted, options))
        .collect()
}

/// Rule 5: every emitted string is normalised to itself, or, for an N13
/// collision, is among the readings.
///
/// # Panics
///
/// When an emitted string reads as anything else.
pub fn check_idempotent(rereads: &[Reread]) {
    for reread in rereads {
        let itself = reread.answer == Answer::Read(vec![reread.emitted.clone()]);
        let among = reread.collision && reread.answer.clone().strings().contains(&reread.emitted);
        assert!(
            itself || among,
            "emitted {:?} re-reads in {:?} as {:?}",
            reread.emitted,
            reread.language,
            reread.answer
        );
    }
}

// ---------------------------------------------------------------------------
// 6. Whitespace

/// `input` as typed, padded, with doubled spaces, a tab for each space and
/// U+00A0 for each space, read.
#[must_use = "an observation asserts nothing until `check_whitespace` is given it"]
pub fn observe_whitespace(input: &str, options: Options) -> Forms {
    observe_all(
        vec![
            String::from(input),
            format!("  {input}\t "),
            input.replace(' ', "  "),
            input.replace(' ', "\t"),
            input.replace(' ', "\u{a0}"),
        ],
        options,
    )
}

/// Rule 6: whitespace never changes an answer.
///
/// # Panics
///
/// When two spacings disagree.
pub fn check_whitespace(forms: &[(String, Answer)]) {
    check_agree("whitespace changes the answer", forms);
}

// ---------------------------------------------------------------------------
// 7. Options (N5, N6)

/// One option that is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Choice {
    /// [`Options::numeric_order`].
    NumericOrder(NumericOrder),
    /// [`Options::default_century`].
    DefaultCentury(Century),
}

impl Choice {
    /// Each option that `options` sets. Every field is named, so an option
    /// added to [`Options`] does not compile until it is listed here.
    fn all(options: Options) -> Vec<Self> {
        let Options {
            language: _,
            numeric_order,
            default_century,
        } = options;
        let order = numeric_order.map(Self::NumericOrder);
        let century = default_century.map(Self::DefaultCentury);
        order.into_iter().chain(century).collect()
    }

    /// The notes of an outcome without this option that it exists to resolve.
    #[must_use = "this only lists the notes: no outcome is searched for them here"]
    pub const fn resolves(self) -> &'static [Note] {
        match self {
            Self::NumericOrder(_) => &[Note::NumericOrderAmbiguous, Note::NumericResolvedByLocale],
            Self::DefaultCentury(_) => &[Note::DecadeAmbiguity],
        }
    }

    /// `options` without this option.
    const fn without(self, options: Options) -> Options {
        match self {
            Self::NumericOrder(_) => Options {
                numeric_order: None,
                ..options
            },
            Self::DefaultCentury(_) => Options {
                default_century: None,
                ..options
            },
        }
    }
}

/// What one option does to an input's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OptionEffect {
    /// The option.
    pub choice: Choice,
    /// The answer without it.
    pub without: Answer,
    /// Every note of every reading of the outcome without it.
    pub notes: Vec<Note>,
}

/// An input's answer, and its answer without each option.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OptionsObservation {
    /// The input.
    pub input: String,
    /// Its answer under every option given.
    pub answer: Answer,
    /// What each option that is set does to it.
    pub effects: Vec<OptionEffect>,
}

/// `input` under `options`, and under them without each one that is set.
#[must_use = "an observation asserts nothing until `check_options` is given it"]
pub fn observe_options(input: &str, options: Options) -> OptionsObservation {
    let effects = Choice::all(options)
        .into_iter()
        .map(|choice| {
            let without = normalize_with(input, choice.without(options));
            OptionEffect {
                choice,
                without: Answer::of(&without),
                notes: readings(&without)
                    .into_iter()
                    .flat_map(|(_, notes)| notes)
                    .collect(),
            }
        })
        .collect();
    OptionsObservation {
        input: String::from(input),
        answer: Answer::of(&normalize_with(input, options)),
        effects,
    }
}

/// Rule 7: an option changes only what it resolves (N5, N6), whatever the
/// other options are.
///
/// An option may change an outcome only when the one without it is `NoMatch
/// ImpossibleDate` or `NoMatch TooManyReadings` (the readings that failed,
/// or were too many to build, are not visible), or when that one carries the
/// note the option resolves and the option's outcome is not `NoMatch
/// OutOfGrammar`.
///
/// # Panics
///
/// When an option changes any other outcome.
pub fn check_options(observation: &OptionsObservation) {
    let answer = &observation.answer;
    for effect in &observation.effects {
        let choice = effect.choice;
        assert!(
            *answer == effect.without
                || matches!(
                    effect.without,
                    Answer::Refused(NoMatchReason::ImpossibleDate | NoMatchReason::TooManyReadings)
                )
                || *answer != Answer::Refused(NoMatchReason::OutOfGrammar)
                    && choice.resolves().iter().any(|n| effect.notes.contains(n)),
            "{choice:?} changes {:?} from {:?} to {answer:?}, which carries none of {:?}",
            observation.input,
            effect.without,
            choice.resolves()
        );
    }
}

// ---------------------------------------------------------------------------
// 8. No masked year beside a stated one (N9)

/// The value of every reading of `input` under `options`.
#[must_use = "an observation asserts nothing until `check_no_masked_year` is given it"]
pub fn observe_values(input: &str, options: Options) -> Vec<Edtf> {
    readings(&normalize_with(input, options))
        .into_iter()
        .map(|(value, _)| value)
        .collect()
}

/// Rule 8: no reading is an interval with a year-less date at one end and a
/// stated year at the other.
///
/// A year-less date is N9's: a month or season under an `XXXX` year. A bare
/// `XXXX` says "year unknown", so `XXXX/1985` is honest.
///
/// # Panics
///
/// When one is.
pub fn check_no_masked_year(values: &[Edtf]) {
    for value in values {
        if let Edtf::Interval(interval) = value.clone() {
            if let (Some(start), Some(end)) = (
                endpoint_date(interval.start()),
                endpoint_date(interval.end()),
            ) {
                assert!(
                    (!month_without_year(&start) || year_less(&end))
                        && (!month_without_year(&end) || year_less(&start)),
                    "{value} has a month under XXXX at one end and a stated year at the other"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 9. Readings are honest

/// One reading as emitted, and what core makes of its text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Emitted {
    /// The EDTF string emitted.
    pub edtf: String,
    /// The value reported with it.
    pub value: Edtf,
    /// The string, parsed by core.
    pub reparsed: Option<Edtf>,
    /// The value, written by core.
    pub canonical: String,
}

/// What `input` gave under `options`, and what core makes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Honesty {
    /// The input.
    pub input: String,
    /// The input parsed as EDTF by core, if it is valid EDTF.
    pub valid: Option<Edtf>,
    /// Whether the outcome was `Ambiguous`.
    pub ambiguous: bool,
    /// Whether the outcome was `NoMatch`.
    pub refused: bool,
    /// Every reading.
    pub readings: Vec<Emitted>,
}

/// `input` under `options`, with each reading reparsed and rewritten by
/// core.
#[must_use = "an observation asserts nothing until `check_honest` is given it"]
pub fn observe_honest(input: &str, options: Options) -> Honesty {
    let outcome = normalize_with(input, options);
    let strings = Answer::of(&outcome).strings();
    let readings = strings
        .into_iter()
        .zip(readings(&outcome))
        .map(|(edtf, (value, _))| {
            let reparsed = Edtf::parse(&edtf).ok();
            let canonical = value.to_string();
            Emitted {
                edtf,
                value,
                reparsed,
                canonical,
            }
        })
        .collect();
    Honesty {
        input: String::from(input),
        valid: Edtf::parse(input).ok(),
        ambiguous: matches!(outcome, Outcome::Ambiguous(_)),
        refused: matches!(outcome, Outcome::NoMatch { reason: _ }),
        readings,
    }
}

/// Rule 9: every reading is canonical, reparses to its value, and no two
/// are equal; an ambiguity has two readings or more; and valid EDTF is read
/// as itself, or, for an N13 collision, among the readings.
///
/// # Panics
///
/// When any of those fails.
pub fn check_honest(observation: &Honesty) {
    let input = &observation.input;
    for (index, reading) in observation.readings.iter().enumerate() {
        assert_eq!(
            reading.reparsed.as_ref(),
            Some(&reading.value),
            "{input:?}: emitted {:?} does not reparse to its value",
            reading.edtf
        );
        assert_eq!(
            reading.canonical, reading.edtf,
            "{input:?}: emitted {:?} is not canonical",
            reading.edtf
        );
        assert!(
            observation
                .readings
                .iter()
                .take(index)
                .all(|earlier| earlier.value != reading.value),
            "{input:?}: reading {:?} reported twice",
            reading.edtf
        );
    }
    assert!(
        !observation.ambiguous || observation.readings.len() >= 2,
        "{input:?}: ambiguous with fewer than two readings"
    );
    if let Some(valid) = observation.valid.as_ref() {
        assert!(
            !observation.refused,
            "{input:?}: valid EDTF was not matched"
        );
        assert!(
            observation.ambiguous
                || observation
                    .readings
                    .iter()
                    .all(|reading| reading.value == *valid),
            "{input:?}: valid EDTF was read as another value"
        );
        assert!(
            observation
                .readings
                .iter()
                .any(|reading| reading.value == *valid),
            "{input:?}: valid EDTF was not among its readings"
        );
    }
}

// ---------------------------------------------------------------------------
// 10. Roman numerals (N15)

/// One decimal place of a Roman numeral, 0 to 9, in every form it takes:
/// each digit with its additive form, and 4 and 9 with their subtractive
/// pair as well.
fn roman_place(one: &str, five: &str, ten: &str) -> Vec<(u32, String)> {
    let mut forms = Vec::new();
    for (base, head) in [(0, ""), (5, five)] {
        for (count, digit) in (base..).take(5).enumerate() {
            forms.push((digit, format!("{head}{}", one.repeat(count))));
        }
    }
    forms.push((4, format!("{one}{five}")));
    forms.push((9, format!("{one}{ten}")));
    forms
}

/// Every Roman numeral from 1 to 99 with its value, in Latin capitals: a
/// tens part, then a ones part, at least one of them.
#[must_use = "this only writes the numerals: none is read by the normaliser here"]
pub fn roman_numerals() -> Vec<(u32, String)> {
    let ones = roman_place("I", "V", "X");
    let mut all = Vec::new();
    for (tens, left) in roman_place("X", "L", "C") {
        for (digit, right) in &ones {
            let value = tens.saturating_mul(10).saturating_add(*digit);
            if value > 0 {
                all.push((value, format!("{left}{right}")));
            }
        }
    }
    all
}

/// Letters beside each century word of a language.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RomanObservation {
    /// The letters, in Latin capitals.
    pub letters: String,
    /// They, as typed, before each century word, and with each one-letter
    /// word written onto them as well.
    pub forms: Forms,
}

/// `typed` beside every century word of the language; `None` where it does
/// not write centuries in Roman numerals.
#[must_use = "an observation asserts nothing until `check_roman` is given it"]
pub fn observe_roman(typed: &str, options: Options) -> Option<RomanObservation> {
    let lang = lang_for(options.language);
    if !lang.roman_centuries {
        return None;
    }
    let mut inputs = Vec::new();
    for word in lang.century_words {
        inputs.push(format!("{typed} {word}"));
        if word.chars().count() == 1 {
            inputs.push(format!("{typed}{word}"));
        }
    }
    Some(RomanObservation {
        letters: typed
            .to_lowercase()
            .chars()
            .map(|letter| lang.roman_letter(letter))
            .collect::<String>()
            .to_uppercase(),
        forms: observe_all(inputs, options),
    })
}

/// Rule 10: letters beside a century word are that century when they are
/// one of [`roman_numerals`], and are refused when they are not.
///
/// # Panics
///
/// When a numeral gives another answer, or other letters are read.
pub fn check_roman(observation: &RomanObservation) {
    let expected = roman_numerals()
        .into_iter()
        .find(|(_, form)| *form == observation.letters)
        .map_or(
            Answer::Refused(NoMatchReason::OutOfGrammar),
            |(value, _)| Answer::Read(vec![format!("{:02}XX", value.saturating_sub(1))]),
        );
    for (input, answer) in &observation.forms {
        assert_eq!(
            *answer, expected,
            "{input:?} is not read by the numeral's form"
        );
    }
}

// ---------------------------------------------------------------------------
// 11. Alternatives share a stated year (N16)

/// A list that holds dates or periods without a year beside some that state
/// one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SharedYearObservation {
    /// What the list is to give: its items with the stated year written on
    /// each that has none, or a refusal.
    pub expected: Answer,
    /// Each "or" form, read.
    pub forms: Forms,
}

/// The year an item states for its list, if it states one (N16).
///
/// It is the year of a date, and of a period that begins and ends in it.
fn year_stated(value: &Edtf) -> Option<Year> {
    match value {
        Edtf::Date(date) => (!month_without_year(date)).then(|| date.year()),
        Edtf::Interval(period) => {
            let (IntervalEndpoint::Date(start), IntervalEndpoint::Date(end)) =
                (period.start(), period.end())
            else {
                return None;
            };
            let year = start.year().exact()?;
            (end.year().exact() == Some(year)).then(|| start.year())
        }
        Edtf::DateTime(_) | Edtf::Set(_) | Edtf::Range(_) => None,
    }
}

/// What a list of `items` gives with `year` written on each that has none.
///
/// A year can make one of them impossible: 29 February in a common year.
fn with_year(items: &[Edtf], year: i64) -> Answer {
    let dated = |date: Date| {
        let stated = Year::from_value(year).ok()?;
        Date::new(stated, date.month(), date.day()).ok()
    };
    let end_in = |end: IntervalEndpoint| match end {
        IntervalEndpoint::Date(date) => dated(date).map(IntervalEndpoint::Date),
        IntervalEndpoint::OnOrBefore(date) => dated(date).map(IntervalEndpoint::OnOrBefore),
        IntervalEndpoint::OnOrAfter(date) => dated(date).map(IntervalEndpoint::OnOrAfter),
        IntervalEndpoint::Open | IntervalEndpoint::Unknown => Some(end),
    };
    let written: Option<Vec<SetElement>> = items
        .iter()
        .map(|item| match item {
            Edtf::Date(date) if lacks_year(item) => dated(*date).map(SetElement::Date),
            Edtf::Date(date) => Some(SetElement::Date(*date)),
            Edtf::Interval(period) if lacks_year(item) => {
                Interval::new(end_in(period.start())?, end_in(period.end())?)
                    .ok()
                    .map(SetElement::Interval)
            }
            Edtf::Interval(period) => Some(SetElement::Interval(*period)),
            Edtf::DateTime(_) | Edtf::Set(_) | Edtf::Range(_) => None,
        })
        .collect();
    written
        .and_then(one_of)
        .map_or(Answer::Refused(NoMatchReason::ImpossibleDate), |edtf| {
            Answer::Read(vec![edtf])
        })
}

/// Every "or" form of `left` and `right`, read, with what N16 says the list
/// gives.
///
/// `None` unless every alternative of both sides reads alone as one date or
/// one period, in the numeric order the list settles (N5), some without a year
/// and some stating one, and none takes an era of another, or its period after
/// a part word ("1st half" beside "last quarter 1976"), which rule 15 holds.
/// The dates are unqualified: a qualifier at the edge of a list scopes all of
/// it (N14), not the one alternative. None is a list joined by "and", which
/// "or" refuses.
#[must_use = "an observation asserts nothing until `check_shared_year` is given it"]
pub fn observe_shared_year(
    left: &str,
    right: &str,
    options: Options,
) -> Option<SharedYearObservation> {
    let listed: Vec<String> = [left, right]
        .into_iter()
        .flat_map(|side| alternatives(side, options.language))
        .collect();
    let lang = lang_for(options.language);
    if may_take_an_era(&listed, options)
        || may_take_a_form(&listed, options)
        || may_take_a_period(&listed, options)
        || listed.iter().any(|side| lists_members(side, lang))
    {
        return None;
    }
    let orders = in_one_text(&[left, right], options)?;
    let items: Vec<Edtf> = in_either_order(orders, |under| {
        listed
            .iter()
            .map(|alternative| {
                one_reading(alternative, under)
                    .filter(|value| matches!(value, Edtf::Date(_) | Edtf::Interval(_)))
            })
            .collect()
    })?;
    if !items.iter().any(lacks_year) {
        return None;
    }
    let stated: Vec<Option<i64>> = items
        .iter()
        .filter_map(year_stated)
        .map(|year| year.exact())
        .collect();
    let (first, others) = stated.split_first()?;
    let shared = first.filter(|_| others.iter().all(|year| year == first));
    Some(SharedYearObservation {
        expected: shared.map_or(Answer::Refused(NoMatchReason::OutOfGrammar), |year| {
            with_year(&items, year)
        }),
        forms: observe_all(or_forms(left, right, options.language), options),
    })
}

/// Rule 11: in a list, a date or a period without a year takes the one the
/// others state.
///
/// A period across two years states none. Where the stated years disagree, or
/// one is not fully specified, the list is refused (N16).
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_shared_year(observation: &SharedYearObservation) {
    for (input, answer) in &observation.forms {
        assert_eq!(
            *answer, observation.expected,
            "alternatives do not share the stated year: {input:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 12. An era belongs to the year of any date (N3)

/// A date form with an era, in each place the era may stand.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EraObservation {
    /// What each is to give: what the form gives without an era, in the year
    /// the era gives.
    pub expected: Answer,
    /// Each text with the era, read.
    pub forms: Forms,
}

/// `form` with `year` and the era phrase `era`, in each place the era may
/// stand: at the end of the date, and beside the year, past each year marker.
///
/// A year of less than four digits is one only with the era beside it: in
/// "12 January BC" the number is a day. One of more stands in no form that
/// tells its year by its four digits.
fn era_texts(form: &YearForm, year: i64, era: &(&[&str], Era), lang: &Lang) -> Vec<String> {
    let phrase = era.0.join(" ");
    let short = format!("{year}");
    let padded = format!("{year:04}");
    let mut texts = Vec::new();
    if form.place != YearPlace::FourDigits || padded.len() == 4 {
        texts.push(format!("{} {phrase}", form.with(&padded)));
    }
    if form.place == YearPlace::LastNumber {
        texts.push(format!("{} {phrase}", form.with(&short)));
    }
    if form.place == YearPlace::Word {
        texts.push(form.with(&format!("{short} {phrase}")));
        for marker in lang.noise_trailing {
            texts.push(form.with(&format!("{short} {marker}. {phrase}")));
        }
        if era.1.leads {
            texts.push(form.with(&format!("{phrase} {short}")));
        }
    }
    texts
}

/// What `form` gives without an era, each reading in `year`, which no reading
/// is out of: `None` where one is not a date.
fn in_year(form: &YearForm, year: i64, options: Options) -> Option<Answer> {
    let readings = readings(&normalize_with(&form.with("1985"), options));
    let moved = |(value, _): (Edtf, Vec<Note>)| {
        let Edtf::Date(date) = value else {
            return None;
        };
        let stated = Year::from_value(year).ok()?;
        let moved = Date::new(stated, date.month(), date.day()).ok()?;
        Some(Edtf::Date(moved).to_string())
    };
    Some(Answer::Read(
        readings.into_iter().map(moved).collect::<Option<_>>()?,
    ))
}

/// `form` with `year` of each era of the language's table, in each place the
/// era may stand, read beside what the form gives without one.
///
/// `year` is at least 1, as no era has a year 0. An era whose year is past the
/// ones core holds (D30) is left out.
#[must_use = "an observation asserts nothing until `check_era` is given it"]
pub fn observe_era(form: &YearForm, year: i64, options: Options) -> Vec<EraObservation> {
    let lang = lang_for(options.language);
    lang.eras
        .iter()
        .filter_map(|row| {
            let astronomical = if row.1.bc {
                1_i64.checked_sub(year)?
            } else {
                year
            };
            Some(EraObservation {
                expected: in_year(form, astronomical, options)?,
                forms: observe_all(era_texts(form, year, row, lang), options),
            })
        })
        .collect()
}

/// Rule 12: a date with an era is the date of the year that the era gives.
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_era(observations: &[EraObservation]) {
    for observation in observations {
        for (input, answer) in &observation.forms {
            assert_eq!(
                *answer, observation.expected,
                "the era is not the year's: {input:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 13. A hyphen that touches a year is its sign (N4)

/// A date form whose year, with a sign, is at one of its ends.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SignedYearObservation {
    /// The dates of "june 0500" or "0500 june", whose negatives are the sign's
    /// readings. A year before year zero has no shortened end (N4).
    pub unsigned: Answer,
    /// "june - 0500", the separator's readings; `None` where the year is
    /// first, and a hyphen before it separates nothing.
    pub separated: Option<Answer>,
    /// "june -0500" or "-0500 june", with each hyphen of the repertoire.
    pub apart: Forms,
    /// Whether a comma stands before the hyphen in those: "march 15, -0500".
    pub after_comma: bool,
    /// "june-0500", with each hyphen.
    pub joined: Forms,
    /// "june– 0500", with each typographic dash, spaced on either side or
    /// neither.
    pub dashed: Forms,
}

/// `form` with `year`, of four digits, in every way a sign or a separator
/// stands before it.
///
/// `None` for a form in digits alone that does not start with its year: what
/// stands before the year there is a separator of its own.
#[must_use = "an observation asserts nothing until `check_signed_year` is given it"]
pub fn observe_signed_year(
    form: &YearForm,
    year: u16,
    options: Options,
) -> Option<SignedYearObservation> {
    let first = form.before.is_empty();
    if !first && form.place != YearPlace::Word {
        return None;
    }
    let digits = format!("{year:04}");
    // "march 15" of "march 15, 1985": its comma is a space.
    let date = form.before.trim_end_matches([' ', ',']);
    let after = |gap: &str| format!("{date}{gap}{digits}");
    let gaps = |signs: &[char], spaces: &[[&str; 2]]| {
        let texts = signs.iter().flat_map(|sign| {
            let gap = |[left, right]: &[&str; 2]| after(&format!("{left}{sign}{right}"));
            spaces.iter().map(gap).collect::<Vec<String>>()
        });
        observe_all(texts.filter(|_| !first).collect(), options)
    };
    let read = |input: &str| Answer::of(&normalize_with(input, options));
    let signed = HYPHENS.map(|hyphen| form.with(&format!("{hyphen}{digits}")));
    Some(SignedYearObservation {
        unsigned: read_dates(&form.with(&digits), options),
        separated: (!first).then(|| read(&after(" - "))),
        apart: observe_all(signed.into(), options),
        after_comma: form.before.contains(','),
        joined: gaps(&HYPHENS, &[["", ""]]),
        dashed: gaps(&DASHES, &[["", ""], [" ", ""], ["", " "], [" ", " "]]),
    })
}

/// Rule 13: a hyphen that touches a year is its sign (N4).
///
/// Written as a sign, it gives the sign's reading, then the separator's, but
/// after a comma, across which a separator joins nothing (N14). Written as a joiner, it gives both where the separator has a reading, and
/// is refused where it has none. A typographic dash gives the separator's
/// alone.
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_signed_year(observation: &SignedYearObservation) {
    // Each reading is one date, which starts with its year.
    let signs = observation.unsigned.clone().strings();
    let ranges = observation.separated.clone().map(Answer::strings);
    let signed: Vec<String> = signs.iter().map(|date| format!("-{date}")).collect();
    let both = Answer::Read([signed.clone(), ranges.unwrap_or_default()].concat());
    let apart = if observation.after_comma {
        Answer::Read(signed)
    } else {
        both.clone()
    };
    for (input, answer) in &observation.apart {
        assert_eq!(*answer, apart, "written as a sign: {input:?}");
    }
    if let Some(separated) = &observation.separated {
        let joined = match separated {
            Answer::Read(_) => &both,
            Answer::Refused(_) => separated,
        };
        for (input, answer) in &observation.joined {
            assert_eq!(answer, joined, "written as a joiner: {input:?}");
        }
        for (input, answer) in &observation.dashed {
            assert_eq!(answer, separated, "a dash: {input:?}");
        }
    }
}

// ---------------------------------------------------------------------------
// 14. A season across two years (N17)

/// A season word with two adjacent years.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CrossYearObservation {
    /// The readings N17 gives the season of the two years, in order.
    pub expected: Vec<String>,
    /// The season of the first year to the second year, in each way the second
    /// is written, read.
    pub forms: Vec<Honesty>,
}

/// A row of the language's table of the parts of a year, with `year` and the
/// year after it.
///
/// The second is written whole and, where N4 reads it, by its last two digits
/// and by its last one. The other range forms give what these do (rule 1).
///
/// `None` where either year is beyond ±9999, which prose does not write.
#[must_use = "an observation asserts nothing until `check_cross_year_season` is given it"]
pub fn observe_cross_year_season(
    (row, code): &(&[&str], u8),
    year: i16,
    options: Options,
) -> Option<CrossYearObservation> {
    let word = row.join(" ");
    let next = year.checked_add(1)?;
    let written = |value: i16| {
        let sign = if value < 0 { "-" } else { "" };
        (value.unsigned_abs() <= 9999).then(|| format!("{sign}{:04}", value.unsigned_abs()))
    };
    let (first, second) = (written(year)?, written(next)?);
    // A year before year zero is never shortened, and one digit never opens
    // another decade.
    let last_two = (year > 0).then(|| format!("{:02}", next % 100));
    let last_one = (year > 0 && next % 10 != 0).then(|| format!("{}", next % 10));
    let short = last_two.into_iter().chain(last_one);
    let start = format!("{first}-{code}");
    let through = format!("{start}/{second}");
    let across = matches!(code, 22 | 24 | 28 | 30).then(|| format!("{start}/{second}-{code}"));
    let forms = iter::once(format!("{word} {first} - {second}"))
        .chain(short.map(|end| format!("{word} {first} - {end}")))
        .map(|input| observe_honest(&input, options))
        .collect();
    Some(CrossYearObservation {
        expected: across.into_iter().chain([through]).collect(),
        forms,
    })
}

/// Rule 14: a season of two adjacent years has the readings N17 gives it, and
/// each is honest ([`check_honest`]), so it reparses in core.
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_cross_year_season(observation: &CrossYearObservation) {
    for form in &observation.forms {
        check_honest(form);
        let strings: Vec<&String> = form.readings.iter().map(|read| &read.edtf).collect();
        assert_eq!(
            strings,
            observation.expected.iter().collect::<Vec<_>>(),
            "a season across two years: {:?}",
            form.input
        );
    }
}

// ---------------------------------------------------------------------------
// 15. What is written once is every item's (N1, N2, N6, N16, N20)

/// One item of a range or a list, where another item says a part of it too.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SharedItem {
    /// It without that part, as the text writes it: "500", "3rd", "early", "12".
    pub once: String,
    /// It with that part: "500 bc", "3rd century", "early 19th century", "12
    /// january".
    pub whole: String,
}

impl SharedItem {
    /// An item that leaves nothing out.
    fn full(whole: String) -> Self {
        Self {
            once: whole.clone(),
            whole,
        }
    }
}

/// A text that writes something once, beside the text that writes it on every
/// item.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WrittenOnceObservation {
    /// "500 bc-400 bc", read.
    pub stated: Answer,
    /// "500-400 bc", and what it reads as.
    pub once: (String, Answer),
}

/// `once` and `stated`, read.
fn written_once(once: &str, stated: &str, options: Options) -> WrittenOnceObservation {
    let read = |input: &str| Answer::of(&normalize_with(input, options));
    WrittenOnceObservation {
        stated: read(stated),
        once: (once.into(), read(once)),
    }
}

/// Every list of `items`, joined by each "or" and each "and" word.
fn once_in_lists(items: &[SharedItem], options: Options) -> Vec<WrittenOnceObservation> {
    let listed = |word: &str, text: fn(&SharedItem) -> &str| {
        let texts: Vec<&str> = items.iter().map(text).collect();
        texts.join(&format!(" {word} "))
    };
    let lang = lang_for(options.language);
    lang.or_words
        .iter()
        .chain(lang.and_words)
        .map(|word| {
            let once = listed(word, |item| &item.once);
            written_once(&once, &listed(word, |item| &item.whole), options)
        })
        .collect()
}

/// Every range form of two items; none of more.
///
/// A form that is another text than its parts ([`keeps_tokens`]), written once or
/// on every item ("3727-27 january"), or one date ([`is_joined_date`]) is left
/// out.
fn once_in_ranges(items: &[SharedItem], options: Options) -> Vec<WrittenOnceObservation> {
    let [start, end] = items else {
        return Vec::new();
    };
    let lang = lang_for(options.language);
    range_templates(lang.range_pairs)
        .into_iter()
        .filter_map(|[before, between]| {
            let parts = [&before, &start.once, &between, &end.once].map(String::as_str);
            let once = parts.concat();
            let whole = [&before, &start.whole, &between, &end.whole].map(String::as_str);
            let same = [parts, whole].iter().all(|form| keeps_tokens(form, lang))
                && !is_joined_date(&once, options);
            same.then(|| written_once(&once, &whole.concat(), options))
        })
        .collect()
}

/// Every range form and every list of `items`, as they are written and
/// with every item whole.
#[must_use = "an observation asserts nothing until `check_written_once` is given it"]
pub fn observe_written_once(items: &[SharedItem], options: Options) -> Vec<WrittenOnceObservation> {
    let mut observed = once_in_ranges(items, options);
    observed.extend(once_in_lists(items, options));
    observed
}

/// Every range form and every list of `items`, which have no era, with
/// each era of the language's table once.
///
/// It stands after the last item, or before its year where it may lead one, or
/// before the year that opens a list.
///
/// A range that an era opens is left out: N4 reads its end as a shortened year
/// where it can be one.
#[must_use = "an observation asserts nothing until `check_written_once` is given it"]
pub fn observe_shared_era(items: &[SharedItem], options: Options) -> Vec<WrittenOnceObservation> {
    let (Some((first, later)), Some((last, earlier))) = (items.split_first(), items.split_last())
    else {
        return Vec::new();
    };
    let led = |item: &SharedItem| item.whole.bytes().all(|byte| byte.is_ascii_digit());
    let mut observed = Vec::new();
    for (row, era) in lang_for(options.language).eras {
        let phrase = row.join(" ");
        let after = |item: &SharedItem| format!("{} {phrase}", item.whole);
        let before = |item: &SharedItem| format!("{phrase} {}", item.whole);
        let led_last = (era.leads && led(last)).then(|| before(last));
        for end in iter::once(after(last)).chain(led_last) {
            let mut shared: Vec<SharedItem> = earlier
                .iter()
                .map(|item| SharedItem {
                    once: item.once.clone(),
                    whole: after(item),
                })
                .collect();
            shared.push(SharedItem::full(end));
            observed.extend(observe_written_once(&shared, options));
        }
        if era.leads && led(first) {
            let mut shared = vec![SharedItem::full(before(first))];
            // A decade of a century has no place for an era, and keeps none.
            let takes_one = |text: &String| {
                matches!(Answer::of(&normalize_with(text, options)), Answer::Read(_))
            };
            shared.extend(later.iter().map(|item| {
                SharedItem {
                    once: item.whole.clone(),
                    whole: Some(after(item))
                        .filter(takes_one)
                        .unwrap_or_else(|| item.whole.clone()),
                }
            }));
            observed.extend(once_in_lists(&shared, options));
        }
    }
    observed
}

/// Rule 15: a text that writes something once is the text that writes it on
/// every item, or is refused as that one is.
///
/// # Panics
///
/// When the two differ.
pub fn check_written_once(observations: &[WrittenOnceObservation]) {
    for WrittenOnceObservation {
        stated,
        once: (input, answer),
    } in observations
    {
        assert_eq!(
            answer, stated,
            "what is written once is not every item's: {input:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 16. One text has one numeric order (N5)

/// An all-numeric date with its year last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct NumericDate {
    /// Its first number.
    pub first: u8,
    /// Its second number.
    pub second: u8,
    /// Its year, of four digits.
    pub year: u16,
    /// What stands between its numbers: `/`, `.` or `-`.
    pub separator: char,
}

impl NumericDate {
    /// It as written, its year in four digits: N5 reads no shorter one.
    fn text(self) -> String {
        let Self {
            first,
            second,
            year,
            separator,
        } = self;
        format!("{first}{separator}{second}{separator}{year:04}")
    }

    /// The date it is in `order`; `None` where that makes a number over 12 a
    /// month.
    fn read_in(self, order: NumericOrder) -> Option<Date> {
        let (day, month) = match order {
            NumericOrder::DayFirst => (self.first, self.second),
            NumericOrder::MonthFirst => (self.second, self.first),
        };
        let year = Year::from_value(i64::from(self.year)).ok()?;
        let field = |number| DateField::from_value(number).ok();
        Date::new(year, Some(field(month)?), Some(field(day)?)).ok()
    }
}

/// Two all-numeric dates in one text, joined in one way.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OneOrderObservation {
    /// What each form is to give: the two dates in one order, once for each
    /// order the text may be in.
    pub expected: Answer,
    /// Each form, read.
    pub forms: Forms,
}

/// The pairs `left` and `right` are in one text, one for each order that
/// reads both; where both orders do, the option or the language's convention
/// leaves one (N5).
fn pairs_in_one_order(left: NumericDate, right: NumericDate, options: Options) -> Vec<[Date; 2]> {
    let pair = |order| Some([left.read_in(order)?, right.read_in(order)?]);
    let day_first = pair(NumericOrder::DayFirst);
    let month_first = pair(NumericOrder::MonthFirst);
    let chosen = options
        .numeric_order
        .or_else(|| lang_for(options.language).implied_numeric_order);
    match (day_first, month_first, chosen) {
        (Some(both), Some(_), Some(NumericOrder::DayFirst))
        | (Some(_), Some(both), Some(NumericOrder::MonthFirst)) => vec![both],
        _ => day_first.into_iter().chain(month_first).collect(),
    }
}

/// The answer that gives each of `pairs` as `write` writes it, each string
/// once. A pair with no form, such as a reversed range, makes the text an
/// impossible date (N14), and so does a text with no pair.
fn written_pairs(pairs: &[[Date; 2]], write: impl Fn([Date; 2]) -> Option<String>) -> Answer {
    let mut strings: Vec<String> = Vec::new();
    for &pair in pairs {
        let Some(edtf) = write(pair) else {
            return Answer::Refused(NoMatchReason::ImpossibleDate);
        };
        if !strings.contains(&edtf) {
            strings.push(edtf);
        }
    }
    if strings.is_empty() {
        Answer::Refused(NoMatchReason::ImpossibleDate)
    } else {
        Answer::Read(strings)
    }
}

/// `left` and `right` joined by every range form that is the same text as its
/// parts, and by every "or" word, of the language.
#[must_use = "an observation asserts nothing until `check_one_order` is given it"]
pub fn observe_one_order(
    left: NumericDate,
    right: NumericDate,
    options: Options,
) -> [OneOrderObservation; 2] {
    let pairs = pairs_in_one_order(left, right, options);
    let range = |[start, end]: [Date; 2]| {
        let interval =
            Interval::new(IntervalEndpoint::Date(start), IntervalEndpoint::Date(end)).ok()?;
        Some(Edtf::Interval(interval).to_string())
    };
    let list = |pair: [Date; 2]| one_of(pair.map(SetElement::Date).into());
    let [before, after] = [left, right].map(NumericDate::text);
    [
        OneOrderObservation {
            expected: written_pairs(&pairs, range),
            forms: observe_all(
                whole_range_forms(&before, &after, lang_for(options.language)),
                options,
            ),
        },
        OneOrderObservation {
            expected: written_pairs(&pairs, list),
            forms: observe_all(or_forms(&before, &after, options.language), options),
        },
    ]
}

/// Rule 16: each reading of a text reads all its all-numeric dates in one
/// order, and the text is refused where they prove two (N5).
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_one_order(observations: &[OneOrderObservation]) {
    for observation in observations {
        for (input, answer) in &observation.forms {
            assert_eq!(
                *answer, observation.expected,
                "the dates are not read in one order: {input:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 17. A phrase is its value

/// A phrase written for a value or for none, and what it gave.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhraseObservation {
    /// The phrase.
    pub phrase: String,
    /// What it is to give: the value it is written for alone, or a refusal.
    pub expected: Answer,
    /// What it gave.
    pub answer: Answer,
}

/// `phrase`, read under `options`, beside the value it is written for.
#[must_use = "an observation asserts nothing until `check_phrase` is given it"]
pub fn observe_phrase(phrase: &str, value: &Edtf, options: Options) -> PhraseObservation {
    PhraseObservation {
        phrase: String::from(phrase),
        expected: Answer::Read(vec![value.to_string()]),
        answer: Answer::of(&normalize_with(phrase, options)),
    }
}

/// `phrase`, which names no one value, read under `options`: it is to be
/// refused as outside the grammar.
#[must_use = "an observation asserts nothing until `check_phrase` is given it"]
pub fn observe_no_value(phrase: &str, options: Options) -> PhraseObservation {
    PhraseObservation {
        phrase: String::from(phrase),
        expected: Answer::Refused(NoMatchReason::OutOfGrammar),
        answer: Answer::of(&normalize_with(phrase, options)),
    }
}

/// Rule 17: a phrase has one reading, and it is the value it is written for;
/// one that names no value is refused.
///
/// # Panics
///
/// When it gives anything else.
pub fn check_phrase(observation: &PhraseObservation) {
    assert_eq!(
        observation.answer, observation.expected,
        "{:?} is not read as its value",
        observation.phrase
    );
}

// ---------------------------------------------------------------------------
// 18. A solidus is a range sign and an "or" (N4)

/// Two items with a solidus between them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SolidusObservation {
    /// "june - july 1940", read.
    pub range: Answer,
    /// "june or july 1940", read.
    pub list: Answer,
    /// "june / july 1940" and "june/july 1940", read.
    pub forms: Forms,
}

/// `left` and `right` with a solidus between them, spaced and not, beside the
/// range and the list they are: alone, then with a before/after phrase, the one
/// at `phrase` of the language's, counted round.
///
/// `None` unless each side reads alone and holds no range candidate or looser
/// word. The unspaced form is left out where it is one date or EDTF, which is
/// that alone (N5, N18), and where a side holds a solidus of its own.
#[must_use = "an observation asserts nothing until `check_solidus` is given it"]
pub fn observe_solidus(
    left: &str,
    right: &str,
    phrase: usize,
    options: Options,
) -> Option<[SolidusObservation; 2]> {
    let lang = lang_for(options.language);
    let read = |input: &str| Answer::of(&normalize_with(input, options));
    let sides = [left, right];
    if !sides
        .into_iter()
        .all(|side| binds_within(side, Level::Range, options) && read(side) != refusal())
    {
        return None;
    }
    let joined = format!("{left}/{right}");
    let is_one = edtf(&lex(&joined, lang)).is_some() || is_joined_date(&joined, options);
    let own = sides.into_iter().any(|side| side.contains('/'));
    let unspaced = (!is_one && !own).then_some(joined);
    let texts: Vec<String> = iter::once(format!("{left} / {right}"))
        .chain(unspaced)
        .collect();
    let range = format!("{left} - {right}");
    let list = list_form(left, lang.or_words.first()?, right);
    let under = |template: Option<&OpenTemplate>| {
        let within = |text: &str| {
            template.map_or_else(|| String::from(text), |row| row.parts(text).concat())
        };
        SolidusObservation {
            range: read(&within(&range)),
            list: read(&within(&list)),
            forms: observe_all(texts.iter().map(|text| within(text)).collect(), options),
        }
    };
    let phrases = every_open_template(lang);
    Some([under(None), under(phrases.iter().cycle().nth(phrase))])
}

/// A text outside the grammar (N11).
const fn refusal() -> Answer {
    Answer::Refused(NoMatchReason::OutOfGrammar)
}

/// Rule 18: a solidus between two items gives every reading of their range,
/// then every other one of their list, and is refused where either is, as the
/// first refused one is.
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_solidus(observations: &[SolidusObservation]) {
    for observation in observations {
        check_one_solidus(observation);
    }
}

/// [`check_solidus`], of one text.
fn check_one_solidus(observation: &SolidusObservation) {
    let expected = match (&observation.range, &observation.list) {
        (Answer::Read(range), Answer::Read(list)) => {
            let others = list.iter().filter(|edtf| !range.contains(edtf));
            Answer::Read(range.iter().chain(others).cloned().collect())
        }
        (refused @ Answer::Refused(_), _) | (_, refused) => refused.clone(),
    };
    for (input, answer) in &observation.forms {
        assert_eq!(
            *answer, expected,
            "a solidus is not the range and the list: {input:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 19. A shortened end year (N4, N13)

/// A year of four digits and an end of one or two, in the forms that give one
/// answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShortenedEndObservation {
    /// The readings N4 and N13 give the two, in order; none is a refusal.
    pub expected: Vec<String>,
    /// Each form, read.
    pub forms: Forms,
}

/// The year that `end` shortens after `start`, each as written: `start` with
/// its last digits replaced, where that is later, or else, for 00 after a year
/// that ends in 99, the next year (N4).
fn lengthened(start: &str, end: &str) -> Option<String> {
    let kept = start.get(..start.len().checked_sub(end.len())?)?;
    let same = format!("{kept}{end}");
    // Texts of one length are in the order of their numbers.
    if *same > *start {
        return Some(same);
    }
    let century: u8 = kept.parse().ok()?;
    let next = century.checked_add(1).filter(|&next| next < 100)?;
    (end == "00" && start.ends_with("99")).then(|| format!("{next:02}{end}"))
}

/// `start` and `end`, one or two digits, in every range form and on each side
/// of a solidus.
///
/// An unspaced hyphen and an unspaced solidus can write one date, so each is
/// observed apart from the forms that cannot: ISO's month of two digits is that
/// month alone.
#[must_use = "an observation asserts nothing until `check_shortened_end` is given it"]
pub fn observe_shortened_end(
    start: u16,
    end: &str,
    options: Options,
) -> Option<[ShortenedEndObservation; 4]> {
    let year = format!("{start:04}");
    let number: u8 = end.parse().ok()?;
    let dated = format!("{year}-{number:02}");
    let month = (1..=12).contains(&number).then(|| dated.clone());
    let code = (21..=41).contains(&number).then_some(dated);
    let named = lengthened(&year, end);
    let range = named.as_ref().map(|later| format!("{year}/{later}"));
    let list = named.as_ref().map(|later| format!("[{year},{later}]"));
    let in_range: Vec<String> = month.iter().chain(&code).chain(&range).cloned().collect();
    let either: Vec<String> = month.iter().chain(&range).chain(&list).cloned().collect();
    // A dash, a space or a word separates no date, so the date needs a range
    // beside it.
    let beside = |readings: &[String]| match named {
        Some(_) => readings.to_vec(),
        None => Vec::new(),
    };
    let iso_month = month.filter(|_| end.len() == 2);
    let joined = iso_month.map_or_else(|| in_range.clone(), |only| vec![only]);
    let hyphens = HYPHENS.map(|hyphen| format!("{year}{hyphen}{end}"));
    let mut others = range_forms(&year, end, options.language);
    others.retain(|form| !hyphens.contains(form));
    let observed = |expected, inputs| ShortenedEndObservation {
        expected,
        forms: observe_all(inputs, options),
    };
    Some([
        observed(joined, hyphens.into()),
        observed(beside(&in_range), others),
        observed(either.clone(), vec![format!("{year}/{end}")]),
        observed(beside(&either), vec![format!("{year} / {end}")]),
    ])
}

/// Rule 19: a shortened end year gives the range N4 reads, and the date N13
/// names beside it, and no other reading.
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_shortened_end(observations: &[ShortenedEndObservation]) {
    for ShortenedEndObservation { expected, forms } in observations {
        let answer = if expected.is_empty() {
            refusal()
        } else {
            Answer::Read(expected.clone())
        };
        for (input, given) in forms {
            assert_eq!(*given, answer, "a shortened end year: {input:?}");
        }
    }
}

/// A year and a shortened end, each with its own qualifiers, in every form but
/// the unspaced hyphen's, and the values each text reads as.
///
/// An unspaced hyphen can write EDTF, whose marks are its own (N13).
#[must_use = "an observation asserts nothing until `check_marked_end` is given it"]
pub fn observe_marked_end(start: &str, end: &str, options: Options) -> Vec<(String, Vec<Edtf>)> {
    let hyphens = HYPHENS.map(|hyphen| format!("{start}{hyphen}{end}"));
    let solidus = format!("{start} / {end}");
    range_forms(start, end, options.language)
        .into_iter()
        .filter(|form| !hyphens.contains(form))
        .chain([solidus])
        .map(|form| {
            let values = observe_values(&form, options);
            (form, values)
        })
        .collect()
}

/// Rule 19, of qualifiers: the date a colliding text may be has those of the
/// range's start on its year and those of the range's end on its second number.
///
/// # Panics
///
/// When a part has any other.
pub fn check_marked_end(observations: &[(String, Vec<Edtf>)]) {
    for (input, values) in observations {
        let [Edtf::Date(date), Edtf::Interval(range), ..] = values.as_slice() else {
            continue;
        };
        let ends = [range.start(), range.end()]
            .map(|end| endpoint_date(end).map(|dated| dated.year().qualifier()));
        let parts = [
            Some(date.year().qualifier()),
            date.month().map(DateField::qualifier),
        ];
        assert_eq!(
            parts, ends,
            "a part has not its end's qualifiers: {input:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 20. A date with its year first (N5)

/// The `day`th of `month` in `year`, each as the language writes it: the day
/// first, then the year first, the day with each ordinal suffix and without.
#[must_use = "an observation asserts nothing until `check_year_first` is given it"]
pub fn observe_year_first(day: u8, month: &str, year: &str, options: Options) -> Forms {
    let suffixes = lang_for(options.language).ordinal_suffixes.iter().copied();
    let year_first = iter::once("")
        .chain(suffixes)
        .map(|suffix| format!("{year} {month} {day}{suffix}"));
    let day_first = format!("{day} {month} {year}");
    observe_all(iter::once(day_first).chain(year_first).collect(), options)
}

/// Rule 20: a day after its year and its month's name is the day before them.
///
/// # Panics
///
/// When a form gives anything else than the day first does.
pub fn check_year_first(forms: &[(String, Answer)]) {
    check_agree("the year first changes the date", forms);
}

// ---------------------------------------------------------------------------
// 21. A symbol in round brackets (N10)

/// `input` with each qualification symbol after it, bare and in round brackets.
///
/// The bare one is a word, and so are the brackets, which are written onto
/// `input` too. That form is left out where `input` has other tokens with them
/// on it, as a set has.
#[must_use = "an observation asserts nothing until `check_bracketed_symbol` is given it"]
pub fn observe_bracketed_symbol(input: &str, options: Options) -> Vec<Forms> {
    let lang = lang_for(options.language);
    ["?", "~", "%"]
        .map(|symbol| {
            let bracketed = format!("({symbol})");
            let attached = keeps_tokens(&[input, &bracketed], lang);
            let forms = [format!("{input} {symbol}"), format!("{input} {bracketed}")]
                .into_iter()
                .chain(attached.then(|| format!("{input}{bracketed}")));
            observe_all(forms.collect(), options)
        })
        .into()
}

/// Rule 21: a qualification symbol in round brackets is the symbol.
///
/// # Panics
///
/// When brackets change an answer.
pub fn check_bracketed_symbol(observations: &[Forms]) {
    for forms in observations {
        check_agree("round brackets change the symbol", forms);
    }
}

// ---------------------------------------------------------------------------
// 22. Two bounds joined by "and" (N8, N14)

/// A lower and an upper bound, joined by each "and" word in either order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BetweenObservation {
    /// The range from the one to the other, or the refusal where there is none.
    pub expected: Answer,
    /// Each form, read.
    pub forms: Forms,
}

/// `lower` and `upper`, each under a set row of its side of the before/after
/// phrases, joined by "and".
///
/// The rows are those `rows` counts to, from the first again after the last.
/// `None` unless each bound reads alone, as one unqualified reading in either
/// numeric order, and takes nothing of the other: a mark at the end of the text
/// would be both bounds' (N10), and what is written once rule 15 holds.
#[must_use = "an observation asserts nothing until `check_between` is given it"]
pub fn observe_between(
    [lower, upper]: [&str; 2],
    rows: [usize; 2],
    options: Options,
) -> Option<BetweenObservation> {
    let lang = lang_for(options.language);
    let templates = every_open_template(lang);
    let bound = |operand: &str, meanings: [Open; 2], row: usize| {
        let mut sided = templates
            .iter()
            .filter(|template| meanings.contains(&template.meaning))
            .cycle();
        let template = sided.nth(row)?;
        (binds_within(operand, Level::Open, options) && template.keeps_tokens(operand, lang))
            .then(|| template.parts(operand).concat())
    };
    let [low_row, high_row] = rows;
    let low = bound(lower, [Open::After, Open::OnOrAfter], low_row)?;
    let high = bound(upper, [Open::Before, Open::OnOrBefore], high_row)?;
    let orders = in_one_text(&[lower, upper], options)?;
    let alone = |text: &str| {
        in_either_order(orders, |under| one_reading(text, under))
            .map(|value| value.to_string())
            .filter(|edtf| unqualified(edtf))
    };
    let (first, last) = (alone(&low)?, alone(&high)?);
    let span = format!(
        "{}..{}",
        first.strip_suffix("..]")?,
        last.strip_prefix("[..")?
    );
    for listed in [[&low, &high], [&high, &low]] {
        let sides = listed.map(Clone::clone);
        if may_take_an_era(&sides, options) || may_take_a_form(&sides, options) {
            return None;
        }
    }
    let forms = [(&low, &high), (&high, &low)]
        .into_iter()
        .flat_map(|(one, other)| and_forms(one, other, options.language))
        .collect();
    Some(BetweenObservation {
        expected: Edtf::parse(&span)
            .map_or(Answer::Refused(NoMatchReason::ImpossibleDate), |range| {
                Answer::Read(vec![range.to_string()])
            }),
        forms: observe_all(forms, options),
    })
}

/// Rule 22: a lower bound and an upper bound joined by "and" are the range
/// between them.
///
/// # Panics
///
/// When a form gives anything else.
pub fn check_between(observation: &BetweenObservation) {
    for (input, answer) in &observation.forms {
        assert_eq!(
            *answer, observation.expected,
            "two bounds are not the range between them: {input:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 23. A hyphen for each unknown digit of a year (N2)

/// One year with unknown digits, in each way it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct HyphenatedYear<'text> {
    /// With an `X` for each unknown digit: "185X".
    pub masked: &'text str,
    /// With a hyphen for each: "185-".
    pub hyphenated: &'text str,
    /// Its three known digits left open, where it has three: "185 -".
    pub left_open: Option<&'text str>,
}

/// Every text that holds one year, with a hyphen for each unknown digit of it.
///
/// They are the year alone, at each end of every range form with the year
/// `other`, on each side of every "or" and "and", under every before/after
/// phrase, twice in a list, and at the end of every date form of the language on
/// the `day`th of
/// a month ([`year_forms`]). A part after the year would end a range:
/// "185- June" is 185 to its June.
///
/// Each is to give what the text with an `X` for each digit gives. Where that
/// reads and the year has three known digits, what the text with those left
/// open gives follows, if it reads too.
#[must_use = "an observation asserts nothing until `check_phrase` is given it"]
pub fn observe_hyphenated_year(
    year: HyphenatedYear<'_>,
    other: &str,
    day: u8,
    options: Options,
) -> Vec<PhraseObservation> {
    let language = options.language;
    let texts = |written: &str| {
        let forms = year_forms(language, day).into_iter();
        let mut all: Vec<String> = forms
            .filter(|form| form.place == YearPlace::Word && form.after.is_empty())
            .map(|form| form.with(written))
            .collect();
        for [left, right] in [[written, other], [other, written]] {
            all.extend(range_forms(left, right, language));
            all.extend(or_forms(left, right, language));
            all.extend(and_forms(left, right, language));
        }
        // One text reads the form one way.
        all.extend(or_forms(written, written, language));
        all.extend(and_forms(written, written, language));
        all.extend(open_forms(written, language));
        all
    };
    let answer = |text: &str| Answer::of(&normalize_with(text, options));
    let left_open = year.left_open.map(texts).unwrap_or_default();
    let open_answers = left_open.iter().map(|text| answer(text).strings());
    texts(year.masked)
        .into_iter()
        .zip(texts(year.hyphenated))
        .zip(open_answers.chain(iter::repeat(Vec::new())))
        .map(|((masked, phrase), open)| {
            let expected = match answer(&masked) {
                Answer::Read(readings) => Answer::Read([readings, open].concat()),
                refused @ Answer::Refused(_) => refused,
            };
            let given = answer(&phrase);
            PhraseObservation {
                phrase,
                expected,
                answer: given,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 24. A comma or a semicolon parts the items of a list (N14)

/// A list with its word between every two items, beside the texts where a comma
/// or a semicolon stands for some or all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PartedObservation {
    /// What the list with its word between every two items gives.
    pub joined: Answer,
    /// Each text with a comma or a semicolon, read.
    pub parted: Forms,
}

/// The texts between the commas of `item` that could part a list. The comma
/// before a clause about a date's parts is the clause's (N10).
fn cut_at_commas(item: &str, lang: &Lang) -> Vec<String> {
    let mut texts = vec![String::new()];
    for token in lex(item, lang) {
        let is_clause = matches!(
            token.kind,
            Kind::Doubt {
                parts: _,
                qualifier: _
            }
        );
        if token.may_part() {
            texts.push(String::new());
        } else if is_clause {
            // The lexer makes one only after a date and a comma.
            let clause = texts.pop().unwrap_or_default();
            if let Some(date) = texts.last_mut() {
                date.push_str(&format_args!(",{clause}{}", token.typed).to_string());
            }
        } else if let Some(text) = texts.last_mut() {
            text.push_str(token.typed);
        }
    }
    texts.iter().map(|text| String::from(text.trim())).collect()
}

/// Whether any texts between the commas of `items` and of their list read as one
/// item that is none of them, alone or beside the others.
fn may_run_together(items: &[String], options: Options) -> bool {
    let lang = lang_for(options.language);
    // The texts that the commas of every item leave, each with its item.
    let pieces: Vec<(usize, String)> = (0..)
        .zip(items)
        .flat_map(|(at, item)| {
            cut_at_commas(item, lang)
                .into_iter()
                .map(move |text| (at, text))
        })
        .collect();
    let item_of = |at: usize| pieces.get(at).map(|piece| piece.0);
    // Whether the pieces from one to another read as one item beside the others,
    // those of an item that is not cut with their own comma.
    let reads_as_one = |from: usize, to: usize| {
        let is_cut = |item: usize| {
            [from.checked_sub(1), to.checked_sub(1)]
                .into_iter()
                .flatten()
                .any(|at| item_of(at) == Some(item) && item_of(at.saturating_add(1)) == Some(item))
        };
        lang.or_words.iter().any(|word| {
            let mut previous = None;
            let texts: Vec<String> = (0..)
                .zip(&pieces)
                .map(|(at, (item, text))| {
                    let same = previous.replace(*item) == Some(*item);
                    if at == 0 {
                        text.clone()
                    } else if at > from && at < to {
                        format!(" {text}")
                    } else if same && !is_cut(*item) {
                        format!(", {text}")
                    } else {
                        format!(" {word} {text}")
                    }
                })
                .collect();
            !is_unread(&texts.concat(), options)
        })
    };
    let mut runs = (0..pieces.len())
        .flat_map(|from| (from.saturating_add(2)..=pieces.len()).map(move |to| (from, to)))
        .filter(|&(from, to)| item_of(from) != item_of(to.saturating_sub(1)));
    runs.any(|(from, to)| {
        let run = pieces.iter().take(to).skip(from);
        let texts: Vec<&str> = run.map(|piece| piece.1.as_str()).collect();
        !is_unread(&texts.join(" "), options) || reads_as_one(from, to)
    })
}

/// `items` in every list of them that a comma or a semicolon parts: for each
/// "or" and "and" word, and with no word where the language has both.
///
/// `None` unless there are three or more, none holds a list, each text has the
/// items' own tokens ([`keeps_tokens`]), and none that stand together read as one
/// item beside the others: there a comma is inside a date, and parts nothing.
/// Nor is a list with a comma in an item that does not read with its word: in
/// "june 5 or 6 or 10, 19" that comma would part an item after the word.
#[must_use = "an observation asserts nothing until `check_parted` is given it"]
pub fn observe_parted(items: &[String], options: Options) -> Option<Vec<PartedObservation>> {
    let lang = lang_for(options.language);
    let (last, earlier) = items
        .split_last()
        .filter(|(_, earlier)| earlier.len() > 1)?;
    let holds_list = |item: &String| !binds_within(item, Level::Alternative, options);
    if items.iter().any(holds_list) || may_run_together(items, options) {
        return None;
    }
    let parted = |between: &str, before_last: &str| {
        let opening = earlier.iter().flat_map(|item| [item.as_str(), between]);
        let mut parts: Vec<&str> = opening.collect();
        parts.pop();
        parts.extend([before_last, last]);
        keeps_tokens(&parts, lang).then(|| parts.concat())
    };
    let answer = |text: &str| Answer::of(&normalize_with(text, options));
    let holds_comma = |item: &String| lex(item, lang).iter().any(Token::may_part);
    if items.iter().any(holds_comma) {
        let unread = |word: &&str| is_unread(&items.join(&format!(" {word} ")), options);
        if lang.or_words.iter().any(unread) {
            return None;
        }
    }
    let signs = [", ", "; "];
    let mut observed = Vec::new();
    let mut joined = Vec::new();
    for words in [lang.or_words, lang.and_words] {
        for word in words {
            let said = format!(" {word} ");
            let whole = answer(&parted(&said, &said)?);
            let texts: Option<Vec<String>> = signs
                .into_iter()
                .flat_map(|sign| {
                    [
                        (sign, said.clone()),
                        (sign, format!("{}{said}", sign.trim())),
                    ]
                })
                .map(|(sign, before_last)| parted(sign, &before_last))
                .collect();
            joined.push(whole.clone());
            observed.push(PartedObservation {
                joined: whole,
                parted: observe_all(texts?, options),
            });
        }
    }
    if !lang.and_words.is_empty() {
        let texts: Option<Vec<String>> = signs.into_iter().map(|sign| parted(sign, sign)).collect();
        let mut both = together(&joined);
        if let Answer::Read(strings) = &mut both {
            let mut seen: Vec<String> = Vec::new();
            strings.retain(|edtf| {
                let is_new = !seen.contains(edtf);
                seen.push(edtf.clone());
                is_new
            });
        }
        observed.push(PartedObservation {
            joined: both,
            parted: observe_all(texts?, options),
        });
    }
    Some(observed)
}

/// Rule 24: a list whose items a comma or a semicolon parts is the list with
/// its word between every two of them, or is refused as that one is.
///
/// # Panics
///
/// When the two differ.
pub fn check_parted(observations: &[PartedObservation]) {
    for PartedObservation { joined, parted } in observations {
        for (input, answer) in parted {
            assert_eq!(
                answer, joined,
                "a comma does not part as the word does: {input:?}"
            );
        }
    }
}

#[cfg(test)]
mod planted {
    //! Each check's assertions, pinned: one fabricated bad observation per
    //! assertion, and a test that each observation observes.

    use alloc::{string::String, vec, vec::Vec};

    use edtf_core::Edtf;

    use super::*;
    use crate::normalize;

    /// English, and no other option.
    pub(super) fn en() -> Options {
        Options::default()
    }

    /// Russian, and no other option.
    pub(super) fn ru() -> Options {
        Options {
            language: Language::Russian,
            ..Options::default()
        }
    }

    /// One reading or more, by their EDTF.
    pub(super) fn read(strings: &[&str]) -> Answer {
        Answer::Read(strings.iter().copied().map(String::from).collect())
    }

    // -----------------------------------------------------------------------
    // The observations observe

    #[test]
    fn every_date_form_is_read_with_a_year() {
        for options in [en(), ru()] {
            for day in [1, 15, 28] {
                for form in year_forms(options.language, day) {
                    let input = form.with("1985");
                    let values = observe_values(&input, options);
                    assert_ne!(values, [], "{input:?}");
                    for value in values {
                        assert!(
                            matches!(value, Edtf::Date(date) if date.year().exact() == Some(1985)),
                            "{input:?} is {value:?}"
                        );
                    }
                }
            }
        }
    }

    /// The form that writes its year between `before` and `after`.
    fn year_form(before: &str, place: YearPlace, after: &str) -> YearForm {
        YearForm {
            before: String::from(before),
            place,
            after: String::from(after),
        }
    }

    #[test]
    fn an_era_is_written_in_each_place_it_may_stand() {
        let russian = lang_for(Language::Russian);
        let texts = |form: &YearForm, leads| {
            let lang = lang_for(Language::English);
            era_texts(form, 44, &(&["a", "d"], Era { bc: false, leads }), lang)
        };
        let june = year_form("", YearPlace::Word, " june");
        assert_eq!(
            texts(&june, true),
            ["0044 june a d", "44 a d june", "a d 44 june"]
        );
        assert_eq!(texts(&june, false), ["0044 june a d", "44 a d june"]);
        let last = year_form("15/03/", YearPlace::LastNumber, "");
        assert_eq!(texts(&last, true), ["15/03/0044 a d", "15/03/44 a d"]);
        let digits = year_form("", YearPlace::FourDigits, "/3");
        assert_eq!(texts(&digits, true), ["0044/3 a d"]);
        // More than four digits are a year where its place tells it, and only there.
        let ad = (
            &["a", "d"][..],
            Era {
                bc: false,
                leads: false,
            },
        );
        let long = |form: &YearForm| era_texts(form, 12000, &ad, lang_for(Language::English));
        assert_eq!(long(&june), ["12000 june a d", "12000 a d june"]);
        assert_eq!(long(&last), ["15/03/12000 a d", "15/03/12000 a d"]);
        assert_eq!(long(&digits), Vec::<String>::new());
        let era = (
            &["\u{43d}\u{44d}"][..],
            Era {
                bc: false,
                leads: false,
            },
        );
        let marked = era_texts(&year_form("", YearPlace::Word, ""), 44, &era, russian);
        assert!(marked.contains(&String::from("44 \u{433}. \u{43d}\u{44d}")));
    }

    #[test]
    fn a_date_with_an_era_is_observed_with_the_year_it_should_give() {
        let form = year_form("15 march ", YearPlace::Word, "");
        let observed = observe_era(&form, 44, en());
        assert_eq!(observed.len(), lang_for(Language::English).eras.len());
        for (input, expected) in [
            ("15 march 44 bc", "-0043-03-15"),
            ("15 march 44 ce", "0044-03-15"),
            ("15 march ad 44", "0044-03-15"),
        ] {
            let answered = (String::from(input), read(&[expected]));
            assert!(
                observed
                    .iter()
                    .any(|one| one.expected == answered.1 && one.forms.contains(&answered)),
                "{input:?}"
            );
        }
        // Both orders of a numeric date move to the era's year.
        let numeric = observe_era(&year_form("4/3/", YearPlace::LastNumber, ""), 44, en());
        assert!(
            numeric
                .iter()
                .any(|one| one.expected == read(&["-0043-03-04", "-0043-04-03"]))
        );
        // The last year of core is one of BC alone, a year further back.
        let last = observe_era(&form, 1_000_000_000_000_000_000, en());
        let bc_rows = lang_for(Language::English)
            .eras
            .iter()
            .filter(|row| row.1.bc);
        assert_eq!(last.len(), bc_rows.count());
        assert!(
            last.iter()
                .all(|one| one.expected == read(&["Y-999999999999999999-03-15"]))
        );
        check_era(&last);
        // A form that gives no date has no year to compare.
        assert_eq!(
            observe_era(&year_form("before ", YearPlace::Word, ""), 44, en()),
            []
        );
    }

    #[test]
    fn every_language_is_listed() {
        for (index, language) in LANGUAGES.into_iter().enumerate() {
            assert_eq!(position(language), index, "{language:?}");
        }
    }

    #[test]
    fn options_are_read_by_their_names() {
        // `Options` is not comparable: what it holds is.
        let read_by = |language, order, century| {
            named_options(language, order, century).map(|options| {
                (
                    options.language,
                    options.numeric_order,
                    options.default_century,
                )
            })
        };
        for (tag, language) in [("en", Language::English), ("ru", Language::Russian)] {
            assert_eq!(read_by(tag, None, None), Some((language, None, None)));
            for (name, order) in [
                ("dayFirst", NumericOrder::DayFirst),
                ("monthFirst", NumericOrder::MonthFirst),
            ] {
                assert_eq!(
                    read_by(tag, Some(name), Some(9900)),
                    Some((language, Some(order), Century::new(9900)))
                );
            }
        }
        for (language, order, century) in [
            ("fr", None, None),
            ("en", Some("yearFirst"), None),
            ("en", None, Some(1950)),
        ] {
            assert_eq!(read_by(language, order, century), None);
        }
    }

    #[test]
    fn the_fuzz_target_draws_every_option_and_no_other() {
        for order in normalize_options::NUMERIC_ORDERS {
            for century in normalize_options::centuries() {
                let languages = normalize_options::LANGUAGES.map(|tag| {
                    named_options(tag, order, century)
                        .expect("the normaliser has the option")
                        .language
                });
                assert_eq!(languages, LANGUAGES, "{order:?} {century:?}");
            }
        }
        let orders = normalize_options::NUMERIC_ORDERS
            .map(|name| named_options("en", name, None)?.numeric_order);
        assert_eq!(
            orders,
            [
                None,
                Some(NumericOrder::DayFirst),
                Some(NumericOrder::MonthFirst)
            ]
        );
        let centuries: Vec<u16> = normalize_options::centuries().flatten().collect();
        let every: Vec<u16> = (0..=u16::MAX)
            .filter_map(Century::new)
            .map(Century::first_year)
            .collect();
        assert_eq!(centuries, every);
    }

    #[test]
    fn answers_name_every_reading() {
        assert_eq!(Answer::of(&normalize("1914")), read(&["1914"]));
        assert_eq!(
            Answer::of(&normalize("12/04/1985")),
            read(&["1985-04-12", "1985-12-04"])
        );
        assert_eq!(
            Answer::of(&normalize("unknown")),
            Answer::Refused(NoMatchReason::ExplicitNoDate)
        );
        assert_eq!(
            Answer::Refused(NoMatchReason::OutOfGrammar).strings(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn compositions_come_from_the_tables() {
        let mut expected = vec![
            String::from("from 1914 to 1920"),
            String::from("between 1914 and 1920"),
            String::from("1914 to 1920"),
            String::from("1914 through 1920"),
        ];
        for sign in [
            '-', '\u{2010}', '\u{2212}', '\u{2011}', '\u{fe63}', '\u{ff0d}', '\u{2012}',
            '\u{2013}', '\u{2014}', '\u{2015}',
        ] {
            expected.push(format!("1914{sign}1920"));
            expected.push(format!("1914 {sign} 1920"));
        }
        assert_eq!(range_forms("1914", "1920", Language::English), expected);
        assert_eq!(
            or_forms("1914", "1920", Language::English),
            ["1914 or 1920"]
        );
        assert_eq!(
            and_forms("1914", "1920", Language::English),
            ["1914 and 1920"]
        );
        assert_eq!(
            open_forms("1914", Language::English),
            [
                "on or before 1914",
                "on or after 1914",
                "no later than 1914",
                "not later than 1914",
                "no earlier than 1914",
                "not earlier than 1914",
                "not after 1914",
                "not before 1914",
                "prior to 1914",
                "earlier than 1914",
                "later than 1914",
                "up to 1914",
                "before 1914",
                "pre-1914",
                "ante 1914",
                "after 1914",
                "post-1914",
                "post 1914",
                "until 1914",
                "through 1914",
                "to 1914",
                "since 1914",
                "from 1914",
                "by 1914",
                "1914 at the earliest",
                "1914 at the latest",
                "1914 or later",
                "1914 or earlier",
                "1914 and later",
                "1914 and after",
                "1914 and earlier",
                "1914 and before",
                "1914 onwards",
                "1914 onward",
                "from 1914 onwards",
                "from 1914 onward",
                "1914-",
                "1914 -",
                "1914\u{2010}",
                "1914 \u{2010}",
                "1914\u{2212}",
                "1914 \u{2212}",
                "1914\u{2011}",
                "1914 \u{2011}",
                "1914\u{fe63}",
                "1914 \u{fe63}",
                "1914\u{ff0d}",
                "1914 \u{ff0d}",
                "1914\u{2012}",
                "1914 \u{2012}",
                "1914\u{2013}",
                "1914 \u{2013}",
                "1914\u{2014}",
                "1914 \u{2014}",
                "1914\u{2015}",
                "1914 \u{2015}",
            ]
        );
    }

    #[test]
    fn every_phrase_read_after_its_operand_has_one_read_before_it() {
        for language in LANGUAGES {
            let lang = lang_for(language);
            for (row, meaning) in lang.open_postfixes {
                assert!(
                    lang.open_phrases.iter().any(|phrase| phrase.1 == *meaning),
                    "{language:?} {row:?}"
                );
            }
        }
    }

    #[test]
    fn a_phrase_with_no_like_meaning_before_the_operand_is_still_a_row() {
        let templates = open_templates(
            &[(&["before"], Open::Before)],
            &[(&["or", "later"], Open::OnOrAfter)],
            &[],
        );
        let rows: Vec<_> = templates
            .iter()
            .map(|template| {
                let held_to = template.held_to.as_ref().map(|around| around.concat());
                (template.phrase.as_str(), held_to)
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("before", Some(String::from("before "))),
                ("or later", None)
            ]
        );
    }

    #[test]
    fn a_phrase_read_after_its_operand_is_held_to_its_meaning() {
        let observation = observe_open("1985", en()).expect("a date is an operand");
        assert!(observation.contains(&OpenForm {
            input: String::from("1985 or later"),
            answer: read(&["[1985..]"]),
            over_readings: vec![read(&["[1985..]"])],
            settled: None,
        }));
        let english = lang_for(Language::English);
        assert_eq!(
            open_templates(
                &[
                    (&["since"], Open::Since),
                    (&["on", "or", "after"], Open::OnOrAfter)
                ],
                english.open_postfixes,
                english.open_frames
            )
            .into_iter()
            .skip(2)
            .filter_map(|template| Some((template.phrase, template.held_to?.concat())))
            .collect::<Vec<_>>(),
            [
                ("at the earliest", "on or after "),
                ("or later", "on or after "),
                ("and later", "on or after "),
                ("and after", "on or after "),
                ("onwards", "since "),
                ("onward", "since "),
                ("from onwards", "since "),
                ("from onward", "since "),
            ]
            .map(|(phrase, held_to)| (String::from(phrase), String::from(held_to)))
        );
    }

    #[test]
    #[should_panic(
        expected = "before/after does not compose: \"1985 or later\" gives Read([\"[..1985]\"]), not [Read([\"[1985..]\"])]"
    )]
    fn a_phrase_read_after_its_operand_with_another_meaning_fails() {
        check_open_composes(&[OpenForm {
            input: String::from("1985 or later"),
            answer: read(&["[..1985]"]),
            over_readings: vec![read(&["[1985..]"])],
            settled: None,
        }]);
    }

    /// `left` and `right` read alone as dates, every form that joins them by
    /// an unspaced hyphen is left out of rule 1, every other form is read,
    /// an unspaced dash's included, and they agree.
    #[track_caller]
    fn assert_only_hyphen_joins_left_out(left: &str, right: &str, options: Options) {
        let forms = observe_range_forms(left, right, options).expect("the sides are two dates");
        let read: Vec<&String> = forms.iter().map(|form| &form.0).collect();
        let joins = HYPHENS.map(|hyphen| format!("{left}{hyphen}{right}"));
        let mut expected = range_forms(left, right, options.language);
        expected.retain(|form| !joins.contains(form));
        assert_eq!(
            read,
            expected.iter().collect::<Vec<_>>(),
            "{left:?} {right:?}"
        );
        check_range_forms_agree(&forms);
    }

    #[test]
    fn a_join_that_writes_a_date_is_not_compared() {
        assert_only_hyphen_joins_left_out("1000", "12 january 1914", en());
        let forms =
            observe_range_forms("1000", "12 january 1914", en()).expect("the sides are two dates");
        assert!(
            forms.contains(&(
                String::from("1000\u{2013}12 january 1914"),
                read(&["1000/1914-01-12"])
            )),
            "a typographic dash is never inside a date (#407)"
        );
    }

    #[test]
    fn a_join_that_writes_a_month_and_a_year_is_not_compared() {
        assert_only_hyphen_joins_left_out("1985", "4 bc", en());
    }

    #[test]
    fn a_join_that_writes_a_date_in_lookalike_letters_is_not_compared() {
        // #419: Cyrillic letters, which N18 folds: the join is `1985-XX`.
        assert_only_hyphen_joins_left_out("1985", "\u{425}\u{425} ", ru());
    }

    /// The level of each word of `text`.
    fn levels(text: &str, language: Language) -> Vec<Option<Level>> {
        let lang = lang_for(language);
        words(&lex(text, lang))
            .map(|word| level(word, lang))
            .collect()
    }

    #[test]
    fn a_word_has_the_level_of_its_table() {
        let range = Some(Level::Range);
        let en = Language::English;
        assert_eq!(levels("from 1914 TO 1918", en), [range, None, range, None]);
        assert_eq!(levels("1914 - 1914-9", en), [None, range, range]);
        assert_eq!(
            levels("before no later than 1914", en),
            [Some(Level::Open), Some(Level::Open), None]
        );
        assert_eq!(
            levels("on or after 1914 or 1918 or later", en),
            [
                Some(Level::Open),
                None,
                Some(Level::Alternative),
                None,
                Some(Level::Open)
            ],
            "an \"or\" inside a phrase is the phrase's"
        );
        assert_eq!(
            levels("1914 or or. 1918", en),
            [None, Some(Level::Alternative), None, None],
            "a full stop is part of the word"
        );
        assert_eq!(
            levels("-0044 1985-04 1985-04/1990 1980-\u{435}", Language::Russian),
            [None; 4],
            "a sign, a date's hyphens and a suffix's compose nothing"
        );
        assert_eq!(
            levels(
                "\u{434}\u{43e} 44 \u{434}\u{43e} \u{43d}. \u{44d}.",
                Language::Russian
            ),
            [range, None],
            "a word of both tables has the tighter level, and a year with its era is one word"
        );
    }

    #[test]
    fn an_operand_listing_alternatives_is_not_observed() {
        // N14: "or" binds more loosely than a before/after phrase, so
        // "until 1863 or 1863" is `../1863` or `1863`.
        for (operand, options) in [
            ("1863 or 1863", en()),
            ("1914 - 1918 or 1920", en()),
            ("1863 \u{438}\u{43b}\u{438} 1863", ru()),
        ] {
            assert_eq!(observe_open(operand, options), None, "{operand:?}");
        }
    }

    #[test]
    fn an_operand_holding_a_range_composes() {
        // The near misses of the row above: a range binds more tightly than
        // a before/after phrase.
        for (operand, options) in [
            ("from 1914 to 1918", en()),
            ("1914 - 1918", en()),
            ("\u{441} 1914 \u{43f}\u{43e} 1918", ru()),
        ] {
            check_open_composes(&observe_open(operand, options).expect("the operand is one span"));
        }
    }

    #[test]
    fn a_range_side_listing_alternatives_is_not_observed() {
        let mut observed = vec![("1914 or 1914", "1920"), ("1911", "1914 or 1914")];
        observed.retain(|&(left, right)| observe_range_forms(left, right, en()).is_some());
        assert_eq!(observed, []);
    }

    #[test]
    fn a_range_side_holding_a_range_candidate_is_not_observed() {
        // N4: the hyphen of "1914-9", which reads alone as 1914-09, is a
        // range candidate.
        let mut observed = vec![("1914-9", "1989"), ("1911", "9-1989")];
        observed.retain(|&(left, right)| observe_range_forms(left, right, en()).is_some());
        assert_eq!(observed, []);
    }

    #[test]
    fn a_range_side_holding_a_bound_hyphen_or_word_is_compared_in_every_form() {
        // The near misses: a suffix's hyphen, a date's own hyphen, and the
        // range word inside an era phrase.
        for (left, right, options) in [
            ("1980-\u{435}", "1990", ru()),
            ("1985-04", "1990", en()),
            ("1984", "1985-04", en()),
            ("44 \u{434}\u{43e} \u{43d}. \u{44d}.", "1990", ru()),
        ] {
            let forms = observe_range_forms(left, right, options).expect("the sides are dates");
            assert_eq!(
                forms.len(),
                range_forms(left, right, options.language).len(),
                "{left:?} {right:?}"
            );
            check_range_forms_agree(&forms);
        }
    }

    /// Digits too many for a day are a year after a month in every form of
    /// the range, the unspaced hyphen's included (N4, N5).
    #[test]
    fn a_year_after_a_month_is_compared_in_every_form() {
        for language in LANGUAGES {
            for (left, right) in [("1000-01", "0001"), ("1985-04", "0012")] {
                let options = Options { language, ..en() };
                let forms = observe_range_forms(left, right, options).expect("the sides are dates");
                assert_eq!(
                    forms.len(),
                    range_forms(left, right, language).len(),
                    "{left:?} {right:?}"
                );
                check_range_forms_agree(&forms);
            }
        }
    }

    // #423, the crash inputs: each join by a hyphen writes a date, or part of
    // one, that neither side holds.

    #[test]
    fn a_join_that_writes_a_date_before_a_comma_is_not_compared() {
        assert_only_hyphen_joins_left_out("1985", "\u{425}\u{425},", ru());
    }

    #[test]
    fn a_join_that_writes_a_date_before_a_solidus_is_not_compared() {
        assert_only_hyphen_joins_left_out("1911", "11/1919", en());
    }

    #[test]
    fn a_join_that_writes_a_negative_year_is_not_compared() {
        assert_only_hyphen_joins_left_out("january ", "1200-12", en());
    }

    #[test]
    fn range_forms_are_observed_between_two_dates_only() {
        let forms = observe_range_forms("1914", "1920", en());
        assert_eq!(forms.as_ref().map(Vec::len), Some(24), "every form is read");
        assert!(
            forms
                .iter()
                .flatten()
                .all(|form| form.1 == read(&["1914/1920"]))
        );
        for (left, right) in [
            ("12/04/1985", "1990"),
            ("1990", "the 80s"),
            ("circa 1914", "1920"),
            ("1914", "1985/1990"),
            ("1914", "nonsense"),
        ] {
            assert_eq!(
                observe_range_forms(left, right, en()),
                None,
                "{left:?} {right:?}"
            );
        }
    }

    #[test]
    fn or_is_observed_with_the_set_it_should_give() {
        let observation = observe_or("1914", "[..1916]", en());
        assert_eq!(
            observation
                .as_ref()
                .map(|observed| observed.expected.as_str()),
            Some("[1914,..1916]")
        );
        assert_eq!(
            observation.map(|observed| observed.forms),
            Some(vec![(
                String::from("1914 or [..1916]"),
                read(&["[1914,..1916]"])
            )])
        );
        assert_eq!(
            observe_or("1914", "1914", en()).map(|observed| observed.expected),
            Some(String::from("1914"))
        );
        for (left, right, expected) in [
            ("1985/1990", "1914", "[1985/1990,1914]"),
            ("from 1914 to 1918", "until 1900", "[1914/1918,../1900]"),
            ("1985/1990", "[1985/1990]", "1985/1990"),
            ("1914", "1985-04-12T23:20:30", "[1914,1985-04-12T23:20:30]"),
            (
                "1985-04-12T23:20:30",
                "1985-04-12T23:20:30",
                "1985-04-12T23:20:30",
            ),
        ] {
            assert_eq!(
                observe_or(left, right, en()).map(|observed| observed.expected),
                Some(String::from(expected)),
                "{left:?} {right:?}"
            );
        }
        for (left, right) in [
            ("June", "1914"),
            ("June-July", "1914"),
            ("since June", "1914"),
            ("XXXX-01", "1914"),
            ("1914", "[1913,XXXX-01]"),
            ("[..XXXX-01]", "1914"),
            ("1914~", "1920"),
            ("{1914,1915}", "1920"),
            ("1914", "nonsense"),
            ("12/04/1985", "1920"),
        ] {
            assert_eq!(observe_or(left, right, en()), None, "{left:?} {right:?}");
        }
    }

    #[test]
    fn an_or_side_that_takes_something_from_the_rest_is_not_observed() {
        for (left, right) in [
            ("1985", "44 bc"),
            ("500 or 490 bc", "480"),
            ("19th or 20th century", "1985"),
        ] {
            assert_eq!(observe_or(left, right, en()), None, "{left} or {right}");
        }
        assert!(observe_or("44 bc", "1985", en()).is_some());
        // Under a default century "80-е" reads alone, and beside "90-е годы XX
        // века" it is of that century.
        let in_the_1800s = Options {
            default_century: Century::new(1800),
            ..ru()
        };
        let observed = |right: &str| observe_or("80-\u{435}", right, in_the_1800s);
        assert_eq!(observed("90-\u{435} XX \u{432}\u{435}\u{43a}\u{430}"), None);
        assert!(observed("XX \u{432}\u{435}\u{43a}").is_some());
        assert!(observed("90-\u{435}").is_some());
        // Beside "21-е января" "20-е" is a day, and the decade beside "21
        // января".
        let day =
            |written: &str| format!("{written} \u{44f}\u{43d}\u{432}\u{430}\u{440}\u{44f} 1840");
        assert_eq!(observed(&day("21-\u{435}")), None);
        assert!(observed(&day("21")).is_some());
        // No other number has the suffix, so none takes its form.
        assert!(observe_or("1840", &day("21-\u{435}"), in_the_1800s).is_some());
        let year_less = |written: &str| observe_shared_year("20-\u{435}", written, in_the_1800s);
        let january = "\u{44f}\u{43d}\u{432}\u{430}\u{440}\u{44f}";
        assert_eq!(year_less(&format!("21-\u{435} {january}")), None);
        assert!(year_less(&format!("21 {january}")).is_some());
        assert_eq!(observe_shared_year("1985 or june", "1985 bc", en()), None);
        assert!(observe_shared_year("june", "44 bc", en()).is_some());
        // A part word takes the period after another, and with it its year.
        for (left, right) in [
            ("1635 or 1st half", "last quarter 1976"),
            ("1635", "from january to 1st half or last quarter 1976"),
            ("first half or june", "mid-1976"),
            ("first half", "early 1850 to 1860"),
            ("1635 or first half", "the last quarter of 1976"),
        ] {
            assert_eq!(
                observe_shared_year(left, right, en()),
                None,
                "{left} or {right}"
            );
        }
        for (left, right) in [
            ("1635 or june", "last quarter 1976"),
            ("first half", "1976"),
            ("first half", "first half to july 1163"),
            ("first half", "first half-july 1163"),
            ("first half", "july to last quarter 1976"),
            ("last quarter 1976", "first half"),
        ] {
            let observation =
                observe_shared_year(left, right, en()).expect("no part word takes a period");
            check_shared_year(&observation);
        }
    }

    #[test]
    fn an_or_side_holding_an_alternative_without_a_year_is_not_observed() {
        // N16: alone, "12 january OR,0957" is a set in which every date has a
        // year, but "12 january" took it from the other alternative.
        for (right, options) in [
            ("12 january OR,0957", en()),
            (
                "12 \u{44f}\u{43d}\u{432}\u{430}\u{440}\u{44f} \u{438}\u{43b}\u{438} 0957",
                ru(),
            ),
        ] {
            assert_eq!(
                Answer::of(&normalize_with(right, options)),
                read(&["[0957-01-12,0957]"])
            );
            assert_eq!(observe_or("1000", right, options), None, "{right:?}");
            assert_eq!(observe_or(right, "1000", options), None, "{right:?}");
        }
        // A list whose alternatives all state their year still composes.
        let observation = observe_or("1000", "12 january 0957 or 0957", en());
        assert_eq!(
            observation.map(|observed| observed.expected),
            Some(String::from("[1000,0957-01-12,0957]"))
        );
    }

    #[test]
    fn a_shared_year_is_observed_with_what_the_list_should_give() {
        let refused = Answer::Refused(NoMatchReason::OutOfGrammar);
        let impossible = Answer::Refused(NoMatchReason::ImpossibleDate);
        for (left, right, expected) in [
            ("june", "1940", read(&["[1940-06,1940]"])),
            ("1940", "XXXX-06-12", read(&["[1940,1940-06-12]"])),
            ("44 BC", "june", read(&["[-0043,-0043-06]"])),
            ("0957 or 12 january", "0957", read(&["[0957,0957-01-12]"])),
            ("june 1940", "june", read(&["1940-06"])),
            // The stated years disagree, or one is not fully specified.
            ("1000", "12 january OR,0957", refused.clone()),
            ("june", "1940s", refused.clone()),
            ("1940 or june", "1940s", refused.clone()),
            ("1940s or june", "1940", refused),
            // The year makes the date impossible.
            ("29 february", "1941", impossible.clone()),
            ("29 february", "Y17001", impossible),
            ("june", "Y17000", read(&["[Y17000-06,Y17000]"])),
            // A period takes the year on both ends, and gives the one it is in.
            (
                "june-july",
                "september 1940",
                read(&["[1940-06/1940-07,1940-09]"]),
            ),
            (
                "june",
                "july-september 1940",
                read(&["[1940-06,1940-07/1940-09]"]),
            ),
            ("since june", "1940", read(&["[1940-06/..,1940]"])),
            (
                "june or 1914-1918",
                "1940",
                read(&["[1940-06,1914/1918,1940]"]),
            ),
            (
                "june",
                "july-september 1940 or 1941",
                Answer::Refused(NoMatchReason::OutOfGrammar),
            ),
            (
                "28 february - 29 february",
                "1941",
                Answer::Refused(NoMatchReason::ImpossibleDate),
            ),
        ] {
            let observation = observe_shared_year(left, right, en())
                .expect("some alternatives state a year and some do not");
            assert_eq!(observation.expected, expected, "{left:?} {right:?}");
            let input = format!("{left} or {right}");
            assert_eq!(observation.forms, [(input, expected)]);
            check_shared_year(&observation);
        }
        for (left, right) in [
            ("may", "june"),
            ("1914", "1920"),
            ("june", "nonsense"),
            ("june", "1914-1918"),
            ("june", "since 1914"),
            ("june-july", "1914-1918"),
            ("june", "1914~"),
            ("june", "before 1914"),
            ("june", "1/2/1914"),
        ] {
            assert_eq!(
                observe_shared_year(left, right, en()),
                None,
                "{left:?} {right:?}"
            );
        }
    }

    #[test]
    fn a_side_that_lists_members_is_not_observed() {
        // Each side reads alone, and a list with both words is refused (N14).
        let both = "1914 and 1914";
        assert_eq!(Answer::of(&normalize(both)), read(&["1914"]));
        assert_eq!(observe_or(both, "1920", en()), None);
        assert_eq!(observe_or("1920", both, en()), None);
        assert_eq!(observe_shared_year("june", both, en()), None);
        assert_eq!(observe_open(both, en()), None);
        assert_eq!(observe_range_forms(both, "1920", en()), None);
        // The "and" of a range joins no list.
        let range = "between 1914 and 1918";
        let observed = observe_or(range, "1920", en()).expect("a range is an alternative");
        assert_eq!(observed.expected, "[1914/1918,1920]");
        check_or_composes(&observed);
        check_open_composes(&observe_open(range, en()).expect("a range is an operand"));
    }

    #[test]
    fn a_range_of_units_is_an_operand() {
        for operand in [
            "some year from 1670 to 1673",
            "every month from 1985-04 to 1985-06",
            // An interval with an unknown end is none.
            "from 1985, end unknown",
        ] {
            assert_observed_and_composes(operand);
        }
        // Nor is a range with one open side, which a before/after phrase of its
        // own says ("up to"), as no other operand does.
        for operand in ["every year up to 1985", "every year from 1985 onwards"] {
            assert_eq!(observe_open(operand, en()), None, "{operand:?}");
            for form in open_forms(operand, Language::English) {
                assert_eq!(
                    Answer::of(&normalize_with(&form, en())),
                    refusal(),
                    "{form:?}"
                );
            }
        }
    }

    #[test]
    fn a_phrase_around_a_date_comes_from_the_tables() {
        assert_eq!(
            framed_forms("1985", Language::English),
            [
                "every year up to 1985",
                "every year from 1985 onwards",
                "every month up to 1985",
                "every month from 1985 onwards",
                "every day up to 1985",
                "every day from 1985 onwards",
                "from 1985 end unknown",
                "to 1985 start unknown",
            ]
        );
    }

    #[test]
    fn a_phrase_around_a_date_is_a_row_of_its_words() {
        let rows = table_inputs(Language::English);
        for (row, input) in [
            ("every year up to", "every year up to 1670"),
            ("every year from onwards", "every year from 1670 onwards"),
            ("from end unknown", "from 1985 end unknown"),
            ("to start unknown", "to 1985 start unknown"),
            (
                "estimated to be",
                "some year from 1900 to 1999, estimated to be 1950",
            ),
        ] {
            let expected = RowInputs {
                row: String::from(row),
                inputs: vec![String::from(input)],
            };
            assert!(rows.contains(&expected), "{row}");
        }
    }

    #[test]
    fn a_date_is_written_in_each_of_its_words() {
        let english = Language::English;
        let groups = year_group_forms(["1900", "1909"], 3, english);
        for form in [
            "decade 1900 to 1909",
            "decade 1900 through 1909",
            "decade 1900-1909",
        ] {
            assert!(groups.contains(&String::from(form)), "{groups:?}");
        }
        assert!(
            groups.iter().all(|form| !form.contains("from")),
            "{groups:?}"
        );
        assert_eq!(unknown_forms(Unit::Year, "", english), ["an unknown year"]);
        let days = unknown_forms(Unit::Day, "1985", english);
        for form in ["an unknown day in 1985", "an unknown day 1985"] {
            assert!(days.contains(&String::from(form)), "{days:?}");
        }
        assert_eq!(
            estimate_forms(["1900", "1999"], "1950", english),
            ["some year from 1900 to 1999, estimated to be 1950"]
        );
        // A language without the rows has none of the words.
        let russian = Language::Russian;
        assert_eq!(
            year_group_forms(["1900", "1909"], 3, russian),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_phrase_is_observed_with_its_value() {
        let observation = observe_phrase("1914 and 1920", &parsed("{1914,1920}"), en());
        assert_eq!(
            observation,
            PhraseObservation {
                phrase: String::from("1914 and 1920"),
                expected: read(&["{1914,1920}"]),
                answer: read(&["{1914,1920}"]),
            }
        );
        check_phrase(&observation);
    }

    #[test]
    fn a_phrase_with_no_value_is_observed_with_a_refusal() {
        let observation = observe_no_value("1863 and before 1850", en());
        let refused = Answer::Refused(NoMatchReason::OutOfGrammar);
        assert_eq!(
            observation,
            PhraseObservation {
                phrase: String::from("1863 and before 1850"),
                expected: refused.clone(),
                answer: refused,
            }
        );
        check_phrase(&observation);
    }

    /// A phrase written for `190X` that gave `answer`.
    fn decade_phrase(answer: Answer) -> PhraseObservation {
        PhraseObservation {
            phrase: String::from("the 1900s"),
            expected: read(&["190X"]),
            answer,
        }
    }

    #[test]
    #[should_panic(expected = "\"the 1900s\" is not read as its value")]
    fn a_phrase_with_another_reading_beside_its_value_fails() {
        check_phrase(&decade_phrase(read(&["190X", "19XX"])));
    }

    #[test]
    #[should_panic(expected = "\"the 1900s\" is not read as its value")]
    fn a_phrase_read_as_another_value_fails() {
        check_phrase(&decade_phrase(read(&["19XX"])));
    }

    /// `operand` is observed, and every before/after form of it composes.
    #[track_caller]
    fn assert_observed_and_composes(operand: &str) {
        let observed = observe_open(operand, en())
            .ok_or(operand)
            .expect("the operand is observed");
        check_open_composes(&observed);
    }

    #[test]
    fn before_and_after_are_observed_for_operands_only() {
        let observation = observe_open("12/04/1985", en()).expect("two dates are two operands");
        assert!(observation.contains(&OpenForm {
            input: String::from("before 12/04/1985"),
            answer: read(&["[..1985-04-11]", "[..1985-12-03]"]),
            over_readings: vec![read(&["[..1985-04-11]"]), read(&["[..1985-12-03]"])],
            settled: None,
        }));
        assert!(
            observation
                .iter()
                .map(|form| &form.input)
                .eq(&open_forms("12/04/1985", Language::English)),
            "one form a phrase, in the table's order"
        );
        // Two readings of the operand, one answer: the phrase over each
        // reading gives `[0000..]` both times.
        let merged =
            observe_open("from 1st century to 10's", en()).expect("two spans are two operands");
        assert!(merged.contains(&OpenForm {
            input: String::from("no earlier than from 1st century to 10's"),
            answer: read(&["[0000..]"]),
            over_readings: vec![read(&["[0000..]"])],
            settled: None,
        }));
        for operand in [
            "1914",
            "1985/1990",
            "[1667]",
            "{1667}",
            "early 19th century",
            "[1667..1668]",
            "{1667..1668}",
            "1667..1668",
            // Each has no form under some phrase, and is refused there (N8).
            "June",
            "XXXX-06",
            "spring 1985",
            "1985-21/1990",
            "XXXX/1990",
            "1985/XXXX",
            "1985/..",
            "[1667,1668]",
            "{1667,1668}",
            "[..1667]",
            "{..1667}",
            "..1667",
            "1667..1668,1670..1671",
            "1985-04-12T23:20:30",
        ] {
            assert_observed_and_composes(operand);
        }
        for operand in [
            // The season's code is a shortened range too (N13), so the
            // reading given back as text is two.
            "spring 1914",
            "1914-21",
            "circa spring 1100",
            "1914-21?",
            "1914-21~",
            "circa 1914-21?",
            "nonsense",
            // A before/after phrase binds no more tightly than another.
            "before 1914",
        ] {
            assert_eq!(observe_open(operand, en()), None, "{operand:?}");
        }
    }

    #[test]
    fn a_range_that_is_still_running_is_observed_in_every_form() {
        let observed = observe_open_end("1985", en());
        let pairs = lang_for(Language::English).range_pairs.len();
        let signs = HYPHENS.len().saturating_add(DASHES.len());
        // Two words, after each pair and each sign, unspaced and spaced.
        let forms = pairs.saturating_add(signs.saturating_mul(2));
        assert_eq!(observed.len(), forms.saturating_mul(2));
        observed.iter().for_each(check_phrase);
        for start in ["1985?", "1914-1918", "1/2/1985", "before 1985", "present"] {
            assert_eq!(observe_open_end(start, en()), [], "{start:?}");
        }
    }

    #[test]
    fn a_range_is_told_by_the_end_it_keeps() {
        for (texts, kept) in [
            (&["1914/1918"][..], true),
            (&["1911-12", "1911/1912"], true),
            (&["1914/.."], false),
            (&["1914/1918", "1914/.."], false),
            // A text with no reading is no range.
            (&[], false),
        ] {
            let values: Vec<Edtf> = texts
                .iter()
                .map(|text| Edtf::parse(text).expect("the text is EDTF"))
                .collect();
            assert_eq!(keep_the_end(&values), kept, "{texts:?}");
        }
    }

    #[test]
    fn a_bound_takes_what_the_other_side_writes_once() {
        // Alone "the 80s" is of the default century, and beside "the 90s of the
        // 20th century" of that one (N6), which rule 15 holds.
        let options = Options {
            default_century: Century::new(1800),
            ..en()
        };
        let one = "80s";
        let observe = |other| observe_between([one, other], [0, 0], options);
        assert_eq!(observe("90s of the 20th century"), None);
        assert!(observe("1990").is_some());
    }

    #[test]
    fn two_bounds_are_observed_in_either_order() {
        let observe = |operands, rows| observe_between(operands, rows, en());
        // Row 2 of the lower bounds is "not earlier than", and row 3 of the
        // upper ones "not after".
        let observation = observe(["1850", "1860"], [2, 3]).expect("two bounds are observed");
        assert_eq!(
            observation,
            BetweenObservation {
                expected: read(&["[1850..1860]"]),
                forms: vec![
                    (
                        String::from("not earlier than 1850 and not after 1860"),
                        read(&["[1850..1860]"]),
                    ),
                    (
                        String::from("not after 1860 and not earlier than 1850"),
                        read(&["[1850..1860]"]),
                    ),
                ],
            }
        );
        let reversed = observe(["1860", "1850"], [0, 0]).expect("two bounds are observed");
        assert_eq!(
            reversed.expected,
            Answer::Refused(NoMatchReason::ImpossibleDate)
        );
        check_between(&reversed);
        for operands in [
            // No bound alone, two readings, a mark, and a shared era.
            ["June", "1860"],
            ["1/2/1850", "1860"],
            ["1850", "1860?"],
            ["500", "400 BC"],
            // A list is no operand, though this one is a single bound.
            ["1850 or on or after 1850", "1860"],
        ] {
            assert_eq!(observe(operands, [0, 0]), None, "{operands:?}");
        }
        // Russian has no "and" (N14), so there is no form.
        let russian = observe_between(["1850", "1860"], [0, 0], ru());
        assert_eq!(russian.map(|one| one.forms), Some(Vec::new()));
    }

    #[test]
    #[should_panic(
        expected = "two bounds are not the range between them: \"after 1850 and before 1860\""
    )]
    fn two_bounds_that_are_no_range_fail() {
        check_between(&BetweenObservation {
            expected: read(&["[1851..1859]"]),
            forms: vec![(String::from("after 1850 and before 1860"), refusal())],
        });
    }

    #[test]
    fn a_range_sign_with_nothing_after_it_is_observed() {
        let forms = observe_open("1985", en()).expect("a year is an operand");
        for input in ["1985-", "1985 -", "1985\u{2013}", "1985 \u{2013}"] {
            let form = forms.iter().find(|form| form.input == input);
            assert_eq!(
                form.map(|one| &one.answer),
                Some(&read(&["1985/.."])),
                "{input:?}"
            );
        }
        // A hyphen written onto three digits is the fourth too, and a dash is not.
        let short = observe_open("185", en()).expect("a year is an operand");
        let signed = |input: &str| short.iter().any(|form| form.input == input);
        assert!(!signed("185-") && signed("185 -") && signed("185\u{2013}"));
        // An era beside the three digits makes no difference.
        let in_era = observe_open("AD 214", en()).expect("a year is an operand");
        check_open_composes(&in_era);
        let signed_era = |input: &str| in_era.iter().any(|form| form.input == input);
        assert!(!signed_era("AD 214-") && signed_era("AD 214 -"));
        // So that text is an open date itself, which is no operand.
        for input in ["185-", "185-?", "100-%"] {
            assert_eq!(observe_open(input, en()), None, "{input}");
        }
        assert!(observe_open("18--", en()).is_some());
        // "onwards" ends the phrase that "from" opens.
        let opened = observe_open("circa from 1985", en()).expect("the text has a reading");
        check_open_composes(&opened);
        let ended = |form: &OpenForm| form.input == "circa from 1985 onwards";
        assert!(!opened.iter().any(ended));
        let other = |form: &OpenForm| form.input == "circa from 1985 or later";
        assert!(opened.iter().any(other));
        assert_eq!(
            Answer::of(&normalize_with("circa from 1985 onwards", en())),
            read(&["1985~/.."])
        );
        // The end of a period is written: "from" opens that range, or nothing.
        let period = observe_open("1914 to 1918", en()).expect("a period is an operand");
        assert!(period.iter().all(|form| form.input != "from 1914 to 1918"));
        // The mark is the start's in that range, and the whole operand's alone.
        let marked = observe_open("circa 1914 to 1918", en()).expect("a period is an operand");
        check_open_composes(&marked);
        let left_out = "from circa 1914 to 1918";
        assert!(marked.iter().all(|form| form.input != left_out));
        assert_eq!(
            Answer::of(&normalize_with(left_out, en())),
            read(&["1914~/1918"])
        );
        let signs = period.iter().filter(|form| form.input.ends_with('-'));
        assert!(signs.clone().count() > 0 && signs.clone().all(|form| form.answer == refusal()));
    }

    #[test]
    fn an_operand_at_the_edge_of_the_four_digit_years_composes() {
        // The unit past the edge is a month or a day in a `Y` year (N8).
        for (operand, before, after) in [
            ("9999-12", "[..9999-11]", "[Y10000-01..]"),
            ("9999-12-31", "[..9999-12-30]", "[Y10000-01-01..]"),
            ("9999-xx", "[..9998-12]", "[Y10000-01..]"),
            ("December 9999", "[..9999-11]", "[Y10000-01..]"),
            ("1900 to 9999-12", "[..1899]", "[Y10000-01..]"),
            ("-9999-01", "[..Y-10000-12]", "[-9999-02..]"),
            ("-9999-01-01", "[..Y-10000-12-31]", "[-9999-01-02..]"),
            ("circa 9999-12", "[..9999-11~]", "[Y10000-01~..]"),
            ("10000 BC", "[..Y-10000]", "[-9998..]"),
            ("June 10001 BC", "[..Y-10000-05]", "[Y-10000-07..]"),
        ] {
            let observation = observe_open(operand, en()).expect("the operand is read");
            check_open_composes(&observation);
            for (phrase, expected) in [("before", before), ("after", after)] {
                let input = format!("{phrase} {operand}");
                let form = observation.iter().find(|form| form.input == input);
                assert_eq!(
                    form.map(|one| &one.answer),
                    Some(&read(&[expected])),
                    "{input:?}"
                );
            }
        }
    }

    #[test]
    fn case_and_whitespace_are_observed() {
        assert_eq!(
            observe_case("Circa 1920", en()),
            [
                (String::from("Circa 1920"), read(&["1920~"])),
                (String::from("CIRCA 1920"), read(&["1920~"])),
                (String::from("circa 1920"), read(&["1920~"])),
            ]
        );
        let inputs: Vec<String> = observe_whitespace("circa 1920", en())
            .into_iter()
            .map(|(input, answer)| {
                assert_eq!(answer, read(&["1920~"]), "{input:?}");
                input
            })
            .collect();
        assert_eq!(
            inputs,
            [
                "circa 1920",
                "  circa 1920\t ",
                "circa  1920",
                "circa\t1920",
                "circa\u{a0}1920",
            ]
        );
    }

    #[test]
    fn a_string_is_reread_in_each_language_under_the_options() {
        // An emitted string is EDTF, and reads alike in every language. This
        // is prose, which one language reads and the century settles.
        let answers = rereads("the 90s", in_century(9900)).map(|one| (one.language, one.answer));
        assert_eq!(
            answers,
            [
                (Language::English, read(&["999X"])),
                (
                    Language::Russian,
                    Answer::Refused(NoMatchReason::OutOfGrammar)
                ),
            ]
        );
    }

    #[test]
    fn a_marked_colliding_code_is_reread_as_a_collision() {
        let rereads = observe_reread("1914-21?", en());
        assert_eq!(
            rereads
                .iter()
                .map(|reread| (reread.emitted.as_str(), reread.collision))
                .collect::<Vec<_>>(),
            [
                ("1914-21?", true),
                ("1914-21?", true),
                ("1914?/1921?", false),
                ("1914?/1921?", false)
            ]
        );
        check_idempotent(&rereads);
    }

    #[test]
    fn rereads_are_observed_in_every_language() {
        let rereads = observe_reread("1914-21", en());
        assert_eq!(
            rereads
                .iter()
                .map(|reread| reread.collision)
                .collect::<Vec<_>>(),
            [true, true, false, false],
            "two readings, two languages; only the sub-year code collides"
        );
        let plain = observe_reread("1914", ru());
        assert_eq!(
            plain,
            [
                Reread {
                    emitted: String::from("1914"),
                    language: Language::English,
                    answer: read(&["1914"]),
                    collision: false,
                },
                Reread {
                    emitted: String::from("1914"),
                    language: Language::Russian,
                    answer: read(&["1914"]),
                    collision: false,
                },
            ]
        );
    }

    /// English, and a default century.
    fn in_century(first_year: u16) -> Options {
        Options {
            default_century: Some(Century::new(first_year).expect("the first year of a century")),
            ..en()
        }
    }

    #[test]
    fn an_answer_is_observed_without_each_option_that_is_set() {
        let options = Options {
            numeric_order: Some(NumericOrder::MonthFirst),
            ..in_century(1700)
        };
        let [order, century] = [
            Choice::NumericOrder(NumericOrder::MonthFirst),
            Choice::DefaultCentury(Century::new(1700).expect("1700 is a century")),
        ];
        let observation = observe_options("the 80s or 12/04/1985", options);
        assert_eq!(observation.input, "the 80s or 12/04/1985");
        assert_eq!(observation.answer, read(&["[178X,1985-12-04]"]));
        let effects: Vec<(Choice, &Answer)> = observation
            .effects
            .iter()
            .map(|effect| (effect.choice, &effect.without))
            .collect();
        assert_eq!(
            effects,
            [
                (order, &read(&["[178X,1985-04-12]", "[178X,1985-12-04]"])),
                (century, &read(&["[188X,1985-12-04]", "[198X,1985-12-04]"])),
            ]
        );
        for effect in &observation.effects {
            assert!(
                effect
                    .choice
                    .resolves()
                    .iter()
                    .any(|note| effect.notes.contains(note)),
                "{effect:?}"
            );
        }
        check_options(&observation);
        assert_eq!(observe_options("the 80s", en()).effects, []);
        assert_eq!(
            order.resolves(),
            [Note::NumericOrderAmbiguous, Note::NumericResolvedByLocale]
        );
        assert_eq!(century.resolves(), [Note::DecadeAmbiguity]);
    }

    #[test]
    fn every_composition_is_read_under_the_options_it_is_given() {
        let last = in_century(9900);
        let forms = observe_range_forms("9985", "the 90s", last).expect("two dates");
        assert_eq!(forms.len(), 24, "every form is read");
        assert!(forms.iter().all(|form| form.1 == read(&["9985/999X"])));
        let or = observe_or("1914", "the 90s", last).expect("two dates");
        assert_eq!(
            (or.expected.as_str(), or.combinations),
            ("[1914,999X]", 1),
            "the century leaves the decade one reading"
        );
        assert!(or.forms.iter().all(|form| form.1 == read(&["[1914,999X]"])));
        let open = observe_open("the 90s", last).expect("a decade is an operand");
        assert!(open.contains(&OpenForm {
            input: String::from("after the 90s"),
            answer: read(&["[Y10000..]"]),
            over_readings: vec![read(&["[Y10000..]"])],
            settled: None,
        }));
        let shared = observe_shared_year("june", "the 90s", last).expect("one states a year");
        assert_eq!(
            shared.expected,
            Answer::Refused(NoMatchReason::OutOfGrammar)
        );
        let reread = observe_reread("the 90s", last);
        assert!(
            reread.len() == 2 && reread.iter().all(|one| one.answer == read(&["999X"])),
            "{reread:?}"
        );
    }

    #[test]
    fn values_and_honesty_are_observed() {
        let values = observe_values("12/04/1985", en());
        assert_eq!(values.len(), 2);
        assert_eq!(observe_values("unknown", en()), Vec::new());
        let honesty = observe_honest("1985-04-12", en());
        assert_eq!(honesty.input, "1985-04-12");
        assert!(honesty.valid.is_some() && !honesty.ambiguous && !honesty.refused);
        assert_eq!(honesty.readings.len(), 1);
        let ambiguous = observe_honest("12/04/1985", en());
        assert!(ambiguous.ambiguous && ambiguous.valid.is_none());
        assert!(
            ambiguous
                .readings
                .iter()
                .all(|reading| reading.reparsed.as_ref() == Some(&reading.value)
                    && reading.canonical == reading.edtf)
        );
        assert!(observe_honest("unknown", en()).refused);
    }

    // -----------------------------------------------------------------------
    // Each assertion of each check, planted

    fn forms(answers: [Answer; 2]) -> Forms {
        let [first, second] = answers;
        vec![(String::from("a"), first), (String::from("b"), second)]
    }

    #[track_caller]
    fn parsed(edtf: &str) -> Edtf {
        Edtf::parse(edtf).expect("the fixture is EDTF")
    }

    #[test]
    fn agreeing_forms_pass() {
        let same = forms([read(&["1914"]), read(&["1914"])]);
        check_range_forms_agree(&same);
        check_case(&same);
        check_whitespace(&same);
        check_range_forms_agree(&[]);
    }

    #[test]
    #[should_panic(expected = "range forms disagree: \"b\" gives")]
    fn range_forms_that_disagree_fail() {
        check_range_forms_agree(&forms([
            read(&["1914/1920"]),
            Answer::Refused(NoMatchReason::OutOfGrammar),
        ]));
    }

    #[test]
    #[should_panic(expected = "\"or\" does not compose: \"1914 or 1920\" gives")]
    fn an_or_that_does_not_compose_fails() {
        check_or_composes(&OrObservation {
            expected: String::from("[1914,1920]"),
            combinations: 1,
            forms: vec![(String::from("1914 or 1920"), read(&["1914", "1920"]))],
        });
    }

    #[test]
    fn an_or_that_composes_passes() {
        check_or_composes(&OrObservation {
            expected: String::from("[1914,1920]"),
            combinations: 64,
            forms: vec![(String::from("1914 or 1920"), read(&["[1914,1920]"]))],
        });
    }

    fn refused_or(combinations: usize) -> OrObservation {
        OrObservation {
            expected: String::from("[1914,1920]"),
            combinations,
            forms: vec![(
                String::from("1914 or 1920"),
                Answer::Refused(NoMatchReason::TooManyReadings),
            )],
        }
    }

    #[test]
    fn an_or_with_too_many_combinations_is_refused() {
        check_or_composes(&refused_or(65));
    }

    #[test]
    #[should_panic(expected = "\"or\" does not compose: \"1914 or 1920\" gives Refused")]
    fn an_or_refused_with_combinations_to_list_fails() {
        check_or_composes(&refused_or(64));
    }

    fn shared_year(answer: Answer) -> SharedYearObservation {
        SharedYearObservation {
            expected: Answer::Refused(NoMatchReason::OutOfGrammar),
            forms: vec![(String::from("1000 or june or 0957"), answer)],
        }
    }

    #[test]
    #[should_panic(expected = "the era is not the year's: \"june 500 bc\"")]
    fn a_date_in_another_year_than_its_eras_fails() {
        check_era(&[EraObservation {
            expected: read(&["-0499-06"]),
            forms: vec![(String::from("june 500 bc"), read(&["0500-06"]))],
        }]);
    }

    /// `first/second/year`.
    fn numeric(first: u8, second: u8, year: u16) -> NumericDate {
        NumericDate {
            first,
            second,
            year,
            separator: '/',
        }
    }

    #[test]
    fn a_numeric_date_has_a_year_of_four_digits() {
        assert_eq!(numeric(6, 2, 5).text(), "6/2/0005");
        assert_eq!(numeric(6, 2, 1972).text(), "6/2/1972");
    }

    #[test]
    fn two_numeric_dates_are_observed_in_each_order_their_text_may_have() {
        let impossible = || Answer::Refused(NoMatchReason::ImpossibleDate);
        let under = |order| Options {
            numeric_order: Some(order),
            ..en()
        };
        let may = numeric(5, 1, 1972);
        let june = numeric(6, 2, 1972);
        let day_proved = numeric(13, 4, 1972);
        let month_proved = numeric(4, 13, 1972);
        for (left, right, options, range, list) in [
            (
                may,
                june,
                en(),
                read(&["1972-01-05/1972-02-06", "1972-05-01/1972-06-02"]),
                read(&["[1972-01-05,1972-02-06]", "[1972-05-01,1972-06-02]"]),
            ),
            (
                may,
                june,
                under(NumericOrder::DayFirst),
                read(&["1972-01-05/1972-02-06"]),
                read(&["[1972-01-05,1972-02-06]"]),
            ),
            (
                may,
                june,
                under(NumericOrder::MonthFirst),
                read(&["1972-05-01/1972-06-02"]),
                read(&["[1972-05-01,1972-06-02]"]),
            ),
            (
                may,
                june,
                ru(),
                read(&["1972-01-05/1972-02-06"]),
                read(&["[1972-01-05,1972-02-06]"]),
            ),
            // A proof comes before the option.
            (
                may,
                day_proved,
                under(NumericOrder::MonthFirst),
                read(&["1972-01-05/1972-04-13"]),
                read(&["[1972-01-05,1972-04-13]"]),
            ),
            (day_proved, month_proved, en(), impossible(), impossible()),
            // Reversed in one order, and refused for it (N14).
            (
                numeric(12, 4, 1985),
                numeric(10, 5, 1985),
                en(),
                impossible(),
                read(&["[1985-04-12,1985-05-10]", "[1985-12-04,1985-10-05]"]),
            ),
        ] {
            let observed = observe_one_order(left, right, options);
            check_one_order(&observed);
            let [ranges, lists] = observed;
            assert!(!ranges.forms.is_empty() && !lists.forms.is_empty());
            assert_eq!([ranges.expected, lists.expected], [range, list]);
        }
    }

    #[test]
    #[should_panic(expected = "the dates are not read in one order: \"5/1/1972 or 6/2/1980\"")]
    fn two_dates_read_in_two_orders_fail() {
        check_one_order(&[OneOrderObservation {
            expected: read(&["[1972-01-05,1980-02-06]", "[1972-05-01,1980-06-02]"]),
            forms: vec![(
                String::from("5/1/1972 or 6/2/1980"),
                read(&["[1972-01-05,1980-06-02]"]),
            )],
        }]);
    }

    #[test]
    fn a_solidus_is_observed_beside_the_range_and_the_list() {
        let observe = |left, right| observe_solidus(left, right, 0, en());
        let [months, _] = observe("june", "july 1940").expect("each side reads alone");
        // Every phrase is drawn, and the first again after the last.
        let text_under = |at| {
            let [_, under] = observe_solidus("1911 ce", "1912", at, en())?;
            under.forms.first().map(|form| form.0.clone())
        };
        let phrases = open_forms("1911 ce / 1912", Language::English);
        for (at, phrase) in phrases.iter().enumerate() {
            assert_eq!(text_under(at).as_ref(), Some(phrase));
        }
        assert_eq!(text_under(phrases.len()).as_ref(), phrases.first());
        assert_eq!(months.range, read(&["1940-06/1940-07"]));
        assert_eq!(months.list, read(&["[1940-06,1940-07]"]));
        let inputs = |observation: SolidusObservation| -> Vec<String> {
            observation.forms.into_iter().map(|form| form.0).collect()
        };
        assert_eq!(inputs(months), ["june / july 1940", "june/july 1940"]);
        // EDTF and an all-numeric date are that alone, and a date's own solidi
        // do not tell which separates it.
        for (left, right) in [
            ("1985", "1990"),
            ("1985", "4 bc"),
            ("june 1985", "3/4/1990"),
            ("3/1985", "june 1990"),
        ] {
            let only = observe(left, right).map(|[alone, _]| inputs(alone));
            assert_eq!(only, Some(vec![format!("{left} / {right}")]));
        }
        for (left, right) in [
            ("12", "1985"),
            ("1985", "no date here"),
            ("1985 - 1986", "1990"),
            ("1985", "before 1990"),
            ("1985 or 1986", "1990"),
        ] {
            assert_eq!(observe(left, right), None, "{left} and {right}");
        }
    }

    /// "june/july 1940", read as `answer`, beside what `range` and `list` are.
    fn solidus(range: Answer, list: Answer, answer: Answer) -> [SolidusObservation; 1] {
        [SolidusObservation {
            range,
            list,
            forms: vec![(String::from("june/july 1940"), answer)],
        }]
    }

    #[test]
    fn a_solidus_that_gives_both_readings_passes() {
        let (range, list) = (read(&["1985/1985"]), read(&["1985"]));
        check_solidus(&solidus(range, list, read(&["1985/1985", "1985"])));
        // A reading of both is reported once.
        check_solidus(&solidus(read(&["a"]), read(&["a", "b"]), read(&["a", "b"])));
        let impossible = || Answer::Refused(NoMatchReason::ImpossibleDate);
        check_solidus(&solidus(impossible(), refusal(), impossible()));
        check_solidus(&solidus(read(&["a"]), refusal(), refusal()));
    }

    #[test]
    #[should_panic(expected = "a solidus is not the range and the list: \"june/july 1940\"")]
    fn a_solidus_read_as_the_range_alone_fails() {
        check_solidus(&solidus(read(&["a"]), read(&["b"]), read(&["a"])));
    }

    #[test]
    #[should_panic(expected = "a solidus is not the range and the list")]
    fn a_solidus_read_where_the_list_is_refused_fails() {
        check_solidus(&solidus(read(&["a"]), refusal(), read(&["a"])));
    }

    #[test]
    fn a_shortened_end_is_observed_with_the_readings_it_should_give() {
        for (start, end, [hyphen, word, solidus, spaced]) in [
            (
                1904,
                "5",
                [
                    &["1904-05", "1904/1905"][..],
                    &["1904-05", "1904/1905"],
                    &["1904-05", "1904/1905", "[1904,1905]"],
                    &["1904-05", "1904/1905", "[1904,1905]"],
                ],
            ),
            (
                1911,
                "12",
                [
                    &["1911-12"],
                    &["1911-12", "1911/1912"],
                    &["1911-12", "1911/1912", "[1911,1912]"],
                    &["1911-12", "1911/1912", "[1911,1912]"],
                ],
            ),
            (
                1914,
                "21",
                [
                    &["1914-21", "1914/1921"],
                    &["1914-21", "1914/1921"],
                    &["1914/1921", "[1914,1921]"],
                    &["1914/1921", "[1914,1921]"],
                ],
            ),
            (1985, "21", [&["1985-21"], &[], &[], &[]]),
            (1999, "12", [&["1999-12"], &[], &["1999-12"], &[]]),
            (
                1999,
                "00",
                [
                    &["1999/2000"],
                    &["1999/2000"],
                    &["1999/2000", "[1999,2000]"],
                    &["1999/2000", "[1999,2000]"],
                ],
            ),
            (1914, "13", [&[], &[], &[], &[]]),
            (1909, "0", [&[], &[], &[], &[]]),
            (9999, "00", [&[], &[], &[], &[]]),
        ] {
            let observed = observe_shortened_end(start, end, en()).expect("the end is a number");
            let expected = observed.each_ref().map(|one| one.expected.clone());
            assert_eq!(expected, [hyphen, word, solidus, spaced], "{start} {end}");
        }
        let observed = observe_shortened_end(1904, "5", en()).expect("the end is a number");
        let inputs = observed.map(|one| one.forms.into_iter().map(|form| form.0).collect());
        let [hyphen, word, solidus, spaced]: [Vec<String>; 4] = inputs;
        assert_eq!(hyphen.len(), HYPHENS.len());
        assert!(word.contains(&"from 1904 to 5".into()) && word.contains(&"1904\u{2013}5".into()));
        assert!(!word.contains(&"1904-5".into()));
        assert_eq!([solidus, spaced], [["1904/5"], ["1904 / 5"]]);
        assert_eq!(observe_shortened_end(1904, "x", en()), None);
    }

    #[test]
    #[should_panic(expected = "a shortened end year: \"1904-5\"")]
    fn a_shortened_end_read_as_its_month_alone_fails() {
        check_shortened_end(&[ShortenedEndObservation {
            expected: vec!["1904-05".into(), "1904/1905".into()],
            forms: vec![("1904-5".into(), read(&["1904-05"]))],
        }]);
    }

    #[test]
    #[should_panic(expected = "a shortened end year: \"1914-13\"")]
    fn a_shortened_end_read_where_it_names_no_later_year_fails() {
        check_shortened_end(&[ShortenedEndObservation {
            expected: Vec::new(),
            forms: vec![("1914-13".into(), read(&["1914/2013"]))],
        }]);
    }

    #[test]
    fn a_marked_end_is_observed_in_every_form_that_is_no_edtf() {
        let observed = observe_marked_end("circa 1911", "12?", en());
        let holds = |form: &str| observed.iter().any(|(input, _)| input == form);
        assert!(holds("from circa 1911 to 12?") && holds("circa 1911 / 12?"));
        assert!(!holds("circa 1911-12?"));
        assert!(observed.contains(&(
            "from circa 1911 to 12?".into(),
            vec![parsed("1911~-12?"), parsed("1911%/1912?")]
        )));
        check_marked_end(&observed);
        // One reading has nothing beside it.
        check_marked_end(&[("1911-12".into(), vec![parsed("1911-12")])]);
    }

    #[test]
    #[should_panic(expected = "a part has not its end's qualifiers: \"1914 - circa 21\"")]
    fn a_date_without_its_ends_qualifier_fails() {
        check_marked_end(&[(
            "1914 - circa 21".into(),
            vec![parsed("1914-21"), parsed("1914/1921~")],
        )]);
    }

    #[test]
    #[should_panic(expected = "a part has not its end's qualifiers")]
    fn a_date_whose_year_lacks_its_starts_qualifier_fails() {
        check_marked_end(&[(
            "from circa 1914 to 21".into(),
            vec![parsed("1914-21"), parsed("1914~/1921")],
        )]);
    }

    #[test]
    fn a_date_is_observed_with_its_year_first() {
        let observed = observe_year_first(2, "january", "1940", en());
        let date = || read(&["1940-01-02"]);
        assert_eq!(
            observed,
            ["2 january 1940", "1940 january 2", "1940 january 2st"]
                .into_iter()
                .chain(["1940 january 2nd", "1940 january 2rd", "1940 january 2th"])
                .map(|input| (String::from(input), date()))
                .collect::<Forms>()
        );
    }

    #[test]
    #[should_panic(expected = "the year first changes the date: \"b\" gives")]
    fn a_date_that_its_year_first_changes_fails() {
        check_year_first(&forms([read(&["1940-01-12"]), read(&["1940-01"])]));
    }

    #[test]
    fn a_bracketed_symbol_is_observed_beside_the_bare_one() {
        let of = |input| -> Vec<Vec<String>> {
            observe_bracketed_symbol(input, en())
                .into_iter()
                .map(|forms| forms.into_iter().map(|(text, _)| text).collect())
                .collect()
        };
        assert_eq!(
            of("1850"),
            [
                ["1850 ?", "1850 (?)", "1850(?)"],
                ["1850 ~", "1850 (~)", "1850(~)"],
                ["1850 %", "1850 (%)", "1850(%)"],
            ]
        );
        // A set is EDTF as one word alone.
        assert_eq!(
            of("[1914,1918]").first().map(Vec::as_slice),
            Some(
                ["[1914,1918] ?", "[1914,1918] (?)"]
                    .map(String::from)
                    .as_slice()
            )
        );
    }

    #[test]
    #[should_panic(expected = "round brackets change the symbol: \"b\" gives")]
    fn a_symbol_that_its_brackets_change_fails() {
        check_bracketed_symbol(&[
            forms([read(&["1850?"]), read(&["1850?"])]),
            forms([read(&["1850~"]), read(&["1850"])]),
        ]);
    }

    /// Items, each as it is written once and whole.
    fn items(texts: &[[&str; 2]]) -> Vec<SharedItem> {
        texts
            .iter()
            .map(|[once, whole]| SharedItem {
                once: (*once).into(),
                whole: (*whole).into(),
            })
            .collect()
    }

    /// Whether `observed` holds `input`, and it and the text with every item
    /// whole both read as `edtf`.
    fn reads_both(observed: &[WrittenOnceObservation], input: &str, edtf: &str) -> bool {
        observed.contains(&WrittenOnceObservation {
            stated: read(&[edtf]),
            once: (input.into(), read(&[edtf])),
        })
    }

    #[test]
    fn a_range_with_an_era_after_it_is_observed_beside_both_ends() {
        let observed = observe_shared_era(&items(&[["1985", "1985"], ["4", "4"]]), en());
        assert!(reads_both(&observed, "1985 to 4 bc", "-1984/-0003"));
        // Joined by a hyphen alone they are a month and its year (N5).
        let holds = |text: &str| observed.iter().any(|one| one.once.0 == text);
        assert!(holds("1985 - 4 bc") && !holds("1985-4 bc"));
        // Two numbers that are no month and year are a range there too.
        let joined = observe_shared_era(&items(&[["500", "500"], ["400", "400"]]), en());
        assert!(reads_both(&joined, "500-400 bc", "-0499/-0399"));
        // An ordinal leaves its century word to the end.
        let ordinals = items(&[["1st", "1st century"], ["2nd century", "2nd century"]]);
        let centuries = observe_shared_era(&ordinals, en());
        assert!(reads_both(&centuries, "1st-2nd century ad", "00XX/01XX"));
    }

    #[test]
    fn a_list_with_an_era_once_is_observed_wherever_the_era_stands() {
        let years = items(&[["40", "40"], ["50", "50"], ["60", "60"]]);
        let observed = observe_shared_era(&years, en());
        for (input, edtf) in [
            ("40 or 50 or 60 bc", "[-0039,-0049,-0059]"),
            ("40 or 50 or 60 ce", "[0040,0050,0060]"),
            ("40 or 50 or ad 60", "[0040,0050,0060]"),
            ("ad 40 or 50 or 60", "[0040,0050,0060]"),
        ] {
            assert!(reads_both(&observed, input, edtf), "{input}");
        }
        assert!(reads_both(
            &observed,
            "40 and 50 and 60 bc",
            "{-0039,-0049,-0059}"
        ));
        // BC leads no year, no era leads a century, and three items are no range.
        for none in ["bc 40", "ad 40 to"] {
            assert!(
                !observed.iter().any(|one| one.once.0.contains(none)),
                "{none}"
            );
        }
        let century = items(&[["40", "40"], ["1st century", "1st century"]]);
        let beside = observe_shared_era(&century, en());
        assert!(!beside.iter().any(|one| one.once.0.contains("ad 1st")));
        assert_eq!(observe_shared_era(&[], en()), []);
        // A decade of a century keeps its reading beside an era that opens the
        // list: it has no place for one.
        let decade = observe_shared_era(&items(&[["40", "40"], ["30s 1st c", "30s 1st c"]]), en());
        assert!(reads_both(&decade, "ad 40 or 30s 1st c", "[0040,003X]"));
    }

    #[test]
    fn a_century_written_once_is_observed_in_lists_and_ranges() {
        let parts = items(&[
            ["early", "early 19th century"],
            ["mid 19th century", "mid 19th century"],
        ]);
        let observed = observe_written_once(&parts, en());
        let list = "[1800..1829,1830..1869]";
        assert!(reads_both(&observed, "early or mid 19th century", list));
        assert!(reads_both(
            &observed,
            "early to mid 19th century",
            "18XX/18XX"
        ));
    }

    /// `texts` as the items of a list.
    fn listed<const N: usize>(texts: [&str; N]) -> Vec<String> {
        texts.map(String::from).to_vec()
    }

    #[test]
    fn a_parted_list_is_observed_beside_the_joined_one() {
        let observed = observe_parted(&listed(["1984", "june 1986", "1988"]), en())
            .expect("no two items are one date");
        let joined: Vec<Answer> = observed.iter().map(|list| list.joined.clone()).collect();
        let (one, all) = ("[1984,1986-06,1988]", "{1984,1986-06,1988}");
        assert_eq!(joined, [read(&[one]), read(&[all]), read(&[one, all])]);
        let texts: Vec<&str> = observed
            .iter()
            .flat_map(|list| &list.parted)
            .map(|(text, _)| text.as_str())
            .collect();
        assert_eq!(
            texts,
            [
                "1984, june 1986 or 1988",
                "1984, june 1986, or 1988",
                "1984; june 1986 or 1988",
                "1984; june 1986; or 1988",
                "1984, june 1986 and 1988",
                "1984, june 1986, and 1988",
                "1984; june 1986 and 1988",
                "1984; june 1986; and 1988",
                "1984, june 1986, 1988",
                "1984; june 1986; 1988",
            ]
        );
        check_parted(&observed);
        // One value has one reading, whichever set the list is.
        let same = observe_parted(&listed(["1984"; 3]), en()).expect("equal items are items");
        assert!(same.iter().all(|list| list.joined == read(&["1984"])));
        check_parted(&same);
        // Russian has no "and" that joins a list, so a list says its word.
        let russian = observe_parted(&listed(["1984", "1986", "1988"]), ru());
        assert_eq!(russian.map(|lists| lists.len()), Some(1));
    }

    #[test]
    fn items_that_a_comma_may_join_are_not_observed() {
        for texts in [
            // Two items are a list already, with the word between them.
            &["1984", "1986"][..],
            // The comma is inside "January, 1940", or a longer date.
            &["january", "1940", "1986"],
            &["1986", "january", "1940"],
            &["12", "january", "1940"],
            // One holds a list.
            &["1984 or 1985", "1986", "1988"],
            &["1984 and 1985", "1986", "1988"],
            &["1984, 1985", "1986", "1988"],
            &["1984; 1985", "1986", "1988"],
            &["june 5", "6", "10, 19"],
            // "1003 april 5" is a date too, its year first.
            &["1000", "from 1000 to 1003", "april 5, 692"],
        ] {
            let items: Vec<String> = texts.iter().copied().map(String::from).collect();
            assert_eq!(observe_parted(&items, en()), None, "{items:?}");
        }
    }

    #[test]
    fn items_run_together_alone_or_beside_the_others() {
        let century = "early eighteenth century";
        for (items, expected) in [
            (&["1984", "1986", "1988"][..], false),
            (&["june 5", "6", "7, 1940"], false),
            // Alone: a date, its year after it.
            (&["12 june 1986", "january", "1940"], true),
            // Beside the others alone: "late 16th" is of the last one's century.
            (&["may 1985", "late", "16th", century], true),
            // An item in no run keeps its comma, and one that a run cuts has none.
            (&["from 1985, end unknown", "late", "16th", century], true),
            (&["may 1985", "late", "16th, 1940", century], true),
            (&["may 1985", "1940, late", "16th", century], true),
        ] {
            let listed: Vec<String> = items.iter().copied().map(String::from).collect();
            assert_eq!(may_run_together(&listed, en()), expected, "{items:?}");
        }
    }

    #[test]
    fn an_item_is_cut_at_its_commas() {
        let lang = lang_for(Language::English);
        for (item, expected) in [
            ("june 5, 1940", &["june 5", "1940"][..]),
            ("june, 5, 1940", &["june", "5", "1940"]),
            (
                "june 5, 1940, the year uncertain",
                &["june 5", "1940, the year uncertain"],
            ),
            ("1984", &["1984"]),
        ] {
            assert_eq!(cut_at_commas(item, lang), expected, "{item}");
        }
    }

    #[test]
    fn a_sign_beside_the_comma_of_a_part_is_not_compared() {
        let lang = lang_for(Language::English);
        for (parts, expected) in [
            (["1985,", "-", "1990"], true),
            (["1985", " - ", ", 1990"], true),
            (["1985", "-", "1990,"], false),
            // The comma beside a sign of the part itself is its own.
            (["before ", "january, -0500", ""], false),
        ] {
            assert_eq!(parts_a_sign(&parts, lang), expected, "{parts:?}");
        }
        // So a date with a comma after it is an operand, and the end of a range
        // that a word writes.
        let forms = observe_open("1985,", en()).expect("a year is an operand");
        assert!(!forms.is_empty() && forms.iter().all(|form| !form.input.ends_with('-')));
        check_open_composes(&forms);
        let ranges = observe_range_forms("1985,", "1990", en()).expect("both are dates");
        let texts: Vec<&str> = ranges.iter().map(|form| form.0.as_str()).collect();
        assert_eq!(
            texts,
            [
                "from 1985, to 1990",
                "between 1985, and 1990",
                "1985, to 1990",
                "1985, through 1990",
            ]
        );
        check_range_forms_agree(&ranges);
    }

    #[test]
    fn a_text_that_its_commas_part_is_no_operand() {
        for text in ["1984, 1984", "1984, 1986", "1984; 1984"] {
            assert!(!is_unread(text, en()), "{text}");
            assert_eq!(observe_open(text, en()), None, "{text}");
            assert_eq!(observe_range_forms(text, "1990", en()), None, "{text}");
        }
        // A comma inside a date or before a clause about it parts nothing.
        for text in ["june, 1984", "1984, the year uncertain", "1984"] {
            assert!(!parts_at_commas(text, en()), "{text}");
        }
        assert!(!parts_at_commas("june 31, 1940, nonsense", en()));
    }

    #[test]
    #[should_panic(expected = "a comma does not part as the word does: \"1984, 1986 or 1988\"")]
    fn a_parted_list_read_as_another_fails() {
        check_parted(&[PartedObservation {
            joined: read(&["[1984,1986,1988]"]),
            parted: vec![(String::from("1984, 1986 or 1988"), read(&["[1984,1988]"]))],
        }]);
    }

    #[test]
    #[should_panic(expected = "what is written once is not every item's: \"500-400 bc\"")]
    fn a_range_whose_start_leaves_its_era_out_fails() {
        check_written_once(&[WrittenOnceObservation {
            stated: read(&["-0499/-0399"]),
            once: (
                String::from("500-400 bc"),
                Answer::Refused(NoMatchReason::ImpossibleDate),
            ),
        }]);
    }

    #[test]
    fn a_list_that_gives_what_its_stated_years_say_passes() {
        check_shared_year(&shared_year(Answer::Refused(NoMatchReason::OutOfGrammar)));
    }

    #[test]
    #[should_panic(
        expected = "alternatives do not share the stated year: \"1000 or june or 0957\""
    )]
    fn a_list_that_gives_anything_else_fails() {
        check_shared_year(&shared_year(read(&["[1000,1000-06,0957]"])));
    }

    /// What a form gives whose hyphen separates a range too (`separator`), or
    /// has no range reading (none).
    fn signed_year(separator: Option<&str>) -> SignedYearObservation {
        let refused = Answer::Refused(NoMatchReason::OutOfGrammar);
        let form = |input: &str, answer: Answer| vec![(String::from(input), answer)];
        let (separated, apart, joined) = separator.map_or_else(
            || (refused.clone(), read(&["-0500-06"]), refused.clone()),
            |range| {
                let both = read(&["-0500-06", range]);
                (read(&[range]), both.clone(), both)
            },
        );
        SignedYearObservation {
            unsigned: read(&["0500-06"]),
            separated: Some(separated.clone()),
            apart: form("w -y", apart),
            after_comma: false,
            joined: form("w-y", joined),
            dashed: form("w\u{2013}y", separated),
        }
    }

    #[test]
    fn a_sign_after_a_comma_is_a_sign_alone() {
        let sign = SignedYearObservation {
            apart: vec![(String::from("w, -y"), read(&["-0500-06"]))],
            after_comma: true,
            ..signed_year(Some("0500-06/0500"))
        };
        check_signed_year(&sign);
    }

    #[test]
    fn every_form_with_its_year_at_an_end_is_held_to_its_sign() {
        for options in [en(), ru()] {
            let forms = year_forms(options.language, 15);
            let held = forms
                .iter()
                .filter_map(|form| observe_signed_year(form, 500, options))
                .inspect(check_signed_year)
                .count();
            let inside = forms
                .iter()
                .filter(|form| form.place != YearPlace::Word && !form.before.is_empty());
            assert_eq!(held, forms.len().saturating_sub(inside.count()));
        }
    }

    #[test]
    fn a_signed_year_is_observed_in_every_way_it_is_written() {
        let inputs =
            |forms: Forms| -> Vec<String> { forms.into_iter().map(|form| form.0).collect() };
        let after = observe_signed_year(&year_form("march 15, ", YearPlace::Word, ""), 500, en())
            .expect("the year is a word");
        assert_eq!(after.unsigned, read(&["0500-03-15"]));
        assert_eq!(after.separated, Some(read(&["0500-03-15/0500"])));
        assert_eq!(
            inputs(after.apart),
            HYPHENS.map(|sign| format!("march 15, {sign}0500"))
        );
        assert!(after.after_comma);
        assert_eq!(
            inputs(after.joined),
            HYPHENS.map(|sign| format!("march 15{sign}0500"))
        );
        let dashed = inputs(after.dashed);
        assert_eq!(dashed.len(), 16);
        for input in [
            "march 15\u{2013}0500",
            "march 15 \u{2014}0500",
            "march 15 \u{2012} 0500",
        ] {
            assert!(dashed.contains(&String::from(input)), "{input:?}");
        }
        let first = observe_signed_year(&year_form("", YearPlace::FourDigits, "/3"), 500, en())
            .expect("the year is first");
        assert_eq!(first.unsigned, read(&["0500-03"]));
        assert_eq!(first.separated, None);
        assert!(!first.after_comma);
        assert_eq!(
            inputs(first.apart),
            HYPHENS.map(|sign| format!("{sign}0500/3"))
        );
        assert_eq!((first.joined, first.dashed), (vec![], vec![]));
        let inside = year_form("3/", YearPlace::FourDigits, "");
        assert_eq!(observe_signed_year(&inside, 500, en()), None);
    }

    #[test]
    fn a_signed_year_read_as_the_rule_says_passes() {
        check_signed_year(&signed_year(Some("0500-06/0500")));
        check_signed_year(&signed_year(None));
    }

    #[test]
    #[should_panic(expected = "written as a sign: \"w -y\"")]
    fn a_sign_read_as_a_separator_alone_fails() {
        let mut observation = signed_year(Some("0500-06/0500"));
        observation.apart = vec![(String::from("w -y"), read(&["0500-06/0500"]))];
        check_signed_year(&observation);
    }

    #[test]
    #[should_panic(expected = "written as a joiner: \"w-y\"")]
    fn a_joiner_read_as_a_sign_alone_fails() {
        let mut observation = signed_year(None);
        observation.joined = vec![(String::from("w-y"), read(&["-0500-06"]))];
        check_signed_year(&observation);
    }

    #[test]
    #[should_panic(expected = "a dash: \"w\u{2013}y\"")]
    fn a_dash_read_as_a_sign_fails() {
        let mut observation = signed_year(None);
        observation.dashed = vec![(String::from("w\u{2013}y"), read(&["-0500-06"]))];
        check_signed_year(&observation);
    }

    /// What "winter 1941-42" gives, where its readings are `edtf`.
    fn winter(edtf: &[&str]) -> CrossYearObservation {
        let mut form = honesty(edtf.iter().copied().map(emitted).collect());
        form.input = String::from("winter 1941-42");
        CrossYearObservation {
            expected: vec![
                String::from("1941-24/1942-24"),
                String::from("1941-24/1942"),
            ],
            forms: vec![form],
        }
    }

    #[test]
    fn every_season_word_across_two_years_is_held_to_its_readings() {
        for options in [en(), ru()] {
            let lang = lang_for(options.language);
            for season in parts_of_year(lang.groupings, lang.modifiers) {
                let observation = observe_cross_year_season(&season, 1941, options)
                    .expect("prose writes the years");
                assert_ne!(observation.forms, [], "{season:?}");
                check_cross_year_season(&observation);
            }
        }
    }

    #[test]
    fn a_season_across_two_years_is_observed_with_the_readings_it_should_give() {
        let observe = |(name, code), year| observe_cross_year_season(&(&[name], code), year, en());
        for (season, expected) in [
            (("spring", 21), vec!["1941-21/1942"]),
            (("summer", 22), vec!["1941-22/1942-22", "1941-22/1942"]),
            (("autumn", 23), vec!["1941-23/1942"]),
            (("winter", 24), vec!["1941-24/1942-24", "1941-24/1942"]),
            (("q1", 33), vec!["1941-33/1942"]),
        ] {
            let observation = observe(season, 1941).expect("prose writes the years");
            assert_eq!(observation.expected, expected);
        }
        // A year after year zero is shortened to two digits and to one.
        for (year, inputs) in [
            (
                1941,
                vec!["winter 1941 - 1942", "winter 1941 - 42", "winter 1941 - 2"],
            ),
            (
                1911,
                vec!["winter 1911 - 1912", "winter 1911 - 12", "winter 1911 - 2"],
            ),
            (1999, vec!["winter 1999 - 2000", "winter 1999 - 00"]),
            (
                1,
                vec!["winter 0001 - 0002", "winter 0001 - 02", "winter 0001 - 2"],
            ),
            (0, vec!["winter 0000 - 0001"]),
            (-500, vec!["winter -0500 - -0499"]),
            (-1, vec!["winter -0001 - 0000"]),
            (
                9998,
                vec!["winter 9998 - 9999", "winter 9998 - 99", "winter 9998 - 9"],
            ),
            (-9999, vec!["winter -9999 - -9998"]),
        ] {
            let observation = observe(("winter", 24), year).expect("prose writes the years");
            let observed: Vec<String> = observation.forms.into_iter().map(|of| of.input).collect();
            assert_eq!(observed, inputs);
        }
        for year in [9999, -10_000, i16::MAX] {
            assert_eq!(observe(("winter", 24), year), None);
        }
    }

    #[test]
    fn a_season_with_the_readings_of_its_two_years_passes() {
        check_cross_year_season(&winter(&["1941-24/1942-24", "1941-24/1942"]));
    }

    #[test]
    #[should_panic(expected = "a season across two years: \"winter 1941-42\"")]
    fn a_season_of_the_first_year_alone_fails() {
        check_cross_year_season(&winter(&["1941-24", "1941-24/1942"]));
    }

    #[test]
    #[should_panic(expected = "does not reparse to its value")]
    fn a_season_reading_that_does_not_reparse_fails() {
        let mut observation = winter(&["1941-24/1942-24", "1941-24/1942"]);
        for reading in observation
            .forms
            .iter_mut()
            .flat_map(|form| &mut form.readings)
        {
            reading.reparsed = None;
        }
        check_cross_year_season(&observation);
    }

    #[test]
    fn an_or_of_lists_is_held_to_its_combinations() {
        // Both values are listed, so a two-way "1900s" adds no element: each
        // list has one reading, whatever its combinations (N14, N19).
        let list = |ambiguous: usize| {
            let mut text = String::from("190X OR 19XX");
            text.push_str(&", or 1900s".repeat(ambiguous));
            text
        };
        assert_eq!(
            alternatives(&list(1), Language::English),
            ["190X", "19XX", "1900s"]
        );
        assert_eq!(
            alternatives("[1667,1668] or 1914", Language::English),
            ["[1667,1668]", "1914"]
        );
        // An "or" inside a before/after phrase ends no alternative (N14).
        assert_eq!(
            alternatives("1863 or on or after 1900", Language::English),
            ["1863", "on or after 1900"]
        );
        for (ambiguous, count, answer) in [
            (3, 64, read(&["[190X,19XX]"])),
            (4, 128, Answer::Refused(NoMatchReason::TooManyReadings)),
        ] {
            let observation =
                observe_or(&list(3), &list(ambiguous), en()).expect("each list has one reading");
            assert_eq!(observation.combinations, count);
            assert!(observation.forms.iter().all(|form| form.1 == answer));
            check_or_composes(&observation);
        }
    }

    #[test]
    fn combinations_are_counted_in_one_numeric_order() {
        for (listed, count) in [
            // Two alternatives of one reading each.
            (&["1863", "1900 or later"][..], 1),
            (&["1/2/1914", "1/3/1914", "1/4/1914"], 2),
            // Each order with each of the decade's readings.
            (&["1/2/1914", "1900s"], 4),
            // Either order starts after one day, so it is no reading of its own.
            (&["after 1/2/1985 to 5/5/1985", "1900s"], 2),
            (&["1/2/1914", "1/3/1914", "13/4/1914"], 1),
        ] {
            let orders = in_one_text(listed, en()).expect("no two prove opposite orders");
            let texts: Vec<String> = listed.iter().copied().map(String::from).collect();
            assert_eq!(combinations(&texts, orders), count, "{listed:?}");
        }
        assert!(in_one_text(&["13/4/1914", "4/13/1914"], en()).is_none());
    }

    #[test]
    fn a_side_is_read_in_the_order_the_other_proves() {
        // N5: "12/04/1985" alone has two readings, or the option's.
        let month_first = Options {
            numeric_order: Some(NumericOrder::MonthFirst),
            ..en()
        };
        for options in [en(), month_first] {
            let listed = observe_or("12/04/1985", "15/04/1985", options)
                .expect("each side has one reading in the text's order");
            assert_eq!(listed.expected, "[1985-04-12,1985-04-15]");
            check_or_composes(&listed);
            let shared = observe_shared_year("12/04/1985 or June", "15/04/1985", options)
                .expect("each alternative is one date in the text's order");
            assert_eq!(shared.expected, read(&["[1985-04-12,1985-06,1985-04-15]"]));
            check_shared_year(&shared);
            assert_eq!(observe_or("13/04/1985", "04/13/1985", options), None);
        }
    }

    #[test]
    #[should_panic(
        expected = "before/after does not compose: \"before x\" gives Read([\"[..1913]\"]), not [Read([\"[..1913]\"]), Read([\"[..1899]\"])]"
    )]
    fn before_and_after_with_too_few_readings_fail() {
        check_open_composes(&[OpenForm {
            input: String::from("before x"),
            answer: read(&["[..1913]"]),
            over_readings: vec![read(&["[..1913]"]), read(&["[..1899]"])],
            settled: None,
        }]);
    }

    #[test]
    #[should_panic(
        expected = "before/after does not compose: \"before x\" gives Read([\"[..1913]\", \"[..1900]\"])"
    )]
    fn before_and_after_with_one_wrong_reading_fail() {
        // As many readings as the operand has, one of them wrong.
        check_open_composes(&[OpenForm {
            input: String::from("before x"),
            answer: read(&["[..1913]", "[..1900]"]),
            over_readings: vec![read(&["[..1913]"]), read(&["[..1899]"])],
            settled: None,
        }]);
    }

    #[test]
    fn an_operand_with_a_mark_on_one_part_is_held_to_that_part() {
        for (operand, input, expected) in [
            ("1985?-04", "before 1985?-04", "[..1985?-03]"),
            ("1985-04-~12", "after 1985-04-~12", "[1985-04-~13..]"),
            ("~1985-04", "~1985-04 or later", "[1985~-04..]"),
            // Without its mark it is a colliding code, which has two readings.
            ("1914?-21", "no later than 1914?-21", "[..1914?-21]"),
        ] {
            let forms = observe_open(operand, en()).expect("the operand is read");
            let form = forms.iter().find(|form| form.input == input);
            assert_eq!(
                form.map(|one| one.over_readings.as_slice()),
                Some([read(&[expected])].as_slice()),
                "{input:?}"
            );
            check_open_composes(&forms);
        }
    }

    #[test]
    fn a_date_takes_the_marks_of_another_part_by_part() {
        let date = |edtf: &str| ends(&parsed(edtf)).map(|[only, _]| only);
        for (unit, like, expected) in [
            ("1984-12", "1985?-~01", "1984?-~12"),
            ("1985-04-11", "1985-04-~12", "1985-04-~11"),
            ("1984", "1985~", "1984~"),
        ] {
            let marked = date(unit)
                .zip(date(like))
                .and_then(|(bare, other)| marked_as(bare, other));
            assert!(marked.is_some(), "{unit} as {like}");
            assert_eq!(marked, date(expected), "{unit} as {like}");
        }
    }

    #[test]
    fn a_qualified_operand_is_held_to_its_reading() {
        let forms = observe_open("early 19th century~", en())
            .expect("a qualified century part is an operand");
        assert!(forms.contains(&OpenForm {
            input: String::from("no later than early 19th century~"),
            answer: read(&["[..1829~]"]),
            over_readings: vec![read(&["[..1829~]"])],
            settled: None,
        }));
        check_open_composes(&forms);
    }

    #[test]
    #[should_panic(
        expected = "before/after does not compose: \"no later than 1914?/1918~\" gives Read([\"[..1918]\"])"
    )]
    fn an_answer_without_the_operands_qualifier_fails() {
        check_open_composes(&[OpenForm {
            input: String::from("no later than 1914?/1918~"),
            answer: read(&["[..1918]"]),
            over_readings: vec![read(&["[..1918~]"])],
            settled: None,
        }]);
    }

    #[test]
    fn an_operand_with_a_qualifier_inside_the_noise_composes() {
        // "примерно" stands before the year marker "гг.".
        for language in LANGUAGES {
            let lang = lang_for(language);
            for noise in lang.noise_trailing {
                for word in lang.approx_trailing {
                    let operand = format!("1914 {word} {noise}.");
                    let options = Options { language, ..en() };
                    let read = observe_open(&operand, options).expect("the operand is read");
                    check_open_composes(&read);
                }
            }
        }
    }

    #[test]
    #[should_panic(expected = "before/after does not compose: \"before x\" gives Refused")]
    fn before_and_after_refused_fail() {
        check_open_composes(&[OpenForm {
            input: String::from("before x"),
            answer: Answer::Refused(NoMatchReason::OutOfGrammar),
            over_readings: vec![read(&["[..1913]"])],
            settled: None,
        }]);
    }

    /// A form of an operand with two readings, the second with no form.
    fn half_refused(answer: Answer) -> [OpenForm; 1] {
        [OpenForm {
            input: String::from("before x"),
            answer,
            over_readings: vec![
                read(&["[..1913]"]),
                Answer::Refused(NoMatchReason::OutOfGrammar),
            ],
            settled: None,
        }]
    }

    #[test]
    fn a_form_refused_where_one_reading_has_no_form_passes() {
        check_open_composes(&half_refused(Answer::Refused(NoMatchReason::OutOfGrammar)));
    }

    #[test]
    #[should_panic(
        expected = "before/after does not compose: \"before x\" gives Read([\"[..1913]\"])"
    )]
    fn a_form_read_where_one_reading_has_no_form_fails() {
        check_open_composes(&half_refused(read(&["[..1913]"])));
    }

    /// A form of an operand with one reading, which has no form.
    fn refused_open(answer: Answer) -> [OpenForm; 1] {
        [OpenForm {
            input: String::from("after x"),
            answer,
            over_readings: vec![Answer::Refused(NoMatchReason::OutOfGrammar)],
            settled: None,
        }]
    }

    #[test]
    fn a_form_refused_where_the_reading_has_no_form_passes() {
        check_open_composes(&refused_open(Answer::Refused(NoMatchReason::OutOfGrammar)));
    }

    #[test]
    #[should_panic(
        expected = "before/after does not compose: \"after x\" gives Read([\"[Y10000..]\"])"
    )]
    fn a_form_read_where_the_reading_has_no_form_fails() {
        check_open_composes(&refused_open(read(&["[Y10000..]"])));
    }

    /// A period row over `198X/1995`, held to the span's start as written.
    fn period(answer: Answer) -> [OpenForm; 1] {
        [OpenForm {
            input: String::from("since 198X to 1995"),
            answer: answer.clone(),
            over_readings: vec![answer],
            settled: Some(read(&["198X/.."])),
        }]
    }

    #[test]
    fn a_period_from_the_end_as_written_passes() {
        check_open_composes(&period(read(&["198X/.."])));
    }

    #[test]
    #[should_panic(
        expected = "before/after does not take the end as written: \"since 198X to 1995\" gives Read([\"1980/..\"]), not Some(Read([\"198X/..\"]))"
    )]
    fn a_period_from_a_day_of_the_end_fails() {
        check_open_composes(&period(read(&["1980/.."])));
    }

    #[test]
    fn the_ends_of_a_reading_are_those_of_its_one_date_or_span() {
        for (edtf, expected) in [
            ("198X", Some(["198X", "198X"])),
            ("[198X]", Some(["198X", "198X"])),
            ("XXXX/1900~", Some(["XXXX", "1900~"])),
            ("{1914/1918}", Some(["1914", "1918"])),
            ("1914..1918", Some(["1914", "1918"])),
            ("[1914..1918]", Some(["1914", "1918"])),
            ("1985-04-12T23:20:30", None),
            ("1914/..", None),
            ("../1914", None),
            ("1914..", None),
            ("[..1914]", None),
            ("1914..1985-04-12T23:20:30", None),
            ("1914..1918,1920..1921", None),
            ("[1914,1918]", None),
        ] {
            let found = ends(&parsed(edtf)).map(|dates| dates.map(|date| date.to_string()));
            assert_eq!(
                found,
                expected.map(|dates| dates.map(String::from)),
                "{edtf:?}"
            );
        }
    }

    #[test]
    fn the_ends_settle_a_period_and_a_refusal() {
        let refused = Some(Answer::Refused(NoMatchReason::OutOfGrammar));
        let unknown_start = [parsed("XXXX~/1900?")];
        let unknown_end = [parsed("198X~/1995"), parsed("198X/XXXX-01~")];
        for (meaning, over_start, over_end) in [
            (
                Open::Since,
                Some(read(&["XXXX~/.."])),
                Some(read(&["198X~/..", "198X/.."])),
            ),
            (
                Open::Until,
                Some(read(&["../1900?"])),
                Some(read(&["../1995", "../XXXX-01~"])),
            ),
            (Open::Before, refused.clone(), None),
            (Open::OnOrAfter, refused.clone(), None),
            (Open::After, None, refused.clone()),
            (Open::OnOrBefore, None, refused.clone()),
        ] {
            assert_eq!(settled(meaning, &unknown_start), over_start, "{meaning:?}");
            assert_eq!(settled(meaning, &unknown_end), over_end, "{meaning:?}");
            let no_operand = [parsed("1985"), parsed("[1667,1668]")];
            assert_eq!(settled(meaning, &no_operand), refused, "{meaning:?}");
        }
    }

    #[test]
    fn before_and_after_that_compose_pass() {
        check_open_composes(&[OpenForm {
            input: String::from("before x"),
            answer: read(&["[..1899]", "[..1799]"]),
            over_readings: vec![read(&["[..1899]"]), read(&["[..1799]"])],
            settled: None,
        }]);
    }

    #[test]
    #[should_panic(expected = "case changes the answer: \"b\" gives")]
    fn case_that_changes_an_answer_fails() {
        check_case(&forms([read(&["1920~"]), read(&["1920"])]));
    }

    #[test]
    #[should_panic(expected = "whitespace changes the answer: \"b\" gives")]
    fn whitespace_that_changes_an_answer_fails() {
        check_whitespace(&forms([read(&["1920~"]), read(&["1920"])]));
    }

    fn reread(answer: Answer, collision: bool) -> Reread {
        Reread {
            emitted: String::from("1914-21"),
            language: Language::English,
            answer,
            collision,
        }
    }

    #[test]
    fn rereads_as_itself_or_among_a_collision_pass() {
        check_idempotent(&[
            reread(read(&["1914-21"]), false),
            reread(read(&["1914-21", "1914/1921"]), true),
        ]);
    }

    #[test]
    #[should_panic(
        expected = "emitted \"1914-21\" re-reads in English as Read([\"1914-21\", \"1914/1921\"])"
    )]
    fn a_reread_among_readings_that_do_not_collide_fails() {
        check_idempotent(&[reread(read(&["1914-21", "1914/1921"]), false)]);
    }

    #[test]
    #[should_panic(
        expected = "emitted \"1914-21\" re-reads in English as Read([\"1914/1921\", \"1914-21-01\"])"
    )]
    fn a_collision_without_the_string_fails() {
        check_idempotent(&[reread(read(&["1914/1921", "1914-21-01"]), true)]);
    }

    /// What a default century did to "x", which gave `without` and `notes`
    /// without it.
    fn century_effect(without: Answer, notes: Vec<Note>, answer: Answer) -> OptionsObservation {
        OptionsObservation {
            input: String::from("x"),
            answer,
            effects: vec![OptionEffect {
                choice: Choice::DefaultCentury(Century::new(1900).expect("1900 is a century")),
                without,
                notes,
            }],
        }
    }

    #[test]
    fn options_that_resolve_their_note_pass() {
        let both = read(&["188X", "198X"]);
        check_options(&century_effect(
            both.clone(),
            vec![Note::DecadeAmbiguity],
            read(&["198X"]),
        ));
        check_options(&century_effect(both.clone(), Vec::new(), both));
    }

    #[test]
    fn an_option_that_settles_a_refusal_passes() {
        for reason in [
            NoMatchReason::ImpossibleDate,
            NoMatchReason::TooManyReadings,
        ] {
            check_options(&century_effect(
                Answer::Refused(reason),
                Vec::new(),
                read(&["198X"]),
            ));
        }
        // Seven bare decades: 128 combinations, and one in a stated century.
        let observation = observe_options(&["the 80s"; 7].join(" or "), in_century(1900));
        assert_eq!(observation.answer, read(&["198X"]));
        assert_eq!(
            observation.effects.first().map(|effect| &effect.without),
            Some(&Answer::Refused(NoMatchReason::TooManyReadings))
        );
        check_options(&observation);
    }

    #[test]
    #[should_panic(expected = "changes \"x\" from Refused(OutOfGrammar) to Read([\"198X\"])")]
    fn an_option_that_reads_what_is_out_of_grammar_fails() {
        check_options(&century_effect(
            Answer::Refused(NoMatchReason::OutOfGrammar),
            Vec::new(),
            read(&["198X"]),
        ));
    }

    #[test]
    #[should_panic(
        expected = "changes \"x\" from Read([\"188X\", \"198X\"]) to Refused(OutOfGrammar)"
    )]
    fn an_option_that_takes_its_ambiguity_out_of_grammar_fails() {
        check_options(&century_effect(
            read(&["188X", "198X"]),
            vec![Note::DecadeAmbiguity],
            Answer::Refused(NoMatchReason::OutOfGrammar),
        ));
    }

    #[test]
    #[should_panic(
        expected = "changes \"x\" from Read([\"188X\", \"198X\"]) to Read([\"198X\"]), which carries none of [DecadeAmbiguity]"
    )]
    fn an_option_that_changes_another_outcome_fails() {
        check_options(&century_effect(
            read(&["188X", "198X"]),
            vec![Note::NumericOrderAmbiguous],
            read(&["198X"]),
        ));
    }

    #[test]
    fn stated_years_on_both_ends_pass() {
        check_no_masked_year(&[
            parsed("1985-06/1985-12"),
            parsed("XXXX-06/XXXX-07"),
            parsed("XXXX/1985"),
            parsed("1985/XXXX"),
            parsed("../1985"),
            parsed("1985"),
        ]);
    }

    #[test]
    #[should_panic(
        expected = "XXXX-06/1985-04-12 has a month under XXXX at one end and a stated year at the other"
    )]
    fn a_masked_year_beside_a_stated_one_fails() {
        check_no_masked_year(&[parsed("XXXX-06/1985-04-12")]);
    }

    fn emitted(edtf: &str) -> Emitted {
        let value = parsed(edtf);
        Emitted {
            edtf: String::from(edtf),
            value: value.clone(),
            reparsed: Some(value),
            canonical: String::from(edtf),
        }
    }

    fn honesty(readings: Vec<Emitted>) -> Honesty {
        Honesty {
            input: String::from("x"),
            valid: None,
            ambiguous: readings.len() > 1,
            refused: readings.is_empty(),
            readings,
        }
    }

    #[test]
    fn honest_readings_pass() {
        check_honest(&honesty(vec![emitted("1914")]));
        check_honest(&honesty(vec![emitted("1985-04-12"), emitted("1985-12-04")]));
        check_honest(&honesty(Vec::new()));
        let mut collision = honesty(vec![emitted("1914-21"), emitted("1914/1921")]);
        collision.valid = Some(parsed("1914-21"));
        check_honest(&collision);
        let mut itself = honesty(vec![emitted("1914")]);
        itself.valid = Some(parsed("1914"));
        check_honest(&itself);
    }

    #[test]
    #[should_panic(expected = "\"x\": emitted \"1914\" does not reparse to its value")]
    fn a_reading_that_does_not_reparse_fails() {
        let mut reading = emitted("1914");
        reading.reparsed = Some(parsed("1915"));
        check_honest(&honesty(vec![reading]));
    }

    #[test]
    #[should_panic(expected = "\"x\": emitted \"1914\" is not canonical")]
    fn a_reading_that_is_not_canonical_fails() {
        let mut reading = emitted("1914");
        reading.canonical = String::from("+1914");
        check_honest(&honesty(vec![reading]));
    }

    #[test]
    #[should_panic(expected = "\"x\": reading \"1914\" reported twice")]
    fn a_reading_reported_twice_fails() {
        check_honest(&honesty(vec![
            emitted("1915"),
            emitted("1914"),
            emitted("1914"),
        ]));
    }

    #[test]
    #[should_panic(expected = "\"x\": ambiguous with fewer than two readings")]
    fn an_ambiguity_of_one_fails() {
        let mut observation = honesty(vec![emitted("1914")]);
        observation.ambiguous = true;
        check_honest(&observation);
    }

    #[test]
    #[should_panic(expected = "\"x\": valid EDTF was not matched")]
    fn valid_edtf_refused_fails() {
        let mut observation = honesty(Vec::new());
        observation.valid = Some(parsed("1914"));
        check_honest(&observation);
    }

    #[test]
    #[should_panic(expected = "\"x\": valid EDTF was read as another value")]
    fn valid_edtf_read_as_another_fails() {
        let mut observation = honesty(vec![emitted("1914"), emitted("1915")]);
        observation.ambiguous = false;
        observation.valid = Some(parsed("1914"));
        check_honest(&observation);
    }

    #[test]
    #[should_panic(expected = "\"x\": valid EDTF was not among its readings")]
    fn valid_edtf_missing_from_an_ambiguity_fails() {
        let mut observation = honesty(vec![emitted("1915"), emitted("1916")]);
        observation.valid = Some(parsed("1914"));
        check_honest(&observation);
    }

    #[test]
    fn roman_letters_are_observed_beside_every_century_word() {
        // Cyrillic х and small і, typed in both cases.
        let observation = observe_roman("\u{445}\u{406}v", ru())
            .expect("Russian writes centuries in Roman numerals");
        assert_eq!(observation.letters, "XIV");
        let inputs: Vec<&str> = observation
            .forms
            .iter()
            .map(|(input, _)| input.as_str())
            .collect();
        assert_eq!(inputs.len(), 13, "twelve words, and one of one letter");
        for input in [
            "\u{445}\u{406}v \u{432}\u{435}\u{43a}",
            "\u{445}\u{406}v \u{432}",
            "\u{445}\u{406}v\u{432}",
        ] {
            assert!(inputs.contains(&input), "{input:?}");
        }
        assert_eq!(observe_roman("xiv", en()), None);
    }

    #[test]
    fn a_hyphenated_year_is_read_in_every_text_with_one_year() {
        for options in [en(), ru()] {
            let year = HyphenatedYear {
                masked: "185X",
                hyphenated: "185-",
                left_open: Some("185 -"),
            };
            let observed = observe_hyphenated_year(year, "1900", 12, options);
            let expected = |phrase: &str| {
                let found = observed.iter().find(|one| one.phrase == phrase);
                found.map(|one| one.expected.clone())
            };
            assert_eq!(expected("185-"), Some(read(&["185X", "0185/.."])));
            assert_eq!(expected("185--1900"), Some(read(&["185X/1900"])));
            assert_eq!(
                expected("1900-185-"),
                Some(Answer::Refused(NoMatchReason::ImpossibleDate))
            );
            let lang = lang_for(options.language);
            for name in named_parts(lang) {
                assert_eq!(expected(&format!("{name} 185-")), Some(refusal()));
            }
            for (month, _) in lang.months {
                let day = format!("12 {month} 185-");
                assert!(expected(&day).is_none_or(|answer| answer == refusal()));
            }
            // A part after the year, or a date in digits, is another text.
            let (month, _) = lang.months.first().expect("a language has months");
            assert_eq!(expected(&format!("185- {month}")), None);
            assert_eq!(expected("3/185-"), None);
            let lists = lang.or_words.iter().chain(lang.and_words);
            for form in lists.map(|word| list_form("1900", word, "185-")) {
                assert!(matches!(expected(&form), Some(Answer::Read(all)) if all.len() == 2));
            }
            for form in open_forms("185-", options.language) {
                assert!(expected(&form).is_some(), "{form:?}");
            }
            let century = HyphenatedYear {
                masked: "18XX",
                hyphenated: "18--",
                left_open: None,
            };
            let one_reading = observe_hyphenated_year(century, "1900", 12, options);
            assert_eq!(one_reading.len(), observed.len());
            assert_eq!(
                one_reading.first().map(|one| &one.expected),
                Some(&read(&["18XX"]))
            );
        }
    }

    /// Rule 10 over `letters`, whose one form gave `answer`.
    fn check_letters(letters: &str, answer: Answer) {
        check_roman(&RomanObservation {
            letters: String::from(letters),
            forms: vec![(String::from("x"), answer)],
        });
    }

    #[test]
    #[should_panic(expected = "\"x\" is not read by the numeral's form")]
    fn a_numeral_read_as_another_century_fails() {
        check_letters("XIX", read(&["19XX"]));
    }

    #[test]
    #[should_panic(expected = "\"x\" is not read by the numeral's form")]
    fn a_numeral_refused_fails() {
        check_letters("XXXX", Answer::Refused(NoMatchReason::OutOfGrammar));
    }

    #[test]
    #[should_panic(expected = "\"x\" is not read by the numeral's form")]
    fn letters_that_are_no_numeral_read_as_a_century_fail() {
        check_letters("IVX", read(&["03XX"]));
    }
}

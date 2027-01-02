// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Per-language pattern tables.
//!
//! The grammar in `engine.rs` is language-neutral; everything
//! language-specific lives in a [`Lang`] value. Adding a locale means adding
//! one `Lang` const (and its word tables), not touching the grammar.
//!
//! Every table is `&'static` so the crate stays `no_std` + zero-dep; lookup
//! is linear scan, which beats hash machinery at these sizes. The lexer
//! (`lexer.rs`) reads the tables to find a token's suffix, and makes a row of
//! several words one token. All entries are lower case, as a token's folded
//! text is, and dotless where the comparison ignores dots (era phrases,
//! trailing noise).

use alloc::string::String;

use edtf_core::{Qualifier, SetKind};

use crate::NumericOrder;

/// Which part of a century a modifier selects (N1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Span {
    /// First three decades ("early", "начало").
    Early,
    /// Middle four decades ("mid", "середина").
    Mid,
    /// Last three decades ("late", "конец").
    Late,
    /// First five decades ("first half", "первая половина").
    FirstHalf,
    /// Last five decades ("second half", "вторая половина").
    SecondHalf,
    /// First twenty-five years ("first quarter").
    FirstQuarter,
    /// Second twenty-five years ("second quarter").
    SecondQuarter,
    /// Third twenty-five years ("third quarter").
    ThirdQuarter,
    /// Last twenty-five years ("fourth quarter", "last quarter").
    FourthQuarter,
}

impl Span {
    /// The sub-year code of this part of a year: ISO 8601-2 4.8.1 names a half
    /// and a quarter of one exactly, and no third (N7).
    pub(crate) const fn sub_year_code(self) -> Option<u8> {
        Some(match self {
            Self::FirstQuarter => 33,
            Self::SecondQuarter => 34,
            Self::ThirdQuarter => 35,
            Self::FourthQuarter => 36,
            Self::FirstHalf => 40,
            Self::SecondHalf => 41,
            Self::Early | Self::Mid | Self::Late => return None,
        })
    }
}

/// What a before/after phrase means (N8). Each row of a language's
/// `open_phrases`, `open_postfixes` and `open_frames` carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Open {
    /// "before", "earlier than", "pre-", "до": strictly before,
    /// `[..pred(lo)]`.
    Before,
    /// "no later than", "by", "or earlier", "не позднее": on or before,
    /// `[..hi]`.
    OnOrBefore,
    /// "until", "up to", "по": a period ending, `../X`.
    Until,
    /// "after", "later than", "post-", "после": strictly after,
    /// `[succ(hi)..]`.
    After,
    /// "no earlier than", "or later", "не ранее": on or after, `[lo..]`.
    OnOrAfter,
    /// "since", "onwards", "начиная с", "с": a period starting, `X/..`.
    Since,
    /// "from", and a range sign with nothing after it ("1900-"): a period
    /// starting too. They open a range, so they take no operand that is a
    /// period, whose end is written: "from 1914-1918" is not `1914/..`.
    From,
}

/// What an era phrase says of the year beside it (N3). Each row of a
/// language's `eras` carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Era {
    /// Whether it counts years back from year one.
    pub bc: bool,
    /// Whether the language also writes it before the year ("AD 500").
    pub leads: bool,
}

/// An era before year one, written after its year.
const BC: Era = Era {
    bc: true,
    leads: false,
};

/// The common era, written after its year.
const CE: Era = Era {
    bc: false,
    leads: false,
};

/// The common era, written after its year or before it.
const LEADING_AD: Era = Era {
    bc: false,
    leads: true,
};

/// What a unit word names: a part of a date, and a date that ends with it.
/// Each row of a language's `units` carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    /// "year".
    Year,
    /// "month".
    Month,
    /// "day".
    Day,
}

/// The side a range of units is open on (N8). Each row of a language's
/// `unit_opens` carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnitOpen {
    /// "up to 1985": `..1985`.
    Before,
    /// "from 1985 onwards": `1985..`.
    After,
}

/// A phrase written around a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frame {
    /// The words before the date.
    pub before: &'static [&'static str],
    /// The words after it: none where the phrase ends with the date.
    pub after: &'static [&'static str],
}

/// Which end of an interval a phrase says is unknown (N4). Each row of a
/// language's `unknown_ends` carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnknownEnd {
    /// "to 1985, start unknown".
    Start,
    /// "from 1985, end unknown".
    End,
}

/// `?`.
const UNCERTAIN: Qualifier = Qualifier {
    uncertain: true,
    approximate: false,
};

/// `~`.
const APPROXIMATE: Qualifier = Qualifier {
    uncertain: false,
    approximate: true,
};

/// `%`.
const UNCERTAIN_AND_APPROXIMATE: Qualifier = Qualifier {
    uncertain: true,
    approximate: true,
};

/// One language's complete table set.
pub(crate) struct Lang {
    /// Whether a comma may stand between the groups of three digits of a
    /// number ("170,000,000", N3).
    pub groups_digits: bool,
    /// Month names and abbreviations (all grammatical forms), → month 1–12.
    pub months: &'static [(&'static str, u8)],
    /// The names that are a part of a year alone, → sub-year codes 21–39 (N7):
    /// seasons (all grammatical forms), "Q1" to "Q4" and quadrimesters. A half
    /// and a quarter in words are rows of `modifiers`.
    pub groupings: &'static [(&'static [&'static str], u8)],
    /// Words that may stand between a part and its whole: a day and its month, a
    /// month or a part of a year and its year, and a decade and its century ("the
    /// first half OF 1940", N5, N6, N7).
    pub of_words: &'static [&'static str],
    /// Words that may stand between a day and its time of day ("at", N21).
    pub at_words: &'static [&'static str],
    /// The names of UTC, which a time of day may end with, its shift from
    /// UTC written onto it ("UTC+04:30", N21).
    pub utc_words: &'static [&'static str],
    /// The word before the parts of a date that a clause after it is about
    /// ("…, THE day approximate", N10), and before the century that a decade is
    /// of ("the 80s of THE 19th century", N6).
    pub articles: &'static [&'static str],
    /// What such a clause says of the parts it names, and the qualifier each
    /// makes (N10).
    pub doubts: &'static [(&'static [&'static str], Qualifier)],
    /// Ordinal words usable in century phrases ("nineteenth").
    pub ordinal_words: &'static [(&'static str, u32)],
    /// Ordinal suffixes strippable from digits ("19th", "19-й").
    pub ordinal_suffixes: &'static [&'static str],
    /// Leading words meaning approximate, as `~` does in every language (N10).
    pub approx_leading: &'static [&'static str],
    /// Attached approximate prefixes ("c1860", "ок.1920"), longest first.
    pub approx_attached: &'static [&'static str],
    /// Leading words meaning uncertain, as `?` does in every language (N10).
    pub uncertain_leading: &'static [&'static str],
    /// Trailing tokens meaning approximate ("1860 approx").
    pub approx_trailing: &'static [&'static str],
    /// Trailing tokens meaning uncertain ("1862 maybe").
    pub uncertain_trailing: &'static [&'static str],
    /// Leading noise dropped before matching ("the", "в").
    pub noise_leading: &'static [&'static str],
    /// Trailing noise dropped before matching, dotless ("гг" for "1918 гг.").
    pub noise_trailing: &'static [&'static str],
    /// Whole inputs that deliberately return `NoMatch` (N12), word by word.
    pub explicit_no_date: &'static [&'static [&'static str]],
    /// Era phrases as dotless token sequences, longest first, and what each
    /// says (N3).
    pub eras: &'static [(&'static [&'static str], Era)],
    /// Century keywords following an ordinal ("century", "век"), dotless.
    pub century_words: &'static [&'static str],
    /// Decade suffixes strippable from digits ("1860s", "1980-е").
    pub decade_suffixes: &'static [&'static str],
    /// Part words, read before a century or a shorter period ("early",
    /// "первая половина", N1). A half and a quarter name a part of a year too
    /// ([`Span::sub_year_code`], N7).
    pub modifiers: &'static [(&'static [&'static str], Span)],
    /// Before/after phrases read before their operand and what each means,
    /// longest phrase first (N8). One that ends with a hyphen is written onto
    /// its operand ("pre-1850").
    pub open_phrases: &'static [(&'static [&'static str], Open)],
    /// Before/after phrases read after their operand ("or later") and what
    /// each means, longest phrase first (N8).
    pub open_postfixes: &'static [(&'static [&'static str], Open)],
    /// Before/after phrases written around their operand ("from … onwards")
    /// and what each means (N8).
    pub open_frames: &'static [(Frame, Open)],
    /// Words splitting "X or Y" alternatives (N14).
    pub or_words: &'static [&'static str],
    /// Words joining "X and Y", the members of one set (N14).
    pub and_words: &'static [&'static str],
    /// The words for a year, a month and a day.
    pub units: &'static [(&'static str, Unit)],
    /// The words that say how many of a range's units are meant ("some",
    /// "every"), and the set each makes (N8).
    pub quantifiers: &'static [(&'static str, SetKind)],
    /// What a range of units is written with: the word before its first and
    /// the word before its last ("some year from … to …", N8).
    pub unit_ranges: &'static [(&'static str, &'static str)],
    /// What a range of units with one open side is written with, after "every
    /// year", and which side each leaves open (N8).
    pub unit_opens: &'static [(Frame, UnitOpen)],
    /// What an interval with one unknown end is written with, and which end
    /// (N4).
    pub unknown_ends: &'static [(Frame, UnknownEnd)],
    /// The words for a run of years that is named by its first and its last
    /// ("the decade 1900 to 1909"), and how many of a year's four digits all of
    /// its years share (N2).
    pub year_groups: &'static [(&'static str, usize)],
    /// What stands before the unit that a date leaves open ("an unknown day
    /// in April 1985"), word by word (N9).
    pub unknown_phrases: &'static [&'static [&'static str]],
    /// What stands between a range of years and the estimate of the year
    /// meant ("…, estimated to be 1950"), word by word (N6).
    pub estimate_phrases: &'static [&'static [&'static str]],
    /// Range phrase pairs: optional leading marker + separator word
    /// ("from … to …", "с … по …").
    pub range_pairs: &'static [(Option<&'static str>, &'static str)],
    /// What stands for the end of a range that is still running ("1900 to
    /// present"), word by word (N8).
    pub open_ends: &'static [&'static [&'static str]],
    /// Whether centuries may be written as Roman numerals ("XIX век").
    pub roman_centuries: bool,
    /// Letters of the language's script that stand for EDTF letters, in
    /// both cases, → the upper-case Latin letter (N18). Folded only where
    /// the result parses as EDTF, so prose is never rewritten.
    pub edtf_letters: &'static [(char, char)],
    /// Lower-case letters of the language's script that stand for the
    /// letters of a Roman numeral, → the lower-case Latin letter (N15).
    pub roman_letters: &'static [(char, char)],
    /// Numeric day/month order implied by the language's convention, if any;
    /// "12.04.1985" is unambiguously day-first in Russian usage (N5).
    pub implied_numeric_order: Option<NumericOrder>,
}

impl Lang {
    /// `letter` as EDTF writes it: a lookalike as the letter it stands for
    /// (N18), an ASCII letter in upper case.
    pub(crate) fn edtf_letter(&self, letter: char) -> char {
        self.edtf_letters
            .iter()
            .find(|&&(lookalike, _)| lookalike == letter)
            .map_or(letter, |&(_, edtf)| edtf)
            .to_ascii_uppercase()
    }

    /// `folded` as a Roman numeral, 1 to 99 ("xix" → 19), where the
    /// language writes centuries in them (N15).
    ///
    /// It is read by its form: a tens part, then a ones part. With neither
    /// it is empty, as no token is, and the value is 0, which is no
    /// century. The language's lookalike letters are read as the letters
    /// they stand for: Russian sources routinely type "ХІХ век" with
    /// Cyrillic Х.
    pub(crate) fn roman_numeral(&self, folded: &str) -> Option<u32> {
        if !self.roman_centuries {
            return None;
        }
        let latin: String = folded.chars().map(|c| self.roman_letter(c)).collect();
        // No tens part holds an i or a v, and every ones part starts with one.
        let (tens, ones) = latin.split_at(latin.find(['i', 'v']).unwrap_or(latin.len()));
        roman_tens(tens)?.checked_add(roman_ones(ones)?)
    }

    /// `letter` as a Roman numeral writes it: a lookalike as the Latin
    /// letter it stands for (N15).
    pub(crate) fn roman_letter(&self, letter: char) -> char {
        self.roman_letters
            .iter()
            .find(|&&(lookalike, _)| lookalike == letter)
            .map_or(letter, |&(_, latin)| latin)
    }
}

/// The value of a Roman numeral's tens part: 0 where it has none (N15).
fn roman_tens(part: &str) -> Option<u32> {
    Some(match part {
        "" => 0,
        "x" => 10,
        "xx" => 20,
        "xxx" => 30,
        "xl" | "xxxx" => 40,
        "l" => 50,
        "lx" => 60,
        "lxx" => 70,
        "lxxx" => 80,
        "xc" | "lxxxx" => 90,
        _ => return None,
    })
}

/// The value of a Roman numeral's ones part: 0 where it has none (N15).
fn roman_ones(part: &str) -> Option<u32> {
    Some(match part {
        "" => 0,
        "i" => 1,
        "ii" => 2,
        "iii" => 3,
        "iv" | "iiii" => 4,
        "v" => 5,
        "vi" => 6,
        "vii" => 7,
        "viii" => 8,
        "ix" | "viiii" => 9,
        _ => return None,
    })
}

/// Table set for the requested language.
pub(crate) fn lang_for(language: crate::Language) -> &'static Lang {
    match language {
        crate::Language::English => &EN,
        crate::Language::Russian => &RU,
    }
}

/// Human-readable name for a sub-year grouping code, for ambiguity readings.
pub(crate) const fn season_name(code: u8) -> &'static str {
    match code {
        21 => "spring",
        22 => "summer",
        23 => "autumn",
        24 => "winter",
        _ => "sub-year grouping",
    }
}

// ---------------------------------------------------------------------------
// English

/// The English table set.
static EN: Lang = Lang {
    groups_digits: true,
    months: &[
        ("january", 1),
        ("jan", 1),
        ("february", 2),
        ("feb", 2),
        ("march", 3),
        ("mar", 3),
        ("april", 4),
        ("apr", 4),
        ("may", 5),
        ("june", 6),
        ("jun", 6),
        ("july", 7),
        ("jul", 7),
        ("august", 8),
        ("aug", 8),
        ("september", 9),
        ("sept", 9),
        ("sep", 9),
        ("october", 10),
        ("oct", 10),
        ("november", 11),
        ("nov", 11),
        ("december", 12),
        ("dec", 12),
    ],
    groupings: &[
        (&["spring"], 21),
        (&["summer"], 22),
        (&["autumn"], 23),
        (&["fall"], 23),
        (&["winter"], 24),
        (&["northern", "spring"], 25),
        (&["northern", "summer"], 26),
        (&["northern", "autumn"], 27),
        (&["northern", "fall"], 27),
        (&["northern", "winter"], 28),
        (&["southern", "spring"], 29),
        (&["southern", "summer"], 30),
        (&["southern", "autumn"], 31),
        (&["southern", "fall"], 31),
        (&["southern", "winter"], 32),
        (&["q1"], 33),
        (&["q2"], 34),
        (&["q3"], 35),
        (&["q4"], 36),
        (&["first", "quadrimester"], 37),
        (&["second", "quadrimester"], 38),
        (&["third", "quadrimester"], 39),
    ],
    of_words: &["of"],
    at_words: &["at"],
    utc_words: &["utc"],
    articles: &["the"],
    doubts: &[
        (
            &["uncertain", "and", "approximate"],
            UNCERTAIN_AND_APPROXIMATE,
        ),
        (&["approximate"], APPROXIMATE),
        (&["uncertain"], UNCERTAIN),
    ],
    ordinal_words: &[
        ("first", 1),
        ("second", 2),
        ("third", 3),
        ("fourth", 4),
        ("fifth", 5),
        ("sixth", 6),
        ("seventh", 7),
        ("eighth", 8),
        ("ninth", 9),
        ("tenth", 10),
        ("eleventh", 11),
        ("twelfth", 12),
        ("thirteenth", 13),
        ("fourteenth", 14),
        ("fifteenth", 15),
        ("sixteenth", 16),
        ("seventeenth", 17),
        ("eighteenth", 18),
        ("nineteenth", 19),
        ("twentieth", 20),
        ("twenty-first", 21),
    ],
    ordinal_suffixes: &["st", "nd", "rd", "th"],
    approx_leading: &[
        "circa",
        "ca",
        "c",
        "approx",
        "approximately",
        "about",
        "around",
    ],
    approx_attached: &["circa", "ca.", "ca", "c.", "c"],
    uncertain_leading: &["possibly", "probably", "perhaps", "maybe", "uncertain"],
    approx_trailing: &["approx", "approximately"],
    uncertain_trailing: &["maybe", "possibly", "perhaps", "uncertain", "guess"],
    noise_leading: &["the", "in", "on", "of", "year", "dated", "active"],
    noise_trailing: &[],
    explicit_no_date: &[
        &["unknown"],
        &["undated"],
        &["no", "date"],
        &["n.d."],
        &["n.d"],
    ],
    eras: &[
        (&["anno", "domini"], LEADING_AD),
        (&["a", "d"], LEADING_AD),
        (&["bce"], BC),
        (&["bc"], BC),
        (&["ad"], LEADING_AD),
        (&["ce"], CE),
    ],
    century_words: &["century", "centuries", "cent", "c"],
    decade_suffixes: &["'s", "s"],
    modifiers: &[
        (&["first", "half"], Span::FirstHalf),
        (&["1st", "half"], Span::FirstHalf),
        (&["second", "half"], Span::SecondHalf),
        (&["2nd", "half"], Span::SecondHalf),
        (&["latter", "half"], Span::SecondHalf),
        (&["first", "quarter"], Span::FirstQuarter),
        (&["1st", "quarter"], Span::FirstQuarter),
        (&["second", "quarter"], Span::SecondQuarter),
        (&["2nd", "quarter"], Span::SecondQuarter),
        (&["third", "quarter"], Span::ThirdQuarter),
        (&["3rd", "quarter"], Span::ThirdQuarter),
        (&["fourth", "quarter"], Span::FourthQuarter),
        (&["4th", "quarter"], Span::FourthQuarter),
        (&["last", "quarter"], Span::FourthQuarter),
        (&["early"], Span::Early),
        (&["beginning"], Span::Early),
        (&["start"], Span::Early),
        (&["middle"], Span::Mid),
        (&["mid"], Span::Mid),
        (&["late"], Span::Late),
        (&["end"], Span::Late),
    ],
    open_phrases: &[
        (&["on", "or", "before"], Open::OnOrBefore),
        (&["on", "or", "after"], Open::OnOrAfter),
        (&["no", "later", "than"], Open::OnOrBefore),
        (&["not", "later", "than"], Open::OnOrBefore),
        (&["no", "earlier", "than"], Open::OnOrAfter),
        (&["not", "earlier", "than"], Open::OnOrAfter),
        (&["not", "after"], Open::OnOrBefore),
        (&["not", "before"], Open::OnOrAfter),
        (&["prior", "to"], Open::Before),
        (&["earlier", "than"], Open::Before),
        (&["later", "than"], Open::After),
        (&["up", "to"], Open::Until),
        (&["before"], Open::Before),
        (&["pre-"], Open::Before),
        (&["ante"], Open::Before),
        (&["after"], Open::After),
        (&["post-"], Open::After),
        (&["post"], Open::After),
        (&["until"], Open::Until),
        (&["through"], Open::Until),
        (&["to"], Open::Until),
        (&["since"], Open::Since),
        (&["from"], Open::From),
        (&["by"], Open::OnOrBefore),
    ],
    open_postfixes: &[
        (&["at", "the", "earliest"], Open::OnOrAfter),
        (&["at", "the", "latest"], Open::OnOrBefore),
        (&["or", "later"], Open::OnOrAfter),
        (&["or", "earlier"], Open::OnOrBefore),
        (&["and", "later"], Open::OnOrAfter),
        (&["and", "after"], Open::OnOrAfter),
        (&["and", "earlier"], Open::OnOrBefore),
        (&["and", "before"], Open::OnOrBefore),
        (&["onwards"], Open::Since),
        (&["onward"], Open::Since),
    ],
    open_frames: &[
        (
            Frame {
                before: &["from"],
                after: &["onwards"],
            },
            Open::Since,
        ),
        (
            Frame {
                before: &["from"],
                after: &["onward"],
            },
            Open::Since,
        ),
    ],
    or_words: &["or"],
    and_words: &["and"],
    units: &[
        ("year", Unit::Year),
        ("month", Unit::Month),
        ("day", Unit::Day),
    ],
    quantifiers: &[("some", SetKind::OneMember), ("every", SetKind::AllMembers)],
    unit_ranges: &[("from", "to")],
    unit_opens: &[
        (
            Frame {
                before: &["up", "to"],
                after: &[],
            },
            UnitOpen::Before,
        ),
        (
            Frame {
                before: &["from"],
                after: &["onwards"],
            },
            UnitOpen::After,
        ),
    ],
    unknown_ends: &[
        (
            Frame {
                before: &["from"],
                after: &["end", "unknown"],
            },
            UnknownEnd::End,
        ),
        (
            Frame {
                before: &["to"],
                after: &["start", "unknown"],
            },
            UnknownEnd::Start,
        ),
    ],
    year_groups: &[("decade", 3), ("century", 2), ("millennium", 1)],
    unknown_phrases: &[&["an", "unknown"]],
    estimate_phrases: &[&["estimated", "to", "be"]],
    range_pairs: &[
        (Some("from"), "to"),
        (Some("between"), "and"),
        (None, "to"),
        (None, "through"),
    ],
    open_ends: &[&["present"], &["now"]],
    roman_centuries: false,
    edtf_letters: &[],
    roman_letters: &[],
    implied_numeric_order: None,
};

// ---------------------------------------------------------------------------
// Russian
//
// Grammatical case matters: dates appear in nominative ("январь"), genitive
// ("января 1985 года"), prepositional ("в мае 1945"), and instrumental
// ("весной 2001"). Tables carry every form the grammar should accept; the
// engine never inflects.

/// The Russian table set.
static RU: Lang = Lang {
    groups_digits: false,
    months: &[
        ("\u{44f}\u{43d}\u{432}\u{430}\u{440}\u{44c}", 1),
        ("\u{44f}\u{43d}\u{432}\u{430}\u{440}\u{44f}", 1),
        ("\u{44f}\u{43d}\u{432}\u{430}\u{440}\u{435}", 1),
        ("\u{44f}\u{43d}\u{432}", 1),
        ("\u{444}\u{435}\u{432}\u{440}\u{430}\u{43b}\u{44c}", 2),
        ("\u{444}\u{435}\u{432}\u{440}\u{430}\u{43b}\u{44f}", 2),
        ("\u{444}\u{435}\u{432}\u{440}\u{430}\u{43b}\u{435}", 2),
        ("\u{444}\u{435}\u{432}", 2),
        ("\u{43c}\u{430}\u{440}\u{442}", 3),
        ("\u{43c}\u{430}\u{440}\u{442}\u{430}", 3),
        ("\u{43c}\u{430}\u{440}\u{442}\u{435}", 3),
        ("\u{43c}\u{430}\u{440}", 3),
        ("\u{430}\u{43f}\u{440}\u{435}\u{43b}\u{44c}", 4),
        ("\u{430}\u{43f}\u{440}\u{435}\u{43b}\u{44f}", 4),
        ("\u{430}\u{43f}\u{440}\u{435}\u{43b}\u{435}", 4),
        ("\u{430}\u{43f}\u{440}", 4),
        ("\u{43c}\u{430}\u{439}", 5),
        ("\u{43c}\u{430}\u{44f}", 5),
        ("\u{43c}\u{430}\u{435}", 5),
        ("\u{438}\u{44e}\u{43d}\u{44c}", 6),
        ("\u{438}\u{44e}\u{43d}\u{44f}", 6),
        ("\u{438}\u{44e}\u{43d}\u{435}", 6),
        ("\u{438}\u{44e}\u{43d}", 6),
        ("\u{438}\u{44e}\u{43b}\u{44c}", 7),
        ("\u{438}\u{44e}\u{43b}\u{44f}", 7),
        ("\u{438}\u{44e}\u{43b}\u{435}", 7),
        ("\u{438}\u{44e}\u{43b}", 7),
        ("\u{430}\u{432}\u{433}\u{443}\u{441}\u{442}", 8),
        ("\u{430}\u{432}\u{433}\u{443}\u{441}\u{442}\u{430}", 8),
        ("\u{430}\u{432}\u{433}\u{443}\u{441}\u{442}\u{435}", 8),
        ("\u{430}\u{432}\u{433}", 8),
        (
            "\u{441}\u{435}\u{43d}\u{442}\u{44f}\u{431}\u{440}\u{44c}",
            9,
        ),
        (
            "\u{441}\u{435}\u{43d}\u{442}\u{44f}\u{431}\u{440}\u{44f}",
            9,
        ),
        (
            "\u{441}\u{435}\u{43d}\u{442}\u{44f}\u{431}\u{440}\u{435}",
            9,
        ),
        ("\u{441}\u{435}\u{43d}\u{442}", 9),
        ("\u{441}\u{435}\u{43d}", 9),
        ("\u{43e}\u{43a}\u{442}\u{44f}\u{431}\u{440}\u{44c}", 10),
        ("\u{43e}\u{43a}\u{442}\u{44f}\u{431}\u{440}\u{44f}", 10),
        ("\u{43e}\u{43a}\u{442}\u{44f}\u{431}\u{440}\u{435}", 10),
        ("\u{43e}\u{43a}\u{442}", 10),
        ("\u{43d}\u{43e}\u{44f}\u{431}\u{440}\u{44c}", 11),
        ("\u{43d}\u{43e}\u{44f}\u{431}\u{440}\u{44f}", 11),
        ("\u{43d}\u{43e}\u{44f}\u{431}\u{440}\u{435}", 11),
        ("\u{43d}\u{43e}\u{44f}\u{431}", 11),
        ("\u{43d}\u{43e}\u{44f}", 11),
        ("\u{434}\u{435}\u{43a}\u{430}\u{431}\u{440}\u{44c}", 12),
        ("\u{434}\u{435}\u{43a}\u{430}\u{431}\u{440}\u{44f}", 12),
        ("\u{434}\u{435}\u{43a}\u{430}\u{431}\u{440}\u{435}", 12),
        ("\u{434}\u{435}\u{43a}", 12),
    ],
    groupings: &[
        (&["\u{432}\u{435}\u{441}\u{43d}\u{430}"], 21),
        (&["\u{432}\u{435}\u{441}\u{43d}\u{44b}"], 21),
        (&["\u{432}\u{435}\u{441}\u{43d}\u{43e}\u{439}"], 21),
        (&["\u{43b}\u{435}\u{442}\u{43e}"], 22),
        (&["\u{43b}\u{435}\u{442}\u{430}"], 22),
        (&["\u{43b}\u{435}\u{442}\u{43e}\u{43c}"], 22),
        (&["\u{43e}\u{441}\u{435}\u{43d}\u{44c}"], 23),
        (&["\u{43e}\u{441}\u{435}\u{43d}\u{438}"], 23),
        (&["\u{43e}\u{441}\u{435}\u{43d}\u{44c}\u{44e}"], 23),
        (&["\u{437}\u{438}\u{43c}\u{430}"], 24),
        (&["\u{437}\u{438}\u{43c}\u{44b}"], 24),
        (&["\u{437}\u{438}\u{43c}\u{43e}\u{439}"], 24),
    ],
    of_words: &[],
    at_words: &[],
    utc_words: &[],
    articles: &[],
    doubts: &[],
    ordinal_words: &[],
    ordinal_suffixes: &[
        "-\u{439}",
        "-\u{433}\u{43e}",
        "-\u{44f}",
        "-\u{435}",
        "-\u{43c}",
        "-\u{43e}\u{43c}",
    ],
    approx_leading: &[
        "\u{43e}\u{43a}\u{43e}\u{43b}\u{43e}",
        "\u{43e}\u{43a}",
        "\u{43f}\u{440}\u{438}\u{43c}\u{435}\u{440}\u{43d}\u{43e}",
        "\u{43f}\u{440}\u{438}\u{431}\u{43b}\u{438}\u{437}\u{438}\u{442}\u{435}\u{43b}\u{44c}\u{43d}\u{43e}",
        "\u{43f}\u{440}\u{438}\u{43c}",
    ],
    approx_attached: &[
        "\u{43e}\u{43a}\u{43e}\u{43b}\u{43e}",
        "\u{43e}\u{43a}.",
        "\u{43e}\u{43a}",
    ],
    uncertain_leading: &[
        "\u{432}\u{43e}\u{437}\u{43c}\u{43e}\u{436}\u{43d}\u{43e}",
        "\u{432}\u{435}\u{440}\u{43e}\u{44f}\u{442}\u{43d}\u{43e}",
        "\u{43f}\u{440}\u{435}\u{434}\u{43f}\u{43e}\u{43b}\u{43e}\u{436}\u{438}\u{442}\u{435}\u{43b}\u{44c}\u{43d}\u{43e}",
    ],
    approx_trailing: &[
        "\u{43f}\u{440}\u{438}\u{43c}\u{435}\u{440}\u{43d}\u{43e}",
        "\u{43f}\u{440}\u{438}\u{431}\u{43b}\u{438}\u{437}\u{438}\u{442}\u{435}\u{43b}\u{44c}\u{43d}\u{43e}",
    ],
    uncertain_trailing: &[
        "\u{432}\u{43e}\u{437}\u{43c}\u{43e}\u{436}\u{43d}\u{43e}",
        "\u{432}\u{435}\u{440}\u{43e}\u{44f}\u{442}\u{43d}\u{43e}",
        "\u{43f}\u{440}\u{435}\u{434}\u{43f}\u{43e}\u{43b}\u{43e}\u{436}\u{438}\u{442}\u{435}\u{43b}\u{44c}\u{43d}\u{43e}",
    ],
    noise_leading: &["\u{432}", "\u{432}\u{43e}"],
    noise_trailing: &[
        "\u{433}",
        "\u{433}\u{433}",
        "\u{433}\u{43e}\u{434}",
        "\u{433}\u{43e}\u{434}\u{430}",
        "\u{433}\u{43e}\u{434}\u{443}",
        "\u{433}\u{43e}\u{434}\u{44b}",
        "\u{433}\u{43e}\u{434}\u{43e}\u{432}",
        "\u{433}\u{43e}\u{434}\u{430}\u{445}",
    ],
    explicit_no_date: &[
        &["\u{43d}\u{435}\u{438}\u{437}\u{432}\u{435}\u{441}\u{442}\u{43d}\u{43e}"],
        &["\u{43d}\u{435}\u{438}\u{437}\u{432}\u{435}\u{441}\u{442}\u{43d}\u{430}"],
        &["\u{431}\u{435}\u{437}", "\u{434}\u{430}\u{442}\u{44b}"],
        &[
            "\u{43d}\u{435}",
            "\u{434}\u{430}\u{442}\u{438}\u{440}\u{43e}\u{432}\u{430}\u{43d}\u{43e}",
        ],
        &["\u{431}.\u{434}."],
        &["\u{431}.\u{434}"],
    ],
    eras: &[
        (
            &[
                "\u{434}\u{43e}",
                "\u{43d}\u{430}\u{448}\u{435}\u{439}",
                "\u{44d}\u{440}\u{44b}",
            ],
            BC,
        ),
        (&["\u{434}\u{43e}", "\u{43d}", "\u{44d}"], BC),
        (&["\u{434}\u{43e}", "\u{43d}\u{44d}"], BC),
        (
            &[
                "\u{43d}\u{430}\u{448}\u{435}\u{439}",
                "\u{44d}\u{440}\u{44b}",
            ],
            CE,
        ),
        (&["\u{43d}", "\u{44d}"], CE),
        (&["\u{43d}\u{44d}"], CE),
    ],
    century_words: &[
        "\u{432}\u{435}\u{43a}",
        "\u{432}\u{435}\u{43a}\u{430}",
        "\u{432}\u{435}\u{43a}\u{435}",
        "\u{432}\u{435}\u{43a}\u{43e}\u{432}",
        "\u{432}\u{435}\u{43a}\u{430}\u{445}",
        "\u{432}\u{432}",
        "\u{432}",
        "\u{441}\u{442}\u{43e}\u{43b}\u{435}\u{442}\u{438}\u{435}",
        "\u{441}\u{442}\u{43e}\u{43b}\u{435}\u{442}\u{438}\u{44f}",
        "\u{441}\u{442}\u{43e}\u{43b}\u{435}\u{442}\u{438}\u{438}",
        "\u{441}\u{442}\u{43e}\u{43b}\u{435}\u{442}\u{438}\u{439}",
        "\u{441}\u{442}",
    ],
    decade_suffixes: &["-\u{435}", "-\u{445}"],
    modifiers: &[
        (
            &[
                "\u{43f}\u{435}\u{440}\u{432}\u{430}\u{44f}",
                "\u{43f}\u{43e}\u{43b}\u{43e}\u{432}\u{438}\u{43d}\u{430}",
            ],
            Span::FirstHalf,
        ),
        (
            &[
                "\u{43f}\u{435}\u{440}\u{432}\u{43e}\u{439}",
                "\u{43f}\u{43e}\u{43b}\u{43e}\u{432}\u{438}\u{43d}\u{435}",
            ],
            Span::FirstHalf,
        ),
        (
            &[
                "\u{43f}\u{435}\u{440}\u{432}\u{43e}\u{439}",
                "\u{43f}\u{43e}\u{43b}\u{43e}\u{432}\u{438}\u{43d}\u{44b}",
            ],
            Span::FirstHalf,
        ),
        (
            &[
                "\u{432}\u{442}\u{43e}\u{440}\u{430}\u{44f}",
                "\u{43f}\u{43e}\u{43b}\u{43e}\u{432}\u{438}\u{43d}\u{430}",
            ],
            Span::SecondHalf,
        ),
        (
            &[
                "\u{432}\u{442}\u{43e}\u{440}\u{43e}\u{439}",
                "\u{43f}\u{43e}\u{43b}\u{43e}\u{432}\u{438}\u{43d}\u{435}",
            ],
            Span::SecondHalf,
        ),
        (
            &[
                "\u{432}\u{442}\u{43e}\u{440}\u{43e}\u{439}",
                "\u{43f}\u{43e}\u{43b}\u{43e}\u{432}\u{438}\u{43d}\u{44b}",
            ],
            Span::SecondHalf,
        ),
        (&["\u{43d}\u{430}\u{447}\u{430}\u{43b}\u{43e}"], Span::Early),
        (&["\u{43d}\u{430}\u{447}\u{430}\u{43b}\u{435}"], Span::Early),
        (&["\u{43d}\u{430}\u{447}\u{430}\u{43b}\u{430}"], Span::Early),
        (&["\u{43d}\u{430}\u{447}"], Span::Early),
        (
            &["\u{441}\u{435}\u{440}\u{435}\u{434}\u{438}\u{43d}\u{430}"],
            Span::Mid,
        ),
        (
            &["\u{441}\u{435}\u{440}\u{435}\u{434}\u{438}\u{43d}\u{435}"],
            Span::Mid,
        ),
        (
            &["\u{441}\u{435}\u{440}\u{435}\u{434}\u{438}\u{43d}\u{44b}"],
            Span::Mid,
        ),
        (&["\u{441}\u{435}\u{440}"], Span::Mid),
        (&["\u{43a}\u{43e}\u{43d}\u{435}\u{446}"], Span::Late),
        (&["\u{43a}\u{43e}\u{43d}\u{446}\u{435}"], Span::Late),
        (&["\u{43a}\u{43e}\u{43d}\u{446}\u{430}"], Span::Late),
        (&["\u{43a}\u{43e}\u{43d}"], Span::Late),
    ],
    // Standing alone, "до" is exclusive ("по" is the inclusive end); inside
    // a range ("с … до …", "от … до …") it stays a range word.
    open_phrases: &[
        (
            &[
                "\u{43d}\u{435}",
                "\u{43f}\u{43e}\u{437}\u{434}\u{43d}\u{435}\u{435}",
            ],
            Open::OnOrBefore,
        ),
        (
            &["\u{43d}\u{435}", "\u{43f}\u{43e}\u{437}\u{436}\u{435}"],
            Open::OnOrBefore,
        ),
        (
            &["\u{43d}\u{435}", "\u{440}\u{430}\u{43d}\u{435}\u{435}"],
            Open::OnOrAfter,
        ),
        (
            &[
                "\u{43d}\u{435}",
                "\u{440}\u{430}\u{43d}\u{44c}\u{448}\u{435}",
            ],
            Open::OnOrAfter,
        ),
        (
            &[
                "\u{43d}\u{430}\u{447}\u{438}\u{43d}\u{430}\u{44f}",
                "\u{441}",
            ],
            Open::Since,
        ),
        (&["\u{440}\u{430}\u{43d}\u{435}\u{435}"], Open::Before),
        (
            &["\u{440}\u{430}\u{43d}\u{44c}\u{448}\u{435}"],
            Open::Before,
        ),
        (&["\u{434}\u{43e}"], Open::Before),
        (&["\u{43f}\u{43e}\u{441}\u{43b}\u{435}"], Open::After),
        (&["\u{43f}\u{43e}\u{437}\u{436}\u{435}"], Open::After),
        (
            &["\u{43f}\u{43e}\u{437}\u{434}\u{43d}\u{435}\u{435}"],
            Open::After,
        ),
        (&["\u{43f}\u{43e}"], Open::Until),
        (&["\u{441}"], Open::Since),
    ],
    open_postfixes: &[
        (
            &[
                "\u{438}\u{43b}\u{438}",
                "\u{43f}\u{43e}\u{437}\u{436}\u{435}",
            ],
            Open::OnOrAfter,
        ),
        (
            &[
                "\u{438}\u{43b}\u{438}",
                "\u{43f}\u{43e}\u{437}\u{434}\u{43d}\u{435}\u{435}",
            ],
            Open::OnOrAfter,
        ),
        (
            &[
                "\u{438}\u{43b}\u{438}",
                "\u{440}\u{430}\u{43d}\u{44c}\u{448}\u{435}",
            ],
            Open::OnOrBefore,
        ),
        (
            &[
                "\u{438}\u{43b}\u{438}",
                "\u{440}\u{430}\u{43d}\u{435}\u{435}",
            ],
            Open::OnOrBefore,
        ),
    ],
    open_frames: &[],
    or_words: &["\u{438}\u{43b}\u{438}"],
    and_words: &[],
    units: &[],
    quantifiers: &[],
    unit_ranges: &[],
    unit_opens: &[],
    unknown_ends: &[],
    year_groups: &[],
    unknown_phrases: &[],
    estimate_phrases: &[],
    range_pairs: &[
        (Some("\u{441}"), "\u{43f}\u{43e}"),
        (Some("\u{43e}\u{442}"), "\u{434}\u{43e}"),
        (Some("\u{441}"), "\u{434}\u{43e}"),
    ],
    open_ends: &[&[
        "\u{43d}\u{430}\u{441}\u{442}\u{43e}\u{44f}\u{449}\u{435}\u{435}",
        "\u{432}\u{440}\u{435}\u{43c}\u{44f}",
    ]],
    roman_centuries: true,
    // Unicode confusables (18.0.0): х Х у У е Е Т; т is Т's lower case.
    edtf_letters: &[
        ('\u{445}', 'X'),
        ('\u{425}', 'X'),
        ('\u{443}', 'Y'),
        ('\u{423}', 'Y'),
        ('\u{435}', 'E'),
        ('\u{415}', 'E'),
        ('\u{442}', 'T'),
        ('\u{422}', 'T'),
    ],
    // і (Ukrainian/Belarusian i) х л с, as typed in "ХІХ век".
    roman_letters: &[
        ('\u{456}', 'i'),
        ('\u{445}', 'x'),
        ('\u{43b}', 'l'),
        ('\u{441}', 'c'),
    ],
    implied_numeric_order: Some(NumericOrder::DayFirst),
};

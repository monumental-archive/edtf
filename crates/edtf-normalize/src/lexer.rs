// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The one source of boundaries.
//!
//! [`lex`] turns an input into tokens before any arm of the grammar runs;
//! the arms in `engine.rs` read tokens and never the text. The lexer states
//! which characters are digits, hyphens, spaces and marks ([`class`]),
//! reads the language's words and suffixes from its [`Lang`] table, and
//! asks core what one date is. It holds no grammar of its own.
//!
//! A *word* is what stands between two blanks: "12", "mid-1930s" and
//! "c.1860" are one word each, of one, three and two tokens. No arm reads
//! part of a word it was not cut at. The tokens' typed texts, joined, are
//! the input. A typographic dash is a word of its own, spaced or not, so it
//! gives what a spaced hyphen gives in its place (N4). A year's sign starts a
//! word, so "January-0500" is two.
//!
//! Five kinds of token hold several words: a table row of several ([`Kind::Phrase`]),
//! a year with the era written beside it ([`Kind::InEra`], N3), a year of more
//! than four digits with the word that names it ([`Kind::NamedYear`], N3), a
//! time of day with the UTC after it ([`Kind::Time`], N21) and a clause about
//! the parts of the date before it ([`Kind::Doubt`], N10). An arm that reads a
//! year so reads its era with it, and none looks for an era. A number with
//! commas between its groups of digits is one token too ([`Kind::Grouped`]).

use core::iter;

use alloc::{format, string::String, vec, vec::Vec};

use edtf_core::{Edtf, Qualifier, Time};

use crate::{
    engine::{day_num, elided_end, grouping, month_of, table_value},
    tables::{Era, Lang, Unit},
};

// ---------------------------------------------------------------------------
// The character repertoire

/// The hyphens: ISO 8601-1 3.2.1's hyphen-minus, hyphen and minus, then
/// Unicode's compatibility forms of them, the non-breaking, small and
/// full-width hyphens. Each reads as the first does (N4).
pub(crate) const HYPHENS: [char; 6] = [
    '-', '\u{2010}', '\u{2212}', '\u{2011}', '\u{fe63}', '\u{ff0d}',
];

/// The typographic dashes: the figure dash, the en dash, the em dash and
/// the horizontal bar. Each is a range sign and never part of a date (N4).
pub(crate) const DASHES: [char; 4] = ['\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}'];

/// What a character is, before any word is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Part of a number.
    Digit,
    /// Joins a date's components, or separates a range.
    Hyphen,
    /// Separates a range, and does nothing else.
    Dash,
    /// Separates the fields of a numeric date, or an interval's ends.
    Solidus,
    /// Separates words, as a space does, or the items of a list.
    Comma,
    /// Separates the items of a list, and does nothing else.
    Semicolon,
    /// Separates words.
    Space,
    /// Opens a shortened year ("'80s"), or joins a suffix to it ("1980's").
    Apostrophe,
    /// Ends an abbreviation ("jan."), or separates the fields of a numeric
    /// date. Noise after a word.
    Stop,
    /// Separates the fields of a time of day ("23:20:30"). Noise after a
    /// leading word ("circa: 1920").
    Colon,
    /// EDTF's qualification symbols, with what each says.
    Symbol(Qualifier),
    /// Stands before a symbol that is written in round brackets ("(?)"). Part of
    /// a word anywhere else.
    Open,
    /// Stands after one.
    Close,
    /// Anything else: a letter of a word.
    Letter,
}

/// The ASCII character `c` is another form of: a hyphen, a full-width
/// digit or a typographic apostrophe. Any other character is itself.
fn ascii(c: char) -> char {
    match c {
        '\u{2019}' => '\'',
        _ if HYPHENS.contains(&c) => '-',
        _ => ('\u{ff10}'..='\u{ff19}')
            .zip('0'..='9')
            .find(|&(full_width, _)| full_width == c)
            .map_or(c, |(_, digit)| digit),
    }
}

/// The repertoire: every character with a meaning of its own.
///
/// `docs/normalize-notes.md`, "The character repertoire", lists it.
fn class(c: char) -> Class {
    let symbol = |uncertain, approximate| {
        Class::Symbol(Qualifier {
            uncertain,
            approximate,
        })
    };
    match ascii(c) {
        '0'..='9' => Class::Digit,
        '-' => Class::Hyphen,
        '/' => Class::Solidus,
        ',' => Class::Comma,
        ';' => Class::Semicolon,
        '\'' => Class::Apostrophe,
        '.' => Class::Stop,
        ':' => Class::Colon,
        '?' => symbol(true, false),
        '~' => symbol(false, true),
        '%' => symbol(true, true),
        '(' => Class::Open,
        ')' => Class::Close,
        _ if DASHES.contains(&c) => Class::Dash,
        _ if c.is_whitespace() => Class::Space,
        _ => Class::Letter,
    }
}

/// Whether `c` is a hyphen.
fn is_hyphen(c: char) -> bool {
    class(c) == Class::Hyphen
}

/// Whether `c` is a solidus.
fn is_solidus(c: char) -> bool {
    class(c) == Class::Solidus
}

/// Whether `c` is a qualification symbol.
fn is_symbol(c: char) -> bool {
    matches!(class(c), Class::Symbol(_))
}

/// Whether a qualification mark may start with `c`.
fn opens_mark(c: char) -> bool {
    matches!(class(c), Class::Symbol(_) | Class::Open)
}

/// `text` cut before the qualification mark it ends with, and what that says:
/// a symbol, or one in round brackets ("?", "(?)", N10).
fn last_mark(text: &str) -> Option<(&str, &str, Qualifier)> {
    let bracketed = text.strip_suffix(|c| class(c) == Class::Close);
    let marked = bracketed.unwrap_or(text);
    let Class::Symbol(qualifier) = class(marked.chars().next_back()?) else {
        return None;
    };
    let unmarked = marked.strip_suffix(is_symbol)?;
    let before = if bracketed.is_some() {
        unmarked.strip_suffix(|c| class(c) == Class::Open)?
    } else {
        unmarked
    };
    Some((before, text.strip_prefix(before)?, qualifier))
}

/// `text` cut before the qualification marks it ends with, and those marks with
/// what each says, left to right.
fn split_marks(text: &str) -> (&str, Vec<(&str, Qualifier)>) {
    let mut bare = text;
    let mut marks = Vec::new();
    while let Some((before, mark, qualifier)) = last_mark(bare) {
        marks.push((mark, qualifier));
        bare = before;
    }
    marks.reverse();
    (bare, marks)
}

/// `text` without the qualification marks it ends with.
fn unmarked(text: &str) -> &str {
    split_marks(text).0
}

/// `c` as prose is compared: in [`ascii`], letters in lower case.
fn fold(c: char) -> impl DoubleEndedIterator<Item = char> {
    ascii(c).to_lowercase()
}

// ---------------------------------------------------------------------------
// Tokens

/// Digits as written: their number, and how many there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Digits {
    /// The number, whose type holds every year core does (D30).
    pub value: i64,
    /// How many digits it is written with.
    pub width: usize,
}

/// Which of the language's tables hold a number's suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Suffix {
    /// `ordinal_suffixes` ("19th", "11-й").
    pub ordinal: bool,
    /// `decade_suffixes` ("1930s", "1980-е").
    pub decade: bool,
}

/// How a hyphen that touches a four-digit year can be that year's sign (N4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
    /// It is written as a sign: a blank, a separator or nothing is before it
    /// ("January -0500", "-0500 June").
    Apart,
    /// It touches the month, day or season before it too, so it is written as
    /// a separator is ("January-0500").
    Joined,
}

/// What a token is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A number, with the table suffix attached to it.
    Number {
        /// Its digits.
        digits: Digits,
        /// Its suffix, if it has one.
        suffix: Option<Suffix>,
    },
    /// A number written with a comma between its groups of three digits
    /// ("170,000,000"), which is a year where the text says so and nothing
    /// anywhere else (N3).
    Grouped(Digits),
    /// A number of more than four digits after the language's word for a year
    /// ("year 170000000"), which says that it is one (N3).
    NamedYear(Digits),
    /// A date unit, or any other text core reads as EDTF ([`edtf`] gives the
    /// value).
    ///
    /// `fields` are the numbers of a date unit written in digits alone
    /// ("1985-04"), which a one-digit day may follow ("1985-04-1"), and
    /// `signed` says whether their year has a minus sign ("-1985-04").
    Date {
        /// Whether a hyphen is its first character.
        signed: bool,
        /// The numbers, left to right; none for any other text.
        fields: Option<Vec<Digits>>,
    },
    /// A numeric date written with one of `/` and `.` ("12/04/1985").
    Numeric {
        /// Its two or three numbers, left to right.
        fields: Vec<Digits>,
    },
    /// A year, or a date in digits alone, with the era written beside it, a
    /// year marker between them included ("44 BC", "AD 500", "44 г. до н. э.",
    /// "15/03/44 BC").
    ///
    /// Without its era it would be a number, a numeric date or a date unit.
    /// It is a kind of its own so that no arm takes its year for a day or a
    /// century.
    InEra {
        /// Its numbers, left to right: the year alone, or a date's two or
        /// three.
        fields: Vec<Digits>,
        /// Whether the era is before year one.
        bc: bool,
        /// Whether the era stands before the year ("AD 500").
        leads: bool,
    },
    /// A time of day, with the UTC after it and a shift from it included
    /// ("23:20:30 UTC+04:30", N21); `None` where core refuses it ("25:00:00").
    Time(Option<Time>),
    /// What is said of some parts of the date before it ("the year and month
    /// uncertain", N10). The comma before it is a token of its own.
    Doubt {
        /// The parts, as written.
        parts: Vec<Unit>,
        /// What is said of each.
        qualifier: Qualifier,
    },
    /// An approximate prefix written onto a number ("c.1860").
    Prefix,
    /// A word of the tables, or text nothing reads.
    Word,
    /// Several words that one table row holds ("no later than").
    Phrase(&'static [&'static str]),
    /// One qualification symbol at the start or the end of a word ("~June",
    /// "1860?"), or alone. At an end its round brackets are included
    /// ("1860(?)").
    Symbol(Qualifier),
    /// A typographic dash, or a hyphen that is neither inside a date unit
    /// nor part of a table word or suffix: the only place a range is cut.
    Hyphen {
        /// How it is the sign of the year after it, where it can be (N4). A
        /// year so signed starts a word of its own ([`words`]).
        sign: Option<Sign>,
    },
    /// A solidus between two texts that are not one date.
    Solidus,
    /// A comma, which separates words as a space does, or the items of a list.
    Comma,
    /// A semicolon, which separates the items of a list.
    Semicolon,
    /// White space, or the empty text on each side of a typographic dash or a
    /// semicolon.
    Space,
}

/// How a text writes the EDTF that core reads from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// As EDTF.
    Typed,
    /// As EDTF once its letters are folded (N18).
    Folded,
    /// As a library writes a year whose last digits are not known, a hyphen
    /// for each: "18--" (N2).
    Hyphens,
}

/// EDTF that begins at a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    /// How many tokens it is written with: several where a sign ("-0044"),
    /// a qualifier ("1984?"), an interval's own hyphens or those for unknown
    /// digits ("18--") are tokens too.
    pub len: usize,
    /// The value core reads.
    pub value: Edtf,
    /// How the text writes it.
    pub form: Form,
}

/// One token of an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token<'text> {
    /// What it is.
    pub kind: Kind,
    /// Its text as typed.
    pub typed: &'text str,
    /// Its word as typed, from it on: what a cut inside the word is read from
    /// ([`solidus_sides`]).
    pub rest_of_word: &'text str,
    /// Its text as the tables are compared with it: lower case, ASCII
    /// digits, one hyphen, one apostrophe. A phrase is its row's words.
    pub folded: String,
    /// Every EDTF text that begins here and that an arm may read whole.
    pub written: Vec<Written>,
}

impl<'text> Token<'text> {
    /// `typed` as a token, before any EDTF text is known to begin at it.
    pub(crate) fn new(kind: Kind, typed: &'text str) -> Self {
        let folded = if let Kind::Phrase(row) = kind {
            row.join(" ")
        } else {
            typed.chars().flat_map(fold).collect()
        };
        Self {
            kind,
            typed,
            rest_of_word: typed,
            folded,
            written: Vec::new(),
        }
    }

    /// Whether the lexer decided the same of `other`: every field is equal
    /// but the text as typed.
    #[cfg(any(test, fuzzing))]
    pub(crate) fn reads_as(&self, other: &Token<'_>) -> bool {
        let Token {
            kind,
            typed: _,
            rest_of_word: _,
            folded,
            written,
        } = other;
        self.kind == *kind && self.folded == *folded && self.written == *written
    }

    /// Whether it separates words.
    pub(crate) const fn is_blank(&self) -> bool {
        matches!(self.kind, Kind::Comma | Kind::Space)
    }

    /// Whether it is a semicolon.
    pub(crate) const fn is_semicolon(&self) -> bool {
        matches!(self.kind, Kind::Semicolon)
    }

    /// Whether it may part two items of a list (N14).
    pub(crate) const fn may_part(&self) -> bool {
        matches!(self.kind, Kind::Comma | Kind::Semicolon)
    }

    /// Its digits and its suffix, if it is a number.
    pub(crate) const fn number(&self) -> Option<(Digits, Option<Suffix>)> {
        let Kind::Number { digits, suffix } = self.kind else {
            return None;
        };
        Some((digits, suffix))
    }

    /// Its number, if it is one with no suffix, its digits in groups or not,
    /// or a year by its name.
    pub(crate) const fn whole_number(&self) -> Option<Digits> {
        if let Kind::Number {
            digits,
            suffix: None,
        }
        | Kind::Grouped(digits)
        | Kind::NamedYear(digits) = self.kind
        {
            Some(digits)
        } else {
            None
        }
    }

    /// Its number, if it is one of more than four digits, which is a year only
    /// where the text says so (N3).
    pub(crate) fn long_number(&self) -> Option<Digits> {
        self.whole_number().filter(|digits| digits.width > 4)
    }

    /// Whether it is a number with more digits than a day of a month, which is a
    /// year beside a month's name.
    pub(crate) fn exceeds_day(&self) -> bool {
        self.whole_number().is_some_and(|digits| digits.width > 2)
    }

    /// The year it is by its name ("year 170000000", N3).
    pub(crate) const fn named_year(&self) -> Option<i64> {
        if let Kind::NamedYear(digits) = self.kind {
            Some(digits.value)
        } else {
            None
        }
    }

    /// Its numbers, if it is a date in digits alone or a number with no
    /// suffix, which may be a year. A year with a sign takes no era (N4).
    fn fields(&self) -> Option<Vec<Digits>> {
        if let Kind::Numeric { fields }
        | Kind::Date {
            signed: false,
            fields: Some(fields),
        } = &self.kind
        {
            return Some(fields.clone());
        }
        Some(vec![self.whole_number()?])
    }

    /// Its year, its hyphen and its second number, where that is a sub-year code
    /// ("1985-30"), which no prose writes.
    fn year_and_code(&self) -> Option<[&'text str; 3]> {
        let Kind::Date {
            fields: Some(fields),
            signed: _,
        } = &self.kind
        else {
            return None;
        };
        let [
            _,
            Digits {
                value: 13..,
                width: _,
            },
        ] = fields.as_slice()
        else {
            return None;
        };
        let (year, from) = self.typed.split_at(self.typed.rfind(is_hyphen)?);
        let code = from.strip_prefix(is_hyphen)?;
        Some([year, from.strip_suffix(code)?, code])
    }

    /// What the symbol before a colliding code says, where this is the code's
    /// year ("~1914" of "~1914-21"): the one date that keeps a symbol before it
    /// in its token (N13).
    pub(crate) fn code_mark(&self) -> Option<Qualifier> {
        match (&self.kind, self.typed.chars().next().map(class)) {
            (
                Kind::Date {
                    signed: _,
                    fields: _,
                },
                Some(Class::Symbol(mark)),
            ) => Some(mark),
            _ => None,
        }
    }

    /// Whether it is a number with a decade suffix ("10-е", "80-х").
    pub(crate) fn has_decade_suffix(&self) -> bool {
        let suffix = self.number().and_then(|(_, suffix)| suffix);
        suffix.is_some_and(|written| written.decade)
    }

    /// Its number with the suffix of `said`, where both have a decade suffix:
    /// "10-х" beside "11-е" is written in one form, so it is "10-е" (N2).
    pub(crate) fn in_form_of(&self, said: &Self) -> Option<Self> {
        if !(self.has_decade_suffix() && said.has_decade_suffix()) {
            return None;
        }
        let ((digits, _), (_, suffix)) = self.number().zip(said.number())?;
        Some(Self::new(Kind::Number { digits, suffix }, self.typed))
    }

    /// What it is with an era written after it: nothing, where it can hold
    /// no year or has an era already.
    pub(crate) fn in_era(&self, bc: bool) -> Option<Kind> {
        self.fields().map(|fields| Kind::InEra {
            fields,
            bc,
            leads: false,
        })
    }

    /// The era written beside its year, if it holds one.
    pub(crate) const fn era(&self) -> Option<Era> {
        if let Kind::InEra {
            bc,
            leads,
            fields: _,
        } = self.kind
        {
            Some(Era { bc, leads })
        } else {
            None
        }
    }

    /// Whether it is a year of an era written with two digits, the first of
    /// them 0 ("08 BC"): the end of a longer one (N4).
    pub(crate) fn is_shortened(&self) -> bool {
        matches!(
            &self.kind,
            Kind::InEra { fields, bc: _, leads: _ }
                if matches!(fields.as_slice(), [Digits { value: ..=9, width: 2 }])
        )
    }

    /// Whether an arm may cut the text here: at a blank, a hyphen or a
    /// solidus.
    const fn is_cut(&self) -> bool {
        self.is_blank() || self.is_hyphen() || matches!(self.kind, Kind::Solidus)
    }

    /// Whether it is a symbol in round brackets, which stands after a date alone
    /// ("1850 (?)", N10).
    pub(crate) fn is_bracketed_symbol(&self) -> bool {
        matches!(self.kind, Kind::Symbol(_)) && self.typed.starts_with(|c| class(c) == Class::Open)
    }

    /// Whether a range may be cut here ([`Kind::Hyphen`]).
    pub(crate) const fn is_hyphen(&self) -> bool {
        matches!(self.kind, Kind::Hyphen { sign: _ })
    }

    /// How it is a year's sign, where it can be one (N4).
    pub(crate) const fn sign(&self) -> Option<Sign> {
        if let Kind::Hyphen { sign } = self.kind {
            sign
        } else {
            None
        }
    }

    /// The folded text without its trailing full stops ("jan.", "гг.").
    pub(crate) fn word(&self) -> &str {
        self.folded.trim_end_matches('.')
    }

    /// The word of a token that opens a phrase, where a colon is noise too
    /// ("circa: 1920").
    pub(crate) fn heading(&self) -> &str {
        self.folded.trim_end_matches(':').trim_end_matches('.')
    }

    /// Whether it is the table row `row`: the phrase itself, or the row's one
    /// word.
    pub(crate) fn is_row(&self, row: &[&str], stops: Stops) -> bool {
        match (&self.kind, row) {
            (Kind::Phrase(phrase), _) => *phrase == row,
            (_, [word]) => self.is(word, stops),
            _ => false,
        }
    }

    /// What the row of `table` that it is means.
    pub(crate) fn meaning<M>(&self, table: &[(&[&str], M)], stops: Stops) -> Option<M>
    where
        M: Copy,
    {
        table
            .iter()
            .find(|(row, _)| self.is_row(row, stops))
            .map(|&(_, meaning)| meaning)
    }

    /// Whether it is `word`.
    pub(crate) fn is(&self, word: &str, stops: Stops) -> bool {
        match stops {
            Stops::Kept => self.folded == word,
            Stops::EndIgnored => self.word() == word,
            Stops::Ignored => self.folded.chars().filter(|&c| c != '.').eq(word.chars()),
        }
    }
}

/// What a token's full stops are when it is compared with a table word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stops {
    /// Part of the word ("n.d.").
    Kept,
    /// Noise at its end ("jan.").
    EndIgnored,
    /// Noise anywhere: "н.э." is "нэ", "b.c." is "bc".
    Ignored,
}

/// `tokens` without the blanks before them.
fn after_blanks<'list, 'text>(mut tokens: &'list [Token<'text>]) -> &'list [Token<'text>] {
    while let Some((_, rest)) = tokens.split_first().filter(|(first, _)| first.is_blank()) {
        tokens = rest;
    }
    tokens
}

/// `tokens` without the blanks around them.
pub(crate) fn trimmed<'list, 'text>(list: &'list [Token<'text>]) -> &'list [Token<'text>] {
    let mut tokens = after_blanks(list);
    while let Some((_, rest)) = tokens.split_last().filter(|(last, _)| last.is_blank()) {
        tokens = rest;
    }
    tokens
}

/// The first word of `tokens` where it is one token, and what follows it.
pub(crate) fn first_word<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> Option<(&'list Token<'text>, &'list [Token<'text>])> {
    let (first, rest) = after_blanks(tokens).split_first()?;
    let whole = rest.first().is_none_or(Token::is_blank);
    whole.then(|| (first, trimmed(rest)))
}

/// The last word of `tokens` where it is one token, and what precedes it.
pub(crate) fn last_word<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> Option<(&'list [Token<'text>], &'list Token<'text>)> {
    let (last, rest) = trimmed(tokens).split_last()?;
    let whole = rest.last().is_none_or(Token::is_blank);
    whole.then(|| (trimmed(rest), last))
}

/// The most tokens of a word that an arm reads by its parts: the three
/// numbers of a date written with hyphens and the two between them
/// ("12-04-1985").
///
/// A longer word that reads does so another way: as one EDTF text
/// ("1985-04-12/1990-05-06", [`edtf`]), or as a range, whose arm cuts it at
/// a hyphen and reads each side ("9-1989-9-1990").
const WORD_TOKENS: usize = 5;

/// The words of `tokens`, left to right. A year's sign starts a word, with a
/// blank before it or without one ("January-0500").
///
/// A word is given up to one token more than [`WORD_TOKENS`], which is
/// enough to tell that no arm reads it, and the rest of it as further
/// words. Every hyphen of a long word is tried as a range, so reading the
/// whole word each time would take the square of its length.
pub(crate) fn words<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> impl Iterator<Item = &'list [Token<'text>]> {
    let mut rest = after_blanks(tokens);
    iter::from_fn(move || {
        let held = rest.iter().take(WORD_TOKENS.saturating_add(1));
        let end = held
            .enumerate()
            .take_while(|&(at, token)| !token.is_blank() && (at == 0 || token.sign().is_none()))
            .count();
        let (word, after_word) = rest.split_at_checked(end)?;
        rest = after_blanks(after_word);
        (!word.is_empty()).then_some(word)
    })
}

/// What stands on each side of every token that `separates`: a whole word
/// ("to", "or"), left to right.
pub(crate) fn sides<'list, 'text>(
    tokens: &'list [Token<'text>],
    separates: impl Fn(&Token<'text>) -> bool,
) -> impl Iterator<Item = [&'list [Token<'text>]; 2]> {
    (0..tokens.len()).filter_map(move |at| {
        let (left, from) = tokens.split_at_checked(at)?;
        let (word, right) = from.split_first()?;
        let whole =
            left.last().is_none_or(Token::is_blank) && right.first().is_none_or(Token::is_blank);
        (whole && separates(word)).then_some([left, right])
    })
}

/// What stands on each side of the one solidus in `tokens` that is a token of
/// its own, or else of the one inside a token: a pair of numbers ("1939/40"),
/// or an interval that is part of a longer text ("winter 1939/1940").
///
/// The dates "12/04/1985" hold solidi of their own, so one that stands between
/// two of them is found by its token. Where one inside a token is cut, each
/// half of its word is read by itself: the "1985-04" of "1985-04/1990 June" is
/// then the one date it is alone.
pub(crate) fn solidus_sides<'text>(
    tokens: &[Token<'text>],
    lang: &Lang,
) -> Option<[Vec<Token<'text>>; 2]> {
    let separate = tokens.iter().any(|token| token.kind == Kind::Solidus);
    let mut places = (0..).zip(tokens).filter(|(_, token)| {
        token.typed.contains(is_solidus) && (!separate || token.kind == Kind::Solidus)
    });
    let (at, token) = places.next()?;
    if places.next().is_some() || token.typed.matches(is_solidus).count() != 1 {
        return None;
    }
    let (before, [_, rest @ ..]) = tokens.split_at_checked(at)? else {
        return None;
    };
    if separate {
        return Some([before.to_vec(), rest.to_vec()]);
    }
    let width = |list: &[Token<'_>]| -> usize { list.iter().map(|one| one.typed.len()).sum() };
    let word_at = before
        .iter()
        .rposition(Token::is_blank)
        .map_or(0, |blank| blank.saturating_add(1));
    let (words_before, in_word) = before.split_at_checked(word_at)?;
    let (before_solidus, _) = cut_while(token.typed, |c| !is_solidus(c));
    let opening = in_word.first().unwrap_or(token).rest_of_word;
    let left = opening.get(..width(in_word).saturating_add(before_solidus.len()))?;
    // What of the word stands after the token, which a mark may have left.
    let after_token = token.rest_of_word.len().saturating_sub(token.typed.len());
    let count_in_word = (0..rest.len())
        .find(|&count| {
            rest.get(..count)
                .is_none_or(|some| width(some) >= after_token)
        })
        .unwrap_or(rest.len());
    let (in_word_after, words_after) = rest.split_at_checked(count_in_word)?;
    // A mark that is the interval's own keeps the interval whole (N10).
    let is_mark = |one: &Token<'_>| one.kind == Kind::Word && one.typed.chars().all(is_symbol);
    if in_word_after.iter().any(is_mark) {
        return None;
    }
    let to_end = token.typed.len().saturating_add(width(in_word_after));
    let right = token
        .rest_of_word
        .get(..to_end)?
        .get(before_solidus.len()..)?;
    let side = |others: [&[Token<'text>]; 2], text: &'text str| {
        let [first, last] = others;
        let mut item = [first, &lex(text, lang), last].concat();
        join_eras(&mut item, lang);
        mark_signs(&mut item, lang);
        item
    };
    let start = side([words_before, &[]], left);
    let mut end = side([&[], words_after], right.strip_prefix(is_solidus)?);
    // An era shared with the item is no part of its text ([`before_era`]).
    if let (Some(era), Some(year)) = (token.era(), end.first_mut()) {
        if let Some(kind) = year.in_era(era.bc) {
            year.kind = kind;
            year.written.clear();
        }
    }
    Some([start, end])
}

/// The EDTF value `tokens` are, taken whole.
pub(crate) fn edtf<'list>(tokens: &'list [Token<'_>]) -> Option<&'list Written> {
    let first = tokens.first()?;
    first.written.iter().find(|w| w.len == tokens.len())
}

/// Whether the last of `tokens` is the last hyphen of a year that has one for
/// each unknown digit ("18--", N2).
pub(crate) fn ends_with_hyphenated_year(tokens: &[Token<'_>]) -> bool {
    let mut from_last = (1..=YEAR_WIDTH).zip(tokens.iter().rev());
    tokens.last().is_some_and(Token::is_hyphen)
        && from_last.any(|(len, token)| {
            let mut texts = token.written.iter();
            texts.any(|text| text.len == len && text.form == Form::Hyphens)
        })
}

/// Whether the last of `tokens` is a hyphen written onto a number of three
/// digits ("June 185-"), which makes a year of them with its last digit unknown
/// (N2).
///
/// Three digits after a comma are the last group of a longer number.
pub(crate) fn ends_with_a_fourth_place(tokens: &[Token<'_>]) -> bool {
    let [.., number, hyphen] = tokens else {
        return false;
    };
    let is_digit = |c| class(c) == Class::Digit;
    let before = number.typed.trim_end_matches(is_digit);
    let known = number.typed.strip_prefix(before).unwrap_or_default();
    hyphen.is_hyphen()
        && known.chars().count() == 3
        && !before.ends_with(|c| class(c) == Class::Comma)
}

// ---------------------------------------------------------------------------
// Text, compared with a table

/// `text` cut before its first character that `keep` refuses.
fn cut_while(text: &str, keep: impl Fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(|c| !keep(c)).unwrap_or(text.len()))
}

/// What follows `word` where `text`, folded, starts with it.
fn after<'text>(text: &'text str, word: &str) -> Option<&'text str> {
    let mut rest = text.chars();
    let mut expected = word.chars();
    while !expected.as_str().is_empty() {
        for letter in fold(rest.next()?) {
            if expected.next()? != letter {
                return None;
            }
        }
    }
    Some(rest.as_str())
}

/// What precedes `word` where `text`, folded, ends with it.
fn before<'text>(text: &'text str, word: &str) -> Option<&'text str> {
    let mut rest = text.chars();
    let mut expected = word.chars();
    while !expected.as_str().is_empty() {
        for letter in fold(rest.next_back()?).rev() {
            if expected.next_back()? != letter {
                return None;
            }
        }
    }
    Some(rest.as_str())
}

/// Whether `text`, folded, is `word`.
fn is(text: &str, word: &str) -> bool {
    after(text, word).is_some_and(str::is_empty)
}

/// `text` as digits and nothing else. A number too large for
/// [`Digits::value`] is past every year core holds (D30), and is none.
fn digits(text: &str) -> Option<Digits> {
    let number: String = text.chars().map(ascii).collect();
    let width = number.len();
    let all = text.chars().all(|c| class(c) == Class::Digit);
    let value = number.parse().ok().filter(|_| all)?;
    Some(Digits { value, width })
}

/// The one place text is read as EDTF (N18).
///
/// It is tried as typed, then folded: the language's lookalike letters read
/// as the EDTF letters they stand for, and ASCII letters upper-cased. Last, it
/// is tried as a year with a hyphen for each unknown digit (N2).
fn read_edtf(text: &str, lang: &Lang) -> Option<(Edtf, Form)> {
    let typed: String = text.chars().map(ascii).collect();
    if let Ok(value) = Edtf::parse(&typed) {
        return Some((value, Form::Typed));
    }
    let folded: String = typed.chars().map(|c| lang.edtf_letter(c)).collect();
    if let Ok(value) = Edtf::parse(&folded) {
        return Some((value, Form::Folded));
    }
    hyphenated_year(&typed).filter(|(_, rest)| rest.chars().all(is_symbol))?;
    Some((Edtf::parse(&typed.replace('-', "X")).ok()?, Form::Hyphens))
}

/// How many digits a year has in EDTF, known or not.
const YEAR_WIDTH: usize = 4;

/// The year of four places that `text` starts with, digits first and a hyphen
/// for each digit that is not known ("18--"), and what follows it (N2). A mark
/// may stand before it, as before a year of EDTF ("~18--").
///
/// A number or a letter after the hyphens leaves the last of them a range
/// sign: "185-190 BC" has no such year.
fn hyphenated_year(text: &str) -> Option<(&str, &str)> {
    let (_, after_marks) = cut_while(text, is_symbol);
    let (known, from) = cut_while(after_marks, |c| class(c) == Class::Digit);
    let unknown = YEAR_WIDTH
        .checked_sub(digits(known)?.width)
        .filter(|&count| count > 0)?;
    let hyphens = from.chars().take(unknown).take_while(|&c| is_hyphen(c));
    let width: usize = hyphens.clone().map(char::len_utf8).sum();
    let (year, rest) =
        text.split_at_checked(text.len().checked_sub(from.len())?.checked_add(width)?)?;
    let ends = rest
        .chars()
        .next()
        .is_none_or(|c| is_hyphen(c) || is_symbol(c) || class(c) == Class::Open);
    (hyphens.count() == unknown && ends).then_some((year, rest))
}

/// Whether `text`, without one symbol before it and one after it, is
/// `NNNN-NN` with a sub-year code 21 to 41 that is also an elided end year
/// ("1914-21", "1914-21?", "~1914-21").
///
/// It is no EDTF token: the range grammar reads its hyphen, and gives both
/// readings where a span may stand (N13).
fn collides(text: &str) -> bool {
    let led = text.strip_prefix(is_symbol).unwrap_or(text);
    let code = last_mark(led).map_or(led, |(before, _, _)| before);
    let (year, rest) = cut_while(code, |c| !is_hyphen(c));
    let Some((start, end)) = digits(year).zip(rest.strip_prefix(is_hyphen).and_then(digits)) else {
        return false;
    };
    start.width == 4 && (21..=41).contains(&end.value) && elided_end(start.value, end).is_some()
}

/// The most hyphens in one date: its sign, and one on each side of its
/// month.
const DATE_HYPHENS: usize = 3;

/// `text` cut at each hyphen that can end one date, then at its own end:
/// the pieces a date unit or a table word with a hyphen may be, shortest
/// first, each with what follows it.
fn heads(text: &str) -> impl DoubleEndedIterator<Item = (&str, &str)> {
    let mut ends: Vec<usize> = text
        .char_indices()
        .filter(|&(_, c)| is_hyphen(c))
        .map(|(at, _)| at)
        .take(DATE_HYPHENS.saturating_add(1))
        .collect();
    if ends.len() <= DATE_HYPHENS {
        ends.push(text.len());
    }
    ends.into_iter().map(|end| text.split_at(end))
}

// ---------------------------------------------------------------------------
// The lexer

/// `input` as tokens, by the tables of `lang`.
pub(crate) fn lex<'text>(input: &'text str, lang: &Lang) -> Vec<Token<'text>> {
    let mut lexer = Lexer {
        lang,
        tokens: Vec::new(),
    };
    let mut rest = input;
    while !rest.is_empty() {
        let (space, after_space) = cut_while(rest, |c| class(c) == Class::Space);
        let (run, after_run) = cut_while(after_space, |c| {
            !matches!(class(c), Class::Space | Class::Dash | Class::Semicolon)
        });
        let (dashes, after_dashes) = cut_while(after_run, |c| class(c) == Class::Dash);
        let (semicolons, after_semicolons) =
            cut_while(after_dashes, |c| class(c) == Class::Semicolon);
        lexer.push(Kind::Space, space);
        lexer.run(run);
        lexer.apart(&Kind::Hyphen { sign: None }, dashes);
        lexer.apart(&Kind::Semicolon, semicolons);
        rest = after_semicolons;
    }
    let phrased = join(input, lexer.tokens, |before, from| {
        phrase_at(before.last(), from, lang).map(|(row, len)| (Kind::Phrase(row), len))
    });
    let grouped = join(input, phrased, |before, from| {
        grouped_at(before, from, lang)
    });
    let cut = cut_codes(grouped, lang);
    let dated = join(input, cut, |before, from| year_at(before, from, lang));
    let named = join(input, dated, |before, from| {
        named_year_at(before.last(), from, lang)
    });
    let timed = join(input, named, |_, from| time_at(from, lang));
    let mut tokens = join(input, timed, |before, from| doubt_at(before, from, lang));
    mark_signs(&mut tokens, lang);
    tokens
}

/// Mark each hyphen of `tokens` that can be a year's sign as one ([`sign_at`]).
fn mark_signs(tokens: &mut [Token<'_>], lang: &Lang) {
    for at in 0..tokens.len() {
        if let Some(sign) = sign_at(tokens, at, lang) {
            if let Some(hyphen) = tokens.get_mut(at) {
                hyphen.kind = Kind::Hyphen { sign: Some(sign) };
            }
        }
    }
}

/// The tokens read so far.
struct Lexer<'text, 'lang> {
    /// The tables read from.
    lang: &'lang Lang,
    /// The tokens, left to right.
    tokens: Vec<Token<'text>>,
}

impl<'text> Lexer<'text, '_> {
    /// Add a token, unless its text is empty.
    fn push(&mut self, kind: Kind, typed: &'text str) {
        if !typed.is_empty() {
            self.tokens.push(Token::new(kind, typed));
        }
    }

    /// Add each character of `separators` as a word of its own, a `kind`: the
    /// tokens of " - ", its spaces empty.
    fn apart(&mut self, kind: &Kind, separators: &'text str) {
        for separator in separators.split_inclusive(|_| true) {
            self.tokens.extend([
                Token::new(Kind::Space, ""),
                Token::new(kind.clone(), separator),
                Token::new(Kind::Space, ""),
            ]);
        }
    }

    /// Add the before/after phrase that is written onto what follows it in
    /// `run` ("pre-1850") as a word of its own, the space after it empty (N8),
    /// and give what follows. Symbols may stand before it, as before any word.
    fn attached_phrase(&mut self, run: &'text str) -> &'text str {
        let (marks, text) = cut_while(run, is_symbol);
        let phrases = self.lang.open_phrases.iter();
        let operand = phrases
            .filter_map(|(row, _)| match row {
                [word] if word.ends_with('-') => after(text, word),
                _ => None,
            })
            .find(|rest| !rest.is_empty());
        let Some((phrase, rest)) = operand.and_then(|rest| Some((text.strip_suffix(rest)?, rest)))
        else {
            return run;
        };
        self.symbols(split_marks(marks).1);
        self.tokens
            .extend([Token::new(Kind::Word, phrase), Token::new(Kind::Space, "")]);
        rest
    }

    /// Read the text between two spaces, typographic dashes or semicolons.
    ///
    /// A set, a range or a datetime is one token, its commas and hyphens its
    /// own (N18); any other comma separates words.
    fn run(&mut self, typed: &'text str) {
        let run = self.attached_phrase(typed);
        if matches!(
            read_edtf(run, self.lang),
            Some((Edtf::Set(_) | Edtf::Range(_) | Edtf::DateTime(_), _))
        ) {
            let first = self.tokens.len();
            self.push(
                Kind::Date {
                    signed: false,
                    fields: None,
                },
                run,
            );
            self.write(run, first);
            return;
        }
        let mut rest = run;
        while !rest.is_empty() {
            let (word, after_word) = cut_while(rest, |c| class(c) != Class::Comma);
            self.word(word);
            let (comma, after_comma) = cut_while(after_word, |c| class(c) == Class::Comma);
            self.push(Kind::Comma, comma);
            rest = after_comma;
        }
    }

    /// Read one word: the texts that its solidi separate.
    fn word(&mut self, word: &'text str) {
        let mut rest = word;
        for at in self.separating_solidi(word) {
            let taken = word.len().saturating_sub(rest.len());
            let (part, from) = rest.split_at(at.saturating_sub(taken));
            let (solidus, after_solidus) = cut_while(from, is_solidus);
            self.joined(part);
            self.push(Kind::Solidus, solidus);
            rest = after_solidus;
        }
        self.joined(rest);
    }

    /// Where each solidus of `word` stands that separates two items ("19th/20th",
    /// "1985-04/june"), the first of several in a row.
    ///
    /// One inside EDTF or an all-numeric date is part of it, unless a number
    /// suffix follows the last number, as in "1985/4-й". One between two dates
    /// of EDTF is not, though the two are no interval ("1985-04/1980-05").
    fn separating_solidi(&self, word: &'text str) -> Vec<usize> {
        let bare = |text: &'text str| {
            let marked = text.trim_start_matches(is_symbol);
            let number = self.prefix(marked).map_or(marked, |(_, number)| number);
            unmarked(number)
        };
        if !word.contains(is_solidus) || read_edtf(bare(word), self.lang).is_some() {
            return Vec::new();
        }
        let is_date = |text| matches!(read_edtf(text, self.lang), Some((Edtf::Date(_), _)));
        if let [(at, _)] = *word.match_indices(is_solidus).take(2).collect::<Vec<_>>() {
            let (left, from) = word.split_at(at);
            let right = from.strip_prefix(is_solidus).unwrap_or_default();
            if is_date(bare(left)) && is_date(bare(right)) {
                return vec![at];
            }
        }
        let mut found = Vec::new();
        let mut from = 0_usize;
        // What stands between two hyphens, each with the hyphen after it.
        for run in word.split_inclusive(is_hyphen) {
            let text = run.trim_end_matches(is_hyphen);
            let after_text = word.get(from.saturating_add(text.len())..);
            let suffixed = self.opens_suffix(after_text.unwrap_or_default());
            if suffixed || !is_numeric_date(bare(text)) {
                let firsts = text.match_indices(is_solidus).filter(|&(at, _)| {
                    !text
                        .get(..at)
                        .is_some_and(|left| left.ends_with(is_solidus))
                });
                found.extend(firsts.map(|(at, _)| from.saturating_add(at)));
            }
            from = from.saturating_add(run.len());
        }
        found
    }

    /// Read a text that no solidus separates: its pieces and the hyphens
    /// between them.
    fn joined(&mut self, word: &'text str) {
        let first = self.tokens.len();
        let mut rest = self.piece(word);
        while let Some(hyphen) = rest.chars().next() {
            let (typed, after_hyphen) = rest.split_at(hyphen.len_utf8());
            self.push(Kind::Hyphen { sign: None }, typed);
            rest = self.piece(after_hyphen);
        }
        self.write(word, first);
    }

    /// Read what `text` starts with, up to a hyphen that may separate a
    /// range or the end. What is left is empty or starts with that hyphen.
    fn piece(&mut self, text: &'text str) -> &'text str {
        // A symbol before a colliding code is EDTF's own mark on the year, so
        // it stays in the year's token (N13).
        let (leading, marked) = if collides(text) {
            ("", text)
        } else {
            cut_while(text, is_symbol)
        };
        self.symbols(split_marks(leading).1);
        let (prefix, number) = self.prefix(marked).unwrap_or(("", marked));
        self.push(Kind::Prefix, prefix);
        let found = heads(number).rfind(|&(unit, rest)| self.is_unit(unit, rest));
        if let Some((unit, rest)) = found {
            let (date, marks) = split_marks(unit);
            let unsigned = date.strip_prefix(is_hyphen);
            let fields = unsigned
                .unwrap_or(date)
                .split(is_hyphen)
                .map(digits)
                .collect();
            let signed = unsigned.is_some();
            self.push(Kind::Date { signed, fields }, date);
            self.symbols(marks);
            return rest;
        }
        // A hyphen inside a suffix or a table word ("11-й", "twenty-first")
        // is part of it.
        let (piece, rest) = heads(number)
            .rfind(|&(head, _)| {
                let core = unmarked(head);
                self.numeral(core).is_some() || self.lettered(core).is_some()
            })
            .or_else(|| heads(number).next())
            .unwrap_or((number, ""));
        let (core, marks) = split_marks(piece);
        self.core(core);
        self.symbols(marks);
        rest
    }

    /// Add `marks`, which a piece starts or ends with.
    fn symbols(&mut self, marks: Vec<(&'text str, Qualifier)>) {
        for (mark, qualifier) in marks {
            self.push(Kind::Symbol(qualifier), mark);
        }
    }

    /// Read a piece without its symbols: one token, or an ordinal and the
    /// letter written onto it.
    fn core(&mut self, core: &'text str) {
        let whole = self
            .numeral(core)
            .or_else(|| {
                read_edtf(core, self.lang).map(|_| Kind::Date {
                    signed: false,
                    fields: None,
                })
            })
            .or_else(|| numeric(core))
            .or_else(|| is_clock(core).then(|| Kind::Time(time_of(core, ""))));
        if let (None, Some((ordinal, kind, letter))) = (&whole, self.lettered(core)) {
            self.push(kind, ordinal);
            self.push(Kind::Word, letter);
        } else {
            self.push(whole.unwrap_or(Kind::Word), core);
        }
    }

    /// The approximate prefix written onto a number that `text` starts with
    /// ("c.1860"), and what follows it.
    fn prefix(&self, text: &'text str) -> Option<(&'text str, &'text str)> {
        let number = self
            .lang
            .approx_attached
            .iter()
            .filter_map(|prefix| after(text, prefix))
            .find(|rest| rest.starts_with(|c| class(c) == Class::Digit))?;
        Some((text.strip_suffix(number)?, number))
    }

    /// Whether `unit`, its trailing symbols aside, is a date unit (N4).
    ///
    /// Core reads it as one date with a month, season or sub-year code. It
    /// never ends at a hyphen that opens a number suffix, or that stands for an
    /// unknown digit of a year: "1018-10--" is 1018 to 10XX.
    fn is_unit(&self, unit: &str, rest: &str) -> bool {
        let date = unmarked(unit);
        let last = date.rsplit(is_hyphen).next().unwrap_or_default();
        date.contains(is_hyphen)
            && !self.opens_suffix(rest)
            && hyphenated_year(&[last, rest].concat()).is_none()
            && !collides(date)
            && matches!(
                read_edtf(date, self.lang),
                Some((Edtf::Date(value), _)) if value.month().is_some()
            )
    }

    /// Whether `rest` starts with one of the language's hyphen suffixes
    /// ("-й" in "11-й", "-е" in "1980-е"), whole. That hyphen binds the
    /// number before it.
    fn opens_suffix(&self, rest: &str) -> bool {
        self.lang
            .ordinal_suffixes
            .iter()
            .chain(self.lang.decade_suffixes)
            .filter(|suffix| suffix.starts_with(is_hyphen))
            .filter_map(|suffix| after(rest, suffix))
            .any(|end| end.is_empty() || end.starts_with(|c| is_hyphen(c) || opens_mark(c)))
    }

    /// `text` as a number with or without a suffix, or as an ordinal word.
    fn numeral(&self, text: &str) -> Option<Kind> {
        self.number(text).or_else(|| {
            let ordinals = self.lang.ordinal_words;
            ordinals
                .iter()
                .any(|&(word, _)| is(text, word))
                .then_some(Kind::Word)
        })
    }

    /// `text` as a number: digits, and a suffix of the tables. An
    /// apostrophe may open a decade ("'80s").
    fn number(&self, text: &str) -> Option<Kind> {
        let shortened = text.strip_prefix(|c| class(c) == Class::Apostrophe);
        let (number, rest) = cut_while(shortened.unwrap_or(text), |c| class(c) == Class::Digit);
        let held = |suffixes: &[&str]| suffixes.iter().any(|suffix| is(rest, suffix));
        let suffix = Suffix {
            ordinal: shortened.is_none() && held(self.lang.ordinal_suffixes),
            decade: held(self.lang.decade_suffixes),
        };
        let suffixed = suffix.ordinal || suffix.decade;
        let plain = shortened.is_none() && rest.is_empty();
        (suffixed || plain).then_some(Kind::Number {
            digits: digits(number)?,
            suffix: suffixed.then_some(suffix),
        })
    }

    /// `text` as an ordinal with a one-letter century word written onto it
    /// ("19c", "XIXв."): the ordinal, its kind and the letter.
    fn lettered(&self, text: &'text str) -> Option<(&'text str, Kind, &'text str)> {
        let bare = text.trim_end_matches(|c| class(c) == Class::Stop);
        let ordinal = self
            .lang
            .century_words
            .iter()
            .filter(|word| word.chars().count() == 1)
            .find_map(|letter| before(bare, letter))?;
        let kind = self
            .numeral(ordinal)
            .or_else(|| self.is_roman(ordinal).then_some(Kind::Word))?;
        Some((ordinal, kind, text.strip_prefix(ordinal)?))
    }

    /// Whether `text` is a Roman numeral the language reads (N15).
    fn is_roman(&self, text: &str) -> bool {
        let folded: String = text.chars().flat_map(fold).collect();
        self.lang.roman_numeral(&folded).is_some()
    }

    /// Record every EDTF text in `word`, whose tokens start at `first`.
    ///
    /// One may begin where an arm may start to read: at the word's start or
    /// after a hyphen, and after each symbol or approximate prefix there.
    fn write(&mut self, word: &'text str, first: usize) {
        let tokens = self.tokens.get(first..).unwrap_or_default();
        let mut found = Vec::with_capacity(tokens.len());
        let mut rest = word;
        // Whether a text that begins here may be the whole word, where one may
        // begin at all.
        let mut opens = Some(true);
        for (at, token) in tokens.iter().enumerate() {
            let from = tokens.get(at..).unwrap_or_default();
            let texts = opens.map(|whole| written(rest, from, whole, self.lang));
            found.push((rest, texts.unwrap_or_default()));
            rest = rest.strip_prefix(token.typed).unwrap_or_default();
            if token.is_hyphen() {
                opens = Some(false);
            } else if !matches!(token.kind, Kind::Prefix | Kind::Symbol(_)) {
                opens = None;
            }
        }
        for (token, (from_it, texts)) in self.tokens.iter_mut().skip(first).zip(found) {
            token.rest_of_word = from_it;
            token.written = texts;
        }
    }
}

/// Every EDTF text that begins at the first of `tokens`, which are `text`
/// and end a word.
///
/// A text ends where an arm may cut: before a hyphen or at the word's end,
/// with its trailing symbols or without them. A date that is no unit holds
/// one hyphen token at most, its sign ("-0044", "Y-17000"), so two ends are
/// enough; a `whole` word may be an interval, which holds more, and a year may
/// have a hyphen for each unknown digit ([`hyphenated_year`]).
fn written(text: &str, tokens: &[Token<'_>], whole: bool, lang: &Lang) -> Vec<Written> {
    let len = tokens.len();
    let hyphens = tokens
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, token)| token.is_hyphen())
        .map(|(at, _)| at);
    let mut ends: Vec<usize> = hyphens.chain(iter::once(len)).take(2).collect();
    // Its digits are one token, and each of its hyphens and marks is one.
    let open_year = hyphenated_year(text).map(|(year, _)| {
        let signs = year.chars().filter(|&c| is_hyphen(c) || is_symbol(c));
        let end = signs.count().saturating_add(1);
        let after_year = tokens.iter().skip(end);
        let marks = after_year.take_while(|token| matches!(token.kind, Kind::Symbol(_)));
        marks.count().saturating_add(end)
    });
    for end in [whole.then_some(len), open_year].into_iter().flatten() {
        if !ends.contains(&end) {
            ends.push(end);
        }
    }
    let read = |count: usize| {
        let width = tokens
            .iter()
            .take(count)
            .map(|token| token.typed.len())
            .sum();
        let (edtf, _) = text.split_at_checked(width)?;
        let (value, form) = read_edtf(edtf, lang).filter(|_| !collides(edtf))?;
        Some(Written {
            len: count,
            value,
            form,
        })
    };
    ends.into_iter()
        .filter_map(|end| tokens.get(..end))
        .flat_map(|held| {
            let symbols = held
                .iter()
                .rev()
                .take_while(|token| matches!(token.kind, Kind::Symbol(_)))
                .count();
            // EDTF ends with one symbol at most ("1984?").
            let bare = held.len().saturating_sub(symbols);
            [Some(bare), (symbols > 0).then_some(bare.saturating_add(1))]
        })
        .flatten()
        .filter_map(read)
        .collect()
}

/// Whether `text` is an all-numeric date with solidi (N5): three numbers, or a
/// month number and a year of four digits in either order.
fn is_numeric_date(text: &str) -> bool {
    let Some(Kind::Numeric { fields }) = numeric(text) else {
        return false;
    };
    let is_month = |field: Digits| month_of(field).is_some();
    match *fields.as_slice() {
        [first, second] => {
            first.width == 4 && is_month(second) || second.width == 4 && is_month(first)
        }
        _ => true,
    }
}

/// `text` as a numeric date: two or three numbers separated by one of `/`
/// and `.`.
fn numeric(text: &str) -> Option<Kind> {
    [Class::Solidus, Class::Stop]
        .into_iter()
        .find_map(|separator| {
            let fields: Vec<Digits> = text
                .split(|c| class(c) == separator)
                .map(digits)
                .collect::<Option<_>>()?;
            matches!(fields.len(), 2 | 3).then_some(Kind::Numeric { fields })
        })
}

/// Whether `text` is `fields` numbers of two digits with a colon between
/// them.
fn is_two_digit(text: &str, fields: usize) -> bool {
    let width = |field| digits(field).map(|number| number.width);
    let mut written = text.split(|c| class(c) == Class::Colon);
    written
        .by_ref()
        .take(fields)
        .filter_map(width)
        .eq(iter::repeat_n(2, fields))
        && written.next().is_none()
}

/// Whether `text` is written as a complete time of day is: "23:20:30".
fn is_clock(text: &str) -> bool {
    is_two_digit(text, 3)
}

/// The time of day that `clock` is at `shift` from UTC, both as EDTF writes
/// them, or `None` where core refuses it.
///
/// Core reads a time within a date alone, so it is given one of a day. Which
/// day makes no difference to a time.
fn time_of(clock: &str, shift: &str) -> Option<Time> {
    let text: String = clock.chars().chain(shift.chars()).map(ascii).collect();
    match Edtf::parse(&format!("2000-01-01T{text}")) {
        Ok(Edtf::DateTime(read)) => Some(read.time()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tokens of several words

/// `tokens` with every run that `run_at` finds made one token.
///
/// `run_at` is given the tokens before a place and those from it on. It says
/// what the run that starts there is and how many tokens it takes.
fn join<'text>(
    input: &'text str,
    tokens: Vec<Token<'text>>,
    run_at: impl Fn(&[Token<'text>], &[Token<'text>]) -> Option<(Kind, usize)>,
) -> Vec<Token<'text>> {
    let mut joined: Vec<Token<'text>> = Vec::with_capacity(tokens.len());
    let mut rest = tokens.into_iter();
    let mut at = 0_usize;
    loop {
        let next = match run_at(&joined, rest.as_slice()) {
            Some((kind, len)) => {
                end_written(&mut joined);
                let width = rest.by_ref().take(len).map(|token| token.typed.len()).sum();
                input
                    .split_at_checked(at)
                    .and_then(|(_, from)| from.split_at_checked(width))
                    .map(|(typed, _)| Token::new(kind, typed))
            }
            None => rest.next(),
        };
        let Some(token) = next else {
            return joined;
        };
        at = at.saturating_add(token.typed.len());
        joined.push(token);
    }
}

/// The number that `tokens` start with, where a comma stands between each two
/// of its groups of three digits and its language writes it so, and how many
/// tokens it takes (N3).
///
/// It is a word of its own, or follows a hyphen, a symbol or an approximate
/// prefix. Of numbers that commas join, all are its groups or none is.
fn grouped_at(before: &[Token<'_>], tokens: &[Token<'_>], lang: &Lang) -> Option<(Kind, usize)> {
    let starts = match before {
        [.., number, comma] if comma.typed == "," => number.number().is_none(),
        [.., last] => starts_word(Some(last)) || last.kind == Kind::Prefix,
        [] => true,
    };
    let (first, mut rest) = tokens.split_first()?;
    let first_group = first
        .whole_number()
        .filter(|group| group.width <= 3 && !first.folded.starts_with('0'));
    let mut number = first_group.filter(|_| lang.groups_digits && starts)?;
    while let [comma, next, after_next @ ..] = rest {
        let Some(group) = next.whole_number().filter(|_| comma.typed == ",") else {
            break;
        };
        number = Digits {
            value: number
                .value
                .checked_mul(1000)?
                .checked_add(group.value)
                .filter(|_| group.width == 3)?,
            width: number.width.checked_add(group.width)?,
        };
        rest = after_next;
    }
    let len = tokens.len().checked_sub(rest.len())?;
    let read_apart = len == 3 && day_num(first).is_some() && ends_with_month(before, lang);
    (len > 1 && ends_word(rest) && !read_apart).then_some((Kind::Grouped(number), len))
}

/// Whether a comma or a semicolon stands beside the token at `at`, before it or
/// after it, with a blank between or none (N14). A mark there is the date's.
pub(crate) fn is_beside_comma(tokens: &[Token<'_>], at: usize) -> bool {
    let apart = |token: &&Token<'_>| !matches!(token.kind, Kind::Space | Kind::Symbol(_));
    let before = tokens.iter().take(at).rev().find(apart);
    let after = tokens.iter().skip(at.saturating_add(1)).find(apart);
    before.into_iter().chain(after).any(Token::may_part)
}

/// Whether the token at `at` parts two items of a list (N14): a semicolon, or a
/// comma that is no number's.
///
/// A comma that touches the number on each side is a number's where a group of
/// three digits follows it, whether or not that number is well written:
/// "1000,000" is no list of two years, and "1984,1986" is one (N3).
pub(crate) fn parts_at(tokens: &[Token<'_>], at: usize, lang: &Lang) -> bool {
    let is_number = |token: &Token<'_>| token.whole_number().is_some();
    let groups = at
        .checked_sub(1)
        .and_then(|from| tokens.get(from..))
        .is_some_and(|from| {
            matches!(from, [number, comma, group, ..]
            if comma.typed == "," && is_number(number)
                && group.whole_number().is_some_and(|digits| digits.width == 3))
        });
    tokens.get(at).is_some_and(Token::may_part) && !(lang.groups_digits && groups)
}

/// Whether `tokens` end with the name of a month that has no day before it, so
/// that the number after them is its day: "June 12,500" is a day and a year.
fn ends_with_month(tokens: &[Token<'_>], lang: &Lang) -> bool {
    let mut back = tokens.iter().rev().filter(|token| !token.is_blank());
    let month = back
        .next()
        .and_then(|token| table_value(token, lang.months));
    month.is_some() && back.next().and_then(day_num).is_none()
}

/// Whether `tokens` end with a year and the name of a month after it, so that
/// the number after them is the day of both: "500 June 12".
fn ends_with_year_and_month(tokens: &[Token<'_>], lang: &Lang) -> bool {
    last_word(tokens).is_some_and(|(before, month)| {
        table_value(month, lang.months).is_some() && before.last().is_some_and(Token::exceeds_day)
    })
}

/// The language's word for a year that `tokens` start with and the number of
/// more than four digits after it, as one token, and how many tokens that
/// takes (N3).
///
/// A number with an era beside it is a year's token already.
fn named_year_at(
    before: Option<&Token<'_>>,
    tokens: &[Token<'_>],
    lang: &Lang,
) -> Option<(Kind, usize)> {
    let (word, rest) = tokens.split_first()?;
    let is_year = |&(name, unit): &(&str, Unit)| unit == Unit::Year && word.heading() == name;
    let named = before.is_none_or(Token::is_cut) && lang.units.iter().any(is_year);
    let (number, after_number) = after_blanks(rest).split_first().filter(|_| named)?;
    let digits = number.long_number()?;
    let len = tokens.len().checked_sub(after_number.len())?;
    ends_word(after_number).then_some((Kind::NamedYear(digits), len))
}

/// `tokens` with every sub-year code that an era follows cut from its year.
///
/// "1985-30" is a date of EDTF alone: in prose its second number is no month,
/// so in "1985-30 BC" it is a year, and the hyphen a range's (N20). A range
/// has no code to mark, so the symbol is cut from "~1914-21 BC" too.
fn cut_codes<'text>(tokens: Vec<Token<'text>>, lang: &Lang) -> Vec<Token<'text>> {
    let mut lexer = Lexer {
        lang,
        tokens: Vec::with_capacity(tokens.len()),
    };
    let mut rest = tokens.into_iter();
    while let Some(token) = rest.next() {
        let coded = token.year_and_code();
        if let Some([year, hyphen, code]) =
            coded.filter(|_| following_era(rest.as_slice(), lang).is_some())
        {
            end_written(&mut lexer.tokens);
            lexer.word(year);
            lexer.push(Kind::Hyphen { sign: None }, hyphen);
            lexer.word(code);
        } else if token.code_mark().is_some()
            && matches!(rest.as_slice(), [_, _, later @ ..] if following_era(later, lang).is_some())
        {
            end_written(&mut lexer.tokens);
            lexer.word(token.typed);
        } else {
            lexer.tokens.push(token);
        }
    }
    lexer.tokens
}

/// `item`, which has no era, with an era written after it: its tokens as
/// [`lex`] cuts the longer text, where the last year and the era are one.
pub(crate) fn before_era<'text>(item: &[Token<'text>], bc: bool, lang: &Lang) -> Vec<Token<'text>> {
    let row = lang.eras.iter().find(|(_, era)| era.bc == bc);
    let era = row.map(|&(words, _)| Token::new(Kind::Phrase(words), ""));
    let mut tokens = item.to_vec();
    tokens.push(Token::new(Kind::Space, ""));
    tokens.extend(era);
    let mut cut = cut_codes(tokens, lang);
    join_eras(&mut cut, lang);
    cut
}

/// Make one token of each year of `tokens` and the era beside it, as [`lex`]
/// does.
fn join_eras(tokens: &mut Vec<Token<'_>>, lang: &Lang) {
    let mut from = 0;
    while let Some((before, rest)) = tokens.split_at_checked(from) {
        let dated = year_at(before, rest, lang).and_then(|(kind, len)| {
            // The text is the year's: that of an era would be read as one.
            let year = rest.iter().find(|token| token.fields().is_some())?;
            Some((Token::new(kind, year.typed), len))
        });
        if let Some((year, len)) = dated {
            let after_era = tokens.split_off(from.saturating_add(len));
            tokens.truncate(from);
            end_written(tokens);
            tokens.push(year);
            tokens.extend(after_era);
        }
        from = from.saturating_add(1);
    }
}

/// Drop every EDTF text of the last word of `tokens` that runs on past them.
///
/// What follows is no longer the token the text was read with: "-0044 BC" is
/// not the year `-0044`.
fn end_written(tokens: &mut [Token<'_>]) {
    let word = tokens
        .iter_mut()
        .rev()
        .take_while(|token| !token.is_blank());
    for (held, token) in (1_usize..).zip(word) {
        token.written.retain(|text| text.len <= held);
    }
}

/// The year that `tokens` start with and the era written beside it, as one
/// token, and how many tokens that takes (N3).
///
/// The era stands after its year, past any year marker ("44 г. до н. э."),
/// and after a date in digits alone as after a year. Where its row says so it
/// may stand before a year instead, which is then a word of its own: what
/// follows it in "AD 12/04/1985" is a day. Between two numbers it is the
/// second's: "March 15, AD 44". A day is no year where the year opens its date:
/// the era of "500 June 12 BC" is that of 500.
fn year_at(before: &[Token<'_>], tokens: &[Token<'_>], lang: &Lang) -> Option<(Kind, usize)> {
    let (first, rest) = tokens.split_first()?;
    if let Some(era) = era_of(first, lang).filter(|_| starts_word(before.last())) {
        let (year, after_year) = led_year(era, rest)?;
        return Some((year, tokens.len().checked_sub(after_year.len())?));
    }
    if day_num(first).is_some() && ends_with_year_and_month(before, lang) {
        return None;
    }
    let (era, after_era) = following_era(rest, lang)?;
    let len = tokens.len().checked_sub(after_era.len())?;
    Some((first.in_era(era.bc)?, len))
}

/// The time of day that `tokens` start with and the UTC after it, as one
/// token, and how many tokens that takes (N21).
///
/// UTC is a word of its own, alone or with a shift of hours, or of hours and
/// minutes, written onto it: "UTC", "UTC+04", "UTC-05:00". Any hyphen of the
/// repertoire is the shift's minus sign.
fn time_at(tokens: &[Token<'_>], lang: &Lang) -> Option<(Kind, usize)> {
    let (clock, rest) = tokens.split_first()?;
    if !matches!(clock.kind, Kind::Time(_)) || !rest.first().is_some_and(Token::is_blank) {
        return None;
    }
    let zone = after_blanks(rest);
    let word = zone
        .iter()
        .take_while(|token| !token.is_blank() && !matches!(token.kind, Kind::Symbol(_)));
    let len = word.clone().count();
    let typed: String = word.map(|token| token.typed).collect();
    let shift = lang.utc_words.iter().find_map(|utc| after(&typed, utc))?;
    let written = match shift.strip_prefix(|c| c == '+' || is_hyphen(c)) {
        Some(offset) if is_two_digit(offset, 1) || is_two_digit(offset, 2) => shift,
        None if shift.is_empty() => "Z",
        _ => return None,
    };
    let taken = tokens.len().checked_sub(zone.len())?.checked_add(len)?;
    Some((Kind::Time(time_of(clock.typed, written)), taken))
}

/// The clause that `tokens` start with, as one token, and how many tokens that
/// takes, where it follows a date and a comma (N10).
///
/// It is "the", the parts it is about, joined by "and", and what is said of
/// them. Elsewhere those words are an expression's own: "before, the year
/// uncertain 1985" is a qualifier and its year.
fn doubt_at(before: &[Token<'_>], tokens: &[Token<'_>], lang: &Lang) -> Option<(Kind, usize)> {
    let (article, mut rest) = whole_word(tokens)?;
    if !lang.articles.contains(&article.word()) || !follows_date(before, lang) {
        return None;
    }
    let mut parts = Vec::new();
    loop {
        let (unit, after_unit) = whole_word(after_blanks(rest))?;
        parts.push(table_value(unit, lang.units)?);
        let (next, after_next) = whole_word(after_blanks(after_unit))?;
        if let Some(qualifier) = next.meaning(lang.doubts, Stops::EndIgnored) {
            let len = tokens.len().checked_sub(after_next.len())?;
            return Some((Kind::Doubt { parts, qualifier }, len));
        }
        lang.and_words.contains(&next.word()).then_some(())?;
        rest = after_next;
    }
}

/// The word of one token that `tokens` start with, and what follows it.
fn whole_word<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> Option<(&'list Token<'text>, &'list [Token<'text>])> {
    tokens.split_first().filter(|(_, rest)| ends_word(rest))
}

/// Whether `before` ends with a comma after a token that can end a date: one
/// with a number, the last hyphen of a year with unknown digits, the name of a
/// month or of a part of a year, or what is already said of a date. EDTF's own
/// mark may follow the date ("2004-06-11~").
fn follows_date(before: &[Token<'_>], lang: &Lang) -> bool {
    let apart = |token: &Token<'_>| token.is_blank() || matches!(token.kind, Kind::Symbol(_));
    let Some(at) = before.iter().rposition(|token| !apart(token)) else {
        return false;
    };
    let (date, blanks) = before.split_at(at.saturating_add(1));
    blanks.iter().any(|token| token.kind == Kind::Comma)
        && date.last().is_some_and(|last| {
            matches!(
                last.kind,
                Kind::Number {
                    digits: _,
                    suffix: _
                } | Kind::Date {
                    signed: _,
                    fields: _
                } | Kind::Numeric { fields: _ }
                    | Kind::InEra {
                        fields: _,
                        bc: _,
                        leads: _
                    }
                    | Kind::Doubt {
                        parts: _,
                        qualifier: _
                    }
            ) || table_value(last, lang.months).is_some()
                || grouping(last, lang).is_some()
                || ends_with_hyphenated_year(date)
        })
}

/// The era that stands at the start of `rest`, past any year marker, and what
/// follows it: an era that leads the year after it is that year's.
fn following_era<'list, 'text>(
    mut rest: &'list [Token<'text>],
    lang: &Lang,
) -> Option<(Era, &'list [Token<'text>])> {
    loop {
        let (word, after_word) = after_blanks(rest).split_first()?;
        if let Some(era) = era_of(word, lang).filter(|_| ends_word(after_word)) {
            return led_year(era, after_word)
                .is_none()
                .then_some((era, after_word));
        }
        if !lang.noise_trailing.contains(&word.word()) {
            return None;
        }
        rest = after_word;
    }
}

/// The year that `era` leads, where `rest` follows it, with that era, and what
/// follows the year.
fn led_year<'list, 'text>(
    era: Era,
    rest: &'list [Token<'text>],
) -> Option<(Kind, &'list [Token<'text>])> {
    let (year, after_year) = after_blanks(rest).split_first().filter(|_| era.leads)?;
    let kind = Kind::InEra {
        fields: vec![year.whole_number()?],
        bc: era.bc,
        leads: true,
    };
    Some((kind, after_year))
}

/// The era `token` names, if it is a row of the language's table.
pub(crate) fn era_of(token: &Token<'_>, lang: &Lang) -> Option<Era> {
    token.meaning(lang.eras, Stops::Ignored)
}

/// Whether a word ends where `rest` follows it: at a cut, at a mark or at the
/// end.
fn ends_word(rest: &[Token<'_>]) -> bool {
    rest.first()
        .is_none_or(|next| next.is_cut() || matches!(next.kind, Kind::Symbol(_)))
}

/// Whether a word of a table starts where `before` precedes it: at a cut, at
/// the start, or after a symbol, which only a cut follows where it ends a word.
fn starts_word(before: Option<&Token<'_>>) -> bool {
    before.is_none_or(|token| token.is_cut() || matches!(token.kind, Kind::Symbol(_)))
}

/// How the hyphen at `at` is the sign of the year after it, where it can
/// be: a year of four digits touches it, alone or as the first field of a
/// numeric date (N4). A year with an era takes no sign: the era says which
/// side of year one it is on (N3). A symbol before the hyphen is the signed
/// year's where nothing is before the symbol ("~-0500 June").
fn sign_at(tokens: &[Token<'_>], at: usize, lang: &Lang) -> Option<Sign> {
    let (before, from) = tokens.split_at_checked(at)?;
    from.first().filter(|token| token.is_hyphen())?;
    let next = from.get(1)?;
    let year = if let Kind::Numeric { fields } = &next.kind {
        *fields.first()?
    } else if let Some((digits, None)) = next.number() {
        digits
    } else {
        return None;
    };
    if year.width != 4 || year.value == 0 {
        return None;
    }
    let unmarked = before
        .iter()
        .rfind(|token| !matches!(token.kind, Kind::Symbol(_)));
    if unmarked.is_none_or(Token::is_cut) {
        return Some(Sign::Apart);
    }
    let ends_with_month = |part| {
        let last = trimmed(part).last();
        last.is_some_and(|token| table_value(token, lang.months).is_some())
    };
    let joined = match before {
        [month @ .., day] if day_num(day).is_some() => ends_with_month(month),
        [.., name] if grouping(name, lang).is_some() => true,
        name => ends_with_month(name),
    };
    joined.then_some(Sign::Joined)
}

/// The longest row of several words that `tokens` start with, after a cut,
/// and how many tokens it takes.
fn phrase_at(
    before: Option<&Token<'_>>,
    tokens: &[Token<'_>],
    lang: &Lang,
) -> Option<(&'static [&'static str], usize)> {
    if !starts_word(before) {
        return None;
    }
    let eras = lang.eras.iter().map(|&(row, _)| (row, Stops::Ignored));
    let groupings = lang
        .groupings
        .iter()
        .map(|&(row, _)| (row, Stops::EndIgnored));
    let modifiers = lang
        .modifiers
        .iter()
        .map(|&(row, _)| (row, Stops::EndIgnored));
    let opens = lang
        .open_phrases
        .iter()
        .map(|&(row, _)| (row, Stops::EndIgnored));
    let postfixes = lang
        .open_postfixes
        .iter()
        .map(|&(row, _)| (row, Stops::EndIgnored))
        .filter(|&(row, stops)| ends_alternative(tokens, row, stops, lang));
    let doubts = lang.doubts.iter().map(|&(row, _)| (row, Stops::EndIgnored));
    let whole_rows = [
        lang.explicit_no_date,
        lang.unknown_phrases,
        lang.estimate_phrases,
        lang.open_ends,
    ];
    let kept = whole_rows
        .concat()
        .into_iter()
        .map(|row| (row, Stops::Kept));
    let unit_opens = lang.unit_opens.iter().map(|&(frame, _)| frame);
    let unknown_ends = lang.unknown_ends.iter().map(|&(frame, _)| frame);
    let open_frames = lang.open_frames.iter().map(|&(frame, _)| frame);
    let framed = unit_opens
        .chain(open_frames)
        .chain(unknown_ends)
        .flat_map(|frame| [frame.before, frame.after])
        .map(|row| (row, Stops::EndIgnored));
    eras.chain(groupings)
        .chain(modifiers)
        .chain(opens)
        .chain(postfixes)
        .chain(doubts)
        .chain(kept)
        .chain(framed)
        .filter(|(row, _)| row.len() > 1)
        .filter_map(|(row, stops)| Some((row, row_length(tokens, row, stops)?)))
        .max_by_key(|(row, _)| row.len())
}

/// Whether `tokens` start with `row` and nothing of the same side of a list
/// follows it: an "or" or an "and" word or a semicolon is next, or the
/// expression ends there (N8). A trailing qualifier comes after the expression
/// (N10).
///
/// In "1985 or later than 1990" the words "or later" are no phrase, so that
/// "or" separates two alternatives. A comma ends the alternative too, unless
/// the row's words after its first open a phrase across it: "or later, 1990"
/// has one, and "or later, than 1990" has none.
fn ends_alternative(tokens: &[Token<'_>], row: &[&str], stops: Stops, lang: &Lang) -> bool {
    row_length(tokens, row, stops)
        .and_then(|len| tokens.get(len..))
        .is_some_and(|after_row| {
            let qualifies = |token: &Token<'_>| {
                token.is_blank()
                    || matches!(token.kind, Kind::Symbol(_))
                    || lang.approx_trailing.contains(&token.word())
                    || lang.uncertain_trailing.contains(&token.word())
            };
            let Some(at) = after_row.iter().position(|token| !qualifies(token)) else {
                return true;
            };
            let (passed, rest) = after_row.split_at(at);
            let separates = |next: &Token<'_>| {
                let mut words = lang.or_words.iter().chain(lang.and_words);
                next.is_semicolon() || words.any(|word| next.is(word, Stops::Kept))
            };
            rest.first().is_some_and(separates)
                || (passed.iter().any(Token::may_part) && !opens_after_first(tokens, lang))
        })
}

/// Whether the words of `tokens` after the first open a before/after phrase.
fn opens_after_first(tokens: &[Token<'_>], lang: &Lang) -> bool {
    first_word(tokens).is_some_and(|(_, rest)| {
        let mut phrases = lang.open_phrases.iter().map(|phrase| phrase.0);
        phrases.any(|row| row_length(rest, row, Stops::EndIgnored).is_some())
    })
}

/// How many tokens `row` takes where `tokens` start with its words, each a
/// whole word. Blanks may stand between two of them, never before the first.
fn row_length(tokens: &[Token<'_>], row: &[&str], stops: Stops) -> Option<usize> {
    let mut len = 0;
    let mut rest = tokens;
    for word in row {
        let (first, after_word) = rest.split_first()?;
        if !first.is(word, stops) || !ends_word(after_word) {
            return None;
        }
        len = tokens.len().checked_sub(after_word.len())?;
        rest = after_blanks(after_word);
    }
    Some(len)
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::ToString as _, vec};

    use edtf_core::TimeShift;

    use super::*;
    use crate::{Language, tables::lang_for};

    fn en(input: &str) -> Vec<Token<'_>> {
        lex(input, lang_for(Language::English))
    }

    fn ru(input: &str) -> Vec<Token<'_>> {
        lex(input, lang_for(Language::Russian))
    }

    /// Each token's typed text, a blank in square brackets.
    fn cut(tokens: &[Token<'_>]) -> Vec<String> {
        tokens
            .iter()
            .map(|token| {
                if token.is_blank() {
                    format!("[{}]", token.typed)
                } else {
                    String::from(token.typed)
                }
            })
            .collect()
    }

    /// Every EDTF text the first token opens: its tokens, its value and
    /// how the text writes it.
    fn opened(tokens: &[Token<'_>]) -> Vec<(usize, String, Form)> {
        let texts = tokens.first().map(|token| token.written.as_slice());
        texts
            .unwrap_or_default()
            .iter()
            .map(|w| (w.len, w.value.to_string(), w.form))
            .collect()
    }

    fn number(value: i64, width: usize, suffix: Option<Suffix>) -> Kind {
        Kind::Number {
            digits: Digits { value, width },
            suffix,
        }
    }

    fn kind(tokens: &[Token<'_>], at: usize) -> Option<Kind> {
        tokens.get(at).map(|token| token.kind.clone())
    }

    #[test]
    fn the_repertoire_is_what_the_notes_list() {
        for hyphen in [
            '-', '\u{2010}', '\u{2011}', '\u{2212}', '\u{fe63}', '\u{ff0d}',
        ] {
            assert_eq!(class(hyphen), Class::Hyphen);
        }
        for dash in '\u{2012}'..='\u{2015}' {
            assert_eq!(class(dash), Class::Dash);
        }
        // An Arabic-Indic digit is no digit here, and the characters beside
        // a range of the table are not in it.
        for letter in [
            'a', '\u{660}', '[', '\u{ff1b}', '\u{ff08}', '\u{2016}', '\u{ff0f}', '\u{ff1a}',
        ] {
            assert_eq!(class(letter), Class::Letter);
        }
        for space in [' ', '\t', '\n', '\u{a0}', '\u{2009}', '\u{3000}'] {
            assert_eq!(class(space), Class::Space);
        }
        for (digit, full_width) in ('0'..='9').zip('\u{ff10}'..='\u{ff19}') {
            assert_eq!([digit, full_width].map(class), [Class::Digit; 2]);
            assert_eq!([digit, full_width].map(ascii), [digit; 2]);
        }
        for apostrophe in ['\'', '\u{2019}'] {
            assert_eq!(class(apostrophe), Class::Apostrophe);
        }
        assert_eq!(
            ['/', ',', '.', ':', ';'].map(class),
            [
                Class::Solidus,
                Class::Comma,
                Class::Stop,
                Class::Colon,
                Class::Semicolon
            ]
        );
        assert_eq!(['(', ')'].map(class), [Class::Open, Class::Close]);
        for (symbol, uncertain, approximate) in
            [('?', true, false), ('~', false, true), ('%', true, true)]
        {
            assert_eq!(
                class(symbol),
                Class::Symbol(Qualifier {
                    uncertain,
                    approximate
                })
            );
        }
    }

    #[test]
    fn the_typed_texts_joined_are_the_input() {
        for input in [
            "",
            "  From 12 April, 1985 \u{2014} c.1990?? ",
            "no,  LATER\tthan 1984?/2004~",
            "[1667,1668..] or 1985-04-12T10:10:10Z",
            "-1990--1985/,/x",
            "до н. э.-первая половина XIXв.",
        ] {
            for tokens in [en(input), ru(input)] {
                let joined: String = tokens.iter().map(|token| token.typed).collect();
                assert_eq!(joined, input);
            }
        }
    }

    #[test]
    fn folded_text_is_lower_case_with_one_hyphen_and_apostrophe() {
        let tokens = en("JUNE\u{2010}198\u{ff10}\u{2019}S");
        let folded: Vec<&str> = tokens.iter().map(|t| t.folded.as_str()).collect();
        assert_eq!(folded, ["june", "-", "1980's"]);
    }

    #[test]
    fn a_number_holds_its_suffix() {
        let ordinal = Some(Suffix {
            ordinal: true,
            decade: false,
        });
        let decade = Some(Suffix {
            ordinal: false,
            decade: true,
        });
        let either = Some(Suffix {
            ordinal: true,
            decade: true,
        });
        for (input, expected) in [
            ("1985", number(1985, 4, None)),
            ("04", number(4, 2, None)),
            ("12345", number(12345, 5, None)),
            ("9223372036854775807", number(i64::MAX, 19, None)),
            ("\u{ff10}4", number(4, 2, None)),
            ("19th", number(19, 2, ordinal)),
            ("1930s", number(1930, 4, decade)),
            ("1930's", number(1930, 4, decade)),
            ("'80s", number(80, 2, decade)),
        ] {
            assert_eq!(kind(&en(input), 0), Some(expected), "{input}");
            assert_eq!(en(input).len(), 1, "{input}");
        }
        for (input, expected) in [
            ("11-й", number(11, 2, ordinal)),
            ("11\u{2010}Й", number(11, 2, ordinal)),
            ("80-х", number(80, 2, decade)),
            ("1980-е", number(1980, 4, either)),
            // An apostrophe opens a decade only.
            ("'80-е", number(80, 2, decade)),
        ] {
            assert_eq!(kind(&ru(input), 0), Some(expected), "{input}");
            assert_eq!(ru(input).len(), 1, "{input}");
        }
        for word in ["9223372036854775808", "'80", "19x", "19thx", "th", "''80s"] {
            assert_eq!(kind(&en(word), 0), Some(Kind::Word), "{word}");
        }
    }

    #[test]
    fn a_hyphen_outside_a_unit_and_a_suffix_is_a_token() {
        assert_eq!(cut(&en("9-1989")), ["9", "-", "1989"]);
        assert_eq!(cut(&en("1914-9-1989")), ["1914", "-", "9", "-", "1989"]);
        assert_eq!(cut(&en("mid-1930s")), ["mid", "-", "1930s"]);
        assert_eq!(cut(&en("1985 -1990")), ["1985", "[ ]", "-", "1990"]);
        assert_eq!(cut(&en("1--2-")), ["1", "-", "-", "2", "-"]);
        assert_eq!(cut(&ru("11-й-12-й")), ["11-й", "-", "12-й"]);
        assert_eq!(
            kind(&en("9\u{2212}1989"), 1),
            Some(Kind::Hyphen { sign: None })
        );
    }

    #[test]
    fn a_hyphen_that_touches_a_year_can_be_its_sign() {
        let signs = |input: &str, lex: fn(&str) -> Vec<Token<'_>>| -> Vec<Sign> {
            lex(input).iter().filter_map(Token::sign).collect()
        };
        for input in [
            "-0500",
            " -0500 june",
            "january -0500",
            "january 12th, -0500",
            "january \u{2212}0500?",
            "june-july -0500",
            "or -0500",
            "january --0500",
            "\u{2013} -0500",
            "-1985/4",
            "-1985-4",
            // A symbol before it is the signed year's.
            "~-0500 june",
            "january ~-0500",
        ] {
            assert_eq!(signs(input, en), [Sign::Apart], "{input}");
        }
        for input in [
            "january-0500",
            "jan.-0500",
            "12 january-0500",
            "january 12-0500",
            "june-july-0500",
            "spring-0500",
        ] {
            assert_eq!(signs(input, en), [Sign::Joined], "{input}");
        }
        assert_eq!(signs("12 января-0500", ru), [Sign::Joined]);
        for input in [
            // It touches no year of four digits.
            "january - 0500",
            "january- 0500",
            "january \u{2013}0500",
            "january -500",
            "january -05000",
            "january -0500s",
            "january -0500-03",
            "january -4/1985",
            "january -",
            // Core reads no year -0000.
            "-0000 june",
            // It touches something else before it.
            "1000-0500",
            "12-0500",
            "january 32-0500",
            "january-12-0500",
            "spring 12-0500",
            "before-0500",
            "january?-0500",
            // Its era says which side of year one the year is on.
            "january -0500 bc",
            "-0500 ad",
        ] {
            assert_eq!(signs(input, en), [], "{input}");
        }
        // A year and its sign are one word, spaced or not.
        for input in ["12 january -0500", "12 january-0500"] {
            let tokens = en(input);
            let cuts: Vec<Vec<String>> = words(&tokens).map(cut).collect();
            assert_eq!(cuts, [vec!["12"], vec!["january"], vec!["-", "0500"]]);
        }
    }

    #[test]
    fn a_hyphenated_year_has_four_places_digits_first() {
        for (text, expected) in [
            ("18--", ("18--", "")),
            ("185-", ("185-", "")),
            ("1---", ("1---", "")),
            ("18\u{2010}\u{2212}", ("18\u{2010}\u{2212}", "")),
            ("18--?", ("18--", "?")),
            ("18--(?)", ("18--", "(?)")),
            ("~18--", ("~18--", "")),
            ("18---1900", ("18--", "-1900")),
        ] {
            assert_eq!(hyphenated_year(text), Some(expected), "{text}");
        }
        for text in [
            "1985",
            "1985-",
            "18-",
            "1-85",
            "1-8-",
            "----",
            "-18--",
            "18\u{2013}\u{2013}",
            "185-190",
            "18--x",
        ] {
            assert_eq!(hyphenated_year(text), None, "{text}");
        }
    }

    #[test]
    fn a_hyphenated_year_is_edtf_at_its_digits() {
        let text = String::from;
        let bare = |len, year: &str| vec![(len, String::from(year), Form::Hyphens)];
        for (input, expected) in [
            ("18--", bare(3, "18XX")),
            ("185-", bare(2, "185X")),
            ("1---", bare(4, "1XXX")),
            ("1---1900", vec![]),
            ("1----1900", bare(4, "1XXX")),
            (
                "1---?",
                vec![
                    (4, text("1XXX"), Form::Hyphens),
                    (5, text("1XXX?"), Form::Hyphens),
                ],
            ),
            ("185-190", vec![]),
        ] {
            assert_eq!(opened(&en(input)), expected, "{input}");
        }
        let marked = en("1900-1---?");
        let texts = [(4, "1XXX"), (5, "1XXX?")].map(|(len, edtf)| (len, text(edtf), Form::Hyphens));
        assert_eq!(marked.get(2..).map(opened), Some(texts.to_vec()));
        // It may follow a hyphen, and a unit leaves it its digits.
        for input in ["1018-10--", "1018-~10--"] {
            let tokens = en(input);
            let year = tokens.iter().rposition(|token| token.number().is_some());
            let from = year.and_then(|at| tokens.get(at..));
            assert_eq!(from.map(opened), Some(bare(3, "10XX")), "{input}");
        }
        assert_eq!(cut(&en("1985-04--1990")), ["1985-04", "-", "-", "1990"]);
        for (input, ends) in [
            ("18--", true),
            ("circa 1---", true),
            ("1900-185-", true),
            ("18-", false),
            ("18--?", false),
            ("18---", false),
            ("18XX", false),
            ("1985", false),
            ("", false),
        ] {
            assert_eq!(ends_with_hyphenated_year(&en(input)), ends, "{input}");
        }
    }

    #[test]
    fn a_hyphen_after_three_digits_is_a_fourth_place() {
        for input in ["185-", "June 185-", "AD 185-", "185\u{2010}", "1900-185-"] {
            assert!(ends_with_a_fourth_place(&en(input)), "{input}");
        }
        for input in [
            "",
            "-",
            "185",
            "185 -",
            "185\u{2013}",
            "185 BC-",
            "18--",
            "1850-",
            "185?-",
            "June-",
            "year 170,000-",
        ] {
            assert!(!ends_with_a_fourth_place(&en(input)), "{input}");
        }
    }

    #[test]
    fn a_hyphen_is_beside_a_comma_on_either_side() {
        for (input, expected) in [
            ("1900-, 1950", true),
            ("1900 - , 1950", true),
            ("1900-?; 1950", true),
            ("1900, - 1950", true),
            ("1900, ~-1950", true),
            ("1900 - 1950, 1960", false),
            ("1900, 1950-1960", false),
            ("1900-", false),
        ] {
            let tokens = en(input);
            let at = tokens.iter().position(Token::is_hyphen);
            let beside = at.map(|hyphen| is_beside_comma(&tokens, hyphen));
            assert_eq!(beside, Some(expected), "{input}");
        }
    }

    #[test]
    fn a_semicolon_is_a_word_of_its_own() {
        for input in ["1984;1986", "1984; 1986", "1984 ;1986"] {
            let tokens = en(input);
            assert_eq!(words(&tokens).count(), 3, "{input}");
            assert_eq!(tokens.iter().filter(|t| t.is_semicolon()).count(), 1);
        }
        assert_eq!(
            cut(&en("1984;;1986 BC; 2")),
            [
                "1984", "[]", ";", "[]", "[]", ";", "[]", "1986 BC", "[]", ";", "[]", "[ ]", "2"
            ]
        );
    }

    #[test]
    fn a_typographic_dash_is_the_tokens_of_a_spaced_hyphen() {
        let kinds = |input: &str| -> Vec<Kind> { ru(input).into_iter().map(|t| t.kind).collect() };
        for dash in ["\u{2012}", "\u{2013}", "\u{2014}", "\u{2015}"] {
            for template in ["9{}1989", "{}1000", "1985{}04{}12", "11{}й век"] {
                assert_eq!(
                    kinds(&template.replace("{}", dash)),
                    kinds(&template.replace("{}", " - ")),
                    "{template:?} written with {dash:?}"
                );
            }
        }
        // Its spaces are empty, so the typed texts still join to the input.
        assert_eq!(
            cut(&en("1985-04\u{2013}1990")),
            ["1985-04", "[]", "\u{2013}", "[]", "1990"]
        );
        // A space beside it is a token of its own, and one gap with it.
        let spaced = en("1914 \u{2013}1918");
        assert_eq!(
            cut(&spaced),
            ["1914", "[ ]", "[]", "\u{2013}", "[]", "1918"]
        );
        assert_eq!(words(&spaced).count(), 3);
    }

    #[test]
    fn a_date_unit_is_the_longest_date_with_a_month() {
        for (input, expected) in [
            ("1985-04-1990", vec!["1985-04", "-", "1990"]),
            ("1985-04-12-1986", vec!["1985-04-12", "-", "1986"]),
            ("-1985-04-12-1986", vec!["-1985-04-12", "-", "1986"]),
            ("xxxx-01-1985", vec!["xxxx-01", "-", "1985"]),
            ("1990-1985-04-12", vec!["1990", "-", "1985-04-12"]),
            ("1985-04?-1990", vec!["1985-04", "?", "-", "1990"]),
            // A colliding sub-year code is the range grammar's (N13); one
            // that no elided year can be is not.
            ("1914-21", vec!["1914", "-", "21"]),
            ("1985-21", vec!["1985-21"]),
            ("1914-41", vec!["1914", "-", "41"]),
            ("1941-41", vec!["1941-41"]),
            ("0000-21", vec!["0000-21"]),
            // A symbol before the code stays on its year, and is a token before
            // any other range.
            ("?1914-21", vec!["?1914", "-", "21"]),
            ("~1914-21", vec!["~1914", "-", "21"]),
            ("~1914-21?", vec!["~1914", "-", "21", "?"]),
            ("~1914-18", vec!["~", "1914", "-", "18"]),
            ("?1914-18", vec!["?", "1914", "-", "18"]),
            ("c1914-21", vec!["c", "1914", "-", "21"]),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        let digits = |value, width| Digits { value, width };
        assert_eq!(
            kind(&en("1985-04-1"), 0),
            Some(Kind::Date {
                signed: false,
                fields: Some(vec![digits(1985, 4), digits(4, 2)])
            })
        );
        assert_eq!(
            kind(&en("-1985-04-1"), 0),
            Some(Kind::Date {
                signed: true,
                fields: Some(vec![digits(1985, 4), digits(4, 2)])
            })
        );
        assert_eq!(
            kind(&en("198X-04"), 0),
            Some(Kind::Date {
                signed: false,
                fields: None
            })
        );
    }

    #[test]
    fn a_unit_never_ends_before_a_number_suffix() {
        for (input, expected) in [
            ("1000-11-й", vec!["1000", "-", "11-й"]),
            ("1000-11-й-12", vec!["1000", "-", "11-й", "-", "12"]),
            ("1000-11-й?", vec!["1000", "-", "11-й", "?"]),
            ("1000-11-йв", vec!["1000-11", "-", "йв"]),
            ("1000-11-12", vec!["1000-11-12"]),
        ] {
            assert_eq!(cut(&ru(input)), expected, "{input}");
        }
    }

    #[test]
    fn edtf_that_is_no_unit_is_one_token_too() {
        for input in [
            "198X",
            "1984/2004",
            "1984?/2004",
            "[1667-12-01,1668]",
            "{1667,1668-12..}",
            "..1667-12-01,1668-12-02..1669-01-03",
            "1985-04-12T10:10:10-05:00",
        ] {
            let tokens = en(input);
            assert_eq!(cut(&tokens), [input]);
            assert_eq!(
                kind(&tokens, 0),
                Some(Kind::Date {
                    signed: false,
                    fields: None
                })
            );
            assert_eq!(opened(&tokens), [(1, String::from(input), Form::Typed)]);
        }
        // A comma after one separates it, as after any word.
        assert_eq!(cut(&en("1984/2004,")), ["1984/2004", "[,]"]);
    }

    #[test]
    fn edtf_written_with_several_tokens_is_known_at_its_first() {
        let text = String::from;
        for (input, expected) in [
            ("1985", vec![(1, text("1985"), Form::Typed)]),
            ("-0044", vec![(2, text("-0044"), Form::Typed)]),
            (
                "-0044~",
                vec![
                    (2, text("-0044"), Form::Typed),
                    (3, text("-0044~"), Form::Typed),
                ],
            ),
            (
                "1984??",
                vec![
                    (1, text("1984"), Form::Typed),
                    (2, text("1984?"), Form::Typed),
                ],
            ),
            ("y-17000", vec![(3, text("Y-17000"), Form::Folded)]),
            // A colliding code is no EDTF token, marked or not (N13).
            ("1914-21?", vec![(1, text("1914"), Form::Typed)]),
            (
                "1985-21?",
                vec![
                    (1, text("1985-21"), Form::Typed),
                    (2, text("1985-21?"), Form::Typed),
                ],
            ),
            // An interval's own hyphens may still separate a range.
            (
                "1985-04-12/1990-05-06",
                vec![
                    (1, text("1985-04"), Form::Typed),
                    (3, text("1985-04-12/1990"), Form::Typed),
                    (7, text("1985-04-12/1990-05-06"), Form::Typed),
                ],
            ),
            ("19", vec![]),
        ] {
            assert_eq!(opened(&en(input)), expected, "{input}");
        }
        let range = en("1914-1918");
        assert_eq!(
            range.get(2..).map(opened),
            Some(vec![(1, text("1918"), Form::Typed)])
        );
        // After a hyphen stands a range's end, which is one date: a longer
        // interval is read at a word's start only.
        let after_hyphen = en("1-1985-04-12/1990-05-06");
        assert_eq!(
            after_hyphen.get(2..).map(opened),
            Some(vec![
                (1, text("1985-04"), Form::Typed),
                (3, text("1985-04-12/1990"), Form::Typed)
            ])
        );
        // What stands inside a word opens nothing.
        let lettered = ru("хххв");
        assert_eq!(lettered.get(1..).map(opened), Some(vec![]));
    }

    #[test]
    fn a_numeric_date_has_two_or_three_fields_and_one_separator() {
        let fields = |numbers: &[(i64, usize)]| {
            Some(Kind::Numeric {
                fields: numbers
                    .iter()
                    .map(|&(value, width)| Digits { value, width })
                    .collect(),
            })
        };
        assert_eq!(
            kind(&en("12/04/1985"), 0),
            fields(&[(12, 2), (4, 2), (1985, 4)])
        );
        assert_eq!(kind(&en("4.1985"), 0), fields(&[(4, 1), (1985, 4)]));
        // A field is as long as it is written: the grammar asks its width.
        assert_eq!(
            kind(&en("123456.1985"), 0),
            fields(&[(123_456, 6), (1985, 4)])
        );
        for word in ["1.2.3.4", "12.04.", "1.2x", ".", "+4.1985"] {
            assert_eq!(kind(&en(word), 0), Some(Kind::Word), "{word}");
        }
        assert_eq!(cut(&en("12.04/1985")), ["12.04", "/", "1985"]);
        assert_eq!(cut(&en("june//july/")), ["june", "//", "july", "/"]);
        assert_eq!(kind(&en("june/july"), 1), Some(Kind::Solidus));
    }

    #[test]
    fn a_solidus_outside_a_numeric_date_and_edtf_is_a_token() {
        for (input, expected) in [
            ("19th/20th", vec!["19th", "/", "20th"]),
            ("1985-04/june", vec!["1985-04", "/", "june"]),
            ("june/1985-04-12", vec!["june", "/", "1985-04-12"]),
            ("1939?/40", vec!["1939", "?", "/", "40"]),
            ("1939/c1940", vec!["1939", "/", "c", "1940"]),
            ("june/july/may", vec!["june", "/", "july", "/", "may"]),
            ("1985-04/1980-05?", vec!["1985-04", "/", "1980-05", "?"]),
            // One inside a date or EDTF is part of it, with a prefix before it
            // and a mark after it.
            ("c1911/12?", vec!["c", "1911/12", "?"]),
            ("7/2008", vec!["7/2008"]),
            // Two numbers that are no month and year are two items (N5).
            ("1939/40", vec!["1939", "/", "40"]),
            ("12/13", vec!["12", "/", "13"]),
            ("911/12", vec!["911", "/", "12"]),
            ("10/9 BC", vec!["10", "/", "9 BC"]),
            ("2,000,000/1,000,000", vec!["2,000,000", "/", "1,000,000"]),
            ("c198X/199X?", vec!["c", "198X/199X", "?"]),
            (
                "12/04/1985-15/04/1985",
                vec!["12/04/1985", "-", "15/04/1985"],
            ),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        for (input, expected) in [
            ("19-й/20-й", vec!["19-й", "/", "20-й"]),
            // A suffix makes the number before it no part of a date.
            ("1985/4-й", vec!["1985", "/", "4-й"]),
            ("1985/4-10", vec!["1985/4", "-", "10"]),
        ] {
            assert_eq!(cut(&ru(input)), expected, "{input}");
        }
    }

    #[test]
    fn a_text_is_cut_at_its_one_solidus() {
        let sides = |tokens: &[Token<'_>]| {
            solidus_sides(tokens, lang_for(Language::English)).map(|both| {
                both.map(|side| {
                    let opened: Vec<String> = opened(&side).into_iter().map(|of| of.1).collect();
                    (cut(&side).concat(), opened)
                })
            })
        };
        let side = |text: &str, opened: &[&str]| {
            (
                String::from(text),
                opened.iter().copied().map(String::from).collect(),
            )
        };
        for (input, left, right) in [
            ("1939/40", side("1939", &["1939"]), side("40", &[])),
            ("1911/12", side("1911", &["1911"]), side("12", &[])),
            (
                "june 1939/1940",
                side("june[ ]1939", &[]),
                side("1940", &["1940"]),
            ),
            // What was part of a longer EDTF text is read by itself.
            (
                "1985-04-12/1990-05 june",
                side("1985-04-12", &["1985-04-12"]),
                side("1990-05[ ]june", &["1990-05"]),
            ),
            // The solidus between two dates, and not one inside them.
            (
                "3/4/1985 / 5/1990",
                side("3/4/1985[ ]", &[]),
                side("[ ]5/1990", &[]),
            ),
            // An era is each year's that it stands beside.
            ("ad 1911/12", side("1911", &[]), side("12", &[])),
        ] {
            assert_eq!(sides(&en(input)), Some([left, right]), "{input}");
        }
        for none in [
            "1985",
            "3/4/1985",
            "june/july/may",
            "june//july",
            "3/1985 4/1985",
        ] {
            assert_eq!(sides(&en(none)), None, "{none}");
        }
        let era_of_side = |input: &str| {
            let both = solidus_sides(&en(input), lang_for(Language::English))?;
            Some(both.map(|half| half.last().and_then(Token::era).map(|era| era.bc)))
        };
        assert_eq!(era_of_side("ad 1911/12"), Some([Some(false), None]));
        assert_eq!(era_of_side("10/9 bc"), Some([None, Some(true)]));
        // Its sign is a year's once the year is a token of its own (N4).
        let cut_year = en("january -1000/9990");
        let signs = |tokens: &[Token<'_>]| tokens.iter().filter_map(Token::sign).count();
        assert_eq!(signs(&cut_year), 0);
        let both = solidus_sides(&cut_year, lang_for(Language::English));
        assert_eq!(both.map(|ends| ends.map(|end| signs(&end))), Some([1, 0]));
    }

    #[test]
    fn a_prefix_is_cut_from_the_number_it_is_written_onto() {
        assert_eq!(cut(&en("ca.1860-c1865")), ["ca.", "1860", "-", "c", "1865"]);
        assert_eq!(cut(&en("Circa1860")), ["Circa", "1860"]);
        assert_eq!(kind(&en("c.1860"), 0), Some(Kind::Prefix));
        assert_eq!(cut(&en("c.1985-04-1990")), ["c.", "1985-04", "-", "1990"]);
        // The whole word is EDTF as well, and so is what the prefix leaves.
        let whole = en("~1985-04/1990");
        assert_eq!(
            opened(&whole),
            [
                (2, String::from("1985~"), Form::Typed),
                (4, String::from("1985~-04/1990"), Form::Typed)
            ]
        );
        assert_eq!(
            whole.get(1..).map(opened),
            Some(vec![
                (1, String::from("1985"), Form::Typed),
                (3, String::from("1985-04/1990"), Form::Typed)
            ])
        );
        assert_eq!(kind(&en("ca.june"), 0), Some(Kind::Word));
    }

    #[test]
    fn a_phrase_written_onto_its_operand_is_a_word() {
        for (text, expected) in [
            ("pre-1850", &["pre-", "", "1850"][..]),
            ("~pre-1850", &["~", "pre-", "", "1850"]),
            ("Post\u{2010}June", &["Post\u{2010}", "", "June"]),
            // Nothing is written onto it, and a dash is a word of its own.
            ("pre- 1850", &["pre", "-", " ", "1850"]),
            ("pre\u{2013}1850", &["pre", "", "\u{2013}", "", "1850"]),
        ] {
            let typed: Vec<&str> = en(text).iter().map(|token| token.typed).collect();
            assert_eq!(typed, expected, "{text:?}");
        }
    }

    #[test]
    fn a_century_letter_is_cut_from_its_ordinal() {
        for input in ["19c", "19c.", "19thc", "nineteenthc", "twenty-firstc."] {
            let tokens = en(input);
            assert_eq!(tokens.len(), 2, "{input}");
            assert_eq!(tokens.last().map(Token::word), Some("c"), "{input}");
        }
        assert_eq!(cut(&ru("XIXв.-ХХв")), ["XIX", "в.", "-", "ХХ", "в"]);
        assert_eq!(cut(&ru("11-йв")), ["11-й", "в"]);
        for word in ["xixc", "c", "public"] {
            assert_eq!(cut(&en(word)), [word]);
        }
        for word in ["в", "вв.", "нв"] {
            assert_eq!(cut(&ru(word)), [word]);
        }
    }

    #[test]
    fn a_table_word_keeps_its_hyphen() {
        assert_eq!(
            cut(&en("nineteenth-Twenty-First century")),
            ["nineteenth", "-", "Twenty-First", "[ ]", "century"]
        );
        assert_eq!(cut(&en("twenty-one")), ["twenty", "-", "one"]);
    }

    #[test]
    fn trailing_symbols_are_tokens() {
        let tokens = en("1860?~");
        assert_eq!(cut(&tokens), ["1860", "?", "~"]);
        assert_eq!(
            kind(&tokens, 1),
            Some(Kind::Symbol(Qualifier {
                uncertain: true,
                approximate: false
            }))
        );
        assert_eq!(cut(&en("?")), ["?"]);
    }

    /// One symbol in round brackets is that symbol; brackets around anything
    /// else are letters.
    #[test]
    fn a_symbol_in_round_brackets_is_the_symbol() {
        let says = |text: &str, at: usize| kind(&en(text), at);
        for symbol in ["?", "~", "%"] {
            let spaced = format!("1850 {symbol}");
            assert_eq!(says(&format!("1850({symbol})"), 1), says(&spaced, 2));
            assert_eq!(says(&format!("1850 ({symbol})"), 2), says(&spaced, 2));
        }
        assert_eq!(cut(&en("1850?(~)(?)%")), ["1850", "?", "(~)", "(?)", "%"]);
        // A suffix, a unit and a colliding code are cut as before a bare one.
        assert_eq!(cut(&ru("1980-е(?)")), ["1980-е", "(?)"]);
        assert_eq!(cut(&en("1985-04(?)")), ["1985-04", "(?)"]);
        assert_eq!(cut(&en("1914-21(?)")), ["1914", "-", "21", "(?)"]);
        assert_eq!(cut(&en("~1914-21(?)")), ["~1914", "-", "21", "(?)"]);
        assert_eq!(cut(&en("june/july(?)")), ["june", "/", "july", "(?)"]);
        for input in [
            "1850(?", "1850?)", "1850(?~)", "1850()", "1850(", "1850)", "(1850)", "1850)?(",
        ] {
            assert!(
                !en(input).iter().any(|token| token.typed.contains("(?)")),
                "{input}"
            );
            assert_eq!(
                says(input, 0).map(|one| one == Kind::Word),
                Some(true),
                "{input}"
            );
        }
    }

    #[test]
    fn leading_symbols_are_tokens() {
        for (input, expected) in [
            ("?1860", vec!["?", "1860"]),
            ("?~1860", vec!["?", "~", "1860"]),
            ("~June", vec!["~", "June"]),
            ("~c1860", vec!["~", "c", "1860"]),
            ("1860-%1865?", vec!["1860", "-", "%", "1865", "?"]),
            ("~-1985-04", vec!["~", "-1985-04"]),
            // A row of several words and an era start after one.
            ("~first half", vec!["~", "first half"]),
            ("~AD 500", vec!["~", "AD 500"]),
            // Inside a date a symbol is the date's.
            ("1985-?04", vec!["1985-?04"]),
            ("~1985?-04", vec!["~", "1985?-04"]),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        assert_eq!(kind(&en("%June"), 0), kind(&en("June%"), 1));
        // The marked text is EDTF, and so is what the symbol leaves of it.
        let marked = en("?-1985");
        assert_eq!(opened(&marked), [(3, String::from("-1985?"), Form::Typed)]);
        assert_eq!(
            marked.get(1..).map(opened),
            Some(vec![(2, String::from("-1985"), Form::Typed)])
        );
        // No text begins after a symbol that ends a date.
        let ended = en("1985?-1990");
        assert_eq!(ended.get(1..).map(opened), Some(vec![]));
        assert_eq!(ended.get(2..).map(opened), Some(vec![]));
    }

    #[test]
    fn a_row_of_several_words_is_one_token() {
        for (input, row) in [
            ("No  later, than", &["no", "later", "than"][..]),
            ("later than", &["later", "than"]),
            ("first half", &["first", "half"]),
            ("no date", &["no", "date"]),
        ] {
            let tokens = en(input);
            assert_eq!(cut(&tokens), [input]);
            assert!(
                matches!(tokens.as_slice(), [t] if t.kind == Kind::Phrase(row)),
                "{tokens:?}"
            );
            assert_eq!(
                tokens.first().map(|t| t.folded.clone()),
                Some(row.join(" "))
            );
        }
        assert_eq!(cut(&en("up  to 1985")), ["up  to", "[ ]", "1985"]);
        assert_eq!(
            cut(&en("1985, end unknown or start unknown")),
            [
                "1985",
                "[,]",
                "[ ]",
                "end unknown",
                "[ ]",
                "or",
                "[ ]",
                "start unknown"
            ]
        );
        assert_eq!(cut(&ru("XIX До Н. Э.")), ["XIX", "[ ]", "До Н. Э."]);
        assert_eq!(cut(&ru("до нашей эры?")), ["до нашей эры", "?"]);
        // A phrase stands on either side of a range's hyphen, never across
        // one, and its words are whole.
        assert_eq!(
            cut(&ru("до н. э.-первая половина")),
            ["до н. э.", "-", "первая половина"]
        );
        assert_eq!(cut(&en("later-than")), ["later", "-", "than"]);
        assert_eq!(cut(&en("1/later than")), ["1", "/", "later than"]);
        assert_eq!(cut(&en("later than/")), ["later than", "/"]);
        assert_eq!(kind(&en("before"), 0), Some(Kind::Word));
        // The blank before a phrase is a token of its own.
        assert_eq!(cut(&en(" later than")), ["[ ]", "later than"]);
        assert_eq!(cut(&en("1, later than")), ["1", "[,]", "[ ]", "later than"]);
        assert_eq!(cut(&en("1- later than")), ["1", "-", "[ ]", "later than"]);
        // Its full stops count as the arm that reads the row counts them.
        assert_eq!(cut(&en("no. date")), ["no.", "[ ]", "date"]);
        assert_eq!(cut(&en("no. later than.")), ["no. later than."]);
        assert_eq!(cut(&en("n.o later than")), ["n.o", "[ ]", "later than"]);
    }

    /// The one token of `input`, a year or a date in digits with its era: its
    /// numbers and whether it is BC.
    fn in_era(tokens: &[Token<'_>]) -> Option<(Vec<i64>, bool)> {
        let [token] = tokens else { return None };
        assert_eq!(token.written, [], "no EDTF holds an era");
        let Kind::InEra {
            fields,
            bc,
            leads: _,
        } = &token.kind
        else {
            return None;
        };
        Some((fields.iter().map(|field| field.value).collect(), *bc))
    }

    #[test]
    fn a_year_and_the_era_beside_it_are_one_token() {
        for (input, expected) in [
            ("44 BC", (vec![44], true)),
            ("500,  b.c.e.", (vec![500], true)),
            ("500 ce", (vec![500], false)),
            ("100000 BC", (vec![100_000], true)),
            ("500 A. D.", (vec![500], false)),
            // The common era of a language may stand first.
            ("A.D. 500", (vec![500], false)),
            ("a. d. 500", (vec![500], false)),
            ("Anno Domini 500", (vec![500], false)),
            ("1,000,000 BC", (vec![1_000_000], true)),
            ("AD 12,500", (vec![12_500], false)),
            // A date in digits alone holds its year.
            ("15/03/44 BC", (vec![15, 3, 44], true)),
            ("1985-04 BC", (vec![1985, 4], true)),
        ] {
            assert_eq!(in_era(&en(input)), Some(expected), "{input}");
        }
        for input in ["44 г. до н. э.", "44 гг., г. до нашей эры", "44 до н.э."]
        {
            assert_eq!(in_era(&ru(input)), Some((vec![44], true)), "{input}");
        }
        assert_eq!(in_era(&ru("79 г. н. э.")), Some((vec![79], false)));
    }

    #[test]
    fn a_time_of_day_and_its_utc_are_one_token() {
        let time = |hour, shift| Time::new(hour, 20, 30, shift).ok();
        let offset = |minutes, hours_only| TimeShift::offset(minutes, hours_only).ok();
        for (input, expected) in [
            ("23:20:30", time(23, None)),
            ("23:20:30  utc", time(23, Some(TimeShift::UTC))),
            ("23:20:30 UTC+04:30", time(23, offset(270, false))),
            ("23:20:30 UTC-05", time(23, offset(-300, true))),
            ("23:20:30 UTC\u{2212}05:00", time(23, offset(-300, false))),
            // Core refuses these: they are times that do not exist.
            ("24:20:30", None),
            ("23:20:30 UTC+04:60", None),
            ("23:20:30 UTC-00:00", None),
        ] {
            let tokens = en(input);
            assert_eq!(cut(&tokens), [input]);
            assert_eq!(kind(&tokens, 0), Some(Kind::Time(expected)), "{input}");
        }
        // What is written otherwise is no part of it.
        for (input, expected) in [
            ("23:20:30 UTC+4", vec!["23:20:30", "[ ]", "UTC+4"]),
            ("23:20:30 UTC04", vec!["23:20:30", "[ ]", "UTC04"]),
            ("23:20:30 CET", vec!["23:20:30", "[ ]", "CET"]),
            ("23:20:30?", vec!["23:20:30", "?"]),
            ("23:20:30 UTC?", vec!["23:20:30 UTC", "?"]),
            ("23:20:30-UTC", vec!["23:20:30", "-", "UTC"]),
            ("23:20 UTC", vec!["23:20", "[ ]", "UTC"]),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        for input in ["23:20", "23:20:30:10", "3:20:30", "23:20:3x", "23.20.30"] {
            let tokens = en(input);
            assert!(!matches!(kind(&tokens, 0), Some(Kind::Time(_))), "{input}");
        }
    }

    #[test]
    fn a_clause_after_a_date_and_a_comma_is_one_token() {
        let doubt = |tokens: &[Token<'_>]| match tokens.last().map(|last| last.kind.clone()) {
            Some(Kind::Doubt { parts, qualifier }) => {
                Some((parts, qualifier.uncertain, qualifier.approximate))
            }
            _ => None,
        };
        for (input, expected) in [
            ("1985, the year uncertain", (vec![Unit::Year], true, false)),
            (
                "12/04/1985, the  day and month approximate",
                (vec![Unit::Day, Unit::Month], false, true),
            ),
            (
                "44 BC, the year uncertain and approximate",
                (vec![Unit::Year], true, true),
            ),
            (
                "1985-04, the month uncertain",
                (vec![Unit::Month], true, false),
            ),
            (
                "2004 June, the month uncertain",
                (vec![Unit::Month], true, false),
            ),
            (
                "2004 spring, the year uncertain",
                (vec![Unit::Year], true, false),
            ),
            (
                "2004~ , the year uncertain",
                (vec![Unit::Year], true, false),
            ),
            (
                "1985, the year uncertain, the day approximate",
                (vec![Unit::Day], false, true),
            ),
        ] {
            assert_eq!(doubt(&en(input)), Some(expected), "{input}");
        }
        for input in [
            "the year uncertain",
            ", the year uncertain",
            "1985 the year uncertain",
            "before, the year uncertain",
            "~, the year uncertain",
            "1985, a year uncertain",
            "1985, the year, month uncertain",
            "1985, the year and uncertain",
            "1985, the year uncertain-ish",
        ] {
            assert_eq!(doubt(&en(input)), None, "{input}");
        }
    }

    #[test]
    fn an_era_beside_no_year_is_a_token_of_its_own() {
        for (input, expected) in [
            ("BC 500", vec!["BC", "[ ]", "500"]),
            ("CE 500", vec!["CE", "[ ]", "500"]),
            ("19th BC", vec!["19th", "[ ]", "BC"]),
            ("500 June BC", vec!["500", "[ ]", "June", "[ ]", "BC"]),
            ("198X BC", vec!["198X", "[ ]", "BC"]),
            ("500-BC", vec!["500", "-", "BC"]),
            ("500 BCx", vec!["500", "[ ]", "BCx"]),
            ("500 in BC", vec!["500", "[ ]", "in", "[ ]", "BC"]),
            // A year has one era.
            ("AD 500 BC", vec!["AD 500", "[ ]", "BC"]),
            ("15, AD 44", vec!["15", "[,]", "[ ]", "AD 44"]),
            ("15 CE 44", vec!["15 CE", "[ ]", "44"]),
            // Before a date in digits, or inside a word, it leads no year.
            ("AD 12/04/1985", vec!["AD", "[ ]", "12/04/1985"]),
            ("AD 1985-04", vec!["AD", "[ ]", "1985-04"]),
            ("AD 19th", vec!["AD", "[ ]", "19th"]),
            ("AD-500", vec!["AD", "-", "500"]),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        // It stands on either side of a range's hyphen, and before a mark.
        assert_eq!(cut(&en("27 BC-AD 14?")), ["27 BC", "-", "AD 14", "?"]);
        // A solidus separates two items too.
        assert_eq!(cut(&en("27 BC/AD 14")), ["27 BC", "/", "AD 14"]);
    }

    #[test]
    fn a_number_in_groups_is_one_token() {
        let grouped = |value, width| Some(Kind::Grouped(Digits { value, width }));
        for (input, value, width) in [
            ("1,000", 1000, 4),
            ("12,500", 12_500, 5),
            ("170,000,000", 170_000_000, 9),
            ("999,999,999,999,999,999", 999_999_999_999_999_999, 18),
        ] {
            let tokens = en(input);
            assert_eq!(cut(&tokens), [input]);
            assert_eq!(kind(&tokens, 0), grouped(value, width), "{input}");
        }
        for (input, expected) in [
            // It is a word, or stands beside a hyphen, a mark or a prefix.
            ("12,500-10,000", vec!["12,500", "-", "10,000"]),
            ("c.1,000?", vec!["c.", "1,000", "?"]),
            ("1,000,june", vec!["1,000", "[,]", "june"]),
            ("x, 1,000", vec!["x", "[,]", "[ ]", "1,000"]),
            ("june,45,000", vec!["june", "[,]", "45,000"]),
            ("x/2,000", vec!["x", "/", "2,000"]),
            ("1,000/x", vec!["1,000", "/", "x"]),
            // All of the numbers are its groups, or none is.
            ("1", vec!["1"]),
            ("1, 000", vec!["1", "[,]", "[ ]", "000"]),
            ("1,,000", vec!["1", "[,,]", "000"]),
            ("1,00", vec!["1", "[,]", "00"]),
            ("1,0000", vec!["1", "[,]", "0000"]),
            ("1,000,00", vec!["1", "[,]", "000", "[,]", "00"]),
            ("1000,000", vec!["1000", "[,]", "000"]),
            ("1000,100,000", vec!["1000", "[,]", "100", "[,]", "000"]),
            ("01,000", vec!["01", "[,]", "000"]),
            ("1,000s", vec!["1", "[,]", "000s"]),
            ("1st,000", vec!["1st", "[,]", "000"]),
            // After a month with no day, one group follows the day.
            ("june 12,500", vec!["june", "[ ]", "12", "[,]", "500"]),
            (
                "june, 12,500",
                vec!["june", "[,]", "[ ]", "12", "[,]", "500"],
            ),
            ("june 32,500", vec!["june", "[ ]", "32,500"]),
            ("june 1,000,000", vec!["june", "[ ]", "1,000,000"]),
            ("12 june 1,500", vec!["12", "[ ]", "june", "[ ]", "1,500"]),
            ("spring 12,500", vec!["spring", "[ ]", "12,500"]),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        // Past the numbers a token holds, its groups are no number.
        assert_eq!(en("9,999,999,999,999,999,999").len(), 13);
        // Russian writes its groups apart, and a comma is none of them.
        assert_eq!(cut(&ru("1,000")), ["1", "[,]", "000"]);
    }

    #[test]
    fn a_year_by_its_name_has_more_than_four_digits() {
        for (input, value, width) in [
            ("year 12000", 12_000, 5),
            ("Year, 12000", 12_000, 5),
            ("year: 170,000,000", 170_000_000, 9),
        ] {
            let tokens = en(input);
            let digits = Digits { value, width };
            assert_eq!(cut(&tokens), [input]);
            assert_eq!(kind(&tokens, 0), Some(Kind::NamedYear(digits)), "{input}");
            assert_eq!(tokens.first().and_then(Token::named_year), Some(value));
        }
        for (input, expected) in [
            ("year 1985", vec!["year", "[ ]", "1985"]),
            ("year 1,985", vec!["year", "[ ]", "1,985"]),
            ("month 12000", vec!["month", "[ ]", "12000"]),
            ("year 12000s", vec!["year", "[ ]", "12000s"]),
            ("year 12000/x", vec!["year 12000", "/", "x"]),
            ("1/year 12000", vec!["1", "/", "year 12000"]),
            ("year 12000 bc", vec!["year", "[ ]", "12000 bc"]),
            ("year", vec!["year"]),
        ] {
            assert_eq!(cut(&en(input)), expected, "{input}");
        }
        assert_eq!(en("12000").first().and_then(Token::named_year), None);
    }

    #[test]
    fn a_sub_year_code_before_an_era_is_cut_from_its_year() {
        assert_eq!(cut(&en("1985-30 BC")), ["1985", "-", "30 BC"]);
        assert_eq!(
            cut(&ru("1985-30 г. до н. э.")),
            ["1985", "-", "30 г. до н. э."]
        );
        assert_eq!(cut(&en("-1985-30 BC")), ["-", "1985", "-", "30 BC"]);
        // A month is not, nor is a code with no era after it.
        assert_eq!(cut(&en("1985-12 BC")), ["1985-12 BC"]);
        assert_eq!(cut(&en("1985-30 June")), ["1985-30", "[ ]", "June"]);
        assert_eq!(cut(&en("1985-30 AD 5")), ["1985-30", "[ ]", "AD 5"]);
        // The year is read as it is without the code, and no EDTF text before it
        // runs into it.
        assert_eq!(
            opened(&en("-1985-30 BC")),
            [(2, String::from("-1985"), Form::Typed)]
        );
        assert_eq!(
            opened(&en("-2000/-1985-30 BC")),
            [(2, String::from("-2000/"), Form::Typed)]
        );
    }

    #[test]
    fn an_era_put_after_an_item_is_cut_as_if_it_were_typed() {
        for item in [
            "500",
            "1500-1400",
            "510-08",
            "1985-04",
            "1985-30",
            "june 1985-30",
            "15/03/44",
            "500 \u{433}.",
            "500 \u{438}\u{44e}\u{43d}\u{44f}",
            "y-17000",
            "5 \u{432}\u{435}\u{43a}",
            "5\u{432}",
        ] {
            let lang = lang_for(Language::Russian);
            let typed = format!(
                "{item} \u{434}\u{43e} \u{43d}\u{430}\u{448}\u{435}\u{439} \u{44d}\u{440}\u{44b}"
            );
            let cut = |tokens: Vec<Token<'_>>| -> Vec<(Kind, Vec<Written>)> {
                tokens
                    .into_iter()
                    .map(|token| (token.kind, token.written))
                    .collect()
            };
            assert_eq!(
                cut(before_era(&lex(item, lang), true, lang)),
                cut(lex(&typed, lang)),
                "{item}"
            );
        }
    }

    #[test]
    fn no_edtf_text_runs_into_an_era() {
        // "-0044" and the interval are EDTF, and neither is what is written.
        assert_eq!(opened(&en("-0044 BC")), []);
        assert_eq!(
            opened(&en("1985-04-12/1990-05-06 BC")),
            [
                (1, String::from("1985-04"), Form::Typed),
                (3, String::from("1985-04-12/1990"), Form::Typed)
            ]
        );
        // A text before the word is left as it is.
        assert_eq!(
            opened(&en("1985-04 44 BC")),
            [(1, String::from("1985-04"), Form::Typed)]
        );
    }

    #[test]
    fn a_word_longer_than_an_arm_reads_is_cut() {
        let tokens = en("  1-2-3 1-2-3-4,x");
        let lengths: Vec<usize> = words(&tokens).map(<[_]>::len).collect();
        assert_eq!(lengths, [5, 6, 1, 1]);
    }
}

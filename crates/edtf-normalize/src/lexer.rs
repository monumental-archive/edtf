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
//! gives what a spaced hyphen gives in its place (N4).

use alloc::{string::String, vec::Vec};

use edtf_core::{Edtf, Qualifier};

use crate::{engine::elided_end, tables::Lang};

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
    /// Separates words, as a space does.
    Comma,
    /// Separates words.
    Space,
    /// Opens a shortened year ("'80s"), or joins a suffix to it ("1980's").
    Apostrophe,
    /// Ends an abbreviation ("jan."), or separates the fields of a numeric
    /// date. Noise after a word.
    Stop,
    /// Noise after a leading word ("circa: 1920").
    Colon,
    /// EDTF's qualification symbols, with what each says.
    Symbol(Qualifier),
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
        '\'' => Class::Apostrophe,
        '.' => Class::Stop,
        ':' => Class::Colon,
        '?' => symbol(true, false),
        '~' => symbol(false, true),
        '%' => symbol(true, true),
        _ if DASHES.contains(&c) => Class::Dash,
        _ if c.is_whitespace() => Class::Space,
        _ => Class::Letter,
    }
}

/// Whether `c` is a hyphen.
fn is_hyphen(c: char) -> bool {
    class(c) == Class::Hyphen
}

/// Whether `c` is a qualification symbol.
fn is_symbol(c: char) -> bool {
    matches!(class(c), Class::Symbol(_))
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
    /// The number.
    pub value: u32,
    /// How many digits it is written with, five at most.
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
    /// A date unit, or any other text core reads as EDTF ([`edtf`] gives the
    /// value).
    ///
    /// `fields` are the numbers of a date written in digits alone
    /// ("1985-04"), which a one-digit day may follow ("1985-04-1"); any
    /// other text has none.
    Date {
        /// The numbers, left to right.
        fields: Vec<Digits>,
    },
    /// A numeric date written with one of `/` and `.` ("12/04/1985").
    Numeric {
        /// Its two or three numbers, left to right.
        fields: Vec<Digits>,
    },
    /// An approximate prefix written onto a number ("c.1860").
    Prefix,
    /// A word of the tables, or text nothing reads.
    Word,
    /// Several words that one table row holds ("no later than").
    Phrase(&'static [&'static str]),
    /// One qualification symbol at the end of a word ("1860?").
    Symbol(Qualifier),
    /// A typographic dash, or a hyphen that is neither inside a date unit
    /// nor part of a table word or suffix: the only place a range is cut.
    Hyphen,
    /// A solidus between two texts that are not one date.
    Solidus,
    /// A comma, which separates words as a space does.
    Comma,
    /// White space, or the empty text on each side of a typographic dash.
    Space,
}

/// EDTF that begins at a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    /// How many tokens it is written with: several where a sign ("-0044"),
    /// a qualifier ("1984?") or an interval's own hyphens are tokens too.
    len: usize,
    /// The value core reads.
    pub value: Edtf,
    /// Whether core reads it only once its letters are folded (N18).
    pub folded: bool,
}

/// One token of an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token<'text> {
    /// What it is.
    pub kind: Kind,
    /// Its text as typed.
    pub typed: &'text str,
    /// Its text as the tables are compared with it: lower case, ASCII
    /// digits, one hyphen, one apostrophe. A phrase is its row's words.
    pub folded: String,
    /// Every EDTF text that begins here and that an arm may read whole.
    written: Vec<Written>,
}

impl<'text> Token<'text> {
    /// `typed` as a token, before any EDTF text is known to begin at it.
    fn new(kind: Kind, typed: &'text str) -> Self {
        Self {
            kind,
            typed,
            folded: typed.chars().flat_map(fold).collect(),
            written: Vec::new(),
        }
    }

    /// Whether it separates words.
    pub(crate) const fn is_blank(&self) -> bool {
        matches!(self.kind, Kind::Comma | Kind::Space)
    }

    /// Whether an arm may cut the text here: at a blank or a hyphen.
    const fn is_cut(&self) -> bool {
        self.is_blank() || matches!(self.kind, Kind::Hyphen)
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

/// The first word of `tokens`, and what follows it.
pub(crate) fn first_word<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> Option<(&'list [Token<'text>], &'list [Token<'text>])> {
    let from = after_blanks(tokens);
    let end = from.iter().position(Token::is_blank).unwrap_or(from.len());
    let (word, rest) = from.split_at_checked(end)?;
    (!word.is_empty()).then(|| (word, trimmed(rest)))
}

/// The last word of `tokens`, and what precedes it.
pub(crate) fn last_word<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> Option<(&'list [Token<'text>], &'list [Token<'text>])> {
    let to = trimmed(tokens);
    let start = to
        .iter()
        .rposition(Token::is_blank)
        .map_or(0, |at| at.saturating_add(1));
    let (rest, word) = to.split_at_checked(start)?;
    (!word.is_empty()).then(|| (trimmed(rest), word))
}

/// The words of `tokens`, left to right.
pub(crate) fn words<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> impl Iterator<Item = &'list [Token<'text>]> {
    tokens
        .split(Token::is_blank)
        .filter(|word| !word.is_empty())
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

/// The EDTF value `tokens` are, taken whole.
pub(crate) fn edtf<'list>(tokens: &'list [Token<'_>]) -> Option<&'list Written> {
    let first = tokens.first()?;
    first.written.iter().find(|w| w.len == tokens.len())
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

/// `text` as digits: one to five of them and nothing else.
fn digits(text: &str) -> Option<Digits> {
    let number: String = text.chars().map(ascii).collect();
    let width = number.len();
    let all = text.chars().all(|c| class(c) == Class::Digit);
    let value = number.parse().ok().filter(|_| all && width <= 5)?;
    Some(Digits { value, width })
}

/// The one place text is read as EDTF (N18).
///
/// It is tried as typed, then folded: the language's lookalike letters read
/// as the EDTF letters they stand for, and ASCII letters upper-cased. The
/// flag says whether the fold was needed.
fn read_edtf(text: &str, lang: &Lang) -> Option<(Edtf, bool)> {
    let typed: String = text.chars().map(ascii).collect();
    if let Ok(value) = Edtf::parse(&typed) {
        return Some((value, false));
    }
    let folded: String = typed.chars().map(|c| lang.edtf_letter(c)).collect();
    Some((Edtf::parse(&folded).ok()?, true))
}

/// Whether `text` is `NNNN-NN` with a sub-year code 21 to 41 that is also
/// an elided end year ("1914-21").
///
/// It is no EDTF token: the range grammar reads its hyphen, and gives both
/// readings where a span may stand (N13).
fn collides(text: &str) -> bool {
    let (year, code) = cut_while(text, |c| !is_hyphen(c));
    let Some((start, end)) = digits(year).zip(code.strip_prefix(is_hyphen).and_then(digits)) else {
        return false;
    };
    start.width == 4
        && end.width == 2
        && u8::try_from(end.value).is_ok_and(|code| {
            (21..=41).contains(&code) && elided_end(i64::from(start.value), code).is_some()
        })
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
            !matches!(class(c), Class::Space | Class::Dash)
        });
        let (dashes, after_dashes) = cut_while(after_run, |c| class(c) == Class::Dash);
        lexer.push(Kind::Space, space);
        lexer.run(run);
        lexer.dashes(dashes);
        rest = after_dashes;
    }
    join_phrases(input, lexer.tokens, lang)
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

    /// Add each of `dashes` as a word of its own: the tokens of " - ", its
    /// spaces empty.
    fn dashes(&mut self, dashes: &'text str) {
        for dash in dashes.split_inclusive(|_| true) {
            self.tokens.extend([
                Token::new(Kind::Space, ""),
                Token::new(Kind::Hyphen, dash),
                Token::new(Kind::Space, ""),
            ]);
        }
    }

    /// Read the text between two spaces or typographic dashes.
    ///
    /// A set or a datetime is one token, and a set keeps its commas (N18);
    /// any other comma separates words.
    fn run(&mut self, run: &'text str) {
        if let Some((Edtf::Set(_) | Edtf::DateTime(_), _)) = read_edtf(run, self.lang) {
            let first = self.tokens.len();
            self.push(Kind::Date { fields: Vec::new() }, run);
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
    /// Read one word: its pieces and the hyphens between them.
    fn word(&mut self, word: &'text str) {
        let first = self.tokens.len();
        let mut rest = self.piece(word);
        while let Some(hyphen) = rest.chars().next() {
            let (typed, after_hyphen) = rest.split_at(hyphen.len_utf8());
            self.push(Kind::Hyphen, typed);
            rest = self.piece(after_hyphen);
        }
        self.write(word, first);
    }

    /// Read what `text` starts with, up to a hyphen that may separate a
    /// range or the end. What is left is empty or starts with that hyphen.
    fn piece(&mut self, text: &'text str) -> &'text str {
        let (prefix, number) = self.prefix(text).unwrap_or(("", text));
        self.push(Kind::Prefix, prefix);
        let unit = heads(number).rfind(|&(unit, rest)| self.is_unit(unit, rest));
        if let Some((unit, rest)) = unit {
            let date = unit.trim_end_matches(is_symbol);
            let fields = date.split(is_hyphen).map(digits).collect::<Option<_>>();
            self.push(
                Kind::Date {
                    fields: fields.unwrap_or_default(),
                },
                date,
            );
            self.symbols(unit, date);
            return rest;
        }
        // A hyphen inside a suffix or a table word ("11-й", "twenty-first")
        // is part of it.
        let (piece, rest) = heads(number)
            .rfind(|&(head, _)| {
                let core = head.trim_end_matches(is_symbol);
                self.numeral(core).is_some() || self.lettered(core).is_some()
            })
            .or_else(|| heads(number).next())
            .unwrap_or((number, ""));
        let core = piece.trim_end_matches(is_symbol);
        self.core(core);
        self.symbols(piece, core);
        rest
    }

    /// Add the symbols `text` ends with, after `core`.
    fn symbols(&mut self, text: &'text str, core: &str) {
        let mut rest = text.strip_prefix(core).unwrap_or_default();
        while let Some(symbol) = rest.chars().next() {
            let (typed, after_symbol) = rest.split_at(symbol.len_utf8());
            if let Class::Symbol(qualifier) = class(symbol) {
                self.push(Kind::Symbol(qualifier), typed);
            }
            rest = after_symbol;
        }
    }

    /// Read a piece without its symbols: one token, or the texts between
    /// its solidi.
    fn core(&mut self, core: &'text str) {
        let whole = self
            .numeral(core)
            .or_else(|| read_edtf(core, self.lang).map(|_| Kind::Date { fields: Vec::new() }))
            .or_else(|| numeric(core));
        if let Some(kind) = whole {
            self.push(kind, core);
            return;
        }
        let mut rest = core;
        while !rest.is_empty() {
            let (part, after_part) = cut_while(rest, |c| class(c) != Class::Solidus);
            if let Some((ordinal, kind, letter)) = self.lettered(part) {
                self.push(kind, ordinal);
                self.push(Kind::Word, letter);
            } else {
                let kind = self.numeral(part).or_else(|| numeric(part));
                self.push(kind.unwrap_or(Kind::Word), part);
            }
            let (solidus, after_solidus) = cut_while(after_part, |c| class(c) == Class::Solidus);
            self.push(Kind::Solidus, solidus);
            rest = after_solidus;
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
    /// never ends at a hyphen that opens a number suffix.
    fn is_unit(&self, unit: &str, rest: &str) -> bool {
        let date = unit.trim_end_matches(is_symbol);
        !self.opens_suffix(rest)
            && !collides(date)
            && matches!(
                read_edtf(date, self.lang),
                Some((Edtf::Date(date), _)) if date.month().is_some()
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
            .any(|end| end.is_empty() || end.starts_with(|c| is_hyphen(c) || is_symbol(c)))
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

    /// Whether `text` is letters the language reads as Roman digits (N15).
    fn is_roman(&self, text: &str) -> bool {
        self.lang.roman_centuries
            && !text.is_empty()
            && text
                .chars()
                .flat_map(fold)
                .all(|letter| self.lang.roman_digit(letter).is_some())
    }

    /// Record every EDTF text in `word`, whose tokens start at `first`.
    fn write(&mut self, word: &str, first: usize) {
        let mut found = Vec::new();
        let mut rest = word;
        let mut tokens = self.tokens.get(first..).unwrap_or_default();
        let mut opens = Opens::Word;
        while let Some((token, after_token)) = tokens.split_first() {
            found.push(written(rest, tokens, opens, self.lang));
            opens = match token.kind {
                Kind::Prefix => Opens::Word,
                Kind::Hyphen => Opens::Date,
                _ => Opens::Nothing,
            };
            rest = rest.strip_prefix(token.typed).unwrap_or_default();
            tokens = after_token;
        }
        for (token, texts) in self.tokens.iter_mut().skip(first).zip(found) {
            token.written = texts;
        }
    }
}

/// What may begin at a token, by what stands before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opens {
    /// A whole word, which any EDTF value may be: at its start, or after an
    /// approximate prefix.
    Word,
    /// One date, a range's end: after a hyphen.
    Date,
    /// Nothing an arm reads by itself.
    Nothing,
}

/// Every EDTF text that begins at the first of `tokens`, which are `text`
/// and end a word.
///
/// A text ends where an arm may cut: at the word's end, before a hyphen or
/// around the first symbol. One date holds [`DATE_HYPHENS`] hyphens at most;
/// a whole word may be an interval, which holds more.
fn written(text: &str, tokens: &[Token<'_>], opens: Opens, lang: &Lang) -> Vec<Written> {
    let mut found = Vec::new();
    let mut hyphens = 0_usize;
    let mut rest = text;
    let mut left = tokens;
    let mut in_symbols = false;
    while let Some((token, after_token)) = left.split_first() {
        if opens == Opens::Nothing || (opens == Opens::Date && hyphens > DATE_HYPHENS) {
            break;
        }
        hyphens = hyphens.saturating_add(usize::from(token.kind == Kind::Hyphen));
        rest = rest.strip_prefix(token.typed).unwrap_or_default();
        left = after_token;
        let symbol = matches!(token.kind, Kind::Symbol(_));
        let repeated = symbol && in_symbols;
        in_symbols = symbol;
        let ends = match left.first().map(|next| &next.kind) {
            None | Some(Kind::Hyphen | Kind::Symbol(_)) => {
                hyphens <= DATE_HYPHENS || rest.chars().all(is_symbol)
            }
            Some(_) => false,
        };
        if repeated || !ends {
            continue;
        }
        let whole = text.strip_suffix(rest).unwrap_or_default();
        if let Some((value, folded)) = read_edtf(whole, lang).filter(|_| !collides(whole)) {
            found.push(Written {
                len: tokens.len().saturating_sub(left.len()),
                value,
                folded,
            });
        }
    }
    found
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

// ---------------------------------------------------------------------------
// Phrases

/// `tokens` with every run of words that one table row holds made one
/// token, the longest row first.
fn join_phrases<'text>(
    input: &'text str,
    tokens: Vec<Token<'text>>,
    lang: &Lang,
) -> Vec<Token<'text>> {
    let mut joined: Vec<Token<'text>> = Vec::with_capacity(tokens.len());
    let mut rest = tokens.into_iter();
    let mut at = 0_usize;
    loop {
        let phrase = joined
            .last()
            .is_none_or(Token::is_cut)
            .then(|| phrase_at(rest.as_slice(), lang))
            .flatten();
        let next = match phrase {
            Some((row, len)) => {
                let width = rest.by_ref().take(len).map(|token| token.typed.len()).sum();
                input
                    .split_at_checked(at)
                    .and_then(|(_, from)| from.split_at_checked(width))
                    .map(|(typed, _)| Token {
                        kind: Kind::Phrase(row),
                        typed,
                        folded: row.join(" "),
                        written: Vec::new(),
                    })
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

/// The longest row of several words that `tokens` start with, and how many
/// tokens it takes.
fn phrase_at(tokens: &[Token<'_>], lang: &Lang) -> Option<(&'static [&'static str], usize)> {
    let eras = lang.eras.iter().map(|&(row, _)| (row, Stops::Ignored));
    let modifiers = lang
        .modifiers
        .iter()
        .map(|&(row, _)| (row, Stops::EndIgnored));
    let opens = lang
        .open_phrases
        .iter()
        .map(|&(row, _)| (row, Stops::EndIgnored));
    let undated = lang.explicit_no_date.iter().map(|&row| (row, Stops::Kept));
    eras.chain(modifiers)
        .chain(opens)
        .chain(undated)
        .filter(|(row, _)| row.len() > 1)
        .filter_map(|(row, stops)| Some((row, row_length(tokens, row, stops)?)))
        .max_by_key(|(row, _)| row.len())
}

/// How many tokens `row` takes where `tokens` start with its words, each a
/// whole word.
fn row_length(tokens: &[Token<'_>], row: &[&str], stops: Stops) -> Option<usize> {
    let mut rest = tokens;
    for word in row {
        let (first, after_word) = after_blanks(rest).split_first()?;
        let ends = after_word
            .first()
            .is_none_or(|next| next.is_cut() || matches!(next.kind, Kind::Symbol(_)));
        if !first.is(word, stops) || !ends {
            return None;
        }
        rest = after_word;
    }
    tokens.len().checked_sub(rest.len())
}

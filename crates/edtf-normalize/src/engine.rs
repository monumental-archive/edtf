// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The language-neutral pattern grammar.
//!
//! Preprocessing, qualifier stripping, and the ordered match arms.
//! Everything language-specific comes in through a [`Lang`] table set.
//! Whole-input only — no substring extraction (N11); anything unmatched is
//! `NoMatch`, never a guess.
//!
//! Values are built through `edtf_core`'s validating constructors and
//! rendered via its canonical `Display` ([`outcome_from`]). A constructor's
//! refusal is the calendar check: it turns e.g. a February 31 into
//! [`Expr::Impossible`], and the input fails closed (N14). A value core
//! built is valid EDTF by construction (D31), so nothing is re-parsed.

use core::iter;

use alloc::{
    format,
    string::{String, ToString as _},
    vec,
    vec::Vec,
};

use edtf_core::{
    Bound, BoundDate, Date, DateField, Edtf, Interval, IntervalEndpoint, Qualifier, Set,
    SetElement, SetKind, SetRange, ValueError, Year, YearKind,
};

use crate::{
    Ambiguous, Interpretation, NoMatchReason, Normalized, Note, NumericOrder, Options, Outcome,
    tables::{Lang, Open, Span, lang_for, season_name},
};

// ---------------------------------------------------------------------------
// Internal shapes

/// A matched expression before qualification and rendering.
#[derive(Debug, Clone)]
enum Expr {
    /// A single date.
    Date(Date),
    /// An interval, from the prose grammar or an EDTF token.
    Interval(Interval),
    /// One year of a span, `[lo..hi]` (ISO 8601-2 6.2, 6.3 c): a century
    /// part, or a BC century (N1, N2). `mask` is the looser date a qualifier
    /// falls back to, since a range inside a set cannot carry one (D27).
    Part {
        /// The span's first year.
        lo: Date,
        /// The span's last year.
        hi: Date,
        /// The century's digit mask, where it has one (`18XX`).
        mask: Option<Date>,
    },
    /// A one-of set the grammar built (6.2): before/after (N8) or "or"
    /// alternatives (N14).
    OneOf(Vec<SetElement>),
    /// Any other EDTF value an EDTF token holds: a set or a datetime. It
    /// reads as a whole input and as an "or" alternative only (N18).
    Value(Edtf),
    /// A reading the calendar refuses: core's constructors would not build
    /// it (February 30, a reversed span). It is a reading all the same, so
    /// the whole input fails closed as an impossible date (N14).
    Impossible,
}

impl From<Edtf> for Expr {
    fn from(value: Edtf) -> Self {
        match value {
            Edtf::Date(d) => Self::Date(d),
            Edtf::Interval(iv) => Self::Interval(iv),
            other @ (Edtf::DateTime(_) | Edtf::Set(_)) => Self::Value(other),
        }
    }
}

/// One reading of an ambiguous input.
#[derive(Debug, Clone)]
struct Candidate {
    /// The expression this reading denotes.
    expr: Expr,
    /// How the reading is described to a caller ("day-month-year", …).
    reading: String,
    /// Why this reading exists.
    notes: Vec<Note>,
}

/// Every reading a phrase, or a part of one, admits: never empty. One
/// candidate is a plain answer; several are reported, never picked from.
type Reading = Vec<Candidate>;

/// The most combinations of readings one construct builds: six independent
/// two-way ambiguities (N19).
pub(crate) const MAX_COMBINATIONS: usize = 64;

/// A construct whose parts' readings combine in more ways than can be
/// listed (N19).
///
/// It refuses the whole input. It is an error and not a missing reading, so
/// no arm of the grammar is tried after it.
#[derive(Debug, Clone, Copy)]
struct TooManyReadings;

/// A reading with one candidate.
fn one(expr: Expr, notes: Vec<Note>) -> Reading {
    vec![Candidate {
        expr,
        reading: String::new(),
        notes,
    }]
}

// ---------------------------------------------------------------------------
// Construction helpers: every value is built through core's constructors

/// The expression for a date core built, or the impossible reading for
/// one it refused (N14).
fn checked(date: Result<Date, ValueError>) -> Expr {
    date.map_or(Expr::Impossible, Expr::Date)
}

/// A four-digit `Year` for `year`, or `None` outside the standard range.
fn year_of(year: i64) -> Option<Year> {
    if !(-9999..=9999).contains(&year) {
        return None;
    }
    Year::from_value(year).ok()
}

/// A `Year` for any value, in the one form core accepts for it: four
/// digits within ±9999, `Y`-prefixed beyond (ISO 8601-2 4.7.2).
fn year_any(y: i64) -> Option<Year> {
    Year::from_value(y).ok()
}

/// A year-precision `Date`.
fn date_y(year: i64) -> Option<Date> {
    Date::new(year_of(year)?, None, None).ok()
}

/// A date of `year` with `month` and, when given, `day`: no reading
/// when a part has more than two digits, the impossible reading when the
/// calendar has no such month or day (N14).
fn dated(year: Year, month: u8, day: Option<u8>) -> Option<Expr> {
    let month_field = DateField::from_value(month).ok()?;
    let day_field = day.map(DateField::from_value).transpose().ok()?;
    Some(checked(Date::new(year, Some(month_field), day_field)))
}

/// A month-precision date, or `None` if the year is out of range.
fn date_ym(year: i64, month: u8) -> Option<Expr> {
    dated(year_of(year)?, month, None)
}

/// A day-precision date, or `None` if the year is out of range.
fn date_ymd(year: i64, month: u8, day: u8) -> Option<Expr> {
    dated(year_of(year)?, month, Some(day))
}

/// `XXXX` year for the missing-year forms (N9).
fn masked_year() -> Option<Year> {
    Year::new(YearKind::Standard {
        negative: false,
        digits: [None; 4],
    })
    .ok()
}

/// A year of the common era from its leading digits, the rest unspecified.
fn masked_date(digits: [Option<u8>; 4]) -> Result<Date, ValueError> {
    let year = Year::new(YearKind::Standard {
        negative: false,
        digits,
    })?;
    Date::new(year, None, None)
}

/// `198X` from the two leading digits (19) and the tens digit (8).
fn decade_date(hundreds: u8, tens: u8) -> Expr {
    checked(masked_date([
        Some(hundreds / 10),
        Some(hundreds % 10),
        Some(tens),
        None,
    ]))
}

/// `18XX` from the two leading digits. A BC century has no mask (D21).
fn century_date(hundreds: u8) -> Option<Date> {
    masked_date([Some(hundreds / 10), Some(hundreds % 10), None, None]).ok()
}

/// An interval expression between two dates, or the impossible reading
/// when the end precedes the start (D18).
fn interval(a: Date, b: Date) -> Expr {
    Interval::new(IntervalEndpoint::Date(a), IntervalEndpoint::Date(b))
        .map_or(Expr::Impossible, Expr::Interval)
}

// ---------------------------------------------------------------------------
// Token classifiers

/// Parse an all-digit token as a number.
fn num(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// The token without its trailing full stops.
fn strip_dot(t: &str) -> &str {
    t.trim_end_matches('.')
}

/// Compare a token to a dotless table word, ignoring '.' in the token
/// ("н.э." matches "нэ", "b.c." matches "bc").
fn eq_dotless(token: &str, word: &str) -> bool {
    let mut w = word.chars();
    for c in token.chars() {
        if c == '.' {
            continue;
        }
        if w.next() != Some(c) {
            return false;
        }
    }
    w.next().is_none()
}

/// Look a token up in a word table, its trailing full stops ignored.
fn table_u8(t: &str, table: &[(&str, u8)]) -> Option<u8> {
    let word = strip_dot(t);
    table
        .iter()
        .find(|&&(name, _)| name == word)
        .map(|&(_, value)| value)
}

/// "19", "19th", "19-й", or "nineteenth" as a cardinal.
fn ordinal_num(t: &str, lang: &Lang) -> Option<u32> {
    if let Some(v) = num(t) {
        return Some(v);
    }
    for suffix in lang.ordinal_suffixes {
        if let Some(v) = t.strip_suffix(suffix).and_then(num) {
            return Some(v);
        }
    }
    lang.ordinal_words
        .iter()
        .find(|(w, _)| *w == t)
        .map(|&(_, v)| v)
}

/// Roman numeral ("xix" → 19).
///
/// Latin letters are read in either case: preprocessing keeps an EDTF
/// token as typed, and "XXXX" is one ("XXXX века" → `39XX`). The
/// language's lookalike letters are read too, from its `roman_letters`
/// table — Russian sources routinely type "ХІХ век" with Cyrillic Х (N15).
/// Every letter is lower-cased first, so a kept token in upper-case
/// lookalikes ("ХХХХ века") reads as well.
fn roman_num(t: &str, lang: &Lang) -> Option<u32> {
    // Read from the right, a letter counts against the total where a larger
    // one follows it. The total is signed: "xiiiiiiv" passes below zero on
    // its way to 9.
    let mut total: i64 = 0;
    let mut largest: u32 = 0;
    for letter in t.chars().flat_map(char::to_lowercase).rev() {
        let value = match letter {
            'i' => 1,
            'v' => 5,
            'x' => 10,
            'l' => 50,
            'c' => 100,
            'd' => 500,
            'm' => 1000,
            other => lang
                .roman_letters
                .iter()
                .find(|&&(lookalike, _)| lookalike == other)
                .map(|&(_, value)| value)?,
        };
        total = if value < largest {
            total.checked_sub(i64::from(value))?
        } else {
            largest = value;
            total.checked_add(i64::from(value))?
        };
    }
    u32::try_from(total).ok()
}

/// The two leading digits of the `n`th century, 1 to 99: 18 for the 19th.
///
/// There is no century 0 ("0-1в"): the subtraction refuses it.
fn hundreds_of(n: u32) -> Option<u8> {
    u8::try_from(n.checked_sub(1)?).ok().filter(|&h| h < 99)
}

/// Ordinal in century position, as the century's two leading digits.
///
/// Digits, suffixed digits, ordinal words, and Roman numerals where the
/// language uses them. The bool records the Roman-numeral provenance
/// (surfaced as `Note::RomanCentury`, N15).
fn century_ordinal(t: &str, lang: &Lang) -> Option<(u8, bool)> {
    if let Some(n) = ordinal_num(t, lang) {
        return Some((hundreds_of(n)?, false));
    }
    if lang.roman_centuries {
        return Some((hundreds_of(roman_num(t, lang)?)?, true));
    }
    None
}

/// A number that can be a month: 1 to 12.
fn month_of(n: u32) -> Option<u8> {
    u8::try_from(n).ok().filter(|m| (1..=12).contains(m))
}

/// A number that can be a day of a month: 1 to 31.
fn day_of(n: u32) -> Option<u8> {
    u8::try_from(n).ok().filter(|d| (1..=31).contains(d))
}

/// Day-of-month token: 1–2 digits with optional ordinal suffix.
fn day_num(t: &str, lang: &Lang) -> Option<u8> {
    let digits = lang
        .ordinal_suffixes
        .iter()
        .find_map(|s| t.strip_suffix(s))
        .unwrap_or(t);
    if digits.len() > 2 {
        return None;
    }
    day_of(num(digits)?)
}

/// Year token: 3–4 digits, nonzero.
fn year_num(t: &str) -> Option<i64> {
    if t.len() < 3 || t.len() > 4 {
        return None;
    }
    num(t).filter(|&v| v >= 1).map(i64::from)
}

// ---------------------------------------------------------------------------
// Preprocessing and qualifier stripping

/// The one place input is read as EDTF (N18).
///
/// The text is tried as typed, then folded: the language's lookalike
/// letters read as the EDTF letters they stand for, and ASCII letters
/// upper-cased. The flag says whether the fold changed the text.
fn edtf_token(t: &str, lang: &Lang) -> Option<(Edtf, bool)> {
    let upper: String = t
        .chars()
        .map(|c| {
            lang.edtf_letters
                .iter()
                .find(|&&(l, _)| l == c)
                .map_or(c, |&(_, e)| e)
                .to_ascii_uppercase()
        })
        .collect();
    let folded = (upper != t).then_some((upper.as_str(), true));
    iter::once((t, false))
        .chain(folded)
        .find_map(|(text, fold)| Some((Edtf::parse(text).ok()?, fold)))
}

/// Unify dashes and collapse whitespace; lower-case every prose token.
///
/// Per whitespace-separated token: an EDTF token is kept as typed (its
/// letters and commas are notation, N18); any other is lower-cased, its
/// apostrophes unified and its commas dropped. A token the range splitter
/// cuts (`range_pieces`) is taken piece by piece, so an EDTF piece keeps
/// its case as a whole EDTF token does (N4).
fn preprocess(input: &str, opts: Options, lang: &Lang) -> String {
    let kept_or_folded = |text: &str| {
        if edtf_token(text, lang).is_some() {
            String::from(text)
        } else {
            text.to_lowercase()
                .replace('\u{2019}', "'")
                .replace(',', " ")
        }
    };
    let words: Vec<String> = input
        .replace(['\u{2013}', '\u{2014}'], "-")
        .split_whitespace()
        .map(|tok| {
            if edtf_token(tok, lang).is_some() {
                return String::from(tok);
            }
            // A token the range splitter cuts is read piece by piece, so an
            // EDTF piece ("XXXX-01" in "XXXX-01-1985") is kept as typed too.
            let pieces: Vec<String> = range_pieces(tok, opts, lang)
                .into_iter()
                .map(kept_or_folded)
                .collect();
            pieces.join("-")
        })
        .collect();
    // A comma folds to a space, so the text is cut into words again.
    let text = words.join(" ");
    let toks: Vec<&str> = text.split_whitespace().collect();
    toks.join(" ")
}

/// Strip noise and qualifier words from around an expression.
///
/// Leading noise ("the", "в"), trailing noise ("гг.", "года"), leading and
/// trailing qualifier words, attached approximate prefixes ("c1860",
/// "ок.1920") and a trailing `?`, `~` or `%` on the last token ("1868-1871?").
/// Returns the remainder and the accumulated whole-expression qualifier
/// (N10). Text that is one EDTF token ("1984?/2004~") carries its own
/// qualifiers and is returned untouched (N18).
fn strip_qualifiers(s: &str, lang: &Lang) -> (String, Qualifier) {
    let mut toks: Vec<&str> = s.split(' ').filter(|t| !t.is_empty()).collect();
    let mut q = Qualifier::default();
    if let [t] = toks.as_slice() {
        if edtf_token(t, lang).is_some() {
            return (String::from(*t), q);
        }
    }
    loop {
        if let [first, _, ..] = toks.as_slice() {
            let head = strip_dot(first.trim_end_matches(':'));
            if lang.noise_leading.contains(&head) {
                toks.remove(0);
                continue;
            }
            if lang.approx_leading.contains(&head) {
                q.approximate = true;
                toks.remove(0);
                continue;
            }
            if lang.uncertain_leading.contains(&head) {
                q.uncertain = true;
                toks.remove(0);
                continue;
            }
        }
        if let Some(first) = toks.first_mut() {
            let attached = lang.approx_attached.iter().find_map(|prefix| {
                first
                    .strip_prefix(prefix)
                    .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            });
            if let Some(rest) = attached {
                q.approximate = true;
                *first = rest;
                continue;
            }
        }
        if let [_, .., last] = toks.as_slice() {
            let tail = strip_dot(last);
            if lang.noise_trailing.contains(&tail) {
                toks.pop();
                continue;
            }
            if lang.approx_trailing.contains(&tail) {
                q.approximate = true;
                toks.pop();
                continue;
            }
            if lang.uncertain_trailing.contains(&tail) {
                q.uncertain = true;
                toks.pop();
                continue;
            }
        }
        if let Some(last) = toks.last_mut() {
            let mut chars = last.chars();
            if let Some(symbol @ ('?' | '~' | '%')) = chars.next_back() {
                q.uncertain |= symbol != '~';
                q.approximate |= symbol != '?';
                *last = chars.as_str();
                if last.is_empty() {
                    toks.pop();
                }
                continue;
            }
        }
        break;
    }
    (toks.join(" "), q)
}

/// `toks` without the leading tokens that `words` holds.
fn trim_leading<'toks, 'text>(toks: &'toks [&'text str], words: &[&str]) -> &'toks [&'text str] {
    let mut kept = toks;
    while let [first, rest @ ..] = kept {
        if !words.contains(&strip_dot(first)) {
            break;
        }
        kept = rest;
    }
    kept
}

/// `toks` without the trailing tokens that `words` holds.
fn trim_trailing<'toks, 'text>(toks: &'toks [&'text str], words: &[&str]) -> &'toks [&'text str] {
    let mut kept = toks;
    while let [rest @ .., last] = kept {
        if !words.contains(&strip_dot(last)) {
            break;
        }
        kept = rest;
    }
    kept
}

/// The tokens after a leading `phrase`, if `toks` starts with it.
fn after_phrase<'toks, 'text>(
    toks: &'toks [&'text str],
    phrase: &[&str],
) -> Option<&'toks [&'text str]> {
    let (head, rest) = toks.split_at_checked(phrase.len())?;
    head.iter()
        .zip(phrase)
        .all(|(t, w)| strip_dot(t) == *w)
        .then_some(rest)
}

// ---------------------------------------------------------------------------
// Eras

/// Split a trailing era phrase ("bc", "до н. э.") off the token list.
/// `true` = BC. Table order is longest-first, so "до н э" wins over "н э".
fn split_era<'toks, 'text>(
    toks: &'toks [&'text str],
    lang: &Lang,
) -> Option<(bool, &'toks [&'text str])> {
    lang.eras.iter().find_map(|&(phrase, bc)| {
        let (core, tail) = toks.split_at_checked(toks.len().checked_sub(phrase.len())?)?;
        tail.iter()
            .zip(phrase)
            .all(|(t, w)| eq_dotless(t, w))
            .then_some((bc, core))
    })
}

// ---------------------------------------------------------------------------
// Decades

/// What a decade token denotes, before a century is chosen.
#[derive(Clone, Copy)]
enum DecadeParse {
    /// "1860s", "1980-е": the century's two digits and the tens digit.
    Exact {
        /// The two leading digits (18).
        hundreds: u8,
        /// The tens digit (6), never 0.
        tens: u8,
    },
    /// "1900s": decade `190X` or century `19XX`, by the two leading digits
    /// (N6).
    CenturyAmbig(u8),
    /// "80s", "80-е" — tens digit only; century unknown (N6).
    Bare(u8),
}

/// Read a decade token ("60s", "1960s", "60-е"), if it is one.
fn decade_tok(t: &str, lang: &Lang) -> Option<DecadeParse> {
    let unquoted = t.strip_prefix('\'').unwrap_or(t);
    let digits = lang
        .decade_suffixes
        .iter()
        .find_map(|s| unquoted.strip_suffix(s))?;
    let v = num(digits)?;
    if v % 10 != 0 {
        return None;
    }
    let tens = u8::try_from(v / 10 % 10).ok()?;
    match digits.len() {
        4 => {
            let hundreds = u8::try_from(v / 100).ok()?;
            Some(if tens == 0 {
                DecadeParse::CenturyAmbig(hundreds)
            } else {
                DecadeParse::Exact { hundreds, tens }
            })
        }
        2 => Some(DecadeParse::Bare(tens)),
        _ => None,
    }
}

/// Turn a decade reading into a candidate set, honouring the options.
fn decade_single(parse: DecadeParse, opts: Options) -> Option<Reading> {
    let ambiguous = |expr: Expr, reading: String| Candidate {
        expr,
        reading,
        notes: vec![Note::DecadeAmbiguity],
    };
    Some(match parse {
        DecadeParse::Exact { hundreds, tens } => one(decade_date(hundreds, tens), Vec::new()),
        DecadeParse::CenturyAmbig(hundreds) => {
            let decade = u16::from(hundreds).checked_mul(10)?;
            vec![
                ambiguous(decade_date(hundreds, 0), format!("decade ({decade}X)")),
                ambiguous(
                    Expr::Date(century_date(hundreds)?),
                    format!("century ({hundreds}XX)"),
                ),
            ]
        }
        DecadeParse::Bare(tens) => match opts.default_century {
            None => [18, 19]
                .map(|hundreds| {
                    ambiguous(
                        decade_date(hundreds, tens),
                        format!("the {hundreds}{tens}0s"),
                    )
                })
                .into(),
            Some(century) => {
                let hundreds = u8::try_from(century.first_year() / 100).ok()?;
                one(
                    decade_date(hundreds, tens),
                    vec![Note::DefaultCenturyApplied],
                )
            }
        },
    })
}

// ---------------------------------------------------------------------------
// Centuries

/// "19th century", "19c", "XIX век", bare "xix" (Roman-numeral languages
/// only) → the century's two leading digits (`century_ordinal`), plus the
/// Roman-numeral provenance flag (N15). Era is split off by the caller.
fn century_toks(toks: &[&str], lang: &Lang) -> Option<(u8, bool)> {
    match toks {
        [t] => {
            // Attached single-letter century word: "19c", "19в".
            let bare = strip_dot(t);
            let attached = lang
                .century_words
                .iter()
                .filter(|w| w.chars().count() == 1)
                .find_map(|w| bare.strip_suffix(w))
                .and_then(|ordinal| century_ordinal(ordinal, lang));
            // A bare Roman numeral reads as a century where the language
            // writes centuries that way ("XIX—XX вв." endpoints) — but a
            // lone letter with no century word is too weak a signal.
            attached.or_else(|| {
                if !lang.roman_centuries || t.chars().count() < 2 {
                    return None;
                }
                Some((hundreds_of(roman_num(t, lang)?)?, true))
            })
        }
        [ordinal, word] if lang.century_words.contains(&strip_dot(word)) => {
            century_ordinal(ordinal, lang)
        }
        _ => None,
    }
}

/// The year `offset` years after a century's first.
///
/// The 19th century CE is 1800 to 1899 (ISO 8601-1 3.1.2.23: a century
/// begins with a year divisible by 100), the 2nd BC is -0199 to -0100 and
/// the 1st BC is -0099 to 0000 (year 0 exists; N2/N3).
fn century_year(hundreds: u8, bc: bool, offset: i64) -> Option<Date> {
    let first = if bc {
        i64::from(hundreds).checked_mul(-100)?.checked_sub(99)?
    } else {
        i64::from(hundreds).checked_mul(100)?
    };
    date_y(first.checked_add(offset)?)
}

/// Whole century as an expression: the digit mask where there is one.
fn century_expr(hundreds: u8, bc: bool) -> Option<(Expr, Vec<Note>)> {
    if !bc {
        return Some((Expr::Date(century_date(hundreds)?), vec![Note::CenturyMask]));
    }
    // edtf-core rejects unspecified digits in negative years (D21), and
    // the 1st century BC would need year -0000 anyway — a BC century is
    // a one-of range of its years, and the CenturyMask note would be a
    // lie for it (N2).
    Some((
        Expr::Part {
            lo: century_year(hundreds, true, 0)?,
            hi: century_year(hundreds, true, 99)?,
            mask: None,
        },
        vec![Note::AstronomicalYear, Note::BcCentury],
    ))
}

/// Early/mid/late/half of a century as a decade-rounded one-of range (N1).
fn century_part_expr(span: Span, hundreds: u8, bc: bool) -> Option<(Expr, Vec<Note>)> {
    let (first, last) = match span {
        Span::Early => (0, 29),
        Span::Mid => (30, 69),
        Span::Late => (70, 99),
        Span::FirstHalf => (0, 49),
        Span::SecondHalf => (50, 99),
    };
    let mut notes = vec![Note::CenturyPart];
    // A BC century has no mask (D21), so a qualified BC part is refused.
    let mask = if bc {
        notes.push(Note::AstronomicalYear);
        None
    } else {
        Some(century_date(hundreds)?)
    };
    Some((
        Expr::Part {
            lo: century_year(hundreds, bc, first)?,
            hi: century_year(hundreds, bc, last)?,
            mask,
        },
        notes,
    ))
}

// ---------------------------------------------------------------------------
// Numeric tokens ("12/04/1985", "7/2008", "1985/4")

/// The separator an all-numeric date uses, if it uses exactly one.
fn numeric_sep(t: &str) -> Option<char> {
    let mut sep = None;
    for c in ['/', '-', '.'] {
        if t.contains(c) {
            if sep.is_some() {
                return None; // mixed separators
            }
            sep = Some(c);
        }
    }
    sep
}

/// A day-month-year triple as an expression, if the parts are a real date.
fn dmy(day: u32, month: u32, year: i64) -> Option<Expr> {
    date_ymd(year, month_of(month)?, day_of(day)?)
}

/// Read an all-numeric date token, reporting every ordering it admits.
fn numeric_token(t: &str, opts: Options, lang: &Lang) -> Option<Reading> {
    let sep = numeric_sep(t)?;
    let parts: Vec<&str> = t.split(sep).collect();
    let vals: Vec<u32> = parts.iter().map(|p| num(p)).collect::<Option<_>>()?;
    match (parts.as_slice(), vals.as_slice()) {
        // Year first is order-unambiguous: 1985/04/12.
        ([first, _, _], &[year, month, day]) if first.len() == 4 => Some(one(
            dmy(day, month, i64::from(year))?,
            vec![Note::NumericUnambiguous],
        )),
        // Two small fields then a 4-digit year: the DMY/MDY minefield (N5).
        ([first, second, last], &[a, b, year])
            if last.len() == 4 && first.len() <= 2 && second.len() <= 2 =>
        {
            let day_first = dmy(a, b, i64::from(year));
            let month_first = dmy(b, a, i64::from(year));
            match (a > 12, b > 12) {
                (true, false) => Some(one(day_first?, vec![Note::NumericUnambiguous])),
                (false, true) => Some(one(month_first?, vec![Note::NumericUnambiguous])),
                (true, true) => None,
                (false, false) if a == b => {
                    Some(one(day_first?, vec![Note::NumericOrderIrrelevant]))
                }
                (false, false) => {
                    let (order, note) = match (opts.numeric_order, lang.implied_numeric_order) {
                        (Some(o), _) => (Some(o), Note::NumericResolvedByOption),
                        (None, Some(o)) => (Some(o), Note::NumericResolvedByLocale),
                        (None, None) => (None, Note::NumericOrderAmbiguous),
                    };
                    match order {
                        Some(NumericOrder::DayFirst) => Some(one(day_first?, vec![note])),
                        Some(NumericOrder::MonthFirst) => Some(one(month_first?, vec![note])),
                        None => {
                            let cand = |e: Option<Expr>, reading: &str| {
                                e.map(|expr| Candidate {
                                    expr,
                                    reading: String::from(reading),
                                    notes: vec![Note::NumericOrderAmbiguous],
                                })
                            };
                            let readings: Vec<Candidate> = [
                                cand(day_first, "day-month-year"),
                                cand(month_first, "month-day-year"),
                            ]
                            .into_iter()
                            .flatten()
                            .collect();
                            (!readings.is_empty()).then_some(readings)
                        }
                    }
                }
            }
        }
        // Month and year, either way round: 7/2008, 04.1985, 1985/4, 1985-4
        // (a full "1985-04" is an EDTF token, read before the prose arms).
        ([short, full], &[month, year]) | ([full, short], &[year, month])
            if short.len() <= 2 && full.len() == 4 =>
        {
            Some(one(date_ym(i64::from(year), month_of(month)?)?, Vec::new()))
        }
        _ => None,
    }
}

/// Whether a sub-year-code token is also an elided range ("1914-21").
///
/// Such a token is not an atom: the range grammar reads it, giving both
/// readings where a span may stand and refusing it as a range endpoint,
/// which cannot hold a span (N13).
fn sub_year_collides(t: &str, opts: Options, lang: &Lang) -> bool {
    sub_year_token(t).is_some_and(|(year, code)| endpoint_pair(year, code, opts, lang).is_some())
}

/// The two sides of `NNNN-NN` with NN a sub-year code 21–41: four digits, a
/// hyphen, two digits (N13).
fn sub_year_token(t: &str) -> Option<(&str, &str)> {
    let (year, code) = t.split_once('-')?;
    (year.len() == 4
        && num(year).is_some()
        && code.len() == 2
        && num(code).is_some_and(|c| (21..=41).contains(&c)))
    .then_some((year, code))
}

// ---------------------------------------------------------------------------
// The single-expression grammar

/// Match one date-ish expression: the atom reader every construct reads its
/// parts through. `in_range` suppresses span-producing forms (century
/// parts) so range endpoints stay dates (N1 scope).
#[expect(
    clippy::too_many_lines,
    reason = "the ordered arms ARE the grammar (N11); order carries meaning"
)]
fn parse_single(s: &str, opts: Options, lang: &Lang, in_range: bool) -> Option<Reading> {
    // An empty token list (callers never produce one) falls through every
    // arm to the final `_ => None`.
    let toks: Vec<&str> = s.split(' ').filter(|t| !t.is_empty()).collect();

    // A one-token atom is tried as EDTF before any prose arm, as a whole
    // input and inside a phrase alike (N18). A colliding sub-year token is
    // the range grammar's question instead (N13). The as-typed note is
    // kept only where the token is the whole input (`combine`, `run`).
    if let [t] = toks.as_slice() {
        if sub_year_collides(t, opts, lang) {
            return None;
        }
        if let Some((value, folded)) = edtf_token(t, lang) {
            let note = if folded {
                Note::EdtfLettersNormalized
            } else {
                Note::AlreadyValidEdtf
            };
            return Some(one(Expr::from(value), vec![note]));
        }
    }

    // Trailing era phrase, if any ("500 bc", "xix век до н. э."). A year
    // marker may sit BEFORE it ("44 г. до н. э."), so trailing noise is
    // stripped again now that the era is off (N3 scope).
    let (era, before_era) =
        split_era(&toks, lang).map_or((None, toks.as_slice()), |(bc, rest)| (Some(bc), rest));
    let core_toks = trim_trailing(before_era, lang.noise_trailing);
    let bc = era == Some(true);

    // Part-of-century / decade modifier, spaced or attached ("mid-1930s").
    if let Some((span, rest)) = split_modifier(core_toks, lang) {
        if era.is_none() {
            if let [t] = rest.as_slice() {
                if let Some(d) = decade_tok(t, lang) {
                    // Sub-decade parts would be false precision: the modifier
                    // is dropped and recorded (N1).
                    return Some(with_note(decade_single(d, opts)?, Note::ModifierDropped));
                }
            }
        }
        if let Some((hundreds, roman)) = century_toks(&rest, lang) {
            let (expr, mut notes) = if in_range {
                let (e, mut ns) = century_expr(hundreds, bc)?;
                ns.push(Note::ModifierDropped);
                (e, ns)
            } else {
                century_part_expr(span, hundreds, bc)?
            };
            if roman {
                notes.push(Note::RomanCentury);
            }
            return Some(one(expr, notes));
        }
        return None;
    }

    if let Some((hundreds, roman)) = century_toks(core_toks, lang) {
        let (expr, mut notes) = century_expr(hundreds, bc)?;
        if roman {
            notes.push(Note::RomanCentury);
        }
        return Some(one(expr, notes));
    }

    // Era-qualified plain year: "500 bc" → -0499, "79 ce" → 0079 (N3).
    if era.is_some() {
        let [t] = core_toks else { return None };
        let v = num(t).map(i64::from).filter(|&v| v >= 1)?;
        if t.len() > if bc { 5 } else { 4 } {
            return None;
        }
        let (year, notes) = if bc {
            (1_i64.checked_sub(v)?, vec![Note::AstronomicalYear])
        } else {
            (v, Vec::new())
        };
        return Some(one(Expr::Date(date_y(year)?), notes));
    }

    // Decade of an explicit century: "60-е годы XIX века" → 186X (N6).
    if let [decade, rest @ ..] = core_toks {
        if let Some(DecadeParse::Bare(tens)) = decade_tok(decade, lang) {
            if let Some((hundreds, roman)) =
                century_toks(trim_leading(rest, lang.noise_trailing), lang)
            {
                let mut notes = vec![Note::DecadeOfCentury];
                if roman {
                    notes.push(Note::RomanCentury);
                }
                return Some(one(decade_date(hundreds, tens), notes));
            }
        }
    }

    match core_toks {
        [t] => {
            if let Some(y) = year_num(t) {
                return Some(one(Expr::Date(date_y(y)?), Vec::new()));
            }
            if let Some(d) = decade_tok(t, lang) {
                return decade_single(d, opts);
            }
            if let Some(m) = table_u8(t, lang.months) {
                // "January" → XXXX-01 (N9).
                return Some(one(
                    dated(masked_year()?, m, None)?,
                    vec![Note::MissingYearMasked],
                ));
            }
            numeric_token(t, opts, lang)
        }
        [a, b] => {
            // "spring 2001" / "весной 2001" / "2001 spring" (N7).
            for (st, yt) in [(a, b), (b, a)] {
                if let (Some(code), Some(y)) = (table_u8(st, lang.seasons), year_num(yt)) {
                    return Some(one(dated(year_of(y)?, code, None)?, vec![Note::SeasonCode]));
                }
            }
            // "June 1940" / "1940 June".
            for (mt, yt) in [(a, b), (b, a)] {
                if let (Some(m), Some(y)) = (table_u8(mt, lang.months), year_num(yt)) {
                    return Some(one(date_ym(y, m)?, Vec::new()));
                }
            }
            // "January 12" / "12 January" → XXXX-01-12 (N9).
            for (mt, dt) in [(a, b), (b, a)] {
                if let (Some(m), Some(d)) = (table_u8(mt, lang.months), day_num(dt, lang)) {
                    return Some(one(
                        dated(masked_year()?, m, Some(d))?,
                        vec![Note::MissingYearMasked],
                    ));
                }
            }
            None
        }
        [a, b, c] => {
            // "12 April 1985" / "April 12, 1985" / "12-го апреля 1985".
            for (dt, mt) in [(a, b), (b, a)] {
                if let (Some(d), Some(m), Some(y)) =
                    (day_num(dt, lang), table_u8(mt, lang.months), year_num(c))
                {
                    return Some(one(date_ymd(y, m, d)?, Vec::new()));
                }
            }
            None
        }
        _ => None,
    }
}

/// Split a leading part-of-century modifier phrase off the token list, then
/// drop any noise between it and the rest ("first half OF THE 19th century").
fn split_modifier<'text>(toks: &[&'text str], lang: &Lang) -> Option<(Span, Vec<&'text str>)> {
    let worded = lang
        .modifiers
        .iter()
        .find_map(|&(phrase, span)| Some((span, after_phrase(toks, phrase)?.to_vec())));
    let (span, rest) = worded.or_else(|| {
        // Attached single-word modifier: "mid-1930s", "late-19th".
        let (head, others) = toks.split_first()?;
        let (word, tail) = head.split_once('-')?;
        if tail.is_empty() {
            return None;
        }
        let &(_, span) = lang
            .modifiers
            .iter()
            .find(|&&(phrase, _)| phrase == [word])?;
        Some((
            span,
            iter::once(tail).chain(others.iter().copied()).collect(),
        ))
    })?;
    Some((span, trim_leading(&rest, lang.noise_leading).to_vec()))
}

/// The reading with one more note on every candidate.
fn with_note(mut reading: Reading, note: Note) -> Reading {
    for c in &mut reading {
        c.notes.push(note);
    }
    reading
}

// ---------------------------------------------------------------------------
// Open-ended and two-sided ranges

/// Match a leading before/after phrase from a longest-first table, with
/// the meaning its row carries.
fn match_head<'toks, 'text>(
    toks: &'toks [&'text str],
    phrases: &[(&[&str], Open)],
) -> Option<(Open, &'toks [&'text str])> {
    phrases
        .iter()
        .find_map(|&(phrase, open)| Some((open, after_phrase(toks, phrase)?)))
}

/// Everything a whole input, or one "or" alternative, can be (N4, N8, N14).
///
/// A date, a two-sided range, an open range or an EDTF token. It is never a
/// range endpoint, so the single-expression grammar may read a span here.
fn parse_reading(s: &str, opts: Options, lang: &Lang) -> Result<Option<Reading>, TooManyReadings> {
    let toks: Vec<&str> = s.split(' ').collect();
    if let Some(reading) = parse_single(s, opts, lang, false) {
        return Ok(Some(reading));
    }
    if let Some(reading) = parse_open(&toks, opts, lang)? {
        return Ok(Some(reading));
    }
    parse_range(s, &toks, opts, lang)
}

/// The one way a construct reads its parts (N14, N16).
///
/// Walks every combination of the parts' readings. Each combination takes
/// year inheritance first (`distribute_year`), then the construct's own
/// `build` step; a combination that fails refuses the whole input, because
/// promoting the survivors would fake certainty the prose never had. A part
/// is never the whole input, so an as-typed EDTF token inside a construct
/// carries no note (N18).
///
/// The combinations are counted before any is built, since their number
/// doubles with each two-way part.
///
/// # Errors
///
/// There are more than [`MAX_COMBINATIONS`] (N19).
fn combine(
    parts: impl IntoIterator<Item = Reading>,
    build: impl Fn(Vec<Candidate>) -> Option<Reading>,
) -> Result<Option<Reading>, TooManyReadings> {
    let distinct_parts: Vec<Reading> = parts.into_iter().map(distinct).collect();
    distinct_parts
        .iter()
        .try_fold(1_usize, |count, part| count.checked_mul(part.len()))
        .filter(|&count| count <= MAX_COMBINATIONS)
        .ok_or(TooManyReadings)?;
    let mut combos: Vec<Vec<Candidate>> = vec![Vec::new()];
    for part in &distinct_parts {
        let mut next = Vec::new();
        for prefix in &combos {
            for c in part {
                let mut member = c.clone();
                member.notes.retain(|n| *n != Note::AlreadyValidEdtf);
                let mut combo = prefix.clone();
                combo.push(member);
                next.push(combo);
            }
        }
        combos = next;
    }
    let read = |mut combo: Vec<Candidate>| {
        // An interval or other EDTF value neither gives nor takes a year.
        let mut dates: Vec<(&mut Expr, &mut Vec<Note>)> = combo
            .iter_mut()
            .filter(|c| matches!(c.expr, Expr::Date(_)))
            .map(|c| (&mut c.expr, &mut c.notes))
            .collect();
        distribute_year(&mut dates)?;
        build(combo)
    };
    let readings: Option<Vec<Reading>> = combos.into_iter().map(read).collect();
    Ok(readings.map(|each| each.concat()))
}

/// Before and after (N8): six meanings, one per row of the language's
/// `open_phrases` table.
///
/// Strictly before and after, and on or before and after, are one-of sets
/// (ISO 8601-2 6.3 a, b); "until" and "since" state a period, an open
/// interval.
///
/// The operand is any reading with a start and an end: a date, a span (a
/// one-of range, or an interval with two dated ends) or a one-element set.
/// An open span ("before after 1900"), a set of several, or a datetime
/// gives nothing (N8, N18).
fn parse_open(
    toks: &[&str],
    opts: Options,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let Some((open, rest)) = match_head(toks, lang.open_phrases) else {
        return Ok(None);
    };
    let (inner, q) = strip_qualifiers(&rest.join(" "), lang);
    let Some(operand) = parse_reading(&inner, opts, lang)? else {
        return Ok(None);
    };
    combine([operand], |parts| {
        let [mut c] = <[Candidate; 1]>::try_from(parts).ok()?;
        c.expr = open_expr(open, &c.expr, q)?;
        c.notes.push(Note::BeforeAfter);
        Some(vec![c])
    })
}

/// An operand's first and last date, and whether it is one date.
fn operand_ends(e: &Expr) -> Option<(Date, Date, bool)> {
    let only = |elements: &[SetElement]| match elements {
        [SetElement::Date(d)] => Some((*d, *d, true)),
        [SetElement::Range(r)] => Some((r.start(), r.end(), false)),
        _ => None,
    };
    match e {
        Expr::Date(d) => Some((*d, *d, true)),
        Expr::Interval(iv) => match (iv.start(), iv.end()) {
            (IntervalEndpoint::Date(a), IntervalEndpoint::Date(b)) => Some((a, b, false)),
            _ => None,
        },
        Expr::Part { lo, hi, mask: _ } => Some((*lo, *hi, false)),
        Expr::OneOf(elements) => only(elements),
        Expr::Value(Edtf::Set(set)) => only(set.elements()),
        Expr::Value(_) | Expr::Impossible => None,
    }
}

/// The before/after expression for one operand (N8).
///
/// `lo` is the operand's earliest day and `hi` its latest, each cut to the
/// precision of the date it comes from; a step moves one unit at that
/// precision. Every unit carries the operand's qualifier and `q`.
fn open_expr(open: Open, operand: &Expr, q: Qualifier) -> Option<Expr> {
    // An impossible operand stays impossible under any opening (N14).
    if matches!(operand, Expr::Impossible) {
        return Some(Expr::Impossible);
    }
    let (start, end, single) = operand_ends(operand)?;
    // A year-less end ("June" is `XXXX-06`, N9) has no unit of its own:
    // one read off core's 0000–9999 bounds would state a year the prose
    // never gave. Each set row reads one end and refuses only when that
    // end is year-less; "until" and "since" take it as written.
    let known = |d: Date| {
        let year_less = matches!(
            d.year().kind(),
            YearKind::Standard {
                negative: _,
                digits: [None, None, None, None],
            }
        );
        (!year_less).then_some(d)
    };
    let set = |element| Some(Expr::OneOf(vec![element]));
    let period = |from, to| Interval::new(from, to).ok().map(Expr::Interval);
    match open {
        Open::Before => set(SetElement::OnOrBefore(step(&known(start)?, false, q)?)),
        Open::OnOrBefore => set(SetElement::OnOrBefore(unit(&known(end)?, true, q)?)),
        Open::After => set(SetElement::OnOrAfter(step(&known(end)?, true, q)?)),
        Open::OnOrAfter => set(SetElement::OnOrAfter(unit(&known(start)?, false, q)?)),
        Open::Until => {
            let last = if single { end } else { unit(&end, true, q)? };
            period(
                IntervalEndpoint::Open,
                IntervalEndpoint::Date(last.qualified(q)),
            )
        }
        Open::Since => {
            let first = if single {
                start
            } else {
                unit(&start, false, q)?
            };
            period(
                IntervalEndpoint::Date(first.qualified(q)),
                IntervalEndpoint::Open,
            )
        }
    }
}

/// Whether a date names a season, which has no predecessor or successor
/// (ISO 8601-2 4.8.1 gives codes 21–24 no dates).
fn is_season(d: &Date) -> bool {
    d.month().and_then(DateField::value).is_some_and(|m| m > 12)
}

/// Whether every digit of `d` is specified and its year carries no
/// significant digits: a date that is its own `lo` and `hi` (N8).
fn unmasked(d: &Date) -> bool {
    d.year().significant_digits().is_none() && !d.has_unspecified()
}

/// The first (or last) unit of `d` at its own precision, qualified. A
/// season, or any unmasked date, is its own unit, in its own year form
/// (`Y17E7` stays `Y17E7`).
fn unit(d: &Date, last: bool, q: Qualifier) -> Option<Date> {
    if is_season(d) || unmasked(d) {
        return Some(d.qualified(q));
    }
    cut(edge(d, last)?, d, q)
}

/// The unit just before `d`'s first (or just after its last), qualified,
/// its year in the form its value takes (`Y17E7` → `Y169999999`,
/// `Y10000` → `9999`). A season has none.
fn step(d: &Date, forward: bool, q: Qualifier) -> Option<Date> {
    if is_season(d) {
        return None;
    }
    let day = edge(d, forward)?;
    let next = if forward {
        day.next_day()
    } else {
        day.previous_day()
    };
    cut(next?, d, q)
}

/// The earliest (or latest) calendar day `d` touches.
fn edge(d: &Date, last: bool) -> Option<BoundDate> {
    let bounds = Edtf::Date(*d).bounds();
    match if last { bounds.latest } else { bounds.earliest } {
        Bound::Date(day) => Some(day),
        Bound::NegativeInfinity | Bound::PositiveInfinity | Bound::Unknown => None,
    }
}

/// `like`'s qualifier, every component's merged, with `q`.
fn carried(like: &Date, q: Qualifier) -> Qualifier {
    let mut carried = q;
    for field in [
        Some(like.year().qualifier()),
        like.month().map(DateField::qualifier),
        like.day().map(DateField::qualifier),
    ]
    .into_iter()
    .flatten()
    {
        merge(&mut carried, field);
    }
    carried
}

/// `bound` cut to the precision of `like`, its year in the form its value
/// takes (`year_any`), carrying `like`'s qualifier and `q`.
fn cut(bound: BoundDate, like: &Date, q: Qualifier) -> Option<Date> {
    let year = year_any(bound.year())?;
    let (month, day) = match (like.month(), like.day()) {
        (None, _) => (None, None),
        (Some(_), None) => (Some(DateField::from_value(bound.month()).ok()?), None),
        (Some(_), Some(_)) => (
            Some(DateField::from_value(bound.month()).ok()?),
            Some(DateField::from_value(bound.day()).ok()?),
        ),
    };
    Some(
        Date::new(year, month, day)
            .ok()?
            .qualified(carried(like, q)),
    )
}

/// "1863 or 1864 or 1865" → `[1863,1864,1865]`, ISO's one-of set (N14).
///
/// Every "or" separates whole alternatives, each read as a whole input
/// would be. Qualifiers, the whole input's `outer` included, and a stated
/// year scoping the year-less ones (N16) apply before the set is built.
/// An alternative with several readings gives one set per combination, and
/// more combinations than can be listed refuse the input (N19). When an
/// alternative is a period, a datetime or an all-members set, no single
/// expression exists and each alternative is reported as a reading.
fn parse_or(
    toks: &[&str],
    opts: Options,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    let sides: Vec<String> = toks
        .split(|t| lang.or_words.contains(t))
        .map(|side| side.join(" "))
        .collect();
    if sides.len() < 2 {
        return Ok(None);
    }
    let mut parts = Vec::with_capacity(sides.len());
    for side in sides {
        let (inner, mut q) = strip_qualifiers(&side, lang);
        merge(&mut q, outer);
        let Some(mut reading) = parse_reading(&inner, opts, lang)? else {
            return Ok(None);
        };
        for c in &mut reading {
            if qualify_candidate(c, q).is_none() {
                return Ok(None);
            }
        }
        parts.push(reading);
    }
    combine(parts, |alternatives| {
        if let Some(set) = one_of(&alternatives) {
            let mut notes: Vec<Note> = Vec::new();
            for n in alternatives.iter().flat_map(|c| c.notes.iter().copied()) {
                if !notes.contains(&n) {
                    notes.push(n);
                }
            }
            notes.push(Note::OrAlternatives);
            let named: Vec<&str> = alternatives
                .iter()
                .map(|c| c.reading.as_str())
                .filter(|r| !r.is_empty())
                .collect();
            return Some(vec![Candidate {
                expr: set,
                reading: named.join(" or "),
                notes,
            }]);
        }
        Some(
            alternatives
                .into_iter()
                .map(|mut c| {
                    c.notes.push(Note::OrAlternatives);
                    c.reading = String::from("alternative");
                    c
                })
                .collect(),
        )
    })
}

/// The one-of set the alternatives make, when every one is a date or a
/// one-of set (whose elements are taken in place). Equal elements are
/// written once, and a set left with one plain date is that date.
fn one_of(alternatives: &[Candidate]) -> Option<Expr> {
    let mut elements: Vec<SetElement> = Vec::new();
    for c in alternatives {
        let mine = match &c.expr {
            Expr::Date(d) => vec![SetElement::Date(*d)],
            Expr::Part { lo, hi, mask: _ } => match SetRange::new(*lo, *hi) {
                Ok(r) => vec![SetElement::Range(r)],
                Err(_) => return Some(Expr::Impossible),
            },
            Expr::OneOf(els) => els.clone(),
            Expr::Value(Edtf::Set(set)) if set.kind() == SetKind::OneMember => {
                set.elements().to_vec()
            }
            // One impossible alternative makes the set impossible (N14).
            Expr::Impossible => return Some(Expr::Impossible),
            Expr::Interval(_) | Expr::Value(_) => return None,
        };
        for e in mine {
            if !elements.contains(&e) {
                elements.push(e);
            }
        }
    }
    Some(match elements.as_slice() {
        [SetElement::Date(d)] => Expr::Date(*d),
        _ => Expr::OneOf(elements),
    })
}

/// Two-sided ranges: "from X to Y", "с X по Y", "X to Y", "X-Y".
///
/// The range word is tried at every whitespace token, left to right, and
/// the first position whose two sides read wins ("от 44 г. до н. э. до
/// 1914", where the era phrase holds the separator word). Failing that,
/// the hyphen is tried at every candidate (`range_pieces`): a hyphen
/// inside a date unit is never one (N4). One split that reads gives its
/// readings; several give every split's readings, left to right (N14).
fn parse_range(
    s: &str,
    toks: &[&str],
    opts: Options,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    for (lead, sep) in lang.range_pairs {
        let inner = match (lead, toks) {
            (None, _) => toks,
            (Some(word), [first, rest @ ..]) if first == word => rest,
            (Some(_), _) => continue,
        };
        let found = (0..inner.len()).find_map(|at| match inner.split_at_checked(at)? {
            (left, [word, right @ ..]) if word == sep => {
                endpoint_pair(&left.join(" "), &right.join(" "), opts, lang)
            }
            _ => None,
        });
        if found.is_some() {
            return found.transpose();
        }
    }
    let pieces = range_pieces(s, opts, lang);
    let splits: Vec<Reading> = (1..pieces.len())
        .filter_map(|at| {
            let (left, right) = pieces.split_at_checked(at)?;
            endpoint_pair(left.join("-").trim(), right.join("-").trim(), opts, lang)
        })
        .collect::<Result<_, _>>()?;
    Ok((!splits.is_empty()).then(|| splits.concat()))
}

/// `s` cut at every hyphen that may separate a range (`cut_at_range_hyphen`).
fn range_pieces<'text>(s: &'text str, opts: Options, lang: &Lang) -> Vec<&'text str> {
    let mut pieces = Vec::new();
    let mut rest = s;
    while let Some((piece, after)) = cut_at_range_hyphen(rest, opts, lang) {
        pieces.push(piece);
        rest = after;
    }
    pieces.push(rest);
    pieces
}

/// The two sides of the first hyphen in `s` that may separate a range: the
/// first `-` outside a date unit.
///
/// A date unit is the longest run, starting at a token start or just
/// after a candidate hyphen and ending at a hyphen, a space or the end,
/// that core reads as one date with a month, season or sub-year code
/// (N4): a hyphen inside an ISO 8601 extended-format date separates its
/// components, never a range (ISO 8601-1 §3.2.6). A bare year has no
/// component hyphen, so it is not a unit and a minus before it stays a
/// candidate ("1985 -1990"). A colliding sub-year token is not a unit;
/// it is the range grammar's question (N13). Nor does a unit end at a
/// hyphen that opens a number suffix (`opens_number_suffix`).
fn cut_at_range_hyphen<'text>(
    s: &'text str,
    opts: Options,
    lang: &Lang,
) -> Option<(&'text str, &'text str)> {
    let mut token = s;
    loop {
        let rest = after_date_unit(token, opts, lang)
            .unwrap_or_else(|| token.trim_start_matches(|c| !matches!(c, '-' | ' ')));
        if let Some(after) = rest.strip_prefix('-') {
            return Some((s.strip_suffix(rest)?, after));
        }
        token = rest.strip_prefix(' ')?;
    }
}

/// What follows the longest date unit `s` starts with
/// (`cut_at_range_hyphen`).
fn after_date_unit<'text>(s: &'text str, opts: Options, lang: &Lang) -> Option<&'text str> {
    s.char_indices()
        .filter(|&(_, c)| matches!(c, '-' | ' '))
        .map(|(i, _)| i)
        .chain(iter::once(s.len()))
        .filter_map(|end| s.split_at_checked(end))
        .rfind(|&(unit, rest)| {
            !opens_number_suffix(rest, lang)
                && !sub_year_collides(unit, opts, lang)
                && matches!(edtf_token(unit, lang), Some((Edtf::Date(d), _)) if d.month().is_some())
        })
        .map(|(_, rest)| rest)
}

/// Whether `rest` opens one of the language's hyphen number suffixes.
///
/// The suffix ("-й" in "11-й", "-е" in "1980-е") must end at a space, a
/// hyphen or the end. Such a hyphen binds the number before it, so a
/// date unit never ends there (N4).
fn opens_number_suffix(rest: &str, lang: &Lang) -> bool {
    let lower = rest.to_lowercase();
    lang.ordinal_suffixes
        .iter()
        .chain(lang.decade_suffixes)
        .filter(|suffix| suffix.starts_with('-'))
        .any(|suffix| {
            lower
                .strip_prefix(suffix)
                .is_some_and(|after| after.is_empty() || after.starts_with([' ', '-']))
        })
}

/// Two readings' descriptions, joined for a range built from them.
fn join_readings(left: &str, right: &str) -> String {
    let named: Vec<&str> = [left, right]
        .into_iter()
        .filter(|r| !r.is_empty())
        .collect();
    named.join(" to ")
}

/// Parse both endpoints of a range.
///
/// Per-endpoint qualifiers ("1856-ca. 1865" → `1856/1865~`), elided end
/// years ("1914-18", N4), and bare-ordinal left centuries ("17-19th
/// centuries" → `16XX/18XX`). An endpoint with several readings pairs each
/// with the other side's; a range ambiguous on both sides reports every
/// combination. `None` is a pair of texts that is no range, so another
/// split of the input may still be one.
#[expect(
    clippy::too_many_lines,
    reason = "endpoint pairing is one decision table"
)]
fn endpoint_pair(
    left: &str,
    right: &str,
    opts: Options,
    lang: &Lang,
) -> Option<Result<Reading, TooManyReadings>> {
    let (ls, lq) = strip_qualifiers(left, lang);
    let (rs, rq) = strip_qualifiers(right, lang);
    let lres = parse_single(&ls, opts, lang, true);
    let rres = parse_single(&rs, opts, lang, true);

    let pair: [Reading; 2] = match (lres, rres) {
        (Some(l), Some(r)) => [l, r],
        // "17-19th centuries", "XVII-XIX вв.": a bare ordinal on the left
        // inherits century-ness from the right endpoint.
        (None, Some(r)) => {
            let [
                Candidate {
                    expr: Expr::Date(rd),
                    notes: rnotes,
                    reading: _,
                },
            ] = r.as_slice()
            else {
                return None;
            };
            if !rnotes.contains(&Note::CenturyMask) || ls.contains(' ') {
                return None;
            }
            let (hundreds, roman) = century_ordinal(&ls, lang)?;
            let bc = matches!(
                rd.year().kind(),
                YearKind::Standard {
                    negative: true,
                    digits: _
                }
            );
            let (expr, mut ns) = century_expr(hundreds, bc)?;
            if roman {
                ns.push(Note::RomanCentury);
            }
            [one(expr, ns), r]
        }
        // "1914 - 18": the right side elides the left year's century (N4).
        (Some(l), None) => {
            let [
                Candidate {
                    expr: Expr::Date(ld),
                    reading: _,
                    notes: _,
                },
            ] = l.as_slice()
            else {
                return None;
            };
            // Elision needs an AD start. A BC start (year 0 is 1 BC, N3)
            // has no deterministic elided reading — truncating arithmetic
            // would fabricate one (N4).
            let start = ld.year().value().filter(|&year| year >= 1)?;
            let digits = u8::try_from(num(&rs).filter(|_| rs.len() <= 2)?).ok()?;
            let elided = (start / 100)
                .checked_mul(100)?
                .checked_add(i64::from(digits))?;
            // Mirror the unspaced NNNN-NN limits: 01–12 read as months and
            // are never ranges (N4); 21–41 collide with sub-year codes (N13).
            if elided <= start || digits <= 12 {
                return None;
            }
            // No grammar arm builds a day without a month, so a month-less
            // left endpoint is a bare year — no day check needed.
            if (21..=41).contains(&digits) && ld.month().is_none() {
                let code = DateField::from_value(digits).ok()?;
                let season = Date::new(ld.year(), Some(code), None).map(|d| d.qualified(lq));
                let (a, b) = (ld.qualified(lq), date_y(elided)?.qualified(rq));
                return Some(Ok(vec![
                    Candidate {
                        expr: checked(season),
                        reading: format!("sub-year code {digits} ({})", season_name(digits)),
                        notes: vec![Note::SeasonRangeCollision],
                    },
                    Candidate {
                        expr: interval(a, b),
                        reading: format!("year range {start}/{elided}"),
                        notes: vec![Note::ElidedEndYear, Note::SeasonRangeCollision],
                    },
                ]));
            }
            let r = one(Expr::Date(date_y(elided)?), vec![Note::ElidedEndYear]);
            [l, r]
        }
        (None, None) => return None,
    };

    let build = |start: &Date, end: &Date| -> Option<Expr> {
        let years = start.year().value().zip(end.year().value());
        if years.is_some_and(|(first, last)| first > last) {
            return None; // reversed ranges are prose errors, not dates
        }
        Some(interval(start.qualified(lq), end.qualified(rq)))
    };
    // "June-July 1940": an endpoint without a year inherits the other
    // endpoint's stated year — the year is elided, not missing (N16);
    // `combine` applies that before this step.
    combine(pair, |parts| {
        let [l, r] = <[Candidate; 2]>::try_from(parts).ok()?;
        // A range endpoint is a date: an interval, a set or a datetime
        // cannot stand as one (N1, N18).
        let (ld, rd) = match (&l.expr, &r.expr) {
            (Expr::Date(ld), Expr::Date(rd)) => (ld, rd),
            // An impossible endpoint makes the range impossible (N14).
            (Expr::Impossible, Expr::Date(_) | Expr::Impossible)
            | (Expr::Date(_), Expr::Impossible) => {
                return Some(one(Expr::Impossible, Vec::new()));
            }
            _ => return None,
        };
        // "winter 1941-42": one boundary-spanning winter, or winter 1941
        // through the whole of 1942? Both readings, honestly (N17).
        if let Some(both) = cross_year_season(ld, &l.notes, rd, &r.notes, lq, &build) {
            return Some(both);
        }
        let expr = build(ld, rd)?;
        let reading = join_readings(&l.reading, &r.reading);
        let mut notes = l.notes;
        notes.extend(r.notes);
        Some(vec![Candidate {
            expr,
            reading,
            notes,
        }])
    })
    .transpose()
}

/// A month or day whose year is not given: a fully masked `XXXX` year with
/// a month (N9).
///
/// It holds whether a prose month masked the year or the input typed it as
/// EDTF. A bare `XXXX` is a year that is unknown, not a year-less date: it
/// has nothing for a stated year to scope. A partly masked year (`XX85`)
/// states a year that is not fully specified.
const fn year_less(d: &Date) -> bool {
    d.month().is_some()
        && matches!(
            d.year().kind(),
            YearKind::Standard {
                negative: _,
                digits: [None, None, None, None],
            }
        )
}

/// N16: a stated year scopes every year-less date beside it — both range
/// endpoints, or every "or" alternative.
///
/// A date is year-less by its value (`year_less`), not by how it was read:
/// a note marks only a prose month's mask, so testing one would let a typed
/// `XXXX` year leak beside a stated one.
///
/// When some but not all dates are year-less, every date that states a year
/// must state the same fully specified one; each year-less date takes it
/// and is noted as such. Fails (→ `NoMatch`) when the stated years disagree
/// or are not fully specified: pairing a masked month with a masked decade
/// would compound the guessing.
fn distribute_year(dates: &mut [(&mut Expr, &mut Vec<Note>)]) -> Option<()> {
    let masked = |e: &Expr| matches!(e, Expr::Date(d) if year_less(d));
    let n_masked = dates.iter().filter(|(e, _)| masked(e)).count();
    if n_masked == 0 || n_masked == dates.len() {
        return Some(());
    }
    let mut stated: Option<(i64, YearKind)> = None;
    for (e, _) in &*dates {
        if masked(e) {
            continue;
        }
        let Expr::Date(d) = e else { continue };
        let v = d.year().value()?;
        match stated {
            None => stated = Some((v, d.year().kind())),
            Some((s, _)) if s == v => {}
            Some(_) => return None,
        }
    }
    let (_, kind) = stated?;
    for (e, n) in &mut *dates {
        let Expr::Date(d) = e else { continue };
        if year_less(d) {
            // The stated year can make the date impossible: February 29
            // in a common year (N14).
            let year = Year::new(kind).ok()?.with_qualifier(d.year().qualifier());
            **e = checked(Date::new(year, d.month(), d.day()));
            n.retain(|note| *note != Note::MissingYearMasked);
            n.push(Note::EndpointYearDistributed);
        }
    }
    Some(())
}

/// N17: "winter 1941-42" (and "winter 1941-1942") — EDTF's winter code 24
/// wraps the year boundary, so the prose may name ONE winter or a
/// winter-to-year range. Emit both readings.
fn cross_year_season(
    ld: &Date,
    ln: &[Note],
    rd: &Date,
    rn: &[Note],
    lq: Qualifier,
    build: &impl Fn(&Date, &Date) -> Option<Expr>,
) -> Option<Reading> {
    const WINTER: u8 = 24;
    // No grammar arm builds a day without a month, so a month-less right
    // endpoint is a bare year — no day check needed.
    if ld.month().and_then(DateField::value) != Some(WINTER) || rd.month().is_some() {
        return None;
    }
    let (a, b) = (ld.year().value()?, rd.year().value()?);
    if a.checked_add(1) != Some(b) {
        return None;
    }
    let season = ld.qualified(lq);
    let mut season_notes = ln.to_vec();
    season_notes.push(Note::CrossYearSeason);
    let range = build(ld, rd)?;
    let mut range_notes = ln.to_vec();
    range_notes.extend(rn.iter().copied());
    range_notes.push(Note::CrossYearSeason);
    Some(vec![
        Candidate {
            expr: Expr::Date(season),
            reading: String::from("one winter spanning the year boundary"),
            notes: season_notes,
        },
        Candidate {
            expr: range,
            reading: format!("winter {a} through the whole of {b}"),
            notes: range_notes,
        },
    ])
}

// ---------------------------------------------------------------------------
// Qualification and rendering

/// Fold a qualifier into an accumulating one.
const fn merge(into: &mut Qualifier, q: Qualifier) {
    into.uncertain |= q.uncertain;
    into.approximate |= q.approximate;
}

/// Distribute a whole-expression qualifier over every present component;
/// uniform qualification renders as the trailing form ("1940-06~") via
/// core's canonical Display (N10).
const fn qualify_date(d: &mut Date, q: Qualifier) {
    *d = d.qualified(q);
}

/// Distribute a whole-expression qualifier over every date a reading
/// covers (N10).
///
/// A range inside a set cannot carry one (D27): a century
/// part falls back to its century's mask, recording the dropped modifier
/// (N1), and a span with no mask fails. So does a set or a datetime an
/// EDTF token holds, which has no place for one.
fn qualify_candidate(c: &mut Candidate, q: Qualifier) -> Option<()> {
    if !q.is_qualified() {
        return Some(());
    }
    match &mut c.expr {
        Expr::Date(d) => qualify_date(d, q),
        Expr::Interval(iv) => {
            let [mut start, mut end] = [iv.start(), iv.end()];
            for ep in [&mut start, &mut end] {
                match ep {
                    IntervalEndpoint::Date(d)
                    | IntervalEndpoint::OnOrBefore(d)
                    | IntervalEndpoint::OnOrAfter(d) => qualify_date(d, q),
                    IntervalEndpoint::Open | IntervalEndpoint::Unknown => {}
                }
            }
            // Qualification never moves a bound, so the order still holds.
            *iv = Interval::new(start, end).ok()?;
            c.notes.push(Note::QualifierDistributed);
        }
        Expr::Part { mask, lo: _, hi: _ } => {
            let mut d = (*mask)?;
            qualify_date(&mut d, q);
            c.expr = Expr::Date(d);
            for n in &mut c.notes {
                if *n == Note::CenturyPart {
                    *n = Note::CenturyMask;
                }
            }
            c.notes.push(Note::ModifierDropped);
        }
        Expr::OneOf(elements) => {
            for e in elements {
                match e {
                    SetElement::Date(d) | SetElement::OnOrBefore(d) | SetElement::OnOrAfter(d) => {
                        qualify_date(d, q);
                    }
                    SetElement::Range(_) | _ => return None,
                }
            }
        }
        Expr::Value(_) => return None,
        Expr::Impossible => {}
    }
    Some(())
}

/// The value a reading denotes, or `None` for the impossible reading. Every
/// value was built through core's constructors, so it is valid EDTF at a
/// known level by construction.
fn value_of(expr: Expr) -> Option<Edtf> {
    let one_member = |elements| Set::new(SetKind::OneMember, elements).ok().map(Edtf::Set);
    match expr {
        Expr::Date(d) => Some(Edtf::Date(d)),
        Expr::Interval(iv) => Some(Edtf::Interval(iv)),
        Expr::Part { lo, hi, mask: _ } => {
            one_member(vec![SetElement::Range(SetRange::new(lo, hi).ok()?)])
        }
        Expr::OneOf(elements) => one_member(elements),
        Expr::Value(v) => Some(v),
        Expr::Impossible => None,
    }
}

/// The reading with each value once, its first candidate kept.
///
/// Two candidates of one value are one reading: both of N17's readings of
/// "no earlier than winter 1941-42" start in one winter.
fn distinct(mut reading: Reading) -> Reading {
    let mut seen: Vec<Option<Edtf>> = Vec::new();
    reading.retain(|c| {
        let value = value_of(c.expr.clone());
        let fresh = !seen.contains(&value);
        if fresh {
            seen.push(value);
        }
        fresh
    });
    reading
}

/// An outcome that matched nothing, with the reason.
const fn no_match(reason: NoMatchReason) -> Outcome {
    Outcome::NoMatch { reason }
}

/// Build the public outcome from a reading.
fn outcome_from(reading: Reading) -> Outcome {
    // Fail closed: a reading that dies at the calendar check (February 30,
    // a reversed masked range) is a prose error, and silently promoting the
    // survivor would fake certainty the input never had (N14).
    let interpretations: Option<Vec<Interpretation>> = distinct(reading)
        .into_iter()
        .map(|c| {
            let value = value_of(c.expr)?;
            Some(Interpretation {
                edtf: value.to_string(),
                value,
                reading: c.reading,
                notes: c.notes,
            })
        })
        .collect();
    let Some(mut interps) = interpretations else {
        return no_match(NoMatchReason::ImpossibleDate);
    };
    // A reading is never empty, so at least one interpretation survives.
    if interps.len() == 1 {
        let i = interps.remove(0);
        Outcome::Normalized(Normalized {
            edtf: i.edtf,
            value: i.value,
            notes: i.notes,
        })
    } else {
        Outcome::Ambiguous(Ambiguous {
            interpretations: interps,
        })
    }
}

// ---------------------------------------------------------------------------
// Entry point

/// Normalise one input under `opts`; the crate's whole entry point.
///
/// A whole input is not special: it is preprocessed, stripped of its
/// whole-expression qualifiers and read like any "or" alternative, so a
/// one-token input that is EDTF reads through the atom reader (N18).
pub(crate) fn run(input: &str, opts: Options) -> Outcome {
    let lang = lang_for(opts.language);
    let pre = preprocess(input, opts, lang);
    let (rest, q) = strip_qualifiers(&pre, lang);
    if rest.is_empty() {
        return no_match(NoMatchReason::OutOfGrammar);
    }
    if lang.explicit_no_date.contains(&rest.as_str()) {
        // The form decides what "unknown" means; the reason lets it (N12).
        return no_match(NoMatchReason::ExplicitNoDate);
    }
    let toks: Vec<&str> = rest.split(' ').collect();
    // An "or" list takes the whole input's qualifier on each alternative,
    // before its set is built; any other reading takes it here.
    let found = parse_reading(&rest, opts, lang).and_then(|read| match read {
        Some(reading) => Ok(Some((reading, false))),
        None => Ok(parse_or(&toks, opts, lang, q)?.map(|reading| (reading, true))),
    });
    let (mut reading, qualified) = match found {
        Ok(Some(matched)) => matched,
        Ok(None) => return no_match(NoMatchReason::OutOfGrammar),
        Err(TooManyReadings) => return no_match(NoMatchReason::TooManyReadings),
    };
    // Already-valid EDTF is noted only where the EDTF token is the whole
    // input, with nothing stripped from around it (N18).
    let whole = rest == pre;
    for c in &mut reading {
        if !whole {
            c.notes.retain(|n| *n != Note::AlreadyValidEdtf);
        }
        if !qualified && qualify_candidate(c, q).is_none() {
            return no_match(NoMatchReason::OutOfGrammar);
        }
    }
    outcome_from(reading)
}

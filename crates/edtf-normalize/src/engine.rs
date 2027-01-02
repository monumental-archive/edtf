// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The language-neutral pattern grammar.
//!
//! Qualifier stripping and the ordered match arms. The arms read tokens:
//! `lexer.rs` decides every boundary, before any arm runs, and nothing here
//! reads text. Everything language-specific comes in through a [`Lang`]
//! table set.
//! Whole-input only — no substring extraction (N11); anything unmatched is
//! `NoMatch`, never a guess.
//!
//! Values are built through `edtf_core`'s validating constructors and
//! rendered via its canonical `Display` ([`outcome_from`]). A constructor's
//! refusal is the calendar check: it turns e.g. a February 31 into
//! [`Expr::Impossible`], and the input fails closed (N14). A value core
//! built is valid EDTF by construction (D31), so nothing is re-parsed.

use core::{convert::Infallible, iter};

use alloc::{
    format,
    string::{String, ToString as _},
    vec,
    vec::Vec,
};

use edtf_core::{
    Bound, BoundDate, Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, Precision,
    Qualifier, RangeItem, RangeOperand, RangeSpan, Set, SetElement, SetKind, Time, ValueError,
    Year, YearKind,
};

use crate::{
    Ambiguous, Century, Interpretation, NoMatchReason, Normalized, Note, NumericOrder, Options,
    Outcome,
    lexer::{
        Digits, Form, Kind, Sign, Stops, Token, before_era, edtf, ends_with_a_fourth_place,
        ends_with_hyphenated_year, era_of, first_word, is_beside_comma, last_word, lex, parts_at,
        sides, solidus_sides, trimmed, words,
    },
    tables::{Frame, Lang, Open, Span, Unit, UnitOpen, UnknownEnd, lang_for, season_name},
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
    /// A set the grammar built. One of its members (ISO 8601-2 6.2): some
    /// year of a century or of its part (N1, N2), before/after (N8) or "or"
    /// alternatives (N14). All of them (6.1): what "and" joins (N14). Either:
    /// a range of units (N8).
    Set(SetKind, Vec<SetElement>),
    /// Any other EDTF value an EDTF token holds: a set, a range or a datetime.
    /// It reads as a whole input, as a side of a list, and, where it is one
    /// date or one span, as a before/after operand (N8, N18).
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
            other @ (Edtf::DateTime(_) | Edtf::Set(_) | Edtf::Range(_)) => Self::Value(other),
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
    /// How it reads the forms that one text reads one way.
    ways: Ways,
    /// Whether the symbol that its text keeps before a colliding code is the
    /// whole expression's here: [`scope_symbol`] says so of the range that
    /// "~1914-21" may be, and not of the season (N13).
    symbol_scopes: bool,
    /// The solidus that makes it a range, beside which the text is an "or"
    /// list too (N4). [`parse_reading`] reads that list, and takes it off.
    solidus: Option<Solidus>,
}

/// How a reading takes each written form that one text reads one way, where
/// another way reads otherwise: a form that it does not hold, or that has one
/// reading, is `None`. [`combine`] keeps them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ways {
    /// The order of its all-numeric dates, where nothing settles the text's
    /// ([`Settled`], N5). Only [`numeric_date`] gives one.
    order: Option<NumericOrder>,
    /// What the hyphen after three digits is ("185-", N2). Only
    /// [`parse_hyphenated_end`] gives one.
    hyphen: Option<FourthPlace>,
}

impl Ways {
    /// Those of a reading that holds no such form.
    const ANY: Self = Self {
        order: None,
        hyphen: None,
    };

    /// Whether one text can hold a reading of these ways and one of `other`.
    fn agree(self, other: Self) -> bool {
        let order = self.order.is_none() || other.order.is_none() || self.order == other.order;
        let hyphen = self.hyphen.is_none() || other.hyphen.is_none() || self.hyphen == other.hyphen;
        order && hyphen
    }

    /// The ways of a text that holds both, which [`Ways::agree`].
    fn and(self, other: Self) -> Self {
        Self {
            order: self.order.or(other.order),
            hyphen: self.hyphen.or(other.hyphen),
        }
    }
}

/// What the hyphen written onto a year's three digits is (N2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FourthPlace {
    /// The digit that is not known.
    Digit,
    /// A range sign with nothing after it.
    RangeSign,
}

/// A solidus that is a range sign, by what stands after it.
#[derive(Debug, Clone, Copy)]
enum Solidus {
    /// An end that says its own date.
    Whole,
    /// A shortened end, of this year.
    Shortened(i64),
}

impl Candidate {
    /// A reading that is the same whichever way a form is read.
    const fn new(expr: Expr, reading: String, notes: Vec<Note>) -> Self {
        Self {
            expr,
            reading,
            notes,
            ways: Ways::ANY,
            symbol_scopes: false,
            solidus: None,
        }
    }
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

/// Take `c` for a part of an input. Already-valid EDTF is noted only where it
/// is the whole input (N18).
fn not_whole(c: &mut Candidate) {
    c.notes.retain(|n| *n != Note::AlreadyValidEdtf);
}

/// A reading with one candidate.
fn one(expr: Expr, notes: Vec<Note>) -> Reading {
    vec![Candidate::new(expr, String::new(), notes)]
}

/// What holds for the whole text, settled before any arm reads a part of it.
#[derive(Debug, Clone, Copy)]
struct Settled {
    /// The order of every all-numeric date, and the note that says what
    /// settles it; `None` where nothing does, and each order is a reading
    /// (N5).
    order: Option<(NumericOrder, Note)>,
    /// [`Options::default_century`].
    default_century: Option<Century>,
}

impl Settled {
    /// What `tokens`, a whole text, and its options settle. The text's own
    /// proof of its order comes before the caller's option, and that before
    /// the language's convention (N5).
    fn of(tokens: &[Token<'_>], opts: Options, lang: &Lang) -> Self {
        let proved = proved_order(tokens, lang).map(|order| (order, Note::NumericUnambiguous));
        let chosen = || Some((opts.numeric_order?, Note::NumericResolvedByOption));
        let implied = || Some((lang.implied_numeric_order?, Note::NumericResolvedByLocale));
        Self {
            order: proved.or_else(chosen).or_else(implied),
            default_century: opts.default_century,
        }
    }
}

// ---------------------------------------------------------------------------
// Construction helpers: every value is built through core's constructors

/// The expression for a date core built, or the impossible reading for
/// one it refused (N14).
fn checked(date: Result<Date, ValueError>) -> Expr {
    date.map_or(Expr::Impossible, Expr::Date)
}

/// The `Year` of a value, in its canonical form: four digits within ±9999,
/// `Y`-prefixed beyond (ISO 8601-2 4.7.2). `None` is a year core cannot hold
/// (D30).
fn year_of(year: i64) -> Option<Year> {
    Year::from_value(year).ok()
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

/// A year from its sign and its leading digits, the rest unspecified.
fn masked_date(negative: bool, digits: [Option<u8>; 4]) -> Result<Date, ValueError> {
    let year = Year::new(YearKind::Standard { negative, digits })?;
    Date::new(year, None, None)
}

/// `198X` from the two leading digits (19) and the tens digit (8).
fn decade_date(hundreds: u8, tens: u8) -> Expr {
    checked(masked_date(
        false,
        [Some(hundreds / 10), Some(hundreds % 10), Some(tens), None],
    ))
}

/// A century's digit mask from its two leading digits: `18XX`, or `-01XX`
/// for the 2nd century BC.
///
/// The 1st century BC has none: it holds the year `0000`, which `-00XX` does
/// not (N2).
fn century_date(hundreds: u8, bc: bool) -> Option<Date> {
    if bc && hundreds == 0 {
        return None;
    }
    let digits = [Some(hundreds / 10), Some(hundreds % 10), None, None];
    masked_date(bc, digits).ok()
}

/// A set of `kind` over one range.
fn one_range(kind: SetKind, item: RangeItem) -> Expr {
    Expr::Set(kind, vec![SetElement::Range(item)])
}

/// The mask of the years from the first of `years` to its last, which share
/// their first `shared` digits: `190X` for "1900 to 1909" as a decade (N2).
///
/// Only a run that a mask holds exactly has one: after the shared digits the
/// first year has zeros and the last has nines. The two may be written with
/// fewer digits than four, since the name of the run says what they are.
fn year_group(shared: usize, years: &[Token<'_>], lang: &Lang) -> Option<Expr> {
    let digits_of = |t: &Token<'_>| {
        let year = year_num(t).or_else(|| Some(t.whole_number()?.value))?;
        let YearKind::Standard {
            negative: false,
            digits,
        } = year_of(year)?.kind()
        else {
            return None;
        };
        Some(digits)
    };
    let written: Vec<(usize, &Token<'_>)> = (0..)
        .zip(years)
        .filter(|(_, token)| !token.is_blank())
        .take(4)
        .collect();
    let [(_, first), (sign_at, separator), (_, last)] = *written.as_slice() else {
        return None;
    };
    let (mut mask, end) = (digits_of(first)?, digits_of(last)?);
    let whole = (0..).zip(mask).zip(end).all(|((at, from), to)| {
        if at < shared {
            from == to
        } else {
            (from, to) == (Some(0), Some(9))
        }
    });
    let is_parted = separator.is_hyphen() && is_beside_comma(years, sign_at);
    if !whole || is_parted || !is_range_sign(separator, lang) {
        return None;
    }
    for open in mask.iter_mut().skip(shared) {
        *open = None;
    }
    Some(checked(masked_date(false, mask)))
}

/// Whether `token` separates the two ends of a range that no word opens.
fn is_range_sign(token: &Token<'_>, lang: &Lang) -> bool {
    let word = |&(lead, sep): &(Option<&str>, &str)| lead.is_none() && token.is(sep, Stops::Kept);
    token.is_hyphen() || lang.range_pairs.iter().any(word)
}

/// An interval expression between two dates, or the impossible reading
/// when the end precedes the start (D18).
fn interval(a: Date, b: Date) -> Expr {
    Interval::new(IntervalEndpoint::Date(a), IntervalEndpoint::Date(b))
        .map_or(Expr::Impossible, Expr::Interval)
}

// ---------------------------------------------------------------------------
// Token classifiers

/// A number with no suffix.
const fn plain(t: &Token<'_>) -> Option<Digits> {
    match t.number() {
        Some((digits, None)) => Some(digits),
        _ => None,
    }
}

/// A number with no suffix or an ordinal one.
fn ordinal_digits(t: &Token<'_>) -> Option<Digits> {
    let (digits, suffix) = t.number()?;
    suffix.is_none_or(|s| s.ordinal).then_some(digits)
}

/// Look a token up in a word table, its trailing full stops ignored.
pub(crate) fn table_value<M>(t: &Token<'_>, table: &[(&str, M)]) -> Option<M>
where
    M: Copy,
{
    table
        .iter()
        .find(|&&(name, _)| t.is(name, Stops::EndIgnored))
        .map(|&(_, value)| value)
}

/// The sub-year code of the part of a year that a token names (N7).
pub(crate) fn grouping(t: &Token<'_>, lang: &Lang) -> Option<u8> {
    t.meaning(lang.groupings, Stops::EndIgnored).or_else(|| {
        t.meaning(lang.modifiers, Stops::EndIgnored)?
            .sub_year_code()
    })
}

/// "19", "19th", "19-й", or "nineteenth" as a cardinal.
fn ordinal_num(t: &Token<'_>, lang: &Lang) -> Option<i64> {
    ordinal_digits(t).map(|digits| digits.value).or_else(|| {
        lang.ordinal_words
            .iter()
            .find(|&&(word, _)| t.is(word, Stops::Kept))
            .map(|&(_, value)| i64::from(value))
    })
}

/// The two leading digits of the `n`th century, 1 to 99: 18 for the 19th.
///
/// There is no century 0 ("0-1в"): the subtraction refuses it.
fn hundreds_of(n: i64) -> Option<u8> {
    u8::try_from(n.checked_sub(1)?).ok().filter(|&h| h < 99)
}

/// Ordinal in century position, as the century's two leading digits.
///
/// Digits, suffixed digits, ordinal words, and Roman numerals where the
/// language uses them. The bool records the Roman-numeral provenance
/// (surfaced as `Note::RomanCentury`, N15).
fn century_ordinal(t: &Token<'_>, lang: &Lang) -> Option<(u8, bool)> {
    if let Some(n) = ordinal_num(t, lang) {
        return Some((hundreds_of(n)?, false));
    }
    Some((
        hundreds_of(i64::from(lang.roman_numeral(&t.folded)?))?,
        true,
    ))
}

/// A written field that can be a month: one or two digits, 1 to 12 (N5).
pub(crate) fn month_of(field: Digits) -> Option<u8> {
    u8::try_from(field.value)
        .ok()
        .filter(|month| field.width <= 2 && (1..=12).contains(month))
}

/// A written field that can be a day of a month: one or two digits, 1 to
/// 31 (N5).
fn day_of(field: Digits) -> Option<u8> {
    u8::try_from(field.value)
        .ok()
        .filter(|day| field.width <= 2 && (1..=31).contains(day))
}

/// Day-of-month token: a day's digits with an optional ordinal suffix.
pub(crate) fn day_num(t: &Token<'_>) -> Option<u8> {
    day_of(ordinal_digits(t)?)
}

/// Year token: a number with its era, or else one of 3–4 digits, whatever its
/// value (N3).
fn year_num(t: &Token<'_>) -> Option<i64> {
    if let Kind::InEra {
        fields,
        bc,
        leads: _,
    } = &t.kind
    {
        let [year] = *fields.as_slice() else {
            return None;
        };
        return year_in_era(year, *bc);
    }
    plain(t)
        .filter(|digits| matches!(digits.width, 3 | 4))
        .map(|digits| digits.value)
}

/// The astronomical year that `year` of an era is: 500 BC is -499 and
/// 79 CE is 79. No era has a year 0 (N3).
const fn year_in_era(year: Digits, bc: bool) -> Option<i64> {
    if year.value < 1 {
        return None;
    }
    if bc {
        1_i64.checked_sub(year.value)
    } else {
        Some(year.value)
    }
}

/// The month a word of one token names.
fn month_word(word: &[Token<'_>], lang: &Lang) -> Option<u8> {
    let [name] = word else { return None };
    table_value(name, lang.months)
}

/// The part of a year a word of one token names.
fn grouping_word(word: &[Token<'_>], lang: &Lang) -> Option<u8> {
    let [name] = word else { return None };
    grouping(name, lang)
}

/// The day of a month a word of one token is.
fn day_word(word: &[Token<'_>]) -> Option<u8> {
    let [day] = word else { return None };
    day_num(day)
}

/// The year a word of a date is: a year token, or one after its sign
/// ("January -0500", N4).
///
/// A sign that touches what stands before it is written as a separator, and
/// an endpoint of a range (`in_range`) has no range reading to report beside
/// it, so there it is none.
fn year_word(word: &[Token<'_>], in_range: bool) -> Option<i64> {
    match word {
        [year] => year_num(year),
        [hyphen, year] => match hyphen.sign()? {
            Sign::Joined if in_range => None,
            Sign::Apart | Sign::Joined => year_num(year)?.checked_neg(),
        },
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Qualifiers, noise and phrases

/// Whose the mark at the edge of an EDTF text inside a phrase is ("the
/// 1914/1918~", "~1985-04 or 1990").
#[derive(Clone, Copy, PartialEq, Eq)]
enum EdgeMark {
    /// The text's: it belongs to the part it is written on.
    Text,
    /// The expression's, as any other mark at its edge is.
    Expression,
}

/// Whether `mark`, a symbol, opens an EDTF text and covers one part of it: the
/// year of a longer date, or the start of an interval. A year that stands
/// alone it covers whole (N10).
fn marks_a_part(mark: &Token<'_>) -> bool {
    mark.written
        .iter()
        .any(|text| !matches!(&text.value, Edtf::Date(date) if date.month().is_none()))
}

/// Whether `tokens`, taken whole, are an EDTF interval. A set holds its
/// marks inside its brackets, in its one token.
fn is_interval(tokens: &[Token<'_>]) -> bool {
    edtf(tokens).is_some_and(|written| matches!(written.value, Edtf::Interval(_)))
}

/// Whether the last word of `tokens`, which end with a mark, ends with an
/// EDTF interval that holds it.
///
/// EDTF ends with one mark at most, so only the first of several in a row can
/// be the interval's. The word is searched for that one alone, once however
/// many marks follow it.
fn ends_with_marked_interval(tokens: &[Token<'_>]) -> bool {
    if let [.., before, _] = tokens {
        if matches!(before.kind, Kind::Symbol(_)) {
            return false;
        }
    }
    let word = tokens.rsplit(Token::is_blank).next().unwrap_or_default();
    (0..word.len()).any(|at| word.get(at..).is_some_and(is_interval))
}

/// Read an expression without the noise and qualifiers around it: `read` is
/// given what is left and what they say.
///
/// EDTF is tried first, then prose (N10). Where the expression ends with an
/// EDTF interval and its mark, or opens with a mark on one part of an EDTF
/// text, it is read with that mark the text's own; only where that gives no
/// reading is the mark the expression's. So "the 1985-04/1990~" is an
/// interval, and "June 1985-04/1990~" a prose range; "~1985-04 or 1990" has
/// one approximate year, and "~1985-04-1 or 1990" two approximate dates.
fn read_expression<T, E>(
    tokens: &[Token<'_>],
    lang: &Lang,
    read: impl Fn(&[Token<'_>], Qualifier) -> Result<Option<T>, E>,
) -> Result<Option<T>, E> {
    let (bare, all_said) = strip_qualifiers(tokens, lang, EdgeMark::Expression);
    let (marked, said) = strip_qualifiers(tokens, lang, EdgeMark::Text);
    if marked.len() != bare.len() {
        // A mark left at an edge is part of its text now, so no arm takes it
        // for a part of the expression.
        let mut settled = marked.to_vec();
        for at in [0, marked.len().saturating_sub(1)] {
            if let Some(mark) = settled.get_mut(at) {
                if matches!(mark.kind, Kind::Symbol(_)) {
                    mark.kind = Kind::Word;
                }
            }
        }
        if let Some(found) = read(&settled, said)? {
            return Ok(Some(found));
        }
    }
    read(bare, all_said)
}

/// Strip noise and qualifier words from around an expression.
///
/// Leading noise ("the", "в"), trailing noise ("гг.", "года"), leading and
/// trailing qualifier words, attached approximate prefixes ("c1860",
/// "ок.1920") and a `?`, `~` or `%` before the first token or after the last
/// ("~June 1985", "1868-1871?"). Returns the remainder and the accumulated
/// whole-expression qualifier (N10). Text that is one EDTF word
/// ("1984?/2004~", "~1985-04") carries its own qualifiers and is left
/// untouched (N18); `edge` says whether an EDTF text at the edge of a phrase
/// does too.
fn strip_qualifiers<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
    edge: EdgeMark,
) -> (&'list [Token<'text>], Qualifier) {
    let mut kept = trimmed(tokens);
    let mut q = Qualifier::default();
    // A year with a hyphen for each unknown digit is no EDTF: a mark beside it
    // is the expression's (N2).
    while edtf(kept).is_none_or(|written| written.form == Form::Hyphens) {
        if let Some((first, rest @ [_, ..])) = first_word(kept) {
            let head = &first.heading();
            let approximate = lang.approx_leading.contains(head);
            let uncertain = lang.uncertain_leading.contains(head);
            if approximate || uncertain || lang.noise_leading.contains(head) {
                q.approximate |= approximate;
                q.uncertain |= uncertain;
                kept = rest;
                continue;
            }
        }
        if let [first, rest @ ..] = kept {
            let own = edge == EdgeMark::Text && marks_a_part(first) || first.is_bracketed_symbol();
            if first.kind == Kind::Prefix {
                q.approximate = true;
                kept = rest;
                continue;
            }
            if let (Kind::Symbol(symbol), false) = (&first.kind, own) {
                merge(&mut q, *symbol);
                kept = trimmed(rest);
                continue;
            }
        }
        if let Some((rest @ [_, ..], last)) = last_word(kept) {
            let tail = &last.word();
            let approximate = lang.approx_trailing.contains(tail);
            let uncertain = lang.uncertain_trailing.contains(tail);
            if approximate || uncertain || lang.noise_trailing.contains(tail) {
                q.approximate |= approximate;
                q.uncertain |= uncertain;
                kept = rest;
                continue;
            }
        }
        if let [rest @ .., last] = kept {
            let own = edge == EdgeMark::Text && ends_with_marked_interval(kept);
            if let (Kind::Symbol(symbol), false) = (&last.kind, own) {
                merge(&mut q, *symbol);
                kept = trimmed(rest);
                continue;
            }
        }
        break;
    }
    (kept, q)
}

/// `tokens` without the leading words that `noise` holds.
fn trim_leading<'list, 'text>(
    tokens: &'list [Token<'text>],
    noise: &[&str],
) -> &'list [Token<'text>] {
    let mut kept = tokens;
    while let Some((first, rest)) = first_word(kept) {
        if !noise.contains(&first.word()) {
            break;
        }
        kept = rest;
    }
    kept
}

/// `tokens` without the trailing words that `noise` holds.
fn trim_trailing<'list, 'text>(
    tokens: &'list [Token<'text>],
    noise: &[&str],
) -> &'list [Token<'text>] {
    let mut kept = tokens;
    while let Some((rest, last)) = last_word(kept) {
        if !noise.contains(&last.word()) {
            break;
        }
        kept = rest;
    }
    kept
}

/// The table row `tokens` start with: its meaning, and what follows it.
fn leading_row<'list, 'text, M>(
    tokens: &'list [Token<'text>],
    table: &[(&[&str], M)],
) -> Option<(M, &'list [Token<'text>])>
where
    M: Copy,
{
    let (first, rest) = first_word(tokens)?;
    Some((first.meaning(table, Stops::EndIgnored)?, rest))
}

/// The table row `tokens` end with: its meaning, and what precedes it.
fn trailing_row<'list, 'text, M>(
    tokens: &'list [Token<'text>],
    table: &[(&[&str], M)],
    stops: Stops,
) -> Option<(M, &'list [Token<'text>])>
where
    M: Copy,
{
    let (rest, last) = last_word(tokens)?;
    Some((last.meaning(table, stops)?, rest))
}

// ---------------------------------------------------------------------------
// Eras

/// Split a trailing era phrase ("bc", "до н. э.") off the token list:
/// whether it is BC, and what precedes it.
///
/// It is a century's ("2nd century BC"), or that of a date that ends with a
/// name ([`with_era`]). The era beside a year is part of the year's token.
fn split_era<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
) -> Option<(bool, &'list [Token<'text>])> {
    trailing_row(tokens, lang.eras, Stops::Ignored).map(|(era, rest)| (era.bc, rest))
}

/// `tokens`, a date with an era after it, with the era on its year: the
/// year that opens it ("500 June", "500 June 12"), or else the number that
/// ends it ("June 500"). Nothing where neither is one, or where a sign states the year's
/// era already (N3).
///
/// A year that opens a date has more digits than a day: in "12 January BC"
/// the number is one.
fn with_era<'text>(tokens: &[Token<'text>], bc: bool) -> Option<Vec<Token<'text>>> {
    if tokens.iter().any(|token| token.sign().is_some()) {
        return None;
    }
    let mut dated = tokens.to_vec();
    let year = if dated.first()?.exceeds_day() {
        dated.first_mut()
    } else {
        dated.last_mut()
    }?;
    year.kind = year.in_era(bc)?;
    Some(dated)
}

// ---------------------------------------------------------------------------
// Decades

/// What a decade token denotes, before a century is chosen.
#[derive(Clone, Copy)]
enum DecadeParse {
    /// "1860s", "980s", "1980-е": the century's two digits and the tens digit.
    Exact {
        /// The two leading digits (18).
        hundreds: u8,
        /// The tens digit (6), never 0.
        tens: u8,
    },
    /// "1900s", "500s": decade `190X` or century `19XX`, by the two leading digits
    /// (N6).
    CenturyAmbig(u8),
    /// "80s", "80-е" — tens digit only; century unknown (N6).
    Bare(u8),
}

/// Read a decade token ("60s", "1960s", "60-е"), if it is one.
fn decade_tok(t: &Token<'_>) -> Option<DecadeParse> {
    let (Digits { value, width }, suffix) = t.number()?;
    if !suffix?.decade || value % 10 != 0 {
        return None;
    }
    let tens = u8::try_from(value / 10 % 10).ok()?;
    match width {
        3 | 4 => {
            let hundreds = u8::try_from(value / 100).ok()?;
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
fn decade_single(parse: DecadeParse, settled: Settled) -> Option<Reading> {
    let ambiguous =
        |expr: Expr, reading: String| Candidate::new(expr, reading, vec![Note::DecadeAmbiguity]);
    Some(match parse {
        DecadeParse::Exact { hundreds, tens } => one(decade_date(hundreds, tens), Vec::new()),
        DecadeParse::CenturyAmbig(hundreds) => {
            vec![
                ambiguous(
                    decade_date(hundreds, 0),
                    format!("decade ({hundreds:02}0X)"),
                ),
                ambiguous(
                    Expr::Date(century_date(hundreds, false)?),
                    format!("century ({hundreds:02}XX)"),
                ),
            ]
        }
        DecadeParse::Bare(tens) => match settled.default_century {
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
fn century_words(words: &[&[Token<'_>]], lang: &Lang) -> Option<(u8, bool)> {
    match words {
        // A bare Roman numeral reads as a century where the language writes
        // centuries that way ("XIX—XX вв." endpoints) — but a lone letter
        // with no century word is too weak a signal.
        [[t]] if t.folded.chars().count() >= 2 => Some((
            hundreds_of(i64::from(lang.roman_numeral(&t.folded)?))?,
            true,
        )),
        // The century word stands alone, or is one letter written onto the
        // ordinal: "19c", "19в".
        [[ordinal], [word]] | [[ordinal, word]] if lang.century_words.contains(&word.word()) => {
            century_ordinal(ordinal, lang)
        }
        _ => None,
    }
}

/// The century that `tokens` are, taken whole ([`century_words`]).
fn century(tokens: &[Token<'_>], lang: &Lang) -> Option<(u8, bool)> {
    century_words(&few_words(tokens), lang)
}

/// The century that `after` names for the decade before it: past any year marker
/// ("60-е ГОДЫ XIX века"), and past "of" and its article ("the 80s OF THE 19th
/// century", N6).
fn century_of_decade(after: &[Token<'_>], lang: &Lang) -> Option<(u8, bool)> {
    let named = trim_leading(after, lang.noise_trailing);
    let whole = first_word(named)
        .filter(|(of, _)| lang.of_words.contains(&of.word()))
        .map_or(named, |(_, rest)| trim_leading(rest, lang.articles));
    century(whole, lang)
}

/// One year of a century, from `first` to `last` years after its first: the
/// one-of set over that range (ISO 8601-2 6.2, 6.3 c).
///
/// The 19th century CE is 1800 to 1899 (ISO 8601-1 3.1.2.23: a century
/// begins with a year divisible by 100), the 2nd BC is -0199 to -0100 and
/// the 1st BC is -0099 to 0000 (year 0 exists; N2/N3).
fn year_of_period(hundreds: u8, bc: bool, first: i64, last: i64) -> Option<Expr> {
    let start = if bc {
        i64::from(hundreds).checked_mul(-100)?.checked_sub(99)?
    } else {
        i64::from(hundreds).checked_mul(100)?
    };
    let year = |offset| date_y(start.checked_add(offset)?);
    let span = RangeSpan::new(year(first)?.into(), year(last)?.into()).ok()?;
    Some(one_range(SetKind::OneMember, RangeItem::Between(span)))
}

/// Whole century as an expression: its digit mask, or the one-of range of its
/// years for the 1st century BC, which has no mask (N2).
fn century_expr(hundreds: u8, bc: bool) -> Option<(Expr, Vec<Note>)> {
    let Some(mask) = century_date(hundreds, bc) else {
        return Some((
            year_of_period(hundreds, bc, 0, 99)?,
            vec![Note::AstronomicalYear, Note::BcCentury],
        ));
    };
    let mut notes = vec![Note::CenturyMask];
    if bc {
        notes.push(Note::AstronomicalYear);
    }
    Some((Expr::Date(mask), notes))
}

/// A part of a century as the one-of range of its years (N1).
fn century_part_expr(span: Span, hundreds: u8, bc: bool) -> Option<(Expr, Vec<Note>)> {
    let (first, last) = match span {
        Span::Early => (0, 29),
        Span::Mid => (30, 69),
        Span::Late => (70, 99),
        Span::FirstHalf => (0, 49),
        Span::SecondHalf => (50, 99),
        Span::FirstQuarter => (0, 24),
        Span::SecondQuarter => (25, 49),
        Span::ThirdQuarter => (50, 74),
        Span::FourthQuarter => (75, 99),
    };
    let mut notes = vec![Note::CenturyPart];
    if bc {
        notes.push(Note::AstronomicalYear);
    }
    Some((year_of_period(hundreds, bc, first, last)?, notes))
}

// ---------------------------------------------------------------------------
// Numeric tokens ("12/04/1985", "7/2008", "1985/4")

/// What is written beside the year of an all-numeric date: one thing at
/// most, since an era takes no sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// Nothing.
    Nothing,
    /// Its minus sign ("-1985/4", N4).
    Sign,
    /// An era, and whether it is BC (N3).
    Era(bool),
}

/// The numbers of an all-numeric date, and what is beside its year: a numeric
/// token's fields, or the numbers and dates in digits that hyphens join
/// ("9-1989", "1985-04-1"), the first of them with a sign or the last with an
/// era.
fn numeric_fields(word: &[Token<'_>]) -> Option<(Vec<Digits>, Beside)> {
    let (unsigned, signed) = match word {
        [hyphen, rest @ ..] if hyphen.sign() == Some(Sign::Apart) => (rest, true),
        [t, ..] => (
            word,
            matches!(
                t.kind,
                Kind::Date {
                    signed: true,
                    fields: _
                }
            ),
        ),
        [] => return None,
    };
    let mut beside = if signed {
        Beside::Sign
    } else {
        Beside::Nothing
    };
    if let [t] = unsigned {
        if let Kind::Numeric { fields } = &t.kind {
            return Some((fields.clone(), beside));
        }
        if let Kind::InEra {
            fields,
            bc,
            leads: _,
        } = &t.kind
        {
            return Some((fields.clone(), Beside::Era(*bc)));
        }
    }
    let mut all = Vec::new();
    for part in unsigned.split(Token::is_hyphen) {
        let [t] = part else { return None };
        if matches!(beside, Beside::Era(_)) {
            return None;
        }
        if let Kind::Date { fields, signed: _ } = &t.kind {
            all.extend_from_slice(fields.as_ref()?);
        } else if let Kind::InEra {
            fields,
            bc,
            leads: _,
        } = &t.kind
        {
            let ([number], Beside::Nothing) = (fields.as_slice(), beside) else {
                return None;
            };
            all.push(*number);
            beside = Beside::Era(*bc);
        } else {
            all.push(plain(t)?);
        }
    }
    Some((all, beside))
}

/// The day and the month of an all-numeric date as written, and its year
/// after them, where its layout leaves their order open (N5).
///
/// The year is the field of four digits, or, in an era, the last field
/// whatever its width (N3). A year first leaves no order open.
fn order_open(fields: &[Digits], in_era: bool) -> Option<[Digits; 3]> {
    let &[first, second, year] = fields else {
        return None;
    };
    let year_last = first.width != 4 && (year.width == 4 || in_era);
    year_last.then_some([first, second, year])
}

/// The order of day and month that an all-numeric date in `tokens` proves: it
/// has a month and a day in that order alone (N5), as where a field is over
/// 12. The last that proves one speaks for the text, so a date that reads
/// only in the other order is impossible in it.
///
/// Such a date is one token, or three numbers and the hyphens between them.
/// One that begins its word may be in the era another item of a range or a list
/// states ("13/4/44 - 5/6/43 BC", N20).
pub(crate) fn proved_order(tokens: &[Token<'_>], lang: &Lang) -> Option<NumericOrder> {
    let in_an_era = tokens.iter().any(|token| states_era(token, lang));
    for at in (0..tokens.len()).rev() {
        let (before, from) = tokens.split_at_checked(at)?;
        let shares_era = in_an_era && !before.last().is_some_and(Token::is_hyphen);
        let proved = [1, 5].into_iter().find_map(|len| {
            let (fields, beside) = numeric_fields(from.get(..len)?)?;
            let has_era = shares_era || matches!(beside, Beside::Era(_));
            let [first, second, _] = order_open(&fields, has_era)?;
            let reads = |day, month| day_of(day).is_some() && month_of(month).is_some();
            match (reads(first, second), reads(second, first)) {
                (true, false) => Some(NumericOrder::DayFirst),
                (false, true) => Some(NumericOrder::MonthFirst),
                (true, true) | (false, false) => None,
            }
        });
        if proved.is_some() {
            return proved;
        }
    }
    None
}

/// Read an all-numeric date in the text's one order, or in each where nothing
/// settles it (N5).
///
/// Of two fields the year has four digits, with an era or without (N3).
fn numeric_date(word: &[Token<'_>], settled: Settled) -> Option<Reading> {
    let (fields, beside) = numeric_fields(word)?;
    let year_of_fields = |year: Digits| match beside {
        Beside::Nothing => Some(year.value),
        Beside::Sign => year.value.checked_neg(),
        Beside::Era(bc) => year_in_era(year, bc),
    };
    // A day-month-year triple, if the parts are a real date.
    let dmy = |day: Digits, month: Digits, year: Digits| {
        date_ymd(year_of_fields(year)?, month_of(month)?, day_of(day)?)
    };
    if let Some([first, second, year]) = order_open(&fields, matches!(beside, Beside::Era(_))) {
        let day_first = dmy(first, second, year);
        let month_first = dmy(second, first, year);
        if first.value == second.value {
            return Some(one(day_first?, vec![Note::NumericOrderIrrelevant]));
        }
        if let Some((order, note)) = settled.order {
            let (read, other) = match order {
                NumericOrder::DayFirst => (day_first, month_first),
                NumericOrder::MonthFirst => (month_first, day_first),
            };
            // A date in the other order alone contradicts the text.
            let expr = read.or_else(|| other.map(|_| Expr::Impossible))?;
            return Some(one(expr, vec![note]));
        }
        let in_order = |expr, reading, order| Candidate {
            expr,
            reading: String::from(reading),
            notes: vec![Note::NumericOrderAmbiguous],
            ways: Ways {
                order: Some(order),
                hyphen: None,
            },
            symbol_scopes: false,
            solidus: None,
        };
        return Some(vec![
            in_order(day_first?, "day-month-year", NumericOrder::DayFirst),
            in_order(month_first?, "month-day-year", NumericOrder::MonthFirst),
        ]);
    }
    match *fields.as_slice() {
        // Year first is order-unambiguous: 1985/04/12.
        [year, month, day] if year.width == 4 => {
            Some(one(dmy(day, month, year)?, vec![Note::NumericUnambiguous]))
        }
        // Month and year, either way round: 7/2008, 04.1985, 1985/4, 1985-4
        // (a full "1985-04" is an EDTF token, read before the prose arms).
        [month, year] | [year, month] if year.width == 4 => Some(one(
            date_ym(year_of_fields(year)?, month_of(month)?)?,
            Vec::new(),
        )),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// The single-expression grammar

/// Match one date-ish expression: the atom reader every construct reads its
/// parts through: a date, a day with a time of day after it (N21), or a date
/// with what is said of its parts after it (N10).
/// `in_range` suppresses span-producing forms (century parts) so range
/// endpoints stay dates (N1 scope).
fn parse_single(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    let (said_of, doubts) = split_doubts(tokens);
    if !doubts.is_empty() {
        return doubt_reading(parse_timeless(said_of, settled, lang, in_range)?, &doubts);
    }
    match split_time(tokens, lang) {
        Some((day, time)) => at_time(parse_timeless(day, settled, lang, in_range)?, time),
        None => parse_timeless(tokens, settled, lang, in_range),
    }
}

/// What is said of the parts of one date: each part named, with its
/// qualifier.
type Doubts = Vec<(Unit, Qualifier)>;

/// The clauses that end `tokens`, and the date they are about (N10).
fn split_doubts<'list, 'text>(tokens: &'list [Token<'text>]) -> (&'list [Token<'text>], Doubts) {
    let mut date = tokens;
    let mut doubts = Vec::new();
    while let Some((before, last)) = last_word(date) {
        let Kind::Doubt { parts, qualifier } = &last.kind else {
            break;
        };
        doubts.extend(parts.iter().map(|&part| (part, *qualifier)));
        date = before;
    }
    (date, doubts)
}

/// `date` with each of `doubts` on the part it names: that part's own
/// qualifier (ISO 8601-2 8.4.5). `None` where the date has no such part, or
/// one is named twice. A season or another part of a year is no month.
fn doubted(date: Date, doubts: &[(Unit, Qualifier)]) -> Option<Date> {
    let said = |part| {
        let mut of_part = doubts.iter().filter(|(named, _)| *named == part);
        match (of_part.next(), of_part.next()) {
            (None, _) => Some(Qualifier::default()),
            (Some(&(_, qualifier)), None) => Some(qualifier),
            (Some(_), Some(_)) => None,
        }
    };
    let on_field = |field: Option<DateField>, part| {
        let qualifier = said(part)?;
        match field {
            Some(held) if part == Unit::Day || !is_season(&date) => Some(Some(
                held.with_qualifier(merged(held.qualifier(), qualifier)),
            )),
            _ => (!qualifier.is_qualified()).then_some(field),
        }
    };
    let year = date.year();
    Date::new(
        year.with_qualifier(merged(year.qualifier(), said(Unit::Year)?)),
        on_field(date.month(), Unit::Month)?,
        on_field(date.day(), Unit::Day)?,
    )
    .ok()
}

/// The reading of a date with `doubts` said of it, where each candidate is one
/// date. An impossible one stays impossible (N14).
fn doubt_reading(mut reading: Reading, doubts: &[(Unit, Qualifier)]) -> Option<Reading> {
    for c in &mut reading {
        match c.expr {
            Expr::Date(date) => c.expr = Expr::Date(doubted(date, doubts)?),
            Expr::Impossible => {}
            Expr::Interval(_) | Expr::Set(..) | Expr::Value(_) => return None,
        }
        not_whole(c);
    }
    Some(reading)
}

/// The time of day that ends `tokens`, and what precedes it and its "at"
/// (N21).
fn split_time<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
) -> Option<(&'list [Token<'text>], Option<Time>)> {
    let (before, last) = last_word(tokens)?;
    let Kind::Time(time) = last.kind else {
        return None;
    };
    let day = last_word(before)
        .filter(|(_, at)| lang.at_words.contains(&at.word()))
        .map_or(before, |(day, _)| day);
    Some((day, time))
}

/// The reading of a day at `time`, where each candidate is a complete day
/// without a qualifier: nothing else has a time of day (A.4.3). A time core
/// refuses makes it impossible, as a day core refuses does (N14).
fn at_time(mut reading: Reading, time: Option<Time>) -> Option<Reading> {
    for c in &mut reading {
        c.expr = match (&c.expr, time) {
            (Expr::Date(day), Some(known)) => {
                Expr::Value(Edtf::DateTime(DateTime::new(*day, known).ok()?))
            }
            (Expr::Date(_), None) | (Expr::Impossible, _) => Expr::Impossible,
            _ => return None,
        };
        not_whole(c);
    }
    Some(reading)
}

/// Match one date-ish expression that has no time of day.
fn parse_timeless(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    // One word is tried as EDTF before any prose arm, as a whole input and
    // inside a phrase alike (N18). A colliding sub-year token is no EDTF
    // token: it is the range grammar's question (N13). The as-typed note is
    // kept only where the word is the whole input (`combine`, `run`).
    if let Some(reading) = parse_edtf(tokens) {
        return Some(reading);
    }

    // An era phrase after what is no year ("xix век до н. э.").
    let (era, before_era) =
        split_era(tokens, lang).map_or((None, tokens), |(bc, rest)| (Some(bc), rest));
    parse_in_era(before_era, era, settled, lang, in_range)
}

/// The value `tokens` are as EDTF, if they are (N18).
fn parse_edtf(tokens: &[Token<'_>]) -> Option<Reading> {
    let written = edtf(tokens)?;
    let notes = match written.form {
        Form::Typed => vec![Note::AlreadyValidEdtf],
        Form::Folded => vec![Note::EdtfLettersNormalized],
        Form::Hyphens => Vec::new(),
    };
    Some(one(Expr::from(written.value.clone()), notes))
}

/// Match one date-ish expression in prose, in the era written after it (`era`:
/// whether it is BC), or in none.
fn parse_in_era(
    tokens: &[Token<'_>],
    era: Option<bool>,
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    // The noise between an expression and its era ("xix века н. э.").
    let core = trim_trailing(tokens, lang.noise_trailing);
    if let Some((unit, rest)) = unknown_unit(core, lang) {
        return parse_unknown(unit, rest, era, settled, lang, in_range);
    }
    parse_stated(core, era, settled, lang, in_range)
}

/// The unit that a date leaves open ("an unknown day in April 1985"), and the
/// date it is a part of, which the noise between them is not (N9).
fn unknown_unit<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
) -> Option<(Unit, &'list [Token<'text>])> {
    let (phrase, named) = first_word(tokens)?;
    let rows = lang.unknown_phrases;
    rows.iter().find(|row| phrase.is_row(row, Stops::Kept))?;
    let (unit, rest) = first_word(named)?;
    Some((
        table_value(unit, lang.units)?,
        trim_leading(rest, lang.noise_leading),
    ))
}

/// A date with its year, its month or its day unknown: `XXXX`, or the date
/// that `whole` is with each part after its own down to `unit` unspecified
/// (N9).
///
/// A month is a part of a year, and a day of a year or a month. A season has
/// neither (N7), and what is unknown is part of no date with an unknown part,
/// so this reads none inside another.
fn parse_unknown(
    unit: Unit,
    whole: &[Token<'_>],
    era: Option<bool>,
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    if unit == Unit::Year {
        let year = Date::new(masked_year()?, None, None).ok()?;
        return (whole.is_empty() && era.is_none()).then(|| one(Expr::Date(year), Vec::new()));
    }
    let typed = parse_edtf(whole).filter(|_| era.is_none());
    let mut reading = typed.or_else(|| parse_stated(whole, era, settled, lang, in_range))?;
    let open = DateField::new([None, None]).ok()?;
    for c in &mut reading {
        let Expr::Date(date) = &c.expr else {
            return None;
        };
        let (month, day) = match (date.precision(), unit) {
            (Precision::Year, Unit::Month) => (open, None),
            (Precision::Year, _) => (open, Some(open)),
            (Precision::Month, Unit::Day) => (date.month()?, Some(open)),
            _ => return None,
        };
        c.expr = checked(Date::new(date.year(), Some(month), day));
        c.notes.retain(|note| *note != Note::AlreadyValidEdtf);
    }
    Some(reading)
}

/// Match one date-ish expression whose parts are all stated, in the era it
/// has ([`parse_in_era`]).
fn parse_stated(
    core: &[Token<'_>],
    era: Option<bool>,
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    let core_words = few_words(core);
    let bc = era == Some(true);

    // A part of a century or of a shorter period, its word spaced or attached
    // ("mid-1930s").
    if let Some((span, rest)) = split_modifier(core, lang) {
        if let Some((hundreds, roman)) = century(rest, lang) {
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
        // A half or a quarter of a year is its own code (N7), and any other
        // part of a shorter period is dropped (N1).
        return parse_dated(core, era, settled, lang, in_range)
            .or_else(|| parse_part(span, rest, era, settled, lang, in_range));
    }

    if let Some((hundreds, roman)) = century_words(&core_words, lang) {
        let (expr, mut notes) = century_expr(hundreds, bc)?;
        if roman {
            notes.push(Note::RomanCentury);
        }
        return Some(one(expr, notes));
    }

    parse_dated(core, era, settled, lang, in_range)
}

/// Match the decade, the year or the month that the part word of `span` stands
/// before.
///
/// A part of one would be false precision, so the word is dropped and
/// recorded (N1). A day and a season have no part (N7), and a half or a quarter
/// of a year is a date of its own ([`grouping`]), so none is dropped.
fn parse_part(
    span: Span,
    tokens: &[Token<'_>],
    era: Option<bool>,
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    let written = parse_edtf(tokens).filter(|_| era.is_none());
    let mut reading = written.or_else(|| parse_dated(tokens, era, settled, lang, in_range))?;
    let of_decade = tokens.iter().any(|token| decade_tok(token).is_some());
    let drops_in_year = span.sub_year_code().is_none() || of_decade;
    for c in &mut reading {
        let Expr::Date(d) = &c.expr else { return None };
        if d.day().is_some() || is_season(d) || (d.month().is_none() && !drops_in_year) {
            return None;
        }
        // The part word is not EDTF, so the text is not valid as typed.
        not_whole(c);
    }
    Some(with_note(reading, Note::ModifierDropped))
}

/// Match a decade, a month, a season or a date, `era` the era of its year
/// (N3).
fn parse_dated(
    core: &[Token<'_>],
    era: Option<bool>,
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    let dated;
    let date = match era {
        Some(after) => {
            dated = with_era(core, after)?;
            dated.as_slice()
        }
        None => core,
    };
    let reading = parse_date(date, settled, lang, in_range)?;
    let counted_back = |t: &Token<'_>| {
        matches!(
            t.kind,
            Kind::InEra {
                bc: true,
                fields: _,
                leads: _
            }
        )
    };
    Some(if date.iter().any(counted_back) {
        with_note(reading, Note::AstronomicalYear)
    } else {
        reading
    })
}

/// Match a decade, a month, a part of a year or a date, its year in the era it
/// has: no arm here knows of eras (N3).
fn parse_date(
    core: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
    in_range: bool,
) -> Option<Reading> {
    let year_of_word = |word| year_word(word, in_range);
    if let Some((name, rest)) = first_word(core) {
        if let Some(shared) = table_value(name, lang.year_groups) {
            return Some(one(year_group(shared, rest, lang)?, Vec::new()));
        }
    }
    // Decade of an explicit century: "60-е годы XIX века", "the 60s of the
    // 19th century" → 186X (N6).
    if let Some((decade, rest)) = first_word(core) {
        if let Some(DecadeParse::Bare(tens)) = decade_tok(decade) {
            if let Some((hundreds, roman)) = century_of_decade(rest, lang) {
                let mut notes = vec![Note::DecadeOfCentury];
                if roman {
                    notes.push(Note::RomanCentury);
                }
                return Some(one(decade_date(hundreds, tens), notes));
            }
        }
    }

    match *date_words(core, lang, in_range).as_slice() {
        [[t]] => {
            if let Some(y) = year_num(t).or_else(|| t.named_year()) {
                return Some(one(Expr::Date(date_y(y)?), Vec::new()));
            }
            if let Some(d) = decade_tok(t) {
                return decade_single(d, settled);
            }
            // "January" → XXXX-01 (N9), "spring" → XXXX-21, "Q1" → XXXX-33
            // (N7, N9).
            let named = table_value(t, lang.months)
                .map(|month| (month, vec![Note::MissingYearMasked]))
                .or_else(|| {
                    let part = grouping(t, lang)?;
                    Some((part, vec![Note::SeasonCode, Note::MissingYearMasked]))
                });
            if let Some((month, notes)) = named {
                return Some(one(dated(masked_year()?, month, None)?, notes));
            }
            numeric_date(core, settled)
        }
        [word] => numeric_date(word, settled),
        [a, b] => {
            // "spring 2001" / "весной 2001" / "2001 spring" / "first half 2001"
            // (N7).
            for (gt, yt) in [(a, b), (b, a)] {
                if let (Some(code), Some(y)) = (grouping_word(gt, lang), year_of_word(yt)) {
                    return Some(one(dated(year_of(y)?, code, None)?, vec![Note::SeasonCode]));
                }
            }
            // "June 1940" / "1940 June".
            for (mt, yt) in [(a, b), (b, a)] {
                if let (Some(m), Some(y)) = (month_word(mt, lang), year_of_word(yt)) {
                    return Some(one(date_ym(y, m)?, Vec::new()));
                }
            }
            // "January 12" / "12 January" → XXXX-01-12 (N9).
            for (mt, dt) in [(a, b), (b, a)] {
                if let (Some(m), Some(d)) = (month_word(mt, lang), day_word(dt)) {
                    return Some(one(
                        dated(masked_year()?, m, Some(d))?,
                        vec![Note::MissingYearMasked],
                    ));
                }
            }
            None
        }
        [a, b, c] => {
            // "12 April 1985" / "April 12, 1985" / "1985 April 12" /
            // "12-го апреля 1985".
            for (dt, mt, yt) in [(a, b, c), (b, a, c), (c, b, a)] {
                if let (Some(d), Some(m), Some(y)) =
                    (day_word(dt), month_word(mt, lang), year_of_word(yt))
                {
                    return Some(one(date_ymd(y, m, d)?, Vec::new()));
                }
            }
            None
        }
        _ => None,
    }
}

/// The words of `tokens`, one more than the longest arm reads at most: a
/// day, "of", a month, "of" and a year.
fn few_words<'list, 'text>(tokens: &'list [Token<'text>]) -> Vec<&'list [Token<'text>]> {
    words(tokens).take(6).collect()
}

/// The words of a date, without each "of" between a part of it and what that is
/// a part of: a day before its month ("12th of April 1985", N5), or a month or a
/// part of a year before its year ("June of 1940", "the first half of 1940",
/// N5, N7).
fn date_words<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
    in_range: bool,
) -> Vec<&'list [Token<'text>]> {
    let has_whole = |part: &[Token<'_>], whole: &[Token<'_>]| {
        let of_year = month_word(part, lang).or_else(|| grouping_word(part, lang));
        day_word(part).is_some() && month_word(whole, lang).is_some()
            || of_year.is_some() && year_word(whole, in_range).is_some()
    };
    let joins = |words: &[&[Token<'_>]]| {
        matches!(*words, [part, [of], whole]
            if lang.of_words.contains(&of.word()) && has_whole(part, whole))
    };
    let mut found = few_words(tokens);
    while let Some((at, _)) = (1..).zip(found.windows(3)).find(|(_, three)| joins(three)) {
        found.remove(at);
    }
    found
}

/// Split a leading part word off the token list, then drop any noise between
/// it and the rest ("first half OF THE 19th century").
fn split_modifier<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
) -> Option<(Span, &'list [Token<'text>])> {
    let (span, rest) = leading_row(tokens, lang.modifiers).or_else(|| {
        // Attached single-word modifier: "mid-1930s", "late-19th".
        let [head, hyphen, rest @ ..] = tokens else {
            return None;
        };
        if !hyphen.is_hyphen() || rest.first().is_none_or(Token::is_blank) {
            return None;
        }
        lang.modifiers
            .iter()
            .find(|(row, _)| matches!(row, [word] if head.is(word, Stops::Kept)))
            .map(|&(_, span)| (span, rest))
    })?;
    Some((span, trim_leading(rest, lang.noise_leading)))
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

/// Everything a whole input, or one side of a list, can be (N4, N8, N14).
///
/// A before/after phrase, an interval with an unknown end, or anything a
/// before/after phrase opens, with the qualifier `outer` of the whole. A list
/// takes that on each side, before its set is built.
fn parse_reading(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    let found = match parse_hyphenated_end(tokens, settled, lang)? {
        None => match parse_open(tokens, settled, lang)? {
            None => match parse_unknown_end(tokens, settled, lang)? {
                None => parse_operand(tokens, settled, lang)?,
                unknown => unknown,
            },
            open => open,
        },
        hyphenated => hyphenated,
    };
    let Some(mut reading) = found.and_then(|all| qualify_reading(all, outer)) else {
        return Ok(None);
    };
    let solidi: Vec<Solidus> = reading
        .iter_mut()
        .filter_map(|c| c.solidus.take())
        .collect();
    let Some(&solidus) = solidi.first() else {
        return Ok(Some(reading));
    };
    let Some(list) = parse_solidus_list(tokens, solidus, settled, lang, outer)? else {
        // An impossible range is one whatever the list is (N14).
        let impossible = reading.iter().any(|c| matches!(c.expr, Expr::Impossible));
        return Ok(impossible.then_some(reading));
    };
    Ok(Some([reading, list].concat()))
}

/// What `tokens` are where they end with a year that has a hyphen for each
/// unknown digit ("18--", N2).
///
/// The last hyphen of one date is a range sign with nothing after it too, where
/// that leaves a date open: "185-" is `185X` or `0185/..`. A range has its end
/// written, so "1850-185-" is one range.
fn parse_hyphenated_end(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    if !ends_with_hyphenated_year(tokens) {
        return Ok(None);
    }
    let Some(mut masked) = parse_operand(tokens, settled, lang)? else {
        return Ok(None);
    };
    if !masked.iter().all(|c| matches!(c.expr, Expr::Date(_))) {
        return Ok(Some(masked));
    }
    let left_open = unended_range(tokens).map(|phrase| read_under(phrase, settled, lang));
    let Some(mut open) = left_open.transpose()?.flatten() else {
        return Ok(Some(masked));
    };
    for (readings, role, hyphen) in [
        (&mut masked, "an unknown digit", FourthPlace::Digit),
        (&mut open, "a range separator", FourthPlace::RangeSign),
    ] {
        for c in readings {
            c.reading = format!("hyphen as {role}");
            c.ways.hyphen = Some(hyphen);
        }
    }
    Ok(Some([masked, open].concat()))
}

/// The "or" list that `tokens` are too where a solidus makes a range of them
/// (N4).
///
/// It is the whole text that is the list, so a before/after phrase is that of
/// the alternative it stands beside, as with an "or": "no later than 1911/12"
/// is "no later than 1911 or 1912". A shortened end is read as its year.
fn parse_solidus_list(
    tokens: &[Token<'_>],
    solidus: Solidus,
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    let Some([left, mut right]) = solidus_sides(tokens, lang) else {
        return Ok(None);
    };
    let written;
    if let Solidus::Shortened(year) = solidus {
        let Some(date) = date_y(year) else {
            return Ok(None);
        };
        written = Edtf::Date(date).to_string();
        if let Some(end) = right.iter_mut().find(|token| plain(token).is_some()) {
            if let [whole] = lex(&written, lang).as_slice() {
                *end = whole.clone();
            }
        }
    }
    let list = parse_sides(&[&left, &right], SetKind::OneMember, settled, lang, outer)?;
    Ok(list.map(|mut alternatives| {
        for c in &mut alternatives {
            if c.reading.is_empty() {
                c.reading = String::from("solidus as \"or\"");
            }
            if matches!(solidus, Solidus::Shortened(_)) {
                c.notes.push(Note::ElidedEndYear);
            }
        }
        alternatives
    }))
}

/// What a before/after phrase opens: a date, a year by its estimate (N6), a range
/// of units or a two-sided range (N8).
///
/// A date whose year has a sign after its month, day or season is a range cut
/// at that hyphen too, and each reading is reported, the sign's first (N4):
/// "January -0500". Where no range reads, a hyphen written as a sign is that
/// alone ("an unknown month in -0500"), and one written as a joiner joins
/// nothing, so there is no reading. A year and a month in digits whose month
/// may be a shortened end year is both too, unless it is EDTF: "1904-5" (N13).
/// Any other text is a date or a range, never both.
///
/// It has no before/after arm, so a phrase inside another ("before before
/// 1900") is outside the grammar, however many there are. It is never a range
/// endpoint, so the single-expression grammar may read a span here.
fn parse_operand(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    if let Some(reading) = parse_estimate(tokens, settled, lang)? {
        return Ok(Some(reading));
    }
    if let Some(reading) = parse_units(tokens, settled, lang)? {
        return Ok(Some(reading));
    }
    let Some(signed) = parse_single(tokens, settled, lang, false) else {
        return parse_joined(tokens, settled, lang);
    };
    if may_be_shortened(tokens, lang) {
        return Ok(parse_joined(tokens, settled, lang)?.or(Some(signed)));
    }
    // A hyphen of an EDTF text is its own ("~-0500"), and a sign with nothing
    // before it, or a part word alone, separates nothing ("-0500 June", "early
    // -0500"). A part of a year is a name as a month is.
    let named = first_word(tokens).is_some_and(|(first, _)| grouping(first, lang).is_some());
    let dated = split_modifier(tokens, lang)
        .filter(|_| !named)
        .map_or(tokens, |(_, rest)| rest);
    let mut signs = dated.iter().skip(1).filter_map(Token::sign).peekable();
    if edtf(tokens).is_some() || signs.peek().is_none() {
        return Ok(Some(signed));
    }
    let Some(range) = parse_range(tokens, settled, lang)? else {
        // What is written as a sign is one; a joiner that joins nothing is
        // refused.
        return Ok(signs.all(|sign| sign == Sign::Apart).then_some(signed));
    };
    let mut all = Vec::new();
    for (reading, role) in [(signed, "the year's sign"), (range, "a range separator")] {
        for mut c in reading {
            c.reading = format!("hyphen as {role}");
            all.push(c);
        }
    }
    Ok(Some(all))
}

/// Whether `tokens`, a date, are a year and a month in digits whose month may
/// be a shortened end year (N4), whatever is said of their parts and with a part
/// word before them or without. EDTF's own writing of the two is that month and
/// nothing else ("1911-12", N13).
fn may_be_shortened(tokens: &[Token<'_>], lang: &Lang) -> bool {
    let (said_of, _) = split_doubts(tokens);
    let date = without_part(said_of, lang);
    let Some((fields, Beside::Nothing)) = numeric_fields(date) else {
        return false;
    };
    matches!(*fields.as_slice(), [year, end]
        if year.width == 4 && elided_end(year.value, end).is_some())
        && edtf(date).is_none()
}

/// `tokens` without the part word that opens them ("early 1904", N1).
fn without_part<'list, 'text>(tokens: &'list [Token<'text>], lang: &Lang) -> &'list [Token<'text>] {
    split_modifier(tokens, lang).map_or(tokens, |(_, rest)| rest)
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
/// One text reads one written form one way ([`Ways`]), so no combination holds
/// a part read day first and another read month first (N5), nor "185-" as a year
/// with an unknown digit and "186-" as one left open (N2).
///
/// The combinations are counted before any is built, since their number
/// doubles with each two-way part. A part is read in both ways or in neither, so
/// each part keeps every combination of those before it, and the
/// count never falls.
///
/// # Errors
///
/// There are more than [`MAX_COMBINATIONS`] (N19).
fn combine(
    parts: impl IntoIterator<Item = Reading>,
    build: impl Fn(Vec<Candidate>) -> Option<Reading>,
) -> Result<Option<Reading>, TooManyReadings> {
    let mut combos: Vec<(Ways, Vec<Candidate>)> = vec![(Ways::ANY, Vec::new())];
    for mut part in parts.into_iter().map(distinct) {
        part.iter_mut().for_each(not_whole);
        // The last candidate takes each combination itself, so a list of
        // plain alternatives is not copied once per alternative.
        let Some(last) = part.pop() else { continue };
        let mut next = Vec::new();
        for (ways, mut combo) in combos {
            let agrees = |c: &Candidate| ways.agree(c.ways);
            for c in part.iter().filter(|c| agrees(c)) {
                let mut with_c = combo.clone();
                with_c.push(c.clone());
                next.push((ways.and(c.ways), with_c));
            }
            if agrees(&last) {
                combo.push(last.clone());
                next.push((ways.and(last.ways), combo));
            }
        }
        if next.len() > MAX_COMBINATIONS {
            return Err(TooManyReadings);
        }
        combos = next;
    }
    let read = |(ways, mut combo): (Ways, Vec<Candidate>)| {
        distribute_year(&mut combo)?;
        let mut reading = build(combo)?;
        for c in &mut reading {
            c.ways = ways;
        }
        Some(reading)
    };
    let readings: Option<Vec<Reading>> = combos.into_iter().map(read).collect();
    Ok(readings.map(|each| each.concat()))
}

// ---------------------------------------------------------------------------
// What a range or a list writes once

/// A word that the items of a range or a list share, where one alone writes what
/// follows it.
enum Head<'text> {
    /// A part word, by its table row ("second half").
    Part(&'static [&'static str]),
    /// A decade that its century follows ("90-е" of "90-е годы XX века", N6).
    Decade(Token<'text>),
    /// An ordinal that its century word follows.
    Ordinal(Token<'text>),
}

impl<'text> Head<'text> {
    /// `word`, which ends another item, as it is where what follows this head
    /// follows it too; nothing where it is no word of that kind.
    ///
    /// "first" beside "second half" leaves out "half", and is no ordinal. A
    /// number with a decade suffix is read as the one beside it is, where that
    /// has one in any case: "80-х" beside "90-е годы XX века" is a decade of
    /// that century, and "10-х" beside "11-е века" an ordinal.
    fn taken_by(&self, word: &Token<'text>, lang: &Lang) -> Option<Token<'text>> {
        match self {
            Self::Part(said) => {
                let mut rows = lang.modifiers.iter().map(|part| part.0);
                let row = rows.find(|row| {
                    let shortened = matches!(row, [head, tail @ ..] if !tail.is_empty()
                        && said.ends_with(tail)
                        && word.is(head, Stops::EndIgnored));
                    shortened || word.is_row(row, Stops::EndIgnored)
                })?;
                Some(Token::new(Kind::Phrase(row), word.typed))
            }
            Self::Decade(decade) => word.in_form_of(decade),
            Self::Ordinal(ordinal) => {
                let number = word.in_form_of(ordinal).unwrap_or_else(|| word.clone());
                century_ordinal(&number, lang).map(|_| number)
            }
        }
    }
}

/// What an item writes once, for every item that ends with a word like `head`.
struct Said<'text> {
    /// The word it is written after.
    head: Head<'text>,
    /// What follows that word, up to the last number, name or century word.
    after: Vec<Token<'text>>,
}

/// What `item`, which is no range, writes after each word that another item may
/// share with it (N1, N2, N6), the first of them first: after a part word, its
/// whole period.
fn said_by<'text>(item: &[Token<'text>], lang: &Lang) -> Vec<Said<'text>> {
    let named = |token: &Token<'_>| is_number(token, lang) || has_month(token, lang);
    let is_century = |token: &Token<'_>| lang.century_words.contains(&token.word());
    let Some(end) = item
        .iter()
        .rposition(|token| named(token) || is_century(token))
    else {
        return Vec::new();
    };
    let whole = item.get(..=end).unwrap_or_default();
    let written = |head: Head<'text>, after: &[Token<'text>]| Said {
        head,
        after: after.to_vec(),
    };
    // A part word after a number or a name does not open the item.
    let opening = whole.iter().take_while(|token| !named(token));
    let part = opening.enumerate().find_map(|(at, token)| {
        let row = part_row(token, lang)?;
        let after = whole.get(at.checked_add(1)?..)?;
        let from = after.iter().position(|next| !next.is_hyphen())?;
        Some(written(Head::Part(row), after.get(from..)?))
    });
    let mut said: Vec<Said<'text>> = part.into_iter().collect();
    let numbers = whole.iter().rposition(|token| is_number(token, lang));
    let Some((before, [number, rest @ ..])) = numbers.and_then(|at| whole.split_at_checked(at))
    else {
        return said;
    };
    let follows = rest.iter().find(|token| !token.is_blank());
    if !follows.is_some_and(is_century) {
        return said;
    }
    let decade = before
        .iter()
        .rposition(|token| matches!(decade_tok(token), Some(DecadeParse::Bare(_))))
        .and_then(|at| whole.get(at..)?.split_first())
        .filter(|(_, after)| century_of_decade(after, lang).is_some());
    said.extend(decade.map(|(token, after)| written(Head::Decade(token.clone()), after)));
    said.push(written(Head::Ordinal(number.clone()), rest));
    said
}

/// A day with its month, and its year where one is stated, for the days written
/// alone beside it (N16).
#[derive(Clone)]
struct MonthOfDay<'text> {
    /// The day.
    day: Token<'text>,
    /// The month's name.
    month: Token<'text>,
    /// The word its year is, or nothing.
    year: Vec<Token<'text>>,
    /// Whether the month stands before its day ("January 12").
    opens: bool,
}

impl<'text> MonthOfDay<'text> {
    /// `number` as it is beside this day: with a decade suffix too, it is a day
    /// as this one is ("10-х" beside "11-е января", N2).
    fn in_its_form(&self, number: &Token<'text>) -> Token<'text> {
        number
            .in_form_of(&self.day)
            .unwrap_or_else(|| number.clone())
    }

    /// Whether `number` is a day beside this one.
    fn holds(&self, number: &Token<'text>) -> bool {
        day_num(&self.in_its_form(number)).is_some()
    }

    /// What `item` says for the days before it, where `next` is what the item
    /// after it says. An item of days alone says what that one does.
    fn for_earlier(item: &[Token<'text>], next: Option<Self>, lang: &Lang) -> Option<Self> {
        let named = item
            .iter()
            .position(|token| table_value(token, lang.months).is_some());
        let (before, from) = item.split_at_checked(named.unwrap_or(item.len()))?;
        let mut numbers = before.iter().filter(|token| is_number(token, lang));
        let said = if let Some((month, rest)) = from.split_first() {
            let last = numbers.clone().next_back();
            Some(Self {
                day: last.or_else(|| starting_day(rest))?.clone(),
                month: month.clone(),
                year: stated_year(rest),
                opens: last.is_none(),
            })
        } else {
            next
        };
        said.filter(|day| numbers.all(|number| day.holds(number)))
    }

    /// What `item` says for the days after it, where `previous` is what the
    /// item before it says: a month that stands before its day. An item of a day
    /// alone says what that one does, and one that ends with its year nothing:
    /// in "February 5, 1710-11" the last number may be a year.
    fn for_later(item: &[Token<'text>], previous: Option<Self>, lang: &Lang) -> Option<Self> {
        let named = item
            .iter()
            .rposition(|token| table_value(token, lang.months).is_some());
        let said =
            if let Some((_, [month, rest @ ..])) = named.and_then(|at| item.split_at_checked(at)) {
                Some(Self {
                    day: starting_day(rest)?.clone(),
                    month: month.clone(),
                    year: Vec::new(),
                    opens: true,
                })
            } else {
                previous
            };
        let last = item.iter().rev().find(|token| is_number(token, lang))?;
        said.filter(|day| day.holds(last))
    }
}

/// Whether `item` ends with a number that has more digits than a day, or an era.
fn ends_with_year(item: &[Token<'_>], lang: &Lang) -> bool {
    let last = item.iter().rev().find(|token| is_number(token, lang));
    last.is_some_and(|token| token.number().is_none_or(|(digits, _)| digits.width > 2))
}

/// Whether the last number of `item` is a day with its month's name before it
/// ("April 31"), in that month or not.
fn ends_with_named_day(item: &[Token<'_>], lang: &Lang) -> bool {
    let mut from_end = item
        .iter()
        .rev()
        .filter(|token| !token.is_blank())
        .skip_while(|token| !is_number(token, lang));
    from_end.next().and_then(day_num).is_some()
        && from_end
            .next()
            .is_some_and(|name| table_value(name, lang.months).is_some())
}

/// The day of a month that `tokens` start with, blanks aside.
fn starting_day<'list, 'text>(tokens: &'list [Token<'text>]) -> Option<&'list Token<'text>> {
    let first = tokens.iter().find(|token| !token.is_blank());
    first.filter(|token| day_num(token).is_some())
}

/// The first word of `tokens` that is a year, or nothing.
fn stated_year<'text>(tokens: &[Token<'text>]) -> Vec<Token<'text>> {
    let year = words(tokens).find(|word| year_word(word, true).is_some());
    year.unwrap_or_default().to_vec()
}

/// What the items beside one of a range or of a list say for it where it does
/// not say it itself (N1, N2, N6, N16, N20).
#[derive(Default)]
struct Shared<'text> {
    /// Its era: whether it is BC.
    era: Option<bool>,
    /// What it writes once after a word that the other items share.
    said: Vec<Said<'text>>,
    /// Whether it has a month, so that a bare number beside it may be a day.
    has_month: bool,
    /// The month of the day after it.
    later_day: Option<MonthOfDay<'text>>,
    /// The month of the day before it, which that month opens.
    earlier_day: Option<MonthOfDay<'text>>,
}

impl<'text> Shared<'text> {
    /// What `last`, the end of a range or the last side of a list, says
    /// for the items before it.
    ///
    /// Its era is what is written after its last number, or beside it: in "490
    /// BC to 480" the era is that of 490 alone.
    fn after(last: &[Token<'text>], lang: &Lang) -> Self {
        let numbers = last.iter().rposition(|token| is_number(token, lang));
        let ending = numbers.and_then(|at| last.get(at..)?.split_first());
        let stated = ending.and_then(|(number, rest)| {
            let after_number = || rest.iter().find_map(|token| era_of(token, lang));
            number.era().or_else(after_number)
        });
        Self {
            era: stated.map(|era| era.bc),
            said: said_by(last, lang),
            has_month: last.iter().any(|token| has_month(token, lang)),
            later_day: MonthOfDay::for_earlier(last, None, lang),
            earlier_day: None,
        }
    }

    /// What `first`, the start of a range or the first side of a list, says for
    /// the items after it: the era that opens it ("AD 50 or 60").
    fn before(first: &[Token<'text>], lang: &Lang) -> Self {
        let opening = first
            .iter()
            .find(|token| is_number(token, lang) || has_month(token, lang));
        Self {
            era: opening
                .and_then(Token::era)
                .filter(|era| era.leads)
                .map(|era| era.bc),
            has_month: first.iter().any(|token| has_month(token, lang)),
            ..Self::default()
        }
    }

    /// `item` with what is written once after the word it ends with: "early"
    /// beside "mid 19th century" is "early 19th century", and "18th" beside
    /// "19th century" is "18th century" (N1, N2, N6). Nothing where it ends with
    /// no such word.
    fn with_period(&self, item: &[Token<'text>], lang: &Lang) -> Option<Vec<Token<'text>>> {
        // "xxxx" is EDTF's year before it is the numeral 40 (N18).
        if edtf(item).is_some() {
            return None;
        }
        let before_own_era = split_era(item, lang).map_or(item, |(_, rest)| rest);
        let (last, rest) = before_own_era.split_last()?;
        let (head, after) = self
            .said
            .iter()
            .find_map(|said| Some((said.head.taken_by(last, lang)?, &said.after)))?;
        let mut spelled = rest.to_vec();
        spelled.extend([head, Token::new(Kind::Space, "")]);
        spelled.extend_from_slice(after);
        spelled.extend_from_slice(item.get(before_own_era.len()..)?);
        Some(spelled)
    }

    /// Whether `item` is read with what this one writes once before it is read
    /// alone: it ends with a number whose decade suffix this one's has too, so
    /// "10-е" beside "11-е века" or "11-е января" is no decade (N2, N16), or
    /// with a part word, so "first half" beside "second half of the 19th
    /// century" is no half of a year (N1, N7).
    fn has_form_of(&self, item: &[Token<'_>], lang: &Lang) -> bool {
        let Some(last) = item.last() else {
            return false;
        };
        let number = self.said.iter().find_map(|said| match &said.head {
            Head::Decade(number) | Head::Ordinal(number) => Some(number),
            Head::Part(_) => None,
        });
        let days = [&self.later_day, &self.earlier_day];
        let mut numbers = number
            .into_iter()
            .chain(days.into_iter().flatten().map(|said| &said.day));
        numbers.any(|said| last.in_form_of(said).is_some()) || part_row(last, lang).is_some()
    }

    /// `item`, a day of which is written without its month, with the month of
    /// the day it is joined to, and that day's year; and whether it took the
    /// year (N16). Nothing where there is no such day.
    ///
    /// The month is that of the day after it ("12-13 January"), but where the
    /// month stands before its day, that of the day before it ("January 12 or
    /// 13 or February 2"). A day with a year after it takes only the second
    /// ("January 12-13, 1940"), which gives no year: the two stand together,
    /// before the year or with none.
    fn with_month(&self, item: &[Token<'text>], lang: &Lang) -> Option<(Vec<Token<'text>>, bool)> {
        self.later_day.as_ref().or(self.earlier_day.as_ref())?;
        let first = item.iter().position(|token| is_number(token, lang))?;
        let last = item.iter().rposition(|token| is_number(token, lang))?;
        let holds = |said: &&MonthOfDay<'_>, at| item.get(at).is_some_and(|day| said.holds(day));
        let later = self.later_day.as_ref().filter(|said| holds(said, last));
        let earlier = self.earlier_day.as_ref().filter(|said| holds(said, first));
        let (said, leads) = later
            .filter(|day| !day.opens)
            .map(|day| (day, false))
            .or_else(|| earlier.map(|day| (day, true)))
            .or_else(|| later.map(|day| (day, false)))?;
        let (to_last, rest) = item.split_at_checked(last.checked_add(1)?)?;
        let (before, written) = to_last.split_at_checked(first)?;
        let days: Vec<Token<'text>> = written
            .iter()
            .map(|token| said.in_its_form(token))
            .collect();
        let blank = [Token::new(Kind::Space, "")];
        let month = [said.month.clone()];
        let year = said.year.as_slice();
        let dated = if leads {
            [before, &month, &blank, &days].concat()
        } else {
            [before, &days, &blank, &month].concat()
        };
        Some((
            [dated.as_slice(), &blank, year, rest].concat(),
            !year.is_empty(),
        ))
    }

    /// Whether an item takes the era `bc`: `item` is its text, and
    /// `without_era` what that reads as with no era (N20).
    ///
    /// The common era says nothing of an item that reads without it. Before
    /// year one, an item without a year has one lent to it, with its era
    /// (N16): so has one that ends with a day of a month and opens with no year,
    /// whatever the calendar says of it ("April 31 or 5 BC"). A bare number
    /// beside a month may be a day ("12 or June 5 BC"), so it is no year.
    fn era_is_of(
        &self,
        bc: bool,
        item: &[Token<'_>],
        without_era: Option<&[Candidate]>,
        lang: &Lang,
    ) -> bool {
        if let Some(readings) = without_era {
            let without_year = |c: &Candidate| matches!(YearSaid::by(&c.expr), YearSaid::Missing);
            let opens_with_year = item.first().is_some_and(Token::exceeds_day);
            let lacks_year = ends_with_named_day(item, lang) && !opens_with_year;
            return bc && !lacks_year && !readings.iter().any(without_year);
        }
        !(self.has_month && matches!(item, [number] if day_num(number).is_some()))
    }
}

/// The text whose words the sides before `last`, the last side of a list,
/// share: `last` itself, or the start of the range it is, spelled out beside its
/// end. In "early or mid 19th to 20th century" it is "mid 19th century".
///
/// Nothing where several hyphens each cut a range, which start with no one text.
/// A before/after phrase opens a range first, as [`parse_open`] has it.
fn list_end<'text>(
    last: &[Token<'text>],
    settled: Settled,
    lang: &Lang,
) -> Option<Vec<Token<'text>>> {
    let (stated, _) = strip_qualifiers(last, lang, EdgeMark::Expression);
    let bounded = trailing_row(stated, lang.open_postfixes, Stops::EndIgnored)
        .map_or(stated, |(_, before)| before);
    let operand = leading_row(bounded, lang.open_phrases).map(|(_, rest)| rest);
    for text in operand.into_iter().chain([bounded]) {
        let (core, _) = strip_qualifiers(text, lang, EdgeMark::Expression);
        if parse_single(core, settled, lang, false).is_some() {
            break;
        }
        let ends = range_ends(core, settled, lang);
        if let [[start, end], others @ ..] = ends.as_slice() {
            let (bare, _) = strip_qualifiers(start, lang, EdgeMark::Expression);
            let spelled = Shared::after(end, lang).with_period(bare, lang);
            return others
                .is_empty()
                .then(|| spelled.unwrap_or_else(|| bare.to_vec()));
        }
    }
    Some(last.to_vec())
}

/// The two ends of each range `tokens` are, as [`parse_range`] cuts them: one
/// at a range word, or one at each hyphen that cuts one.
fn range_ends<'list, 'text>(
    tokens: &'list [Token<'text>],
    settled: Settled,
    lang: &Lang,
) -> Vec<[&'list [Token<'text>]; 2]> {
    let reads = |&[left, right]: &[&[Token<'_>]; 2]| {
        endpoint_pair(left, right, Separator::Hyphen, settled, lang).is_some()
    };
    let in_words = lang
        .range_pairs
        .iter()
        .find_map(|&(lead, sep)| sides_of_word(tokens, lead, sep).find(reads));
    in_words.map_or_else(
        || sides_of_hyphens(tokens).filter(reads).collect(),
        |ends| vec![ends],
    )
}

/// The table row of the part word `token` is.
fn part_row(token: &Token<'_>, lang: &Lang) -> Option<&'static [&'static str]> {
    let mut rows = lang.modifiers.iter().map(|part| part.0);
    rows.find(|row| token.is_row(row, Stops::EndIgnored))
}

/// Whether `token` is an era, or a year with one beside it.
pub(crate) fn states_era(token: &Token<'_>, lang: &Lang) -> bool {
    token.era().is_some() || era_of(token, lang).is_some()
}

/// Whether `token` is a number, a date in digits or a century's ordinal.
pub(crate) fn is_number(token: &Token<'_>, lang: &Lang) -> bool {
    matches!(
        token.kind,
        Kind::Number {
            digits: _,
            suffix: _,
        } | Kind::Date {
            signed: _,
            fields: _,
        } | Kind::Numeric { fields: _ }
            | Kind::InEra {
                fields: _,
                bc: _,
                leads: _,
            }
    ) || century_ordinal(token, lang).is_some()
}

/// Whether `token` names a month or a part of a year that is no part word, or
/// is a date in digits that has a month and an era.
pub(crate) fn has_month(token: &Token<'_>, lang: &Lang) -> bool {
    matches!(&token.kind, Kind::InEra { fields, bc: _, leads: _ } if fields.len() > 1)
        || table_value(token, lang.months).is_some()
        || token.meaning(lang.groupings, Stops::EndIgnored).is_some()
}

/// `item` with the era `bc` written after it, and the qualifiers around it
/// (N20); nothing where it states an era or a sign of its own, or is EDTF,
/// which takes none.
fn with_shared_era<'text>(
    item: &[Token<'text>],
    bc: bool,
    lang: &Lang,
) -> Option<(Vec<Token<'text>>, Qualifier)> {
    if item
        .iter()
        .any(|token| states_era(token, lang) || token.sign().is_some())
    {
        return None;
    }
    let mut tokens = item.to_vec();
    // A year with an era is no EDTF, so a mark on either side of it ("~1500",
    // "1500?") is the prose's.
    if tokens.iter().any(|token| token.in_era(bc).is_some()) {
        for token in &mut tokens {
            token.written.clear();
        }
    }
    let (core, mut q) = strip_qualifiers(&tokens, lang, EdgeMark::Expression);
    // The era is the year's, so it stands before what is said of the date's
    // parts (N10).
    let (date, _) = split_doubts(core);
    if edtf(date).is_some() {
        return None;
    }
    // A symbol that a colliding code keeps is a prefix before a year of an era
    // ("~1914-21 BC", N13).
    let mut cut = before_era(date, bc, lang);
    cut.extend_from_slice(core.get(date.len()..)?);
    let (spelled, prefix) = strip_qualifiers(&cut, lang, EdgeMark::Expression);
    merge(&mut q, prefix);
    Some((spelled.to_vec(), q))
}

/// Read one item of a range or a list beside the items it is joined to: what
/// they write once for it too is read as if it were written on it (N2, N16,
/// N20).
///
/// `read` reads an item without the qualifiers around it, which it is given
/// too. An item is what it reads as alone, or as a day of the month beside it,
/// or with what the other writes after a word it shares, or in the shared era,
/// whose readings are noted. What the other writes comes first where the item
/// has the form of the word it is written on. Before year one the era comes
/// first: an item left after year zero would be a thousand years from what was
/// written. An item is no reading there where a mark settled as its text's own
/// is before a date that takes the era: with an era the text is no EDTF, and
/// the mark is the expression's ([`read_expression`]).
fn read_beside<E>(
    item: &[Token<'_>],
    shared: &Shared<'_>,
    lang: &Lang,
    read: impl Fn(&[Token<'_>], Qualifier) -> Result<Option<Reading>, E>,
) -> Result<Option<Reading>, E> {
    let (core, q) = strip_qualifiers(item, lang, EdgeMark::Expression);
    let of_period = shared.with_period(core, lang);
    let read_of_period = || {
        let spelled = of_period.as_deref();
        spelled.map_or(Ok(None), |text| read(text, q))
    };
    let in_form = shared.has_form_of(core, lang);
    let mut without_era = if in_form {
        None
    } else {
        read_expression(item, lang, &read)?
    };
    if let (None, Some((spelled, lent_year))) = (&without_era, shared.with_month(core, lang)) {
        if let Some(reading) = read(&spelled, q)? {
            return Ok(Some(if lent_year {
                with_note(reading, Note::EndpointYearDistributed)
            } else {
                reading
            }));
        }
    }
    if without_era.is_none() {
        without_era = read_of_period()?;
    }
    if in_form && without_era.is_none() {
        without_era = read_expression(item, lang, &read)?;
    }
    let takes = |&bc: &bool| shared.era_is_of(bc, core, without_era.as_deref(), lang);
    let Some(bc) = shared.era.filter(takes) else {
        return Ok(without_era);
    };
    for text in of_period.as_deref().into_iter().chain([item]) {
        let Some((spelled, mut marks)) = with_shared_era(text, bc, lang) else {
            continue;
        };
        merge(&mut marks, q);
        if let Some(mut reading) = read(&spelled, marks)? {
            for c in &mut reading {
                c.symbol_scopes |= item.first().is_some_and(|t| t.code_mark().is_some());
            }
            return Ok(Some(with_note(reading, Note::EraDistributed)));
        }
    }
    let settled_mark = matches!(
        core,
        [mark, date] if mark.kind == Kind::Word && date.in_era(bc).is_some()
    );
    Ok(without_era.filter(|_| !settled_mark))
}

/// The range sign that ends `tokens` with nothing after it ("1900-"), and what
/// precedes it (N8). One with a comma before it has no start ("1900, -", N14).
fn unended_range<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> Option<(Open, &'list [Token<'text>])> {
    let (sign, start) = tokens.split_last()?;
    (sign.is_hyphen() && !is_beside_comma(tokens, start.len())).then_some((Open::From, start))
}

/// Before and after (N8): six meanings, one per row of the language's
/// `open_phrases` table, read before the operand, of its `open_postfixes`
/// table, read after it, and of its `open_frames` table, read around it. A
/// range sign with nothing after it is one more, but for a hyphen that is a
/// year's fourth place too: that reading is never given without the year's
/// ([`parse_hyphenated_end`]). A text may start with a row and end with one
/// ("с 1914 по 1918 или позже", where "с" opens the range): it is read under
/// each, and every reading is reported.
///
/// Strictly before and after, and on or before and after, are one-of sets
/// (ISO 8601-2 6.3 a, b); "until" and "since" state a period, an open
/// interval.
///
/// The operand is any reading with a start and an end: a date, a span (one
/// `a..b`, alone or in a set, or an interval with two dated ends, alone or as
/// a set's one element) or a set of one date. A set's kind makes no
/// difference. An open span ("before after 1900"), a set or a range of
/// several, or a datetime gives nothing (N8, N18).
fn parse_open(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let phrases = [
        leading_row(tokens, lang.open_phrases),
        trailing_row(tokens, lang.open_postfixes, Stops::EndIgnored),
        framed(tokens, lang.open_frames),
        unended_range(tokens).filter(|_| !ends_with_a_fourth_place(tokens)),
    ];
    let readings: Vec<Reading> = phrases
        .into_iter()
        .flatten()
        .filter_map(|phrase| read_under(phrase, settled, lang).transpose())
        .collect::<Result<_, _>>()?;
    Ok((!readings.is_empty()).then(|| readings.concat()))
}

/// What a before/after phrase of the meaning `open` gives over `operand`.
fn read_under(
    (open, operand): (Open, &[Token<'_>]),
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    read_expression(operand, lang, |inner, q| {
        let Some(readings) = parse_operand(inner, settled, lang)? else {
            return Ok(None);
        };
        combine([readings], |parts| {
            let [mut c] = <[Candidate; 1]>::try_from(parts).ok()?;
            c.expr = open_expr(open, &c.expr, q)?;
            c.notes.push(Note::BeforeAfter);
            Some(vec![c])
        })
    })
}

/// An operand's first and last date, which are the same where it is one date.
fn operand_ends(e: &Expr) -> Option<(Date, Date)> {
    let span = |item: &RangeItem| match item {
        RangeItem::Between(s) => match (s.start(), s.end()) {
            (RangeOperand::Date(a), RangeOperand::Date(b)) => Some((a, b)),
            _ => None,
        },
        RangeItem::OnOrBefore(_) | RangeItem::OnOrAfter(_) => None,
    };
    let dated = |iv: &Interval| match (iv.start(), iv.end()) {
        (IntervalEndpoint::Date(a), IntervalEndpoint::Date(b)) => Some((a, b)),
        _ => None,
    };
    let only = |elements: &[SetElement]| match elements {
        [SetElement::Date(d)] => Some((*d, *d)),
        [SetElement::Interval(iv)] => dated(iv),
        [SetElement::Range(item)] => span(item),
        _ => None,
    };
    match e {
        Expr::Date(d) => Some((*d, *d)),
        Expr::Interval(iv) => dated(iv),
        Expr::Set(_, elements) => only(elements),
        Expr::Value(Edtf::Set(set)) => only(set.elements()),
        Expr::Value(Edtf::Range(range)) => match range.items() {
            [item] => span(item),
            _ => None,
        },
        Expr::Value(_) | Expr::Impossible => None,
    }
}

/// Whether an operand is a period: an interval, alone or as the one element of
/// a set of either kind (N8).
fn is_period(e: &Expr) -> bool {
    let elements = match e {
        Expr::Interval(_) => return true,
        Expr::Set(_, elements) => elements.as_slice(),
        Expr::Value(Edtf::Set(set)) => set.elements(),
        Expr::Date(_) | Expr::Value(_) | Expr::Impossible => return false,
    };
    matches!(elements, [SetElement::Interval(_)])
}

/// The before/after expression for one operand (N8).
///
/// A period row takes the operand's start or end as written. A set row counts
/// from a day: `lo` is the operand's earliest and `hi` its latest, each cut to
/// the precision of the date it comes from, and a step moves one unit at that
/// precision. Each part of it carries what that part of the operand does, and
/// `q`.
fn open_expr(open: Open, operand: &Expr, q: Qualifier) -> Option<Expr> {
    // An impossible operand stays impossible under any opening (N14).
    if matches!(operand, Expr::Impossible) {
        return Some(Expr::Impossible);
    }
    let (start, end) = operand_ends(operand)?;
    let set = |item| Some(one_range(SetKind::OneMember, item));
    let period = |from, to| Interval::new(from, to).ok().map(Expr::Interval);
    match open {
        Open::Before => set(RangeItem::OnOrBefore(step(&start, false, q)?.into())),
        Open::OnOrBefore => set(RangeItem::OnOrBefore(unit(&end, true, q)?.into())),
        Open::After => set(RangeItem::OnOrAfter(step(&end, true, q)?.into())),
        Open::OnOrAfter => set(RangeItem::OnOrAfter(unit(&start, false, q)?.into())),
        Open::Until => period(
            IntervalEndpoint::Open,
            IntervalEndpoint::Date(end.qualified(q)),
        ),
        // Its end is written, so the range is not left open.
        Open::From if is_period(operand) => None,
        Open::Since | Open::From => period(
            IntervalEndpoint::Date(start.qualified(q)),
            IntervalEndpoint::Open,
        ),
    }
}

/// Whether a date names a season or another part of a year, which has no
/// predecessor or successor (N7).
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
/// (`Y17E7` stays `Y17E7`). A date with no `edge` has no unit, though it is a
/// season.
fn unit(d: &Date, last: bool, q: Qualifier) -> Option<Date> {
    let day = edge(d, last)?;
    if is_season(d) || unmasked(d) {
        return Some(d.qualified(q));
    }
    cut(day, d, q)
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
///
/// A date whose year is not stated has none: core bounds `XXXX` by the years
/// 0000 and 9999, which the prose never gave (N8).
fn edge(d: &Date, last: bool) -> Option<BoundDate> {
    if year_unstated(d.year()) {
        return None;
    }
    let bounds = Edtf::Date(*d).bounds();
    match if last { bounds.latest } else { bounds.earliest } {
        Bound::Date(day) => Some(day),
        Bound::NegativeInfinity | Bound::PositiveInfinity | Bound::Unknown => None,
    }
}

/// `bound` cut to the precision of `like`, its year in the form its value
/// takes, each part carrying the qualifier of `like`'s and `q`. `None` is a
/// year core cannot hold (D30).
fn cut(bound: BoundDate, like: &Date, q: Qualifier) -> Option<Date> {
    let field = |part: Option<DateField>, value| {
        part.map(|held| DateField::from_value(value).map(|f| f.with_qualifier(held.qualifier())))
            .transpose()
            .ok()
    };
    let year = year_of(bound.year())?.with_qualifier(like.year().qualifier());
    let month = field(like.month(), bound.month())?;
    let day = field(like.day(), bound.day())?;
    Some(Date::new(year, month, day).ok()?.qualified(q))
}

/// Whether the separator after `left`, one of `separators`, is the second word
/// of a range and joins no list: the first after the range's own first word
/// ("between 1960 and 1961").
fn ends_range(left: &[Token<'_>], separators: &[&str], lang: &Lang) -> bool {
    let opens = |t: &Token<'_>| {
        lang.range_pairs.iter().any(|&(lead, sep)| {
            separators.contains(&sep) && lead.is_some_and(|word| t.is(word, Stops::Kept))
        })
    };
    let separates = |t: &Token<'_>| separators.iter().any(|word| t.is(word, Stops::Kept));
    left.iter()
        .rev()
        .find(|t| separates(t) || opens(t))
        .is_some_and(opens)
}

/// The sides of the list `tokens` are: cut at every one of `separators` that is
/// a word of its own. An "or" inside a before/after phrase is part of that
/// phrase's token, and an "and" inside a range is the range's (N14).
pub(crate) fn list_sides<'list, 'text>(
    tokens: &'list [Token<'text>],
    separators: &[&str],
    lang: &Lang,
) -> Vec<&'list [Token<'text>]> {
    let mut cut = Vec::new();
    let mut from = tokens;
    for [left, right] in sides(tokens, |t| {
        separators.iter().any(|word| t.is(word, Stops::Kept))
    }) {
        if ends_range(left, separators, lang) {
            continue;
        }
        let taken = tokens.len().saturating_sub(from.len());
        cut.push(left.get(taken..).unwrap_or_default());
        from = right;
    }
    cut.push(from);
    cut
}

/// "1863 or 1864 or 1865" → `[1863,1864,1865]`, ISO's one-of set, and "1863
/// and 1864" → `{1863,1864}`, its set of all members (N14).
///
/// A list has one such word throughout: a side of an "or" list is no "and"
/// list, so a text with both is refused. Where the sides do not read, a comma
/// or a semicolon parts items too, before the first such word ([`parse_parted`]).
fn parse_list(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    let joined = [
        (lang.or_words, SetKind::OneMember),
        (lang.and_words, SetKind::AllMembers),
    ]
    .into_iter()
    .map(|(separators, kind)| (list_sides(tokens, separators, lang), kind))
    .find(|(sides, _)| sides.len() > 1);
    let Some((mut sides, kind)) = joined else {
        return parse_parted(tokens, &[], None, settled, lang, outer);
    };
    if let Some((_, before_a_word)) = sides.split_last_mut() {
        for side in before_a_word {
            *side = without_last_semicolon(side);
        }
    }
    let read = parse_sides(&sides, kind, settled, lang, outer)?;
    match sides.split_first() {
        Some((opening, later)) if read.is_none() => {
            parse_parted(opening, later, Some(kind), settled, lang, outer)
        }
        _ => Ok(read),
    }
}

/// `side`, which a list's word follows, without a semicolon before that word:
/// "1984; 1986; or 1988". A comma there is a blank already.
fn without_last_semicolon<'list, 'text>(side: &'list [Token<'text>]) -> &'list [Token<'text>] {
    match trimmed(side) {
        [rest @ .., last] if last.is_semicolon() => rest,
        whole => whole,
    }
}

/// The list whose first items a comma or a semicolon parts: those of `opening`,
/// before the list's word, or all of them where it has none (N14).
///
/// Each of `later` stands after a word, and is one item: "1984, 1986 or 1988 or
/// 1990" is a list, and "1984 or 1986, 1988" is none, since nothing says what
/// its comma joins.
///
/// Every way to part `opening` into the fewest items is tried ([`partings`]),
/// and each that reads is reported. A list with no word is a one-of set or a
/// set of all its members, and is refused where it cannot be either.
fn parse_parted(
    opening: &[Token<'_>],
    later: &[&[Token<'_>]],
    kind: Option<SetKind>,
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    if !opening.iter().any(Token::may_part) {
        return Ok(None);
    }
    let mut readings = Vec::new();
    let mut of_all = Vec::new();
    for mut items in partings(opening, later, settled, lang, outer)? {
        items.extend_from_slice(later);
        let read = |as_kind| parse_sides(&items, as_kind, settled, lang, outer);
        let Some(mut reading) = read(kind.unwrap_or(SetKind::OneMember))? else {
            continue;
        };
        if kind.is_none() {
            let Some(mut every) = read(SetKind::AllMembers)? else {
                // An impossible list is one whichever set it is.
                let impossible = reading.iter().any(|c| matches!(c.expr, Expr::Impossible));
                return Ok(impossible.then_some(reading));
            };
            name_reading(&mut reading, "one of the dates listed");
            name_reading(&mut every, "all of the dates listed");
            of_all.extend(every);
        }
        readings.extend(reading);
        if readings.len() > MAX_COMBINATIONS {
            return Err(TooManyReadings);
        }
    }
    readings.extend(of_all);
    Ok((!readings.is_empty()).then_some(readings))
}

/// Add `name` to how each candidate of `reading` is described.
fn name_reading(reading: &mut Reading, name: &str) {
    for c in reading {
        c.reading = if c.reading.is_empty() {
            String::from(name)
        } else {
            format!("{}, {name}", c.reading)
        };
    }
}

/// The most texts between commas that one item holds: two ends of a range,
/// each a month, a day, a year and a clause about each of the three (N10).
const ITEM_PIECES: usize = 12;

/// The texts between the commas and the semicolons of a list, left to right,
/// blanks aside.
struct Pieces<'list, 'text> {
    /// The list, up to its word where it has one.
    tokens: &'list [Token<'text>],
    /// Where each piece starts and ends.
    found: Vec<(usize, usize)>,
}

/// What the items before one and those after it say for a day in it, or
/// nothing, by [`MonthOfDay`].
type Days<'text> = Vec<Option<MonthOfDay<'text>>>;

impl<'list, 'text> Pieces<'list, 'text> {
    /// The pieces of `tokens`.
    fn of(tokens: &'list [Token<'text>], lang: &Lang) -> Self {
        let mut found = Vec::new();
        let mut from = 0_usize;
        let separators = (0..tokens.len()).filter(|&at| parts_at(tokens, at, lang));
        for to in separators.chain([tokens.len()]) {
            if tokens
                .get(from..to)
                .is_some_and(|text| !trimmed(text).is_empty())
            {
                found.push((from, to));
            }
            from = to.saturating_add(1);
        }
        Self { tokens, found }
    }

    /// The text from the piece at `from` to the one before `to`, or nothing
    /// where it is no one item: a semicolon stands in it, or a comma beside a
    /// solidus, which an interval open on that side has there ("1005/, 1254").
    fn text(&self, from: usize, to: usize) -> Option<&'list [Token<'text>]> {
        let (&(start, _), &(_, end)) = (self.found.get(from)?, self.found.get(to.checked_sub(1)?)?);
        let whole = self.tokens.get(start..end)?;
        let written: Vec<&Token<'_>> = whole.iter().filter(|t| t.kind != Kind::Space).collect();
        let parts = written.windows(2).any(|pair| {
            matches!(pair, [one, other]
                if (other.may_part() && one.typed.ends_with('/'))
                    || (one.may_part() && other.typed.starts_with('/')))
        });
        (!parts && !whole.iter().any(Token::is_semicolon)).then_some(whole)
    }

    /// What the pieces before each one say for a day in it, and what those from
    /// each on say for a day before it, where the last is followed by what says
    /// `after` (N16).
    ///
    /// A comma may stand between a month and its day ("June, 5, 6"), so a piece
    /// that says nothing alone is read with the one beside it.
    fn days(&self, after: Option<MonthOfDay<'text>>, lang: &Lang) -> [Days<'text>; 2] {
        let mut earlier: Days<'text> = vec![None];
        let mut later: Days<'text> = vec![after];
        for at in 0..self.found.len() {
            let next = at.saturating_add(1);
            let previous = earlier.last().cloned().flatten();
            let with_previous =
                || MonthOfDay::for_later(self.text(at.checked_sub(1)?, next)?, None, lang);
            let said = self
                .text(at, next)
                .and_then(|piece| MonthOfDay::for_later(piece, previous, lang))
                .or_else(with_previous);
            earlier.push(said);
        }
        for at in (0..self.found.len()).rev() {
            let next = at.saturating_add(1);
            let following = later.last().cloned().flatten();
            let with_next =
                || MonthOfDay::for_earlier(self.text(at, next.saturating_add(1))?, None, lang);
            let said = self
                .text(at, next)
                .and_then(|piece| MonthOfDay::for_earlier(piece, following, lang))
                .or_else(with_next);
            later.push(said);
        }
        later.reverse();
        [earlier, later]
    }

    /// `item`, which ends before the piece at `to`, with the year after it: the
    /// one that piece opens with, where a range sign or a solidus and a number
    /// follow it and `item` does not end with a year of its own ("100-"). Nothing
    /// where there is none.
    ///
    /// Where that is a date, the comma is the date's, and the number after its
    /// year has no one meaning (N4, N16).
    fn with_its_year(
        &self,
        item: &[Token<'text>],
        to: usize,
        lang: &Lang,
    ) -> Option<Vec<Token<'text>>> {
        let next = self.text(to, to.saturating_add(1))?;
        // A semicolon is no comma.
        self.text(to.checked_sub(1)?, to.saturating_add(1))?;
        let halves = solidus_sides(next, lang);
        let (year, end) = if let Some([start, end]) = &halves {
            (trimmed(start).first()?, end.as_slice())
        } else {
            let (year, rest) = trimmed(next).split_first()?;
            let (sign, end) = trimmed(rest).split_first()?;
            is_range_sign(sign, lang).then_some((year, end))?
        };
        trimmed(end)
            .first()
            .filter(|number| is_number(number, lang))?;
        year_num(year).filter(|_| !ends_with_year(item, lang))?;
        let comma = Token::new(Kind::Comma, ",");
        Some([item, &[comma, year.clone()]].concat())
    }
}

/// The ways to part a list from one of its pieces to its end with the fewest
/// items.
struct Parted {
    /// How many items each of them has.
    items: usize,
    /// How many of them there are.
    ways: usize,
    /// The piece after the first item of each, and how many have that item.
    firsts: Vec<(usize, usize)>,
}

/// The pieces that the items of the way `number` of `parted` end before.
fn ends_of_way(parted: &[Parted], mut number: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut from = 0;
    while let Some(rest) = parted.get(from) {
        let mut chosen = None;
        for &(to, ways) in &rest.firsts {
            if number < ways {
                chosen = Some(to);
                break;
            }
            number = number.saturating_sub(ways);
        }
        let Some(to) = chosen else { break };
        ends.push(to);
        from = to;
    }
    ends
}

/// The ways to part `opening`, which the items `later` follow, into items with
/// the fewest commas between two of them, left to right (N14).
///
/// A comma is inside an item wherever the text around it reads as one, so
/// "January 12, 1940, 1941" has two items and not three. Nothing reads across a
/// semicolon. The comma between a date and its own year is the date's, whatever
/// follows the year: "February 5, 1710–11" is refused as "February 5 1710–11" is
/// (N16).
///
/// # Errors
///
/// There are more than [`MAX_COMBINATIONS`] (N19).
fn partings<'list, 'text>(
    opening: &'list [Token<'text>],
    later: &[&'list [Token<'text>]],
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Vec<Vec<&'list [Token<'text>]>>, TooManyReadings> {
    let pieces = Pieces::of(opening, lang);
    let count = pieces.found.len();
    let last = || pieces.text(count.checked_sub(1)?, count);
    let outermost = pieces.text(0, 1).zip(later.last().copied().or_else(last));
    let Some((first, closing)) = outermost else {
        return Ok(Vec::new());
    };
    let [_, mut beside] = ends_say(first, closing, settled, lang);
    let after = later
        .iter()
        .rev()
        .fold(None, |next, item| MonthOfDay::for_earlier(item, next, lang));
    let [earlier_days, later_days] = pieces.days(after, lang);
    let mut parted = vec![Parted {
        items: 0,
        ways: 1,
        firsts: Vec::new(),
    }];
    // From the last piece to the first, so that `parted` ends with what follows
    // the shortest item.
    for from in (0..count).rev() {
        let mut best = Parted {
            items: usize::MAX,
            ways: 0,
            firsts: Vec::new(),
        };
        beside.earlier_day = earlier_days.get(from).cloned().flatten();
        let shortest = from.saturating_add(1);
        for (to, rest) in (shortest..).zip(parted.iter().rev()).take(ITEM_PIECES) {
            let Some(item) = pieces.text(from, to) else {
                break;
            };
            let items = rest.items.saturating_add(1);
            if items > best.items {
                continue;
            }
            beside.later_day = later_days.get(to).cloned().flatten();
            let reads = |text: &[Token<'_>]| {
                !matches!(read_item(text, &beside, settled, lang, outer), Ok(None))
            };
            let dated = pieces.with_its_year(item, to, lang);
            // One piece is an item, whether or not it reads.
            if (to > shortest && !reads(item)) || dated.is_some_and(|text| reads(&text)) {
                continue;
            }
            if items < best.items {
                best = Parted {
                    items,
                    ways: 0,
                    firsts: Vec::new(),
                };
            }
            best.ways = best.ways.saturating_add(rest.ways);
            best.firsts.push((to, rest.ways));
        }
        parted.push(best);
    }
    parted.reverse();
    let ways = parted.first().map_or(0, |whole| whole.ways);
    if ways > MAX_COMBINATIONS {
        return Err(TooManyReadings);
    }
    let items_of = |number| {
        let ends = ends_of_way(&parted, number);
        let starts = iter::once(0).chain(ends.iter().copied());
        starts
            .zip(&ends)
            .filter_map(|(from, &to)| pieces.text(from, to))
            .collect()
    };
    Ok((0..ways).map(items_of).collect())
}

/// The set of `kind` that the sides of a list make: two of them or more (N14).
///
/// Each side is read as a whole input would be, beside the first and the last
/// ([`read_beside`]): an era or the word "century" written once is every side's
/// (N2, N20), and a day alone is of the month beside it (N16). Qualifiers, the
/// whole input's `outer` included, and a stated year scoping the year-less sides
/// (N16) apply before the set is built. A side with several readings gives one
/// set per combination ([`combine`]), and more than can be listed refuse the
/// input (N19). When an alternative of an "or" list is an all-members set, each
/// alternative is reported as a reading.
fn parse_sides(
    texts: &[&[Token<'_>]],
    kind: SetKind,
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    let [opening, .., closing] = *texts else {
        return Ok(None);
    };
    let [mut opened, mut between] = ends_say(opening, closing, settled, lang);
    // A day takes its month from the nearest item that names one (N16).
    let mut later_days: Vec<Option<MonthOfDay<'_>>> = texts
        .iter()
        .rev()
        .scan(None, |next, text| {
            let said = next.clone();
            *next = MonthOfDay::for_earlier(text, next.take(), lang);
            Some(said)
        })
        .collect();
    let mut earlier_day = None;
    // A number after a year may be a year, so a month that opens a later day is
    // not its own.
    let mut after_year = false;
    let mut parts = Vec::with_capacity(texts.len());
    for text in texts {
        let later_day = later_days
            .pop()
            .flatten()
            .filter(|day| !(day.opens && after_year));
        let shared = if later_days.is_empty() {
            &mut opened
        } else {
            &mut between
        };
        shared.later_day = later_day;
        shared.earlier_day.clone_from(&earlier_day);
        earlier_day = MonthOfDay::for_later(text, earlier_day, lang);
        after_year = ends_with_year(text, lang);
        let Some(reading) = read_item(text, shared, settled, lang, outer)? else {
            return Ok(None);
        };
        parts.push(reading);
    }
    // A symbol kept before a code is the whole list's only where the list
    // starts with it: after a phrase ("until ~1914-21 or 1930") it is inside.
    let code_mark = opening.first().and_then(Token::code_mark);
    combine(parts, |mut joined| {
        if let (Some(mark), Some((first, others))) = (code_mark, joined.split_first_mut()) {
            if first.symbol_scopes {
                for other in others {
                    qualify_candidate(other, mark)?;
                }
            }
        }
        gathered(kind, &joined)
    })
}

/// What `opening`, the first side of a list, says for the last, and what the
/// two say for those between them (N2, N20).
fn ends_say<'text>(
    opening: &[Token<'text>],
    closing: &[Token<'text>],
    settled: Settled,
    lang: &Lang,
) -> [Shared<'text>; 2] {
    let opened = Shared::before(opening, lang);
    let closed = Shared {
        said: list_end(closing, settled, lang).map_or_else(Vec::new, |text| said_by(&text, lang)),
        ..Shared::after(closing, lang)
    };
    // An era after the last side speaks for those before it, and one
    // that opens the list for those it leaves.
    let between = Shared {
        era: closed.era.or(opened.era),
        ..closed
    };
    [opened, between]
}

/// Read one side of a list as a whole input would be, beside the others, with
/// the whole input's `outer` qualifier on it (N10).
fn read_item(
    item: &[Token<'_>],
    shared: &Shared<'_>,
    settled: Settled,
    lang: &Lang,
    outer: Qualifier,
) -> Result<Option<Reading>, TooManyReadings> {
    read_beside(item, shared, lang, |inner, q| {
        parse_reading(inner, settled, lang, merged(q, outer))
    })
}

/// What a side of an "and" list says of one date between two (N8).
#[derive(Clone, Copy)]
enum Side {
    /// It is on or after this one.
    Lower(RangeOperand),
    /// It is on or before this one.
    Upper(RangeOperand),
    /// The calendar has no such date (N14).
    Impossible,
}

impl Side {
    /// The bound that `expr` is: what a set row of the before/after phrases
    /// makes. EDTF that is typed is none ([`Expr::Value`]).
    fn of(expr: &Expr) -> Option<Self> {
        match expr {
            Expr::Set(SetKind::OneMember, elements) => match *elements.as_slice() {
                [SetElement::Range(RangeItem::OnOrAfter(date))] => Some(Self::Lower(date)),
                [SetElement::Range(RangeItem::OnOrBefore(date))] => Some(Self::Upper(date)),
                _ => None,
            },
            Expr::Impossible => Some(Self::Impossible),
            Expr::Date(_) | Expr::Interval(_) | Expr::Set(..) | Expr::Value(_) => None,
        }
    }
}

/// The range between a lower bound and an upper bound, in either order:
/// "after 1850 and before 1860" is `[1851..1859]` (N8). It is impossible where
/// the two leave nothing between them, and where either is (N14).
fn between_bounds(joined: &[Candidate]) -> Option<Expr> {
    let [one, other] = joined else { return None };
    match (Side::of(&one.expr)?, Side::of(&other.expr)?) {
        (Side::Lower(first), Side::Upper(last)) | (Side::Upper(last), Side::Lower(first)) => {
            let span = RangeSpan::new(first, last);
            Some(span.map_or(Expr::Impossible, |held| {
                one_range(SetKind::OneMember, RangeItem::Between(held))
            }))
        }
        (Side::Impossible, _) | (_, Side::Impossible) => Some(Expr::Impossible),
        (Side::Lower(_), Side::Lower(_)) | (Side::Upper(_), Side::Upper(_)) => None,
    }
}

/// The set of `kind` that one reading of each side makes, or the range between
/// two bounds that "and" joins ([`between_bounds`]). Where that is none, each
/// side of an "or" list is a reading of it; no side of an "and" list is, since
/// it states them all (N14).
fn gathered(kind: SetKind, joined: &[Candidate]) -> Option<Reading> {
    let (word, note) = match kind {
        SetKind::OneMember => (" or ", Note::OrAlternatives),
        SetKind::AllMembers => (" and ", Note::AndMembers),
    };
    let between = match kind {
        SetKind::OneMember => None,
        SetKind::AllMembers => between_bounds(joined),
    };
    let lists = between.is_none();
    let Some(set) = between.or_else(|| set_of(kind, joined)) else {
        let alternatives = || {
            joined.iter().cloned().map(|mut c| {
                c.notes.push(note);
                c.reading = String::from("alternative");
                c
            })
        };
        return (kind == SetKind::OneMember).then(|| alternatives().collect());
    };
    let mut notes: Vec<Note> = Vec::new();
    for n in joined.iter().flat_map(|c| c.notes.iter().copied()) {
        if !notes.contains(&n) {
            notes.push(n);
        }
    }
    if lists {
        notes.push(note);
    }
    let named: Vec<&str> = joined
        .iter()
        .map(|c| c.reading.as_str())
        .filter(|r| !r.is_empty())
        .collect();
    Some(vec![Candidate::new(set, named.join(word), notes)])
}

/// The set of `kind` the sides of a list make, or `None` where one is a set of
/// the other kind, which is no member of a set (N14).
///
/// A date, a date and time and an interval are each a member; a set of `kind`
/// and a range give their elements in place. Equal elements are written
/// once, and a list left with one date, date and time or interval is that
/// value.
fn set_of(kind: SetKind, joined: &[Candidate]) -> Option<Expr> {
    let mut elements: Vec<SetElement> = Vec::new();
    for c in joined {
        let mine = match value_of(c.expr.clone()) {
            // One impossible side makes the set impossible (N14).
            None => return Some(Expr::Impossible),
            Some(Edtf::Date(d)) => vec![SetElement::Date(d)],
            Some(Edtf::DateTime(dt)) => vec![SetElement::DateTime(dt)],
            Some(Edtf::Interval(iv)) => vec![SetElement::Interval(iv)],
            Some(Edtf::Range(range)) => range
                .items()
                .iter()
                .copied()
                .map(SetElement::Range)
                .collect(),
            Some(Edtf::Set(set)) if set.kind() == kind => set.elements().to_vec(),
            Some(Edtf::Set(_)) => return None,
        };
        for e in mine {
            if !elements.contains(&e) {
                elements.push(e);
            }
        }
    }
    Some(match *elements.as_slice() {
        [SetElement::Date(d)] => Expr::Date(d),
        [SetElement::DateTime(dt)] => Expr::Value(Edtf::DateTime(dt)),
        [SetElement::Interval(iv)] => Expr::Interval(iv),
        _ => Expr::Set(kind, elements),
    })
}

/// The words that open a range of units ("some year", "every month"): the set
/// it makes, the unit of its dates, and what follows.
fn unit_phrase<'list, 'text>(
    tokens: &'list [Token<'text>],
    lang: &Lang,
) -> Option<(SetKind, Unit, &'list [Token<'text>])> {
    let (quantifier, named) = first_word(tokens)?;
    let (unit, rest) = first_word(named)?;
    Some((
        table_value(quantifier, lang.quantifiers)?,
        table_value(unit, lang.units)?,
        rest,
    ))
}

/// Whether `d` is one `unit` and no other: of its precision, with every digit
/// specified and no qualifier (N8).
fn is_one_unit(d: &Date, unit: Unit) -> bool {
    let precision = match unit {
        Unit::Year => Precision::Year,
        Unit::Month => Precision::Month,
        Unit::Day => Precision::Day,
    };
    let marked = |part: Option<DateField>| part.is_some_and(|f| f.qualifier().is_qualified());
    d.precision() == precision
        && unmasked(d)
        && !d.year().qualifier().is_qualified()
        && !marked(d.month())
        && !marked(d.day())
}

/// The two ends of a range of units ("from 1670 to 1673"), as the interval
/// between them: each is one `unit`, or the range is none (N8).
///
/// They are read as the ends of any range are, so the end may leave its
/// century to the start (N4), and the start its era (N20) or its year (N16)
/// to the end.
fn unit_ends(
    unit: Unit,
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let found = lang
        .unit_ranges
        .iter()
        .find_map(|&(lead, sep)| range_in_words(tokens, Some(lead), sep, settled, lang))
        .transpose()?;
    let of_unit = |c: &Candidate| {
        matches!(c.expr, Expr::Impossible)
            || operand_ends(&c.expr)
                .is_some_and(|(a, b)| is_one_unit(&a, unit) && is_one_unit(&b, unit))
    };
    Ok(found.filter(|reading| reading.iter().all(of_unit)))
}

/// The date inside the phrase `tokens` are, and what the phrase means.
fn framed<'list, 'text, M>(
    tokens: &'list [Token<'text>],
    table: &[(Frame, M)],
) -> Option<(M, &'list [Token<'text>])>
where
    M: Copy,
{
    let (first, rest) = first_word(tokens)?;
    table
        .iter()
        .find_map(|&(Frame { before, after }, meaning)| {
            if !first.is_row(before, Stops::EndIgnored) {
                return None;
            }
            if after.is_empty() {
                return Some((meaning, rest));
            }
            let (inner, last) = last_word(rest)?;
            last.is_row(after, Stops::EndIgnored)
                .then_some((meaning, inner))
        })
}

/// What `build` makes of each date that `tokens` read as where an interval's
/// end stands, its own qualifiers on it.
fn with_end(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
    build: impl Fn(Date) -> Option<Expr>,
) -> Result<Option<Reading>, TooManyReadings> {
    let (bare, q) = strip_qualifiers(tokens, lang, EdgeMark::Expression);
    let Some(reading) = parse_single(bare, settled, lang, true) else {
        return Ok(None);
    };
    combine([reading], |parts| {
        let [mut c] = <[Candidate; 1]>::try_from(parts).ok()?;
        c.expr = match c.expr {
            Expr::Date(d) => build(d.qualified(q))?,
            Expr::Impossible => Expr::Impossible,
            Expr::Interval(_) | Expr::Set(..) | Expr::Value(_) => return None,
        };
        Some(vec![c])
    })
}

/// `tokens`, a range of `unit`s, with each number of more than four digits a
/// year where the unit says that it is one (N3).
fn years_of_unit<'text>(unit: Unit, tokens: &[Token<'text>]) -> Vec<Token<'text>> {
    let mut named = tokens.to_vec();
    if unit == Unit::Year {
        for token in &mut named {
            if let Some(digits) = token.long_number() {
                token.kind = Kind::NamedYear(digits);
            }
        }
    }
    named
}

/// Some year of a range with an estimate of it: "from 1900 to 1999, estimated
/// to be 1950" is `1950S2` (N6).
///
/// The range is the years that a count of significant digits leaves the
/// estimate (ISO 8601-2 4.4.3), as core bounds it, or there is no reading.
fn parse_estimate(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let Some((SetKind::OneMember, Unit::Year, rest)) = unit_phrase(tokens, lang) else {
        return Ok(None);
    };
    let named = years_of_unit(Unit::Year, rest);
    let states = |t: &Token<'_>| {
        let rows = lang.estimate_phrases;
        rows.iter().any(|row| t.is_row(row, Stops::Kept))
    };
    let Some([range, estimate]) = sides(&named, states).next() else {
        return Ok(None);
    };
    let Some(mut reading) = unit_ends(Unit::Year, range, settled, lang)? else {
        return Ok(None);
    };
    let year = parse_single(trimmed(estimate), settled, lang, true).and_then(|read| {
        let [only] = <[Candidate; 1]>::try_from(read).ok()?;
        let Expr::Date(date) = only.expr else {
            return None;
        };
        is_one_unit(&date, Unit::Year).then(|| date.year())
    });
    Ok(year.and_then(|estimated| {
        for c in &mut reading {
            c.expr = match operand_ends(&c.expr) {
                Some(ends) => Expr::Date(rounded(estimated, ends)?),
                None => Expr::Impossible,
            };
        }
        Some(reading)
    }))
}

/// `estimate` with the count of significant digits that leaves it the years
/// from the first of `ends` to the last; `None` where no count does.
fn rounded(estimate: Year, ends: (Date, Date)) -> Option<Date> {
    let years = Edtf::Interval(
        Interval::new(
            IntervalEndpoint::Date(ends.0),
            IntervalEndpoint::Date(ends.1),
        )
        .ok()?,
    );
    (1..)
        .map_while(|count| estimate.with_significant_digits(count).ok())
        .filter_map(|year| Date::new(year, None, None).ok())
        .find(|date| Edtf::Date(*date).bounds() == years.bounds())
}

/// A range in a set, by its unit (N8): "some year from 1670 to 1673" is
/// `[1670..1673]`, "every year from 1670 to 1673" is `{1670..1673}`, and
/// "every year up to 1985" is `{..1985}`.
///
/// One side is open in a set of all members only: "1985 or earlier" says it of
/// one.
fn parse_units(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let Some((kind, unit, rest)) = unit_phrase(tokens, lang) else {
        return Ok(None);
    };
    let named = years_of_unit(unit, rest);
    let open = framed(&named, lang.unit_opens).filter(|_| kind == SetKind::AllMembers);
    if let Some((side, inner)) = open {
        let found = with_end(inner, settled, lang, |d| {
            let item = match side {
                UnitOpen::Before => RangeItem::OnOrBefore(d.into()),
                UnitOpen::After => RangeItem::OnOrAfter(d.into()),
            };
            is_one_unit(&d, unit).then(|| one_range(kind, item))
        })?;
        return Ok(found.map(|reading| with_note(reading, Note::BeforeAfter)));
    }
    let Some(mut reading) = unit_ends(unit, &named, settled, lang)? else {
        return Ok(None);
    };
    for c in &mut reading {
        c.expr = operand_ends(&c.expr)
            .and_then(|(a, b)| RangeSpan::new(a.into(), b.into()).ok())
            .map_or(Expr::Impossible, |span| {
                one_range(kind, RangeItem::Between(span))
            });
    }
    Ok(Some(reading))
}

/// An interval with an end that is said to be unknown (ISO 8601-2 10.2 c, d):
/// "from 1985, end unknown" is `1985/`, and "to 1985, start unknown" is
/// `/1985` (N4).
fn parse_unknown_end(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let Some((unknown, inner)) = framed(tokens, lang.unknown_ends) else {
        return Ok(None);
    };
    with_end(inner, settled, lang, |d| {
        let date = IntervalEndpoint::Date(d);
        let (start, end) = match unknown {
            UnknownEnd::Start => (IntervalEndpoint::Unknown, date),
            UnknownEnd::End => (date, IntervalEndpoint::Unknown),
        };
        Interval::new(start, end).ok().map(Expr::Interval)
    })
}

/// A range written with words: `lead` before its start, where it has one, and
/// `sep` before its end.
///
/// `sep` is tried wherever it stands, left to right, and the first position
/// whose two sides read wins.
fn range_in_words(
    tokens: &[Token<'_>],
    lead: Option<&str>,
    sep: &str,
    settled: Settled,
    lang: &Lang,
) -> Option<Result<Reading, TooManyReadings>> {
    sides_of_word(tokens, lead, sep)
        .find_map(|[left, right]| endpoint_pair(left, right, Separator::Hyphen, settled, lang))
}

/// What stands on each side of every `sep` in `tokens`, after `lead` where a
/// range has one; nothing where `lead` is missing.
fn sides_of_word<'list, 'text>(
    tokens: &'list [Token<'text>],
    lead: Option<&str>,
    sep: &str,
) -> impl Iterator<Item = [&'list [Token<'text>]; 2]> {
    let inner = lead.map_or(Some(tokens), |word| {
        let (first, rest) = first_word(tokens)?;
        first.is(word, Stops::Kept).then_some(rest)
    });
    inner
        .into_iter()
        .flat_map(move |text| sides(text, move |t| t.is(sep, Stops::Kept)))
}

/// What stands on each side of every hyphen in `tokens` that is a token of its
/// own.
///
/// The last hyphen of a year with unknown digits is that year's where another
/// hyphen follows it, a mark between them or none: "185--1860" is 185X to 1860,
/// and "185- 190" is 185 to 190 (N2). A hyphen with a comma or a semicolon
/// beside it has no end on that side, so it joins nothing ("1900-, 1950", N14).
fn sides_of_hyphens<'list, 'text>(
    tokens: &'list [Token<'text>],
) -> impl Iterator<Item = [&'list [Token<'text>]; 2]> {
    (0..tokens.len()).filter_map(|at| {
        let (left, from) = tokens.split_at_checked(at)?;
        let (hyphen, right) = from.split_first()?;
        let through = tokens.get(..=at)?;
        let next = right
            .iter()
            .find(|token| !token.is_blank() && !matches!(token.kind, Kind::Symbol(_)));
        let is_digit = ends_with_hyphenated_year(through) && next.is_some_and(Token::is_hyphen);
        let joins = hyphen.is_hyphen() && !is_digit && !is_beside_comma(tokens, at);
        joins.then_some([left, right])
    })
}

/// Two dates joined by a range sign, or by a solidus.
fn parse_joined(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    match parse_range(tokens, settled, lang)? {
        None => parse_solidus(tokens, settled, lang),
        range => Ok(range),
    }
}

/// The range that two dates with a solidus between them are ("June/July
/// 1940", N4). Each reading of it says that it is one, so that the "or" list
/// beside it is read where the whole text is known ([`parse_solidus_list`]).
fn parse_solidus(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let Some([left, right]) = solidus_sides(tokens, lang) else {
        return Ok(None);
    };
    let mut range = endpoint_pair(&left, &right, Separator::Solidus, settled, lang).transpose()?;
    // A shortened end says so itself ([`Shortened::after`]).
    if range.iter().flatten().all(|c| c.solidus.is_none()) {
        for c in range.iter_mut().flatten() {
            c.solidus = Some(Solidus::Whole);
            if c.reading.is_empty() {
                c.reading = String::from("solidus as a range separator");
            }
        }
    }
    Ok(range)
}

/// Two-sided ranges: "from X to Y", "с X по Y", "X to Y", "X-Y".
///
/// The range words are tried first ([`range_in_words`]). Failing that, every
/// hyphen token is tried: a hyphen inside a date unit or a number's suffix is part
/// of that token (N4). One split that reads gives its readings; several give
/// every split's readings, left to right (N14).
fn parse_range(
    tokens: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Result<Option<Reading>, TooManyReadings> {
    let in_words = lang
        .range_pairs
        .iter()
        .find_map(|&(lead, sep)| range_in_words(tokens, lead, sep, settled, lang));
    if in_words.is_some() {
        return in_words.transpose();
    }
    let splits: Vec<Reading> = sides_of_hyphens(tokens)
        .filter_map(|[left, right]| endpoint_pair(left, right, Separator::Hyphen, settled, lang))
        .collect::<Result<_, _>>()?;
    if splits.is_empty() {
        return Ok(None);
    }
    let reading = splits.concat();
    Ok(match tokens.first().and_then(Token::code_mark) {
        Some(mark) => scope_symbol(reading, mark),
        None => Some(reading),
    })
}

/// The readings of a colliding code with the symbol `mark` before it
/// ("~1914-21", N13), from those of its text with the symbol on the year.
///
/// That is the season as EDTF writes it. Before a range the symbol is the
/// whole expression's, as it is in "~1914-18" (N10).
fn scope_symbol(mut reading: Reading, mark: Qualifier) -> Option<Reading> {
    for c in &mut reading {
        if !matches!(c.expr, Expr::Date(_)) {
            qualify_candidate(c, mark)?;
            c.symbol_scopes = true;
        }
    }
    Some(reading)
}

/// The year that a shortened range end of one or two digits names after the
/// year `start` (N4).
///
/// It takes `start`'s leading digits and comes after it. Only 00 after a year
/// that ends in 99 is of the next century, up to 9999: the next year, as a
/// season or a school year is written ("1999–00"). A BC start (year 0 is 1 BC,
/// N3) has no deterministic elided reading: truncating arithmetic would
/// fabricate one.
pub(crate) fn elided_end(start: i64, end: Digits) -> Option<i64> {
    if start < 1 {
        return None;
    }
    let (leading, unit) = match end.width {
        1 => (start / 10, 10),
        2 => (start / 100, 100),
        _ => return None,
    };
    let same = leading.checked_mul(unit)?.checked_add(end.value)?;
    if same > start {
        return Some(same);
    }
    let turns_century = end.width == 2 && end.value == 0 && start % 100 == 99;
    start
        .checked_add(1)
        .filter(|&next| turns_century && next <= 9999)
}

/// Two readings' descriptions, joined for a range built from them.
fn join_readings(left: &str, right: &str) -> String {
    let named: Vec<&str> = [left, right]
        .into_iter()
        .filter(|r| !r.is_empty())
        .collect();
    named.join(" to ")
}

/// Make impossible each start before year one that a shortened end follows
/// ("510-08 BC", N4): one whose year has more digits than the end's two, and
/// takes its era from that end.
fn refuse_elision(starts: &mut [Candidate]) {
    for start in starts {
        // 100 BC is -99, the first year of three digits.
        let longer = |date: &Date| date.year().exact().is_some_and(|year| year <= -99);
        let shares = start.notes.contains(&Note::EraDistributed);
        if matches!(&start.expr, Expr::Date(date) if shares && longer(date)) {
            start.expr = Expr::Impossible;
        }
    }
}

/// Read one end of a range beside the other ([`read_beside`]), with the
/// qualifiers around it on it. An end is one date, so no mark on it is an
/// interval's.
fn endpoint(
    text: &[Token<'_>],
    shared: &Shared<'_>,
    settled: Settled,
    lang: &Lang,
) -> Option<Reading> {
    let Ok(reading) = read_beside(text, shared, lang, |inner, q| {
        let date = parse_single(inner, settled, lang, true);
        Ok::<_, Infallible>(date.and_then(|reading| qualify_reading(reading, q)))
    });
    reading
}

/// Parse both endpoints of a range.
///
/// Each is read beside the other ([`read_beside`]): an era and the word
/// "century" written after the end are the start's too, and an era that opens
/// the range is the end's ("500-400 BC" → `-0499/-0399`, N20; "17-19th
/// centuries" → `16XX/18XX`, N2). A day alone at either is of the other's month
/// and year ("12-13 January 1940" → `1940-01-12/1940-01-13`, N16).
///
/// Per-endpoint qualifiers ("1856-ca. 1865" → `1856/1865~`) and elided end
/// years ("1914-18", N4). An endpoint with several readings pairs each
/// with the other side's; a range ambiguous on both sides reports every
/// combination in one numeric order (N5). `None` is a pair of texts that is
/// no range, so another split of the input may still be one.
fn endpoint_pair(
    left: &[Token<'_>],
    right: &[Token<'_>],
    separator: Separator,
    settled: Settled,
    lang: &Lang,
) -> Option<Result<Reading, TooManyReadings>> {
    if let Some(shortened) = shortened_pair(left, right, separator, settled, lang) {
        return Some(shortened);
    }
    if let Some(open) = open_ended_pair(left, right, settled, lang) {
        return Some(open);
    }
    // Neither says anything for the other unless it reads without it. The end is
    // read beside a month that opens the start ("January 12-13"); an era that
    // does waits, since a shortened year comes before it (N4).
    let month = endpoint(left, &Shared::default(), settled, lang)
        .and_then(|_| MonthOfDay::for_later(left, None, lang));
    let beside_month = Shared {
        earlier_day: month,
        ..Shared::default()
    };
    let end_first = endpoint(right, &beside_month, settled, lang);
    let said = end_first
        .as_ref()
        .map(|_| Shared::after(right, lang))
        .unwrap_or_default();
    let mut starts = endpoint(left, &said, settled, lang)?;
    let (end_tokens, _) = strip_qualifiers(right, lang, EdgeMark::Expression);
    if matches!(split_doubts(end_tokens).0, [year] if year.is_shortened()) {
        refuse_elision(&mut starts);
    }
    let ends = end_first.or_else(|| endpoint(right, &Shared::before(left, lang), settled, lang))?;
    // "June-July 1940": an endpoint without a year inherits the other
    // endpoint's stated year — the year is elided, not missing (N16);
    // `combine` applies that before this step.
    combine([starts, ends], |parts| {
        let [start, end] = <[Candidate; 2]>::try_from(parts).ok()?;
        range_between(start, end)
    })
    .transpose()
}

/// The readings of a start whose range is still running ("1900 to present",
/// N8); `None` where `right` is no such end.
fn open_ended_pair(
    left: &[Token<'_>],
    right: &[Token<'_>],
    settled: Settled,
    lang: &Lang,
) -> Option<Result<Reading, TooManyReadings>> {
    let [end] = trimmed(trim_leading(right, lang.noise_leading)) else {
        return None;
    };
    let mut rows = lang.open_ends.iter();
    rows.find(|row| end.is_row(row, Stops::Kept))?;
    let starts = endpoint(left, &Shared::default(), settled, lang)?;
    combine([starts], |parts| {
        let [mut start] = <[Candidate; 1]>::try_from(parts).ok()?;
        start.expr = open_expr(Open::From, &start.expr, Qualifier::default())?;
        start.notes.push(Note::BeforeAfter);
        Some(vec![start])
    })
    .transpose()
}

/// The range from one reading of its start to one of its end.
fn range_between(l: Candidate, r: Candidate) -> Option<Reading> {
    // A range endpoint is a date: an interval, a set, a range or a datetime
    // cannot stand as one (N1, N18).
    let (start, end) = match (&l.expr, &r.expr) {
        (Expr::Date(start), Expr::Date(end)) => (*start, *end),
        // An impossible endpoint makes the range impossible (N14).
        (Expr::Impossible, Expr::Date(_) | Expr::Impossible)
        | (Expr::Date(_), Expr::Impossible) => {
            return Some(one(Expr::Impossible, Vec::new()));
        }
        _ => return None,
    };
    let mut notes = l.notes;
    notes.extend(r.notes);
    // "winter 1941-42": one winter across the turn of the year, or winter
    // 1941 through the whole of 1942? Both readings, honestly (N17).
    if let Some(both) = cross_year_season(start, end, &notes) {
        return Some(both);
    }
    let reading = join_readings(&l.reading, &r.reading);
    Some(vec![Candidate::new(interval(start, end), reading, notes)])
}

/// The readings of a start and a shortened end year, `right`, with `separator`
/// between them (N4). `None` where `right` is no such year, or none that the
/// start takes. After a day that its month's name precedes it is a day too:
/// "1910 January 12-13" (N16).
fn shortened_pair(
    left: &[Token<'_>],
    right: &[Token<'_>],
    separator: Separator,
    settled: Settled,
    lang: &Lang,
) -> Option<Result<Reading, TooManyReadings>> {
    let (end, of_end) = strip_qualifiers(right, lang, EdgeMark::Expression);
    let ([number], doubts) = split_doubts(end) else {
        return None;
    };
    let digits = plain(number)?;
    let (start, _) = strip_qualifiers(left, lang, EdgeMark::Expression);
    if ends_with_named_day(start, lang) {
        return None;
    }
    let shortened = Shortened {
        digits,
        mark: of_end,
        doubts,
        months: edtf(without_part(start, lang)).is_some(),
        separator,
    };
    let starts = endpoint(left, &Shared::default(), settled, lang)?;
    shortened.after(starts).transpose()
}

/// What separates a year from a shortened end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Separator {
    /// A hyphen, a dash or a range word: a range sign, and the hyphen that
    /// EDTF writes before a sub-year code.
    Hyphen,
    /// A solidus: a range sign and an "or".
    Solidus,
}

/// A shortened end year as written (N4).
#[derive(Debug)]
struct Shortened {
    /// Its one or two digits.
    digits: Digits,
    /// The qualifiers around it.
    mark: Qualifier,
    /// What is said of its parts after it (N10).
    doubts: Doubts,
    /// Whether the start is a year of EDTF, which a hyphen and a month could
    /// follow: one of four digits with no era (N5).
    months: bool,
    /// What stands before it.
    separator: Separator,
}

impl Shortened {
    /// Its readings after each reading of its start (N14).
    ///
    /// After a year alone it may be the month or the sub-year code of one date
    /// too ("1911–12", "1914–21"), and that date comes first (N13).
    fn after(&self, starts: Reading) -> Result<Option<Reading>, TooManyReadings> {
        combine([starts], |parts| {
            let [start] = <[Candidate; 1]>::try_from(parts).ok()?;
            let Expr::Date(date) = start.expr else {
                return None;
            };
            let year = self.year(&date)?;
            let last = Candidate::new(
                Expr::Date(doubted(date_y(year)?, &self.doubts)?.qualified(self.mark)),
                String::new(),
                vec![Note::ElidedEndYear],
            );
            let has_part = start.notes.contains(&Note::ModifierDropped);
            let dated = self.date(&date, has_part);
            let mut years = range_between(start, last)?;
            let solidus = self.separator == Separator::Solidus;
            if solidus {
                for c in &mut years {
                    c.solidus = Some(Solidus::Shortened(year));
                }
            }
            if dated.is_some() || solidus {
                for c in &mut years {
                    if c.reading.is_empty() {
                        c.reading = format!("year range {}/{year}", date.year().exact()?);
                    }
                }
            }
            if dated.is_some() {
                years = with_note(years, Note::SeasonRangeCollision);
            }
            Some(dated.into_iter().chain(years).collect())
        })
    }

    /// The year it names after `start`.
    ///
    /// After a month or a day, a number up to 12 may be a day or the second
    /// year of an Old Style date, so it is no end there ("1911-04 - 12", "24
    /// February 1710–11"), and nor is any number after a solidus. A season has
    /// no days.
    fn year(&self, start: &Date) -> Option<i64> {
        let has_days = start.month().is_some() && !is_season(start);
        let over_months = self.digits.value > 12 && self.separator == Separator::Hyphen;
        elided_end(start.year().exact()?, self.digits).filter(|_| over_months || !has_days)
    }

    /// The date that `start`, a year alone, and it write with a hyphen between
    /// them: a year and a month, or a sub-year code (N13), which a solidus
    /// never writes. Each part keeps its own qualifiers (N10).
    ///
    /// A part word before the year (`has_part`) is one before the month too, and
    /// is dropped there (N1). A season has no part (N7).
    fn date(&self, start: &Date, has_part: bool) -> Option<Candidate> {
        let number = u8::try_from(self.digits.value).ok()?;
        let reading = match number {
            1..=12 if self.months => format!("month {number}"),
            21..=41 if self.separator == Separator::Hyphen && !has_part => {
                format!("sub-year code {number} ({})", season_name(number))
            }
            _ => return None,
        };
        // No grammar arm builds a day without a month, so a month-less start
        // is a bare year.
        if start.month().is_some() {
            return None;
        }
        let field = DateField::from_value(number)
            .ok()?
            .with_qualifier(self.mark);
        // A clause after the number is about the one date it then ends.
        let date = doubted(
            Date::new(start.year(), Some(field), None).ok()?,
            &self.doubts,
        )?;
        Some(Candidate::new(
            Expr::Date(date),
            reading,
            has_part
                .then_some(Note::ModifierDropped)
                .into_iter()
                .chain([Note::SeasonRangeCollision])
                .collect(),
        ))
    }
}

/// Whether nothing of a year is stated: `XXXX`, with no sign and no specified
/// digit. `-XXXX` states that the year is before year zero (N9).
const fn year_unstated(year: Year) -> bool {
    matches!(
        year.kind(),
        YearKind::Standard {
            negative: false,
            digits: [None, None, None, None],
        }
    )
}

/// A month, day or season whose year is not given: a fully masked `XXXX`
/// year with a month, in whose place a season is held (N9).
///
/// It holds whether a prose word masked the year or the input typed it as
/// EDTF. A bare `XXXX` is a year that is unknown, not a year-less date: it
/// has nothing for a stated year to scope. A partly masked year (`XX85`)
/// and a signed one (`-XXXX`) state a year that is not fully specified.
const fn year_less(d: &Date) -> bool {
    d.month().is_some() && year_unstated(d.year())
}

/// What an item of a range or a list says of the year that its items share
/// (N16).
enum YearSaid {
    /// It lacks one, and takes the one another item states.
    Missing,
    /// It states one: which, where that is fully specified (`Year::exact`).
    Stated(Option<i64>),
    /// Neither: a period across two years, or a value of another kind.
    Nothing,
}

impl YearSaid {
    /// What `item` says. A date lacks its year by its value ([`year_less`]), not
    /// by how it was read: a note marks only a prose word's mask, so testing
    /// one would let a typed `XXXX` year leak beside a stated one.
    ///
    /// A period lacks one where no end of it has one, and states one where it
    /// begins and ends in it. One of its ends at least is a date (D6). The set
    /// that a solidus makes says what its members do ("June/July or September
    /// 1940"), and members of two years state no one year.
    fn by(item: &Expr) -> Self {
        let period = match item {
            Expr::Date(date) if year_less(date) => return Self::Missing,
            Expr::Date(date) => return Self::Stated(date.year().exact()),
            Expr::Interval(period) => period,
            Expr::Set(_, elements) => return Self::by_members(elements),
            Expr::Value(_) | Expr::Impossible => return Self::Nothing,
        };
        let ends = [period.start(), period.end()];
        let mut dated = ends.iter().filter_map(endpoint_date);
        if dated.all(|date| year_less(&date)) {
            return Self::Missing;
        }
        match ends {
            [IntervalEndpoint::Date(start), IntervalEndpoint::Date(end)] => {
                let year = start.year().exact();
                if year.is_some() && year == end.year().exact() {
                    Self::Stated(year)
                } else {
                    Self::Nothing
                }
            }
            _ => Self::Nothing,
        }
    }

    /// What a set of `elements` says, where each is a date or a period.
    fn by_members(elements: &[SetElement]) -> Self {
        let Some(members) = elements.iter().map(member).collect::<Option<Vec<Expr>>>() else {
            return Self::Nothing;
        };
        let mut stated = Vec::new();
        for one in &members {
            match Self::by(one) {
                Self::Missing => return Self::Missing,
                Self::Stated(year) => stated.push(year),
                Self::Nothing => return Self::Nothing,
            }
        }
        let first = stated.first().copied().flatten();
        Self::Stated(first.filter(|_| stated.iter().all(|year| *year == first)))
    }
}

/// The date or the period that `element` of a set is, by itself.
const fn member(element: &SetElement) -> Option<Expr> {
    if let SetElement::Date(date) = element {
        return Some(Expr::Date(*date));
    }
    let SetElement::Interval(period) = element else {
        return None;
    };
    Some(Expr::Interval(*period))
}

/// The date an end of an interval has, if any.
const fn endpoint_date(end: &IntervalEndpoint) -> Option<Date> {
    match *end {
        IntervalEndpoint::Date(date)
        | IntervalEndpoint::OnOrBefore(date)
        | IntervalEndpoint::OnOrAfter(date) => Some(date),
        IntervalEndpoint::Open | IntervalEndpoint::Unknown => None,
    }
}

/// `item`, which lacks its year, in `year`: a period on both of its ends, and a
/// set in each member that lacks it.
///
/// The year can make it impossible: February 29 in a common year (N14).
fn in_year(item: &Expr, year: Year) -> Expr {
    let dated = |date: Date| {
        let qualified = year.with_qualifier(date.year().qualifier());
        Date::new(qualified, date.month(), date.day())
    };
    let end_in = |end| {
        Ok(match end {
            IntervalEndpoint::Date(date) => IntervalEndpoint::Date(dated(date)?),
            IntervalEndpoint::OnOrBefore(date) => IntervalEndpoint::OnOrBefore(dated(date)?),
            IntervalEndpoint::OnOrAfter(date) => IntervalEndpoint::OnOrAfter(dated(date)?),
            IntervalEndpoint::Open | IntervalEndpoint::Unknown => end,
        })
    };
    let period = |held: &Interval| Interval::new(end_in(held.start())?, end_in(held.end())?);
    match item {
        Expr::Date(date) => checked(dated(*date)),
        Expr::Interval(held) => period(held).map_or(Expr::Impossible, Expr::Interval),
        Expr::Set(kind, elements) => {
            let with_year = |element: &SetElement| {
                let held =
                    member(element).filter(|one| matches!(YearSaid::by(one), YearSaid::Missing));
                match held.map(|one| in_year(&one, year)) {
                    Some(Expr::Date(date)) => Some(SetElement::Date(date)),
                    Some(Expr::Interval(lent)) => Some(SetElement::Interval(lent)),
                    Some(Expr::Set(_, _) | Expr::Value(_) | Expr::Impossible) => None,
                    None => Some(*element),
                }
            };
            let all: Option<Vec<SetElement>> = elements.iter().map(with_year).collect();
            all.map_or(Expr::Impossible, |members| Expr::Set(*kind, members))
        }
        Expr::Value(_) | Expr::Impossible => item.clone(),
    }
}

/// N16: a stated year scopes every item beside it that lacks one — both range
/// endpoints, or every side of a list.
///
/// When some items lack a year and some state one ([`YearSaid`]), those must
/// state the same fully specified one; each that lacks it takes it and is noted
/// as such. Fails (→ `NoMatch`) when the stated years disagree or are not fully
/// specified: pairing a masked month with a masked decade would compound the
/// guessing.
fn distribute_year(items: &mut [Candidate]) -> Option<()> {
    let mut missing = Vec::new();
    let mut stated = Vec::new();
    for item in items {
        match YearSaid::by(&item.expr) {
            YearSaid::Missing => missing.push(item),
            YearSaid::Stated(year) => stated.push(year),
            YearSaid::Nothing => {}
        }
    }
    let Some((first, others)) = stated.split_first().filter(|_| !missing.is_empty()) else {
        return Some(());
    };
    let year = year_of(first.filter(|_| others.iter().all(|other| other == first))?)?;
    for item in missing {
        item.expr = in_year(&item.expr, year);
        item.notes.retain(|note| *note != Note::MissingYearMasked);
        item.notes.push(Note::EndpointYearDistributed);
    }
    Some(())
}

/// N17: "winter 1941-42" (and "winter 1941-1942") names one winter by both
/// years it touches, or the winter of the first through the second.
///
/// A season divides one calendar year, so the one winter is an interval from
/// that season of the first year to that of the second. Winter lies across the
/// turn of the year in the northern hemisphere and summer in the southern, so
/// both have the two readings, and so have the northern winter and the
/// southern summer; no other part of a year lies across it.
/// Each side must name one year, the second the one after the first. `notes`
/// are those of both sides, which both readings take.
fn cross_year_season(start: Date, end: Date, notes: &[Note]) -> Option<Reading> {
    // No grammar arm builds a day without a month, so a month-less right
    // endpoint is a bare year — no day check needed.
    if end.month().is_some() {
        return None;
    }
    let code = start.month()?.value()?;
    let name = match code {
        22 | 24 => season_name(code),
        28 => "northern winter",
        30 => "southern summer",
        _ => return None,
    };
    let (a, b) = (start.year().exact()?, end.year().exact()?);
    if a.checked_add(1) != Some(b) {
        return None;
    }
    // What qualifies the end qualifies all of it.
    let season = DateField::from_value(code)
        .ok()?
        .with_qualifier(end.year().qualifier());
    let end_season = Date::new(end.year(), Some(season), None).ok()?;
    let all_notes = [notes, &[Note::CrossYearSeason]].concat();
    Some(vec![
        Candidate::new(
            interval(start, end_season),
            format!("one {name} across the turn of the year"),
            all_notes.clone(),
        ),
        Candidate::new(
            interval(start, end),
            format!("{name} {a} through the whole of {b}"),
            all_notes,
        ),
    ])
}

// ---------------------------------------------------------------------------
// Qualification and rendering

/// What `one` and `other` say together.
const fn merged(one: Qualifier, other: Qualifier) -> Qualifier {
    let mut both = one;
    merge(&mut both, other);
    both
}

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
/// A span of years takes it on both ends, as an interval does (N1). A set, a
/// range or a datetime an EDTF token holds fails.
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
        Expr::Set(_, elements) => {
            for e in elements {
                match e {
                    SetElement::Date(d)
                    | SetElement::Range(
                        RangeItem::OnOrBefore(RangeOperand::Date(d))
                        | RangeItem::OnOrAfter(RangeOperand::Date(d)),
                    ) => {
                        qualify_date(d, q);
                    }
                    SetElement::Range(RangeItem::Between(span)) => {
                        let (RangeOperand::Date(first), RangeOperand::Date(last)) =
                            (span.start(), span.end())
                        else {
                            return None;
                        };
                        *span = RangeSpan::new(first.qualified(q).into(), last.qualified(q).into())
                            .ok()?;
                        c.notes.push(Note::QualifierDistributed);
                    }
                    // A datetime has no place for a qualifier, and an
                    // alternative takes its own before the set is built (N14).
                    SetElement::DateTime(_)
                    | SetElement::Interval(_)
                    | SetElement::Range(_)
                    | _ => return None,
                }
            }
        }
        Expr::Value(_) => return None,
        Expr::Impossible => {}
    }
    Some(())
}

/// The reading with `q` distributed over every candidate, or `None` where
/// one has no place for it.
fn qualify_reading(mut reading: Reading, q: Qualifier) -> Option<Reading> {
    for c in &mut reading {
        qualify_candidate(c, q)?;
    }
    Some(reading)
}

/// The value a reading denotes, or `None` for the impossible reading. Every
/// value was built through core's constructors, so it is valid EDTF at a
/// known level by construction.
fn value_of(expr: Expr) -> Option<Edtf> {
    match expr {
        Expr::Date(d) => Some(Edtf::Date(d)),
        Expr::Interval(iv) => Some(Edtf::Interval(iv)),
        Expr::Set(kind, elements) => Set::new(kind, elements).ok().map(Edtf::Set),
        Expr::Value(v) => Some(v),
        Expr::Impossible => None,
    }
}

/// The reading with each value once, its first candidate kept.
///
/// Two candidates of one value are one reading: both of N17's readings of
/// "no earlier than winter 1941-42" start in one winter. A value that both
/// numeric orders give belongs to neither alone, so a part beside it is still
/// read in each (N5): "after 1/2/1985 to 5/5/1985".
fn distinct(reading: Reading) -> Reading {
    let mut kept: Vec<(Option<Edtf>, Candidate)> = Vec::new();
    for c in reading {
        let value = value_of(c.expr.clone());
        if let Some((_, first)) = kept.iter_mut().find(|(seen, _)| *seen == value) {
            if first.ways.order != c.ways.order {
                first.ways.order = None;
            }
        } else {
            kept.push((value, c));
        }
    }
    kept.into_iter().map(|(_, c)| c).collect()
}

/// An outcome that matched nothing, with the reason.
const fn no_match(reason: NoMatchReason) -> Outcome {
    Outcome::NoMatch { reason }
}

/// Build the public outcome from a reading.
fn outcome_from(reading: Reading) -> Outcome {
    // Fail closed: a reading that dies at the calendar check (February 30,
    // a reversed range) is a prose error, and silently promoting the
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
/// A whole input is not special: it is cut into tokens, stripped of its
/// whole-expression qualifiers and read like any side of a list, so a
/// one-word input that is EDTF reads through the atom reader (N18).
pub(crate) fn run(input: &str, opts: Options) -> Outcome {
    let lang = lang_for(opts.language);
    let tokens = lex(input, lang);
    let all = trimmed(&tokens);
    let settled = Settled::of(all, opts, lang);
    let found = read_expression(all, lang, |rest, q| {
        if let [t] = rest {
            let undated = lang.explicit_no_date;
            if undated.iter().any(|row| t.is_row(row, Stops::Kept)) {
                // The form decides what "unknown" means; the reason lets it
                // (N12).
                return Err(NoMatchReason::ExplicitNoDate);
            }
        }
        let read = match parse_reading(rest, settled, lang, q) {
            Ok(None) => parse_list(rest, settled, lang, q),
            found => found,
        };
        let Some(mut reading) = read.map_err(|TooManyReadings| NoMatchReason::TooManyReadings)?
        else {
            return Ok(None);
        };
        // Something was stripped from around it.
        if rest.len() < all.len() {
            reading.iter_mut().for_each(not_whole);
        }
        Ok(Some(reading))
    });
    match found {
        Ok(Some(reading)) => outcome_from(reading),
        Ok(None) => no_match(NoMatchReason::OutOfGrammar),
        Err(reason) => no_match(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one reading of an English input.
    fn read(input: &str) -> Option<String> {
        match run(input, Options::default()) {
            Outcome::Normalized(n) => Some(n.edtf),
            Outcome::Ambiguous(_) | Outcome::NoMatch { reason: _ } => None,
        }
    }

    /// One modifier word may be written onto what it modifies; a modifier of
    /// several words stands apart from it.
    #[test]
    fn only_a_one_word_modifier_is_attached() {
        for (input, expected) in [
            ("early-19th century", Some("[1800..1829]")),
            ("first half 19th century", Some("[1800..1849]")),
            ("first half-19th century", None),
            ("first half-1930s", None),
            ("early-1930s", Some("193X")),
            // Only a hyphen attaches it, and to what follows at once.
            ("early/1930s", None),
            ("early- 1930s", None),
        ] {
            assert_eq!(read(input).as_deref(), expected, "{input}");
        }
    }

    #[test]
    fn a_qualifier_said_twice_is_said() {
        for (input, expected) in [
            ("circa about 1920", "1920~"),
            ("possibly perhaps 1920", "1920?"),
            ("1920 approx approximately", "1920~"),
            ("1920 maybe perhaps", "1920?"),
            ("circa possibly c1920", "1920%"),
        ] {
            assert_eq!(read(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn a_separator_word_stands_between_blanks() {
        assert_eq!(read("1863 or 1864").as_deref(), Some("[1863,1864]"));
        // Open on one side, the word is another: "or~", "to~".
        assert_eq!(read("1863 or~ 1864"), None);
        assert_eq!(read("1863 to~ 1864"), None);
    }

    #[test]
    fn an_ordinal_is_no_decade() {
        assert_eq!(read("10th"), None);
        assert_eq!(read("1980th"), None);
    }

    #[test]
    fn an_elided_end_follows_a_start_of_the_common_era() {
        let one = |value| Digits { value, width: 1 };
        let two = |value| Digits { value, width: 2 };
        for (start, end, expected) in [
            (1914, two(18), Some(1918)),
            (1, two(13), Some(13)),
            (0, two(13), None),
            (-43, two(13), None),
            (1918, two(18), None),
            (1918, two(14), None),
            (1911, two(12), Some(1912)),
            (1900, two(1), Some(1901)),
            (17_000, two(18), Some(17_018)),
            // One digit takes the start's decade, and never the next one.
            (1904, one(5), Some(1905)),
            (1066, one(7), Some(1067)),
            (1, one(2), Some(2)),
            (1909, one(9), None),
            (1909, one(1), None),
            (1909, one(0), None),
            (0, one(1), None),
            // 00 after a year that ends in 99 is the next year, and no other
            // end is of the next century.
            (1999, two(0), Some(2000)),
            (1998, two(2), None),
            (1909, two(9), None),
            (1985, two(0), None),
            (1999, two(10), None),
            (9899, two(0), Some(9900)),
            (9999, two(0), None),
        ] {
            assert_eq!(elided_end(start, end), expected, "{start} and {end:?}");
        }
        // An end of three digits or more is no shortened year.
        for width in 3..=5 {
            assert_eq!(elided_end(1914, Digits { value: 18, width }), None);
        }
    }
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Deterministic prose-date → EDTF normalizer (GitHub issue #20).
//!
//! Real people typing dates into forms need instant, offline, deterministic
//! normalization — "1980s" → `198X` on every keystroke, the same answer every
//! time. This crate is a bounded pattern grammar over date prose: values are
//! built through [`edtf_core`]'s validating constructors and rendered via its
//! canonical `Display`, so every output is valid, canonical EDTF by
//! construction. Anything outside the grammar is [`Outcome::NoMatch`] — never
//! a silent guess. Genuinely ambiguous inputs ("12/04/1985") report every
//! reading instead of picking one, and an input with more readings than can
//! be listed is refused as [`NoMatchReason::TooManyReadings`].
//!
//! The input is cut into tokens once, by one lexer: it alone decides where a
//! word, a number, a date or a range's separator begins and ends, and the
//! grammar reads its tokens. So a range is never cut inside a date
//! ("1985-04-1990" is `1985-04/1990`), and the time an input takes grows with
//! its length.
//!
//! Pattern tables are per-language ([`Language::English`] and
//! [`Language::Russian`] today); adding a locale means adding one table
//! struct, not touching the grammar. Every judgement call is a numbered
//! N-decision in `docs/normalize-notes.md`, cited from the [`Note`] values
//! attached to results.
//!
//! [`Outcome::summary`] is what the CLI and the WebAssembly binding print
//! for a result; it serialises to JSON behind the optional `serde` feature.
//!
//! What the normaliser returns for prose an earlier release read is
//! public API: changing one is a major version ([Stability]).
//!
//! [Stability]: https://github.com/monumental-archive/edtf#stability
//!
//! ```
//! use edtf_normalize::{Outcome, normalize};
//!
//! let Outcome::Normalized(n) = normalize("circa 1920") else {
//!     panic!()
//! };
//! assert_eq!(n.edtf, "1920~");
//!
//! // "12/04/1985" is DD/MM or MM/DD — the form gets both readings, not a guess.
//! assert!(matches!(normalize("12/04/1985"), Outcome::Ambiguous(_)));
//! ```

#![no_std]

extern crate alloc;
#[cfg(test)]
#[macro_use]
extern crate std;

use alloc::{string::String, vec::Vec};

use edtf_core::Edtf;

mod engine;
mod lexer;
#[cfg(test)]
pub mod outputs;
#[cfg(any(test, fuzzing))]
pub mod properties;
mod summary;
mod tables;

pub use summary::{InterpretationSummary, NoteSummary, Summary};

/// Which pattern-table set to match against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Language {
    /// English prose ("circa 1920", "19th century", "the 1980s").
    #[default]
    English,
    /// Russian prose ("около 1920 г.", "XIX век", "1980-е").
    Russian,
}

/// Resolution order for all-numeric dates where both readings are plausible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NumericOrder {
    /// `12/04/1985` reads as 12 April (DD/MM/YYYY).
    DayFirst,
    /// `12/04/1985` reads as December 4 (MM/DD/YYYY).
    MonthFirst,
}

/// Caller-supplied context. Everything is optional; the defaults never guess.
///
/// Start from `Options::default()` and set the fields that matter: more may
/// be added, so it cannot be written as a struct literal outside this crate.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct Options {
    /// Pattern-table language. Defaults to English.
    pub language: Language,
    /// Resolves the DD/MM vs MM/DD ambiguity (N5). Overrides any
    /// locale-implied order. `None` (default) reports both readings.
    pub numeric_order: Option<NumericOrder>,
    /// Century that resolves a bare decade (N6): with
    /// `Century::new(1900)`, "the 80s" reads as `198X`. `None` (default)
    /// reports the plausible readings.
    pub default_century: Option<Century>,
}

/// A century named by its first year: a multiple of 100 from 0 to 9900.
///
/// `1900` is the century 1900–1999. Only a first year constructs, so one
/// century has one spelling: `1950` is refused rather than read as `1900`
/// (N6). The two-digit ISO 8601-1 century (`19` for the 1900s) is not
/// used: it reads as "the 19th century", which is the 1800s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Century(u16);

impl Century {
    /// The century whose first year is `first_year`, or `None` unless
    /// `first_year` is a multiple of 100 in `0..=9900`.
    #[must_use = "a year that starts no century is told by the `None` alone"]
    pub const fn new(first_year: u16) -> Option<Self> {
        if first_year <= 9900 && first_year % 100 == 0 {
            Some(Self(first_year))
        } else {
            None
        }
    }

    /// The century's first year: `1900` for the 1900s.
    #[must_use = "this only reads the year, and has no other effect"]
    pub const fn first_year(self) -> u16 {
        self.0
    }
}

/// Why an output looks the way it does. Each variant cites the N-decision in
/// `docs/normalize-notes.md` that governs it, so a form can explain the
/// conversion to the person typing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Note {
    /// The input was already valid EDTF; only canonicalized.
    AlreadyValidEdtf,
    /// A part of a century (early, mid, late, a half or a quarter) mapped to
    /// the one-of set over the range of its years, `[1800..1829]` (N1).
    CenturyPart,
    /// A part word ("early", "end of", "first half") before a decade or a
    /// month, a third ("early") before a year, or a part of a century at the
    /// end of a range was dropped as false precision and recorded (N1).
    ModifierDropped,
    /// "19th century" → `18XX`: centuries run 1800–1899, and before year zero
    /// "2nd century BC" → `-01XX`, -0199 to -0100 (N2).
    CenturyMask,
    /// The 1st century BC holds year zero, which no digit mask covers: it is
    /// written as a one-of set over its years, `[-0099..0000]` (N2).
    BcCentury,
    /// BC year converted to astronomical numbering: year 0 exists, so
    /// 500 BC → `-0499` (N3).
    AstronomicalYear,
    /// "1914-18", "1904–5", "1999–00": the end year takes the start's leading
    /// digits, or is the next year where that opens a century (N4).
    ElidedEndYear,
    /// Numeric date order was provable from the input: a year-first layout,
    /// or a field whose value exceeds 12 in this date or in another of the
    /// same text, which has one order (N5).
    NumericUnambiguous,
    /// Numeric date order resolved by [`Options::numeric_order`] (N5).
    NumericResolvedByOption,
    /// Numeric date order implied by the language's convention (N5).
    NumericResolvedByLocale,
    /// Day and month were equal, so the order cannot matter (N5).
    NumericOrderIrrelevant,
    /// Both numeric orders are plausible; each is reported, applied to every
    /// all-numeric date of the text (N5).
    NumericOrderAmbiguous,
    /// A decade form with more than one reading ("1900s", "the 80s") (N6).
    DecadeAmbiguity,
    /// Bare decade resolved by [`Options::default_century`] (N6).
    DefaultCenturyApplied,
    /// The name of a season or another part of a year mapped to an ISO 8601-2
    /// sub-year grouping code (N7).
    SeasonCode,
    /// before/after rendered as a one-of set, `[..1916]` or `[1918..]`, or
    /// "until"/"since" as an open interval, `../X` or `X/..`; two bounds
    /// joined by "and" as the one-of set between them, `[1851..1859]`; or
    /// "every year up to" and "every year from … onwards" as a set of all its
    /// members, `{..1985}` or `{1985..}` (N8).
    BeforeAfter,
    /// A date with no year: the year is masked as `XXXX` (N9).
    MissingYearMasked,
    /// A whole-expression qualifier was distributed over both ends of an
    /// interval or of a span of years (N10).
    QualifierDistributed,
    /// "X or Y": one one-of set `[X,Y]`, or, when an alternative is an
    /// all-members set, each alternative reported instead of picking one
    /// (N14). "X, Y" with no word may be this set or [`Note::AndMembers`]'s.
    OrAlternatives,
    /// The number after a year is a month or an EDTF sub-year code, and a
    /// shortened end year too ("1914-21", "1911–12"); both readings reported
    /// (N13).
    SeasonRangeCollision,
    /// Century read from a Roman numeral, Cyrillic lookalike letters
    /// tolerated ("XIX век", "ХІХ век") (N15).
    RomanCentury,
    /// A bare decade tied to an explicit century ("60-е годы XIX века" →
    /// `186X`) (N6).
    DecadeOfCentury,
    /// A range endpoint or alternative without a year inherited the stated
    /// year beside it ("June-July 1940" → `1940-06/1940-07`) (N16).
    EndpointYearDistributed,
    /// "winter 1941-42" may be one winter across the turn of the year
    /// (`1941-24/1942-24`) or a season-to-year range (`1941-24/1942`), and a
    /// summer likewise; both readings reported (N17).
    CrossYearSeason,
    /// EDTF letters are read in either case or script and written as
    /// upper-case Latin ("198х" → `198X`) (N18).
    EdtfLettersNormalized,
    /// An item of a range or a list without an era took the one written
    /// once for all ("500-400 BC" → `-0499/-0399`, "500 or 490 BC" →
    /// `[-0499,-0489]`) (N20).
    EraDistributed,
    /// "X and Y", or "X, Y" with no word: one set of all its members, `{X,Y}`
    /// (N14).
    AndMembers,
}

impl Note {
    /// The N-decision in `docs/normalize-notes.md` this note cites, if any.
    #[must_use = "this only names the decision, and has no other effect"]
    pub const fn decision(self) -> Option<&'static str> {
        match self {
            Self::AlreadyValidEdtf => None,
            Self::CenturyPart | Self::ModifierDropped => Some("N1"),
            Self::CenturyMask | Self::BcCentury => Some("N2"),
            Self::AstronomicalYear => Some("N3"),
            Self::ElidedEndYear => Some("N4"),
            Self::NumericUnambiguous
            | Self::NumericResolvedByOption
            | Self::NumericResolvedByLocale
            | Self::NumericOrderIrrelevant
            | Self::NumericOrderAmbiguous => Some("N5"),
            Self::DecadeAmbiguity | Self::DefaultCenturyApplied | Self::DecadeOfCentury => {
                Some("N6")
            }
            Self::SeasonCode => Some("N7"),
            Self::BeforeAfter => Some("N8"),
            Self::MissingYearMasked => Some("N9"),
            Self::QualifierDistributed => Some("N10"),
            Self::SeasonRangeCollision => Some("N13"),
            Self::OrAlternatives | Self::AndMembers => Some("N14"),
            Self::RomanCentury => Some("N15"),
            Self::EndpointYearDistributed => Some("N16"),
            Self::CrossYearSeason => Some("N17"),
            Self::EdtfLettersNormalized => Some("N18"),
            Self::EraDistributed => Some("N20"),
        }
    }

    /// The note's name on the JSON surface, the code a caller matches on:
    /// the variant in camelCase, `"numericOrderAmbiguous"`.
    #[must_use = "this only names the note, and has no other effect"]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AlreadyValidEdtf => "alreadyValidEdtf",
            Self::CenturyPart => "centuryPart",
            Self::ModifierDropped => "modifierDropped",
            Self::CenturyMask => "centuryMask",
            Self::BcCentury => "bcCentury",
            Self::AstronomicalYear => "astronomicalYear",
            Self::ElidedEndYear => "elidedEndYear",
            Self::NumericUnambiguous => "numericUnambiguous",
            Self::NumericResolvedByOption => "numericResolvedByOption",
            Self::NumericResolvedByLocale => "numericResolvedByLocale",
            Self::NumericOrderIrrelevant => "numericOrderIrrelevant",
            Self::NumericOrderAmbiguous => "numericOrderAmbiguous",
            Self::DecadeAmbiguity => "decadeAmbiguity",
            Self::DefaultCenturyApplied => "defaultCenturyApplied",
            Self::SeasonCode => "seasonCode",
            Self::BeforeAfter => "beforeAfter",
            Self::MissingYearMasked => "missingYearMasked",
            Self::QualifierDistributed => "qualifierDistributed",
            Self::OrAlternatives => "orAlternatives",
            Self::AndMembers => "andMembers",
            Self::SeasonRangeCollision => "seasonRangeCollision",
            Self::RomanCentury => "romanCentury",
            Self::DecadeOfCentury => "decadeOfCentury",
            Self::EndpointYearDistributed => "endpointYearDistributed",
            Self::CrossYearSeason => "crossYearSeason",
            Self::EdtfLettersNormalized => "edtfLettersNormalized",
            Self::EraDistributed => "eraDistributed",
        }
    }

    /// A short human-readable explanation of the note, which any release may
    /// reword: match on [`Note::name`] instead.
    #[must_use = "this only lends the note's text: nothing is reported here"]
    pub const fn message(self) -> &'static str {
        match self {
            Self::AlreadyValidEdtf => "input was already valid EDTF; canonicalized",
            Self::CenturyPart => "part-of-century phrase mapped to the set of its years",
            Self::ModifierDropped => {
                "part word (early, mid, late, a half or a quarter) dropped: its precision would be false"
            }
            Self::CenturyMask => "Nth century runs (N-1)00 to (N-1)99, so it masks as (N-1)XX",
            Self::BcCentury => {
                "the 1st century BC holds year zero, which no mask covers; emitted as a set of its years"
            }
            Self::AstronomicalYear => "BC year converted to astronomical numbering (year 0 exists)",
            Self::ElidedEndYear => {
                "elided end year takes the start year's leading digits, or is the next year"
            }
            Self::NumericUnambiguous => {
                "field order provable from the input (year-first layout or a value over 12)"
            }
            Self::NumericResolvedByOption => "field order resolved by caller options",
            Self::NumericResolvedByLocale => "field order implied by the language's convention",
            Self::NumericOrderIrrelevant => "day and month are equal; order cannot matter",
            Self::NumericOrderAmbiguous => "day/month order unknowable from the input",
            Self::DecadeAmbiguity => "decade form has more than one plausible reading",
            Self::DefaultCenturyApplied => "bare decade resolved by the configured century",
            Self::SeasonCode => {
                "season or other part of a year mapped to ISO 8601-2 sub-year grouping code"
            }
            Self::BeforeAfter => "before/after expressed as a set; until/since as an open interval",
            Self::MissingYearMasked => "no year given; year masked as XXXX",
            Self::QualifierDistributed => "whole-expression qualifier applied to every dated end",
            Self::OrAlternatives => {
                "alternatives expressed as a set, or reported instead of picking one"
            }
            Self::AndMembers => "dates listed together expressed as a set of all of them",
            Self::SeasonRangeCollision => {
                "the number after the year is a month or sub-year code, and a plausible end year"
            }
            Self::RomanCentury => {
                "century read from a Roman numeral (Cyrillic lookalike letters tolerated)"
            }
            Self::DecadeOfCentury => "decade tied to the explicitly named century",
            Self::EndpointYearDistributed => {
                "endpoint or alternative without a year inherited the stated year beside it"
            }
            Self::CrossYearSeason => {
                "season-year-pair prose may name one boundary-spanning season or a range"
            }
            Self::EdtfLettersNormalized => {
                "EDTF letters read in either case or script; written as upper-case Latin"
            }
            Self::EraDistributed => {
                "era written once in a range or a list applied to each item without one"
            }
        }
    }
}

/// A successful, unambiguous normalization.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Normalized {
    /// The canonical EDTF string. Guaranteed to parse in [`edtf_core`].
    pub edtf: String,
    /// The parsed value behind [`Normalized::edtf`] (always
    /// `Edtf::parse(&edtf).unwrap()`).
    pub value: Edtf,
    /// Why the output looks the way it does.
    pub notes: Vec<Note>,
}

/// One plausible reading of an ambiguous input.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Interpretation {
    /// The canonical EDTF string for this reading.
    pub edtf: String,
    /// The parsed value behind [`Interpretation::edtf`].
    pub value: Edtf,
    /// Which reading this is ("day-month-year", "century (19XX)", …).
    pub reading: String,
    /// Why this reading exists.
    pub notes: Vec<Note>,
}

/// A set of plausible readings. Always at least two; the form should ask,
/// not pick.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Ambiguous {
    /// Every plausible reading, in table order.
    pub interpretations: Vec<Interpretation>,
}

/// Why a [`Outcome::NoMatch`] happened — the discriminator a bulk-import
/// triage step routes on (N11/N12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoMatchReason {
    /// The input is outside the pattern grammar (N11). Escalate to a human.
    OutOfGrammar,
    /// The input explicitly says there is no date ("unknown", "без даты")
    /// (N12). What that means — `XXXX`, an empty column, an error — is form
    /// policy.
    ExplicitNoDate,
    /// The prose matched, but every reading named an impossible or
    /// contradictory date (February 30, a reversed range, an impossible
    /// "or" alternative). A prose error: escalate, never guess (N14).
    ImpossibleDate,
    /// The prose matched, but its ambiguous parts combine into more than 64
    /// readings, too many to list for anyone to choose among (N19).
    TooManyReadings,
}

impl NoMatchReason {
    /// The N-decision in `docs/normalize-notes.md` this reason cites.
    #[must_use = "this only names the decision, and has no other effect"]
    pub const fn decision(self) -> &'static str {
        match self {
            Self::OutOfGrammar => "N11",
            Self::ExplicitNoDate => "N12",
            Self::ImpossibleDate => "N14",
            Self::TooManyReadings => "N19",
        }
    }

    /// The reason's name on the JSON surface: `"outOfGrammar"`,
    /// `"explicitNoDate"`, `"impossibleDate"` or `"tooManyReadings"`.
    #[must_use = "this only names the reason, and has no other effect"]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OutOfGrammar => "outOfGrammar",
            Self::ExplicitNoDate => "explicitNoDate",
            Self::ImpossibleDate => "impossibleDate",
            Self::TooManyReadings => "tooManyReadings",
        }
    }
}

/// The honest return type: a match, several readings, or nothing — never a
/// silent guess.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "an input gives one answer, several or none, and no fourth case exists; a non_exhaustive here would make every caller write a catch-all arm, the silent guess this type refuses"
)]
#[expect(
    clippy::large_enum_variant,
    reason = "`Normalized` is the ordinary answer, and an outcome is returned once and matched, never kept in bulk: a Box would add an allocation to the common case and change every caller's match"
)]
pub enum Outcome {
    /// One deterministic answer.
    Normalized(Normalized),
    /// More than one plausible reading; the caller decides.
    Ambiguous(Ambiguous),
    /// No answer, with the reason a triage step needs — this crate will not
    /// guess.
    NoMatch {
        /// Why nothing was produced.
        reason: NoMatchReason,
    },
}

/// Normalize English date prose with default options.
#[must_use = "the input stays as it is: its readings, or the refusal, are in the outcome alone"]
pub fn normalize(input: &str) -> Outcome {
    engine::run(input, Options::default())
}

/// Normalize with explicit [`Options`] (language, numeric order, default
/// century).
#[must_use = "the input stays as it is: its readings, or the refusal, are in the outcome alone"]
pub fn normalize_with(input: &str, options: Options) -> Outcome {
    engine::run(input, options)
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format};

    use super::Note;

    // Every variant, and a match that stops compiling if one is added without
    // extending this list — the guard that keeps the metadata assertions below
    // exhaustive rather than drifting.
    const ALL_NOTES: &[Note] = &[
        Note::AlreadyValidEdtf,
        Note::CenturyPart,
        Note::ModifierDropped,
        Note::CenturyMask,
        Note::BcCentury,
        Note::AstronomicalYear,
        Note::ElidedEndYear,
        Note::NumericUnambiguous,
        Note::NumericResolvedByOption,
        Note::NumericResolvedByLocale,
        Note::NumericOrderIrrelevant,
        Note::NumericOrderAmbiguous,
        Note::DecadeAmbiguity,
        Note::DefaultCenturyApplied,
        Note::SeasonCode,
        Note::BeforeAfter,
        Note::MissingYearMasked,
        Note::QualifierDistributed,
        Note::OrAlternatives,
        Note::AndMembers,
        Note::SeasonRangeCollision,
        Note::RomanCentury,
        Note::DecadeOfCentury,
        Note::EndpointYearDistributed,
        Note::CrossYearSeason,
        Note::EdtfLettersNormalized,
        Note::EraDistributed,
    ];

    const fn _every_note_is_listed(note: Note) {
        match note {
            Note::AlreadyValidEdtf
            | Note::CenturyPart
            | Note::ModifierDropped
            | Note::CenturyMask
            | Note::BcCentury
            | Note::AstronomicalYear
            | Note::ElidedEndYear
            | Note::NumericUnambiguous
            | Note::NumericResolvedByOption
            | Note::NumericResolvedByLocale
            | Note::NumericOrderIrrelevant
            | Note::NumericOrderAmbiguous
            | Note::DecadeAmbiguity
            | Note::DefaultCenturyApplied
            | Note::SeasonCode
            | Note::BeforeAfter
            | Note::MissingYearMasked
            | Note::QualifierDistributed
            | Note::OrAlternatives
            | Note::AndMembers
            | Note::SeasonRangeCollision
            | Note::RomanCentury
            | Note::DecadeOfCentury
            | Note::EndpointYearDistributed
            | Note::CrossYearSeason
            | Note::EdtfLettersNormalized
            | Note::EraDistributed => {}
        }
    }

    #[test]
    fn every_note_name_is_distinct_and_its_variant_in_camel_case() {
        let mut names = BTreeSet::new();
        for &note in ALL_NOTES {
            let name = note.name();
            let (initial, rest) = name.split_at(1);
            assert_eq!(
                format!("{}{rest}", initial.to_ascii_uppercase()),
                format!("{note:?}")
            );
            assert!(names.insert(name), "{note:?} shares its name");
        }
    }

    // Every note's metadata is held against the decision register itself: a
    // cited decision must exist as a numbered entry in normalize-notes.md, so
    // renumbering or deleting a decision without updating the code fails here
    // rather than shipping a citation to nowhere.
    #[test]
    fn note_metadata_is_complete_and_cites_real_decisions() {
        let register = include_str!("../../../docs/normalize-notes.md");

        let mut messages = BTreeSet::new();
        for &note in ALL_NOTES {
            let message = note.message();
            assert!(!message.is_empty(), "{note:?} has an empty message");
            assert!(
                messages.insert(message),
                "{note:?} shares its message with another note"
            );

            if let Some(decision) = note.decision() {
                assert!(
                    register.contains(&format!("**{decision} ")),
                    "{note:?} cites {decision}, which has no entry in normalize-notes.md"
                );
            }
        }
    }
}

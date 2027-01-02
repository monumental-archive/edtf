// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! EDTF (Extended Date/Time Format, ISO 8601-2:2019 Annex A) parsing,
//! validation, level classification, calendar bounds, three-valued temporal
//! relations, value enumeration, and canonical formatting — conformance
//! levels 0–2, complete.
//!
//! `#![no_std]` (requires `alloc`), zero runtime dependencies; JSON support
//! behind the optional `serde` feature.
//!
//! ```
//! use edtf_core::{Bound, Edtf};
//!
//! assert!(edtf_core::is_valid("1985-04-12")); // level 0
//! assert!(edtf_core::is_valid("2004-06~-11")); // level 2 group qualification
//! assert!(!edtf_core::is_valid("1985-02-30")); // no such calendar day
//!
//! let d = Edtf::parse("1985-04-12?").unwrap();
//! assert_eq!(d.level(), 1);
//! assert!(d.is_uncertain());
//!
//! // A text can be at a higher level than the value it denotes:
//! assert_eq!(edtf_core::level("?1985"), Some(2));
//! assert_eq!(Edtf::parse("?1985").unwrap().level(), 1); // `1985?`
//!
//! // Every expression maps to earliest/latest calendar-day bounds:
//! let decade = Edtf::parse("156X").unwrap().bounds();
//! assert_eq!(
//!     format!(
//!         "{}",
//!         match decade.earliest {
//!             Bound::Date(d) => d,
//!             _ => panic!(),
//!         }
//!     ),
//!     "1560-01-01"
//! );
//! assert_eq!(
//!     format!(
//!         "{}",
//!         match decade.latest {
//!             Bound::Date(d) => d,
//!             _ => panic!(),
//!         }
//!     ),
//!     "1569-12-31"
//! );
//!
//! // Display renders the canonical (spec-preferred) form:
//! let messy = Edtf::parse("?2004-?06-?11").unwrap();
//! assert_eq!(messy.to_string(), "2004-06-11?");
//!
//! // Three-valued comparison under uncertainty (see docs/spec-notes.md D23):
//! use edtf_core::Relation;
//! let a = Edtf::parse("1985~").unwrap();
//! let b = Edtf::parse("199X").unwrap();
//! assert_eq!(a.relation(&b).definite(), Some(Relation::Before));
//!
//! // Enumerate the values an expression denotes (see D24-D29):
//! let set = Edtf::parse("{1667,1668,1670..1672}").unwrap();
//! let years: Vec<String> = set.values().unwrap().map(|v| v.to_string()).collect();
//! assert_eq!(years, ["1667", "1668", "1670", "1671", "1672"]);
//! ```
//!
//! The grammar and every validation decision are documented with ISO section
//! citations in `docs/spec-notes.md` at the repository root.
//!
//! What a function returns for an input an earlier release accepted is
//! public API: changing one is a major version ([Stability]).
//!
//! [Stability]: https://github.com/monumental-archive/edtf#stability
#![no_std]

extern crate alloc;

mod bounds;
mod display;
mod enumerate;
mod parser;
#[cfg(any(test, fuzzing))]
pub mod properties;
mod relation;
mod summary;
mod types;

pub use bounds::{Bound, BoundDate, Bounds};
pub use enumerate::{Unenumerable, Values};
pub use relation::{Modality, Relation, Relations};
pub use summary::Summary;
pub use types::{
    Date, DateField, DateTime, Edtf, Interval, IntervalEndpoint, ParseError, Precision, Qualifier,
    Range, RangeItem, RangeOperand, RangeSpan, Set, SetElement, SetKind, Time, TimeShift,
    ValueError, Year, YearKind,
};

/// Returns true if `input` is a valid EDTF string (levels 0–2).
#[must_use = "a string that is not EDTF is told by the `false` alone: nothing panics"]
pub fn is_valid(input: &str) -> bool {
    Edtf::parse(input).is_ok()
}

/// The level of the text `input` (0, 1 or 2), or `None` if it is not valid
/// EDTF: the highest level ISO 8601-2:2019 Annex A gives among the features
/// the text uses, as written.
///
/// A system that supports this level reads the text. The value of the text
/// can be at a lower level, that of its canonical form: [`Edtf::level`]
/// answers for the value. The two differ where a text qualifies in parts
/// what it could qualify as a whole (`?1985` is level 2, and its value, whose
/// canonical form is `1985?`, level 1), and where it writes with a letter a
/// year that four digits can (`Y1985` is level 1, and its value level 0).
#[must_use = "the parsed value is not kept: only the text's level, or that it has none, is returned"]
pub fn level(input: &str) -> Option<u8> {
    parser::parse(input).ok().map(|read| read.level)
}

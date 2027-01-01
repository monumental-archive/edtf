// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The comparison of `edtf-core` with the reference reader
//! (`edtf_oracle`), and the places where the parser is known to depart from
//! the text of ISO 8601.
//!
//! The list can only shrink: `tests/iso.rs` is red on an entry whose witness
//! the parser and the reader agree on, so the change that removes a
//! departure removes its entry. That test and the `roundtrip` fuzz target
//! each include this module, and both compare through [`observe`].

use edtf_core::{Edtf, level};
use edtf_oracle::{Accepted, Observation, Reading, Rule, grammar, read};

/// What the parser answers for a text a departure marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Instead {
    /// The parser refuses the text.
    Refused,
    /// The parser's level of the text, and of its value.
    Level(u8),
    /// The parser's level of the text is the level of its value.
    LevelOfTheValue,
}

/// A place where the parser departs from the standard.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Departure {
    /// The rules whose use marks a text.
    pub rules: &'static [&'static Rule],
    /// Which texts read by one of those rules are marked.
    pub marks: fn(&str) -> bool,
    /// What the parser answers for a marked text.
    pub instead: Instead,
    /// The issue that removes the departure.
    pub issue: &'static str,
    /// A text the parser and the reader disagree on.
    pub witness: &'static str,
}

/// Every known departure.
pub const DEPARTURES: [Departure; 5] = [
    // A.6.5 with 6.3: a range that stands alone.
    Departure {
        rules: &[&grammar::RANGES],
        marks: every_text,
        instead: Instead::Refused,
        issue: "monumental-archive/edtf#625",
        witness: "..1984",
    },
    // 6.1 and 6.2 with 8601-1 3.1.3.1: a member that is no date.
    Departure {
        rules: &[&grammar::DATE_AND_TIME_MEMBER, &grammar::INTERVAL_MEMBER],
        marks: every_text,
        instead: Instead::Refused,
        issue: "monumental-archive/edtf#626",
        witness: "{1985/1990,2000}",
    },
    // 8601-1 4.3.13: a shift of more than fourteen hours.
    Departure {
        rules: &[&grammar::SHIFT, &grammar::HOUR_SHIFT],
        marks: is_beyond_fourteen_hours,
        instead: Instead::Refused,
        issue: "monumental-archive/edtf#627",
        witness: "1985-04-12T23:20:30+15:00",
    },
    // A.5.6 with 10.3.2: unspecified digits in an interval's end.
    Departure {
        rules: &[&grammar::UNSPECIFIED_ENDPOINT],
        marks: every_text,
        instead: Instead::Level(2),
        issue: "monumental-archive/edtf#628",
        witness: "2004-06-XX/2004-07-03",
    },
    // A.6.6 with 8.4.4 and 8.4.5: a text qualified in parts whose value is
    // qualified as a whole.
    Departure {
        rules: &[
            &grammar::INDIVIDUAL,
            &grammar::YEAR_GROUP,
            &grammar::MONTH_GROUP,
        ],
        marks: every_text,
        instead: Instead::LevelOfTheValue,
        issue: "monumental-archive/edtf#629",
        witness: "?1985",
    },
];

/// Every text a departure's rules read is marked.
const fn every_text(_read: &str) -> bool {
    true
}

/// Whether a shift, sign first, is of more than fourteen hours.
fn is_beyond_fourteen_hours(shift: &str) -> bool {
    shift.get(1..).is_some_and(|size| size > "14:00")
}

/// Whether `departure` marks the text `reading` is of.
fn is_marked(reading: &Reading<'_>, departure: &Departure) -> bool {
    departure
        .rules
        .iter()
        .flat_map(|rule| reading.read_by(rule))
        .any(departure.marks)
}

/// The level a parser with these `departures` gives `text`; `None` is a
/// refusal. `value_level` is that of its value, where the parser accepts it.
fn expected(text: &str, departures: &[Departure], value_level: Option<u8>) -> Option<u8> {
    let reading = read(text)?;
    departures
        .iter()
        .filter(|departure| is_marked(&reading, departure))
        .try_fold(reading.level(), |level, departure| {
            match departure.instead {
                Instead::Refused => None,
                Instead::Level(instead) => Some(instead),
                Instead::LevelOfTheValue => Some(value_level.unwrap_or(level)),
            }
        })
}

/// What `edtf-core` answers for `text`, and what the reader answers for it
/// where the parser departs as `departures` say.
#[must_use = "an observation asserts nothing until `edtf_oracle::compare` is given it"]
pub fn observe<'text>(text: &'text str, departures: &[Departure]) -> Observation<'text> {
    let parsed = Edtf::parse(text)
        .ok()
        .zip(level(text))
        .map(|(value, level)| {
            let canonical = value.to_string();
            Accepted {
                level,
                expected_value_level: expected(&canonical, departures, None),
                canonical,
                value_level: value.level(),
            }
        });
    let value_level = parsed
        .as_ref()
        .and_then(|accepted| accepted.expected_value_level);
    Observation {
        text,
        expected: expected(text, departures, value_level),
        parsed,
    }
}

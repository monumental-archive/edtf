// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Canonical formatting tests: exact renderings plus the round-trip
//! property over every valid string in both fixture corpora, and the
//! preferred writing (ISO 8601-2 8.2.4) of every meaning a date can have.

#[path = "support/corpus.rs"]
pub mod corpus;

use corpus::{cases, fixture, text};
use edtf_core::{Edtf, ParseError, level};

/// The canonical form of `input`.
///
/// # Errors
///
/// `input` is not EDTF.
fn canon(input: &str) -> Result<String, ParseError> {
    Edtf::parse(input).map(|value| value.to_string())
}

#[test]
fn canonical_forms_stay_canonical() {
    // Already-preferred spellings render unchanged.
    for canonical in [
        "1985-04-12",
        "1985-04",
        "1985",
        "-1985",
        "Y170000002",
        "Y-17E7",
        "1950S2",
        "2001-21",
        "1985-04-12?",
        "1985~",
        "1985%",
        "2004-06~-11",
        "2004?-06-11",
        "2004-%06-11",
        "1985-04-XX",
        "156X-12-25",
        "1985-04-12T23:20:30Z",
        "1985-04-12T23:20:30+04:30",
        "1985-04-12T23:20:30+04",
        "1985-04-12/..",
        "../1985-04-12",
        "1986-04/",
        "/1985",
        "..2004-06-01/2004-06-20..",
        "{1960,1961-12}",
        "[1667,1760-12]",
        "[..1984]",
        "{1667,1668,1670..1672}",
        "[1800~..1829~]",
        "[2001-21..2002-04-12T23:20:30Z]",
    ] {
        assert_eq!(
            canon(canonical).as_deref(),
            Ok(canonical),
            "canonical form should be stable"
        );
    }
}

#[test]
fn preferred_form_normalization() {
    // ISO 8601-2 §8.2.4: complete > group > individual, no redundancy.
    assert_eq!(canon("?2004-?06-?11").as_deref(), Ok("2004-06-11?"));
    assert_eq!(canon("?2004-?06-11").as_deref(), Ok("2004-06?-11"));
    assert_eq!(canon("2004-06-11%").as_deref(), Ok("2004-06-11%"));
    // Group beats individual (8.2.4 Ex.2): year-only qual renders as `2004?-…`.
    assert_eq!(canon("?2004-06-~11").as_deref(), Ok("2004?-06-~11"));
    assert_eq!(canon("2004?-06-?11").as_deref(), Ok("2004?-06-?11")); // gap prevents grouping
}

/// What may stand in one place a qualifier can take.
const MARKS: [&str; 4] = ["", "?", "~", "%"];

/// The marks of one writing: to the left and to the right of each component.
type Marks = Vec<[&'static str; 2]>;

/// Every way to mark a date of `count` components (8.2), whatever it means.
fn markings(count: usize) -> Vec<Marks> {
    (0..count).fold(vec![Marks::new()], |shorter, _| {
        shorter
            .iter()
            .flat_map(|marks| {
                MARKS.iter().flat_map(move |&left| {
                    MARKS
                        .iter()
                        .map(move |&right| [marks.as_slice(), &[[left, right]]].concat())
                })
            })
            .collect()
    })
}

/// Where a writing stands in the order of spec-notes section 4.5: its
/// qualifiers, the individual ones, the group ones, and the properties they
/// all say. The right of the last component is complete, and no group.
fn rank(marks: &Marks) -> (usize, usize, usize, usize) {
    let placed = |mark: &&str| !mark.is_empty();
    let earlier = marks.split_last().map_or(&[][..], |(_, earlier)| earlier);
    (
        marks.iter().flatten().copied().filter(placed).count(),
        marks.iter().map(|&[left, _]| left).filter(placed).count(),
        earlier
            .iter()
            .map(|&[_, right]| right)
            .filter(placed)
            .count(),
        marks
            .iter()
            .flatten()
            .map(|&mark| if mark == "%" { 2 } else { mark.len() })
            .sum(),
    )
}

#[test]
fn every_meaning_has_one_preferred_writing() {
    for (components, meanings) in [
        (&["2004"][..], 4),
        (&["2004", "06"], 16),
        (&["2004", "21"], 16),
        (&["2004", "06", "11"], 64),
    ] {
        let mut writings: Vec<_> = markings(components.len())
            .iter()
            .map(|marks| {
                let writing = components
                    .iter()
                    .zip(marks)
                    .map(|(digits, [left, right])| format!("{left}{digits}{right}"))
                    .collect::<Vec<_>>()
                    .join("-");
                let canonical = canon(&writing).expect("every writing is EDTF");
                (canonical, rank(marks), writing)
            })
            .collect();
        writings.sort();
        // Two writings of one meaning print alike, so each meaning is one
        // chunk, in the order of its writings.
        let chunks = writings.chunk_by(|(left, ..), (right, ..)| left == right);
        assert_eq!(chunks.clone().count(), meanings, "of {components:?}");
        for chunk in chunks {
            let mut in_order = chunk.iter();
            let (canonical, best, first) = in_order.next().expect("a chunk holds a writing");
            assert_eq!(first, canonical, "the first writing is the canonical form");
            let next = in_order.next().map(|(_, rank, _)| rank);
            assert_ne!(next, Some(best), "{canonical:?} is not first alone");
        }
    }
}

#[test]
fn canonical_form_is_the_preferred_writing() {
    // Each meaning written with a qualifier for each component, and the one
    // writing 8.2.4 prefers for it.
    for (individual, preferred) in [
        ("%2004-~06-~11", "2004?-06-11~"),
        ("%2004-~06-11", "2004?-06~-11"),
        ("?2004-06-~11", "2004?-06-~11"),
        ("%2004-%06-?11", "2004-06~-11?"),
        ("%2004-?06-%11", "2004~-06-~11?"),
        ("2004-%06-%11", "2004-%06-%11"),
    ] {
        // A date is written the same way wherever it stands.
        for [before, after] in [
            ["", ""],
            ["", "/.."],
            ["2003/", ""],
            ["{2003,", "}"],
            ["[..", "]"],
            ["..", ",2005.."],
        ] {
            let expected = format!("{before}{preferred}{after}");
            for date in [individual, preferred] {
                assert_eq!(
                    canon(&format!("{before}{date}{after}")).as_deref(),
                    Ok(expected.as_str())
                );
            }
        }
    }
}

#[test]
fn roundtrip_all_fixture_strings() {
    let corpus =
        fixture("legacy/edtf-conformance-corpus.json").expect("the conformance corpus reads");
    for section in ["level0", "level1", "level2"] {
        for case in cases(&corpus, section).expect("section is an array") {
            let edtf = text(case, "edtf").expect("edtf field");
            let parsed = Edtf::parse(edtf).expect("a valid corpus case parses");
            let rendered = parsed.to_string();
            let reparsed = Edtf::parse(&rendered);
            assert_eq!(
                level(&rendered),
                Some(parsed.level()),
                "the canonical form {rendered:?} of {edtf:?} is at its value's level"
            );
            assert_eq!(
                reparsed,
                Ok(parsed),
                "round-trip must preserve semantics for {edtf:?} (rendered {rendered:?})"
            );
        }
    }
}

#[test]
fn qualifier_groups_and_hour_only_shifts() {
    // Year and month share '?': one group marker, the day stays quiet.
    assert_eq!(canon("?2004-?06-11").as_deref(), Ok("2004-06?-11"));
    // Hour-only shifts stay hour-only; minuted shifts keep their minutes.
    assert_eq!(
        canon("1985-04-12T23:20:30+05").as_deref(),
        Ok("1985-04-12T23:20:30+05")
    );
    assert_eq!(
        canon("1985-04-12T23:20:30+05:30").as_deref(),
        Ok("1985-04-12T23:20:30+05:30")
    );
}

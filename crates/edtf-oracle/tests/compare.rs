// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Each thing the comparison asserts is broken once, and is what it names.

use edtf_oracle::{Accepted, Observation, check, compare};

/// A parser and a reader that agree on `?1985`.
fn agreed() -> Observation<'static> {
    Observation {
        text: "?1985",
        expected: Some(2),
        parsed: Some(accepted()),
    }
}

/// What that parser answered.
fn accepted() -> Accepted {
    Accepted {
        level: 2,
        canonical: String::from("1985?"),
        value_level: 1,
        expected_value_level: Some(1),
    }
}

/// Assert the comparison is red, in these words.
fn assert_finding(seen: &Observation<'_>, finding: &str) {
    assert_eq!(compare(seen), Err(String::from(finding)), "the finding");
}

#[test]
fn a_parser_that_agrees_is_green() {
    assert_eq!(compare(&agreed()), Ok(()));
    let refused = Observation {
        text: "1985-13",
        expected: None,
        parsed: None,
    };
    assert_eq!(compare(&refused), Ok(()));
    check(&agreed());
}

#[test]
fn a_text_only_the_reader_accepts_is_named() {
    assert_finding(
        &Observation {
            parsed: None,
            ..agreed()
        },
        "the parser refuses \"?1985\", which Annex A reads at level 2",
    );
}

#[test]
fn a_text_only_the_parser_accepts_is_named() {
    assert_finding(
        &Observation {
            expected: None,
            ..agreed()
        },
        "the parser accepts \"?1985\", which Annex A does not read",
    );
}

#[test]
fn another_level_of_the_text_is_named() {
    assert_finding(
        &Observation {
            parsed: Some(Accepted {
                level: 1,
                ..accepted()
            }),
            ..agreed()
        },
        "the parser gives \"?1985\" level 1, and Annex A level 2",
    );
}

#[test]
fn another_level_of_the_value_is_named() {
    for (expected, shown) in [(Some(0), "Some(0)"), (None, "None")] {
        assert_finding(
            &Observation {
                parsed: Some(Accepted {
                    expected_value_level: expected,
                    ..accepted()
                }),
                ..agreed()
            },
            &format!(
                "the parser gives the value of \"?1985\" level 1, and Annex A gives its canonical form \"1985?\" level {shown}"
            ),
        );
    }
}

#[test]
#[should_panic(expected = "the parser refuses \"?1985\"")]
fn a_disagreement_panics_where_an_engine_asks_for_one() {
    check(&Observation {
        parsed: None,
        ..agreed()
    });
}

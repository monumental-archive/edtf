// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Assertions on a whole normaliser outcome, under any options.

use edtf_core::Edtf;
use edtf_normalize::{Options, Outcome, normalize_with};

/// Assert that `input` has the one reading `expected`, text and value.
#[track_caller]
pub(crate) fn assert_normalized(input: &str, opts: Options, expected: &str) {
    let outcome = normalize_with(input, opts);
    assert!(
        matches!(&outcome, Outcome::Normalized(n)
            if n.edtf == expected && Edtf::parse(expected).as_ref() == Ok(&n.value)),
        "expected Normalized({expected:?}) for {input:?}, got {outcome:?}"
    );
}

/// Assert that `input` offers exactly these readings, text and value, in
/// order.
#[track_caller]
pub(crate) fn assert_ambiguous(input: &str, opts: Options, expected: &[&str]) {
    let outcome = normalize_with(input, opts);
    let values: Result<Vec<Edtf>, _> = expected.iter().map(|text| Edtf::parse(text)).collect();
    assert!(
        matches!(&outcome, Outcome::Ambiguous(offered)
        if offered.interpretations.iter().map(|i| i.edtf.as_str()).eq(expected.iter().copied())
            && values.is_ok_and(|parsed| {
                offered.interpretations.iter().map(|i| &i.value).eq(&parsed)
            })),
        "expected Ambiguous({expected:?}) for {input:?}, got {outcome:?}"
    );
}

/// Assert that `input` is refused, whatever the reason.
#[track_caller]
pub(crate) fn assert_no_match(input: &str, opts: Options) {
    let outcome = normalize_with(input, opts);
    assert!(
        matches!(outcome, Outcome::NoMatch { reason: _ }),
        "expected NoMatch for {input:?}, got {outcome:?}"
    );
}

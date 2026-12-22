// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Assertions under the default options: English, nothing else resolved.

use edtf_normalize::Options;

use crate::outcome::{assert_ambiguous, assert_no_match};

/// Assert that `input` offers exactly these readings, in order.
#[track_caller]
pub(crate) fn ambiguous(input: &str, expected: &[&str]) {
    assert_ambiguous(input, Options::default(), expected);
}

/// Assert that `input` is refused, whatever the reason.
#[track_caller]
pub(crate) fn no_match(input: &str) {
    assert_no_match(input, Options::default());
}

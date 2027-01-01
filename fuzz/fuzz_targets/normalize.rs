// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Coverage-guided drive of the normaliser's properties
//! (`edtf_normalize::properties`).
//!
//! The input is the options a caller gives (the language, the numeric order
//! and the default century) and a text, in the form `normalize_input`
//! defines. Every rule here runs once, under those options. The text's
//! readings must be honest (rule 9). It is also split at its first newline
//! into A and B, and the composition rules run on them: range forms agree
//! (1), "A or B" composes (2), before and after compose (3), every emitted
//! string re-reads as itself (5), and the alternatives of "A or B" share a
//! stated year (11). The rules live in the crate; this target only feeds
//! them.

#![no_main]

#[path = "../../crates/edtf-core/tests/support/normalize_input.rs"]
pub mod normalize_input;
#[path = "../../crates/edtf-core/tests/support/normalize_options.rs"]
pub mod normalize_options;

use edtf_normalize::properties::{
    check_honest, check_idempotent, check_open_composes, check_or_composes,
    check_range_forms_agree, check_shared_year, named_options, observe_honest, observe_open,
    observe_or, observe_range_forms, observe_reread, observe_shared_year,
};
use libfuzzer_sys::arbitrary;
use normalize_input::Input;

libfuzzer_sys::fuzz_target!(|input: Input<'_>| {
    let Some(options) = named_options(input.language, input.numeric_order, input.default_century)
    else {
        return;
    };
    check_honest(&observe_honest(input.text, options));
    let Some((left, right)) = input.text.split_once('\n') else {
        return;
    };
    if let Some(forms) = observe_range_forms(left, right, options) {
        check_range_forms_agree(&forms);
    }
    if let Some(observation) = observe_or(left, right, options) {
        check_or_composes(&observation);
    }
    if let Some(observation) = observe_shared_year(left, right, options) {
        check_shared_year(&observation);
    }
    for side in [left, right] {
        if let Some(observation) = observe_open(side, options) {
            check_open_composes(&observation);
        }
        check_idempotent(&observe_reread(side, options));
    }
});

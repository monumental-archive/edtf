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

use edtf_normalize::{
    Century, Language, NumericOrder, Options,
    properties::{
        caller_options, check_honest, check_idempotent, check_open_composes, check_or_composes,
        check_range_forms_agree, check_shared_year, observe_honest, observe_open, observe_or,
        observe_range_forms, observe_reread, observe_shared_year,
    },
};
use libfuzzer_sys::arbitrary;
use normalize_input::Input;

/// The options of an input, as the normaliser takes them.
fn options(input: &Input<'_>) -> Options {
    let language = match input.language {
        normalize_input::Language::English => Language::English,
        normalize_input::Language::Russian => Language::Russian,
    };
    let numeric_order = input.numeric_order.map(|order| match order {
        normalize_input::NumericOrder::DayFirst => NumericOrder::DayFirst,
        normalize_input::NumericOrder::MonthFirst => NumericOrder::MonthFirst,
    });
    let default_century = input.default_century.and_then(Century::new);
    caller_options(language, numeric_order, default_century)
}

libfuzzer_sys::fuzz_target!(|input: Input<'_>| {
    let options = options(&input);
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

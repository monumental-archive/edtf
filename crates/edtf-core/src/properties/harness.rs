// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The deterministic string engine: the parser must never panic on any
//! input, and every input is held to the rules in `properties`.
//!
//! Uses a fixed-seed xorshift generator so failures are reproducible; no
//! nightly toolchain or external fuzzer needed, so this guards every CI run.
//! Iteration counts scale up under `--release` (and via `EDTF_FUZZ_ITERS`).

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

extern crate std;

use alloc::vec::Vec;
use core::str::from_utf8;
use std::env;

use super::{
    check_letters, check_qualification, check_text, check_value, check_whitespace, observe_letters,
    observe_qualification, observe_text, observe_value, observe_whitespace,
};
use crate::Edtf;

/// A fixed-seed generator, so a failure reproduces.
struct Rng(u64);

impl Rng {
    const fn next(&mut self) -> u64 {
        // xorshift64* — plenty for fuzzing, fully deterministic.
        let mut x = self.0;
        x ^= x >> 12_u32;
        x ^= x << 25_u32;
        x ^= x >> 27_u32;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `limit`, which is not 0.
    #[expect(
        clippy::arithmetic_side_effects,
        clippy::integer_division_remainder_used,
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "no caller passes 0, and a remainder of a usize limit fits usize"
    )]
    const fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    /// One of `options`; `None` only when there are none.
    fn pick<T>(&mut self, options: &[T]) -> Option<T>
    where
        T: Copy,
    {
        options.get(self.below(options.len())).copied()
    }
}

fn iterations(default: usize) -> usize {
    let asked = env::var("EDTF_FUZZ_ITERS")
        .ok()
        .and_then(|text| text.parse().ok());
    asked.unwrap_or_else(|| {
        if cfg!(debug_assertions) {
            default
        } else {
            default.saturating_mul(10)
        }
    })
}

/// Characters that actually appear in the EDTF grammar, so random inputs
/// exercise deep parser paths instead of failing on byte one.
const ALPHABET: &[u8] = b"0123456789XYESTZ?~%-+:./,{}[]";

/// Hold one input string to every rule a string can be held to: the text
/// rule, and, when it is accepted, the value, letters, whitespace and (for
/// a date) qualification rules.
fn check(input: &str) {
    let text = observe_text(input);
    check_text(&text);
    if let Ok(value) = text.parsed.as_ref() {
        check_value(&observe_value(value, VALUES_CHECKED));
        check_letters(&observe_letters(input));
        check_whitespace(&observe_whitespace(input));
        if let &Edtf::Date(date) = value {
            check_qualification(&observe_qualification(date));
        }
    }
}

/// How much of an enumeration each accepted input checks.
const VALUES_CHECKED: usize = 64;

#[test]
fn random_grammar_soup_never_panics() {
    let mut rng = Rng(0x0EDF_0EDF_0EDF_0EDF);
    let mut buf = Vec::new();
    for _ in 0..iterations(200_000) {
        buf.clear();
        let len = rng.below(24) + 1;
        for _ in 0..len {
            buf.push(rng.pick(ALPHABET).expect("the alphabet has letters"));
        }
        check(from_utf8(&buf).expect("alphabet is ASCII"));
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng(0xBA_D5EE_DBAD_5EED);
    let mut buf = Vec::new();
    for _ in 0..iterations(50_000) {
        buf.clear();
        let len = rng.below(32);
        for _ in 0..len {
            let [byte, ..] = rng.next().to_le_bytes();
            buf.push(byte);
        }
        if let Ok(input) = from_utf8(&buf) {
            check(input);
        }
    }
}

/// The edges of D30's one supported year range, through the harness's check.
///
/// Whatever side of the line each lands on, an accepted one keeps the bound
/// promise. Before D30, `Y1E19` was accepted with unknown bounds.
#[test]
fn year_range_edges_keep_the_bound_promise() {
    for input in [
        "Y999999999999999999",
        "Y-999999999999999999",
        "Y9E17",
        "Y9E17S1",
        "Y1E18",
        "Y1E19",
        "Y9E18S1",
        "Y1E30/1985",
        "[Y1E19,1985]",
        "{Y1E19..Y1E19}",
        "Y9E17/..",
        "/Y9E17",
    ] {
        check(input);
    }
}

#[test]
fn mutated_valid_inputs_never_panic() {
    let seeds: &[&str] = &[
        "1985-04-12",
        "2004-06~-11",
        "?2004-06-~11",
        "Y3388E2S3",
        "156X-12-25",
        "1985-04-12T23:20:30+04:30",
        "..2004-06-01/2004-06-20..",
        "{..1983-12-31,1984-10-10..1984-11-01,1984-11-05..}",
        "[1667,1760-12]",
        "1985-04-12~/",
        "2001-24",
        "X*", // near-miss of explicit-form syntax
    ];
    let mut rng = Rng(0xC0FF_EE00_C0FF_EE00);
    for _ in 0..iterations(20_000) {
        let seed = rng.pick(seeds).expect("there are seeds");
        let mut bytes = seed.as_bytes().to_vec();
        for _ in 0..=rng.below(3) {
            match rng.below(3) {
                0 if !bytes.is_empty() => {
                    // replace
                    let i = rng.below(bytes.len());
                    let letter = rng.pick(ALPHABET).expect("the alphabet has letters");
                    *bytes.get_mut(i).expect("i is below the length") = letter;
                }
                1 => {
                    // insert
                    let i = rng.below(bytes.len() + 1);
                    bytes.insert(i, rng.pick(ALPHABET).expect("the alphabet has letters"));
                }
                _ if !bytes.is_empty() => {
                    // delete
                    let i = rng.below(bytes.len());
                    bytes.remove(i);
                }
                _ => {}
            }
        }
        if let Ok(input) = from_utf8(&bytes) {
            check(input);
        }
    }
}

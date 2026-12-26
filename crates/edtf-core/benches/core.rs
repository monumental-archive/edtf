// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Criterion benchmarks over representative inputs: parse, canonicalize
//! (Display) and bounds, per conformance level. Not a CI gate — run with
//! `mise run bench` (or `cargo bench -p edtf-core`) and publish the numbers in
//! the README on release.

use core::hint::black_box;

use criterion::Criterion;
use edtf_core::{Edtf, ParseError};

/// The benchmark corpus: (label, input) pairs.
///
/// Chosen to cover the grammar, not to flatter it:
/// level 0 calendar forms, level 1 qualification/masks, and the level 2
/// shapes (per-component qualifiers, exponential years, sets) that take the
/// deepest parser paths.
const CASES: &[(&str, &str)] = &[
    ("L0/date", "1985-04-12"),
    ("L0/year", "1985"),
    ("L0/datetime-shift", "1985-04-12T23:20:30+04:30"),
    ("L0/interval", "1964-06-02/2008-08-01"),
    ("L1/qualified", "2004-06~"),
    ("L1/masked", "201X"),
    ("L1/open-interval", "1985-04-12/.."),
    ("L2/component-qualified", "?2004-06-~11"),
    ("L2/masked-day", "156X-12-25"),
    ("L2/exp-year-sig", "Y-17E7S3"),
    (
        "L2/set-ranges",
        "{..1983-12-31,1984-10-10..1984-11-01,1984-11-05..}",
    ),
    ("L2/list", "[1667,1668,1670..1672]"),
];

/// Inputs the parser must reject; error paths are hot in validation
/// workloads (form input, bulk ingest), so they get measured too.
const INVALID: &[(&str, &str)] = &[
    ("calendar", "1985-02-30"),
    ("basic-format", "19850412"),
    ("truncated-set", "{1984-10-10..1984-11-01"),
];

/// Times `Edtf::parse` over each input, as the group `name`.
fn bench_parse(criterion: &mut Criterion, name: &str, inputs: &[(&str, &str)]) {
    let mut group = criterion.benchmark_group(name);
    for &(label, input) in inputs {
        group.bench_function(label, |bencher| {
            bencher.iter(|| Edtf::parse(black_box(input)));
        });
    }
    group.finish();
}

/// Times canonical formatting of each parsed case.
fn bench_canonicalize(criterion: &mut Criterion, parsed: &[(&str, Edtf)]) {
    let mut group = criterion.benchmark_group("canonicalize");
    for case in parsed {
        group.bench_function(case.0, |bencher| {
            bencher.iter(|| black_box(&case.1).to_string());
        });
    }
    group.finish();
}

/// Times the bounds of each parsed case.
fn bench_bounds(criterion: &mut Criterion, parsed: &[(&str, Edtf)]) {
    let mut group = criterion.benchmark_group("bounds");
    for case in parsed {
        group.bench_function(case.0, |bencher| {
            bencher.iter(|| black_box(&case.1).bounds());
        });
    }
    group.finish();
}

/// Runs every group, as `criterion_main!` would, but fails on a case that
/// does not parse instead of panicking inside a group.
///
/// # Errors
///
/// A case in [`CASES`] is not EDTF.
#[expect(
    clippy::significant_drop_tightening,
    reason = "false positive: every group and the summary borrow criterion, up to the last statement"
)]
fn main() -> Result<(), ParseError> {
    let parsed = CASES
        .iter()
        .map(|&(label, input)| Ok((label, Edtf::parse(input)?)))
        .collect::<Result<Vec<_>, ParseError>>()?;

    let mut criterion = Criterion::default().configure_from_args();
    bench_parse(&mut criterion, "parse", CASES);
    bench_parse(&mut criterion, "reject", INVALID);
    bench_canonicalize(&mut criterion, &parsed);
    bench_bounds(&mut criterion, &parsed);
    criterion.final_summary();
    Ok(())
}

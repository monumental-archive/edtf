// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end tests of the `edtf` binary via `std::process`.

extern crate alloc;

use alloc::string::FromUtf8Error;
use core::error::Error;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt as _;
use std::{
    ffi::OsStr,
    io::Write as _,
    process::{Command, Output, Stdio},
};

use serde_json::Value;

/// What one run of the binary printed, and how it exited.
struct Run {
    /// Its standard output.
    stdout: String,
    /// Its standard error.
    stderr: String,
    /// Whether it exited 0.
    success: bool,
    /// Its exit code; `None` if a signal ended it.
    code: Option<i32>,
}

impl TryFrom<Output> for Run {
    type Error = FromUtf8Error;

    fn try_from(output: Output) -> Result<Self, Self::Error> {
        Ok(Self {
            stdout: String::from_utf8(output.stdout)?,
            stderr: String::from_utf8(output.stderr)?,
            success: output.status.success(),
            code: output.status.code(),
        })
    }
}

/// Run `edtf` with `args` and an empty standard input.
///
/// # Errors
///
/// The binary does not start, or prints something that is not UTF-8.
fn edtf(args: &[impl AsRef<OsStr>]) -> Result<Run, Box<dyn Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_edtf"))
        .args(args)
        .output()?;
    Ok(output.try_into()?)
}

/// Run `edtf` with `args` and `input` on its standard input.
///
/// # Errors
///
/// The binary does not start, does not take the input, or prints something
/// that is not UTF-8.
fn edtf_reading(args: &[&str], input: &[u8]) -> Result<Run, Box<dyn Error>> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_edtf"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("the child has no stdin")?
        .write_all(input)?;
    Ok(child.wait_with_output()?.try_into()?)
}

/// What `edtf info` prints about `input`.
///
/// # Errors
///
/// The run fails, or prints something that is not JSON.
fn info(input: &str) -> Result<Value, Box<dyn Error>> {
    let run = edtf(&["info", input])?;
    if !run.success {
        return Err(run.stderr.into());
    }
    Ok(serde_json::from_str(run.stdout.trim())?)
}

#[test]
fn validate_mixed_inputs() {
    let run = edtf(&["validate", "1985-04-12", "1985-02-30"]).expect("edtf runs");
    assert!(!run.success, "one invalid input must fail the run");
    assert!(run.stdout.contains("1985-04-12: ok (level 0)"));
    assert!(run.stderr.contains("1985-02-30"));
    assert!(run.stderr.contains("offset 8"));
}

#[test]
fn canonicalizes() {
    let run = edtf(&["canonical", "?2004-?06-?11"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout.trim(), "2004-06-11?");
}

#[test]
fn levels() {
    let run = edtf(&["level", "156X-12-25"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout.trim(), "2");
}

#[test]
fn info_is_json() {
    let printed = info("1985-04-12/..").expect("info prints JSON");
    assert_eq!(printed.get("kind"), Some(&"interval".into()));
    assert_eq!(printed.get("earliest"), Some(&"1985-04-12".into()));
    assert_eq!(printed.get("latest"), Some(&"infinity".into()));
}

#[test]
fn reads_stdin() {
    let run = edtf_reading(&["validate", "-"], b"1985\n2001-21\n").expect("edtf runs");
    assert!(run.success);
    assert!(run.stdout.contains("1985: ok (level 0)"));
    assert!(run.stdout.contains("2001-21: ok (level 1)"));
}

#[test]
fn help_and_version() {
    let help = edtf(&["--help"]).expect("edtf runs");
    assert!(help.success);
    assert!(help.stdout.contains("USAGE"));
    let version = edtf(&["--version"]).expect("edtf runs");
    assert!(version.success);
    assert!(version.stdout.starts_with("edtf "));
}

#[test]
fn relation_definite() {
    let run = edtf(&["relation", "1985~", "199X"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout.trim(), "definitely before");
}

#[test]
fn relation_possible() {
    // D23 "sometime during": a day within June 2004 may fall before,
    // on or after a day elsewhere within 2004 — nothing is impossible.
    let region = edtf(&["relation", "2004-06", "2004"]).expect("edtf runs");
    assert!(region.success);
    assert_eq!(
        region.stdout.trim(),
        "possibly before, possibly after, possibly overlaps, possibly contains, \
            possibly within, possibly equal"
    );
    // A single day can never contain or partially overlap a region.
    let single_day = edtf(&["relation", "2004-06-11", "2004-06"]).expect("edtf runs");
    assert!(single_day.success);
    assert_eq!(
        single_day.stdout.trim(),
        "possibly before, possibly after, possibly within, possibly equal"
    );
}

#[test]
fn relation_arity_and_parse_errors() {
    let one_date = edtf(&["relation", "1985"]).expect("edtf runs");
    assert!(!one_date.success);
    assert!(one_date.stderr.contains("exactly two"));
    let bad_date = edtf(&["relation", "1985", "not-a-date"]).expect("edtf runs");
    assert!(!bad_date.success);
    assert!(bad_date.stderr.contains("not-a-date"));
}

#[test]
fn from_julian_day() {
    // The October Revolution: 25 October 1917 O.S. = 7 November 1917 N.S.
    let run = edtf(&["from-julian", "1917-10-25"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout.trim(), "1917-11-07");
}

#[test]
fn from_julian_year_is_a_span() {
    let run = edtf(&["from-julian", "1917"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout.trim(), "1917-01-14/1918-01-13");
}

#[test]
fn from_julian_month_and_negative_year() {
    let run = edtf(&["from-julian", "1900-02", "-0044-03-15"]).expect("edtf runs");
    assert!(run.success);
    // Julian Feb 1900 exists through the 29th; offset shifts inside it.
    // Proleptic before the calendars coincide: Gregorian runs 2 days
    // behind Julian this far back (astronomical year -44 = 45 BC).
    assert_eq!(run.stdout, "1900-02-13/1900-03-13\n-0044-03-13\n");
}

/// `from-julian` prints EDTF or nothing (#365).
///
/// A Gregorian day outside the years -9999 to 9999 needs the `Y` form,
/// which carries no month or day, so the conversion is refused. Before #365 the first four printed
/// `10000-03-14`, `10000-03-13`, `9999-03-15/10000-03-13` and
/// `10000-03-14/10001-03-14` and exited 0; the last reported a shape
/// error for a year of the right shape.
#[test]
fn from_julian_refuses_results_without_an_edtf_spelling() {
    for input in [
        "10000-01-01",
        "9999-12-31",
        "9999",
        "10000",
        "-9223372036854775808",
    ] {
        let refused = edtf(&["from-julian", input]).expect("edtf runs");
        assert!(!refused.success, "{input} must be refused");
        assert!(
            refused.stdout.is_empty(),
            "{input} printed {:?}",
            refused.stdout
        );
        assert_eq!(
            refused.stderr.trim(),
            format!("{input}: converted year out of range")
        );
    }
    // A year too large for `i64` is out of range too, not a shape error.
    let too_large = edtf(&["from-julian", "99999999999999999999"]).expect("edtf runs");
    assert!(!too_large.success);
    assert!(
        too_large.stderr.contains("converted year out of range"),
        "got {:?}",
        too_large.stderr
    );
}

#[test]
fn from_julian_rejects_garbage() {
    for bad in [
        "1917-13",
        "1917-02-30",
        "1917-2-3",
        "191A",
        "1917-10-25-01",
        "",
        "1917-aa",
    ] {
        let run = edtf(&["from-julian", bad]).expect("edtf runs");
        assert!(!run.success, "{bad} must be rejected");
        assert!(run.stderr.contains(bad));
    }
}

#[test]
fn unknown_command() {
    let run = edtf(&["frobnicate"]).expect("edtf runs");
    assert!(!run.success);
    assert!(run.stderr.contains("unknown command \"frobnicate\""));
    assert!(run.stderr.contains("USAGE"));
}

#[test]
fn stdin_read_errors_fail_the_run() {
    // Invalid UTF-8 makes `lines()` return an Err — the run must stop with
    // a diagnostic rather than skipping silently.
    let run = edtf_reading(&["validate", "-"], b"\xff\xfe\n").expect("edtf runs");
    assert!(!run.success);
    assert!(run.stderr.contains("stdin:"));
}

#[test]
fn info_covers_every_kind_and_bound_shape() {
    for (input, field, expected) in [
        // Open start: earliest is -infinity.
        ("../1985", "earliest", "-infinity".into()),
        // Unknown end (empty endpoint): latest is null.
        ("1985/", "latest", Value::Null),
        // Datetime and set kinds.
        ("1985-04-12T10:00:00Z", "kind", "datetime".into()),
        ("1985-04-12T10:00:00Z", "precision", "day".into()),
        ("[1985,1987]", "kind", "set".into()),
        // Year, month and season precisions on plain dates.
        ("1985", "precision", "year".into()),
        ("1985-04", "precision", "month".into()),
        ("2001-21", "precision", "season".into()),
    ] {
        let printed = info(input).expect("info prints JSON");
        assert_eq!(printed.get(field), Some(&expected), "{field} of {input}");
    }
}

#[test]
fn no_args_reads_empty_stdin() {
    // `.output()` wires stdin to null (immediate EOF): nothing to validate
    // is a successful, silent run.
    let run = edtf(&["validate"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, "");
}

#[test]
fn blank_stdin_lines_are_skipped() {
    let run = edtf_reading(&["level", "-"], b"\n1985\n\n").expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout, "0\n");
}

#[test]
fn double_dash_ends_options() {
    let validated = edtf(&["validate", "--", "1985"]).expect("edtf runs");
    assert!(
        validated.success,
        "a leading -- is the end-of-options marker, not an input"
    );
    assert_eq!(validated.stdout.trim(), "1985: ok (level 0)");
    assert!(
        validated.stderr.is_empty(),
        "nothing on stderr, got {:?}",
        validated.stderr
    );

    let canonical = edtf(&["canonical", "--", "-0500"]).expect("edtf runs");
    assert!(canonical.success);
    assert_eq!(canonical.stdout.trim(), "-0500");

    let converted = edtf(&["from-julian", "--", "1917"]).expect("edtf runs");
    assert!(converted.success);
    assert_eq!(converted.stdout.trim(), "1917-01-14/1918-01-13");

    let related = edtf(&["relation", "--", "1985", "1990"]).expect("edtf runs");
    assert!(
        related.success,
        "relation takes the two expressions after the marker"
    );

    // Only the first marker is dropped: a second `--` is an input.
    let second_marker = edtf(&["validate", "--", "--"]).expect("edtf runs");
    assert!(!second_marker.success);
    assert!(
        second_marker.stderr.contains("--: invalid EDTF"),
        "got {:?}",
        second_marker.stderr
    );

    // A value beginning with `-` needs no marker, as before.
    let unmarked = edtf(&["validate", "-0500"]).expect("edtf runs");
    assert!(unmarked.success);
}

/// Before #396 this panicked and exited 101.
#[cfg(unix)]
#[test]
fn a_non_utf8_argument_is_reported_and_the_rest_are_read() {
    let run = edtf(&[
        OsStr::new("validate"),
        OsStr::from_bytes(b"\xff"),
        OsStr::new("1985"),
    ])
    .expect("edtf runs");
    assert_eq!(run.code, Some(1_i32), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "\u{fffd}: not valid UTF-8\n");
    assert_eq!(run.stdout, "1985: ok (level 0)\n");
}

#[cfg(unix)]
#[test]
fn a_non_utf8_command_is_unknown() {
    let run = edtf(&[OsStr::from_bytes(b"\xff"), OsStr::new("1985")]).expect("edtf runs");
    assert_eq!(run.code, Some(1_i32), "stderr: {}", run.stderr);
    assert!(
        run.stderr
            .starts_with("edtf: unknown command \"\u{fffd}\"\n\nedtf "),
        "got {:?}",
        run.stderr
    );
    assert_eq!(run.stdout, "");
}

#[cfg(unix)]
#[test]
fn a_non_utf8_relation_operand_is_refused() {
    let (bad, good) = (OsStr::from_bytes(b"\xff"), OsStr::new("1985"));
    for [first, second] in [[bad, good], [good, bad]] {
        let run = edtf(&[OsStr::new("relation"), first, second]).expect("edtf runs");
        assert_eq!(run.code, Some(1_i32), "stderr: {}", run.stderr);
        assert_eq!(run.stderr, "\u{fffd}: not valid UTF-8\n");
        assert_eq!(run.stdout, "");
    }
}

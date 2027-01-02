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

use serde_json::{Value, json};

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

/// The JSON objects `run` printed, one a line.
///
/// # Errors
///
/// A line is not JSON.
fn objects(run: &Run) -> serde_json::Result<Vec<Value>> {
    run.stdout.lines().map(serde_json::from_str).collect()
}

/// The `edtf` field of what `edtf normalize` prints for one input, given
/// as its last argument.
///
/// # Errors
///
/// The run fails, or does not print one JSON object holding `edtf`.
fn normalized(args: &[&str]) -> Result<String, Box<dyn Error>> {
    let run = edtf(args)?;
    if !run.success {
        return Err(format!("{}{}", run.stdout, run.stderr).into());
    }
    let object: Value = serde_json::from_str(run.stdout.trim())?;
    let edtf = object.get("edtf").and_then(Value::as_str);
    Ok(edtf.ok_or("no edtf field")?.to_owned())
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
    let run = edtf(&["level", "156X-12-25", "?1985", "1985?"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(run.stdout, "2\n2\n1\n");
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

/// A Gregorian day beyond ±9999 is printed under its `Y` year
/// (ISO 8601-2 4.7.2).
#[test]
fn from_julian_past_the_four_digit_years() {
    let run = edtf(&["from-julian", "9999-12-31", "9999", "10000", "-9999-01"]).expect("edtf runs");
    assert!(run.success);
    assert_eq!(
        run.stdout,
        "Y10000-03-13\n\
         9999-03-15/Y10000-03-13\n\
         Y10000-03-14/Y10001-03-14\n\
         Y-10000-10-16/Y-10000-11-15\n"
    );
}

/// `from-julian` prints EDTF or nothing (#365): a year of more than 18 digits
/// has no value.
#[test]
fn from_julian_refuses_years_past_the_supported_range() {
    for input in ["1000000000000000000-01-01", "-9223372036854775808"] {
        let refused = edtf(&["from-julian", input]).expect("edtf runs");
        assert!(!refused.success, "{input} must be refused");
        assert!(
            refused.stdout.is_empty(),
            "{input} printed {:?}",
            refused.stdout
        );
        assert_eq!(
            refused.stderr.trim(),
            format!("{input}: year past the supported range of 18 digits")
        );
    }
    // A year too large for `i64` is out of range too, not a shape error.
    let too_large = edtf(&["from-julian", "99999999999999999999"]).expect("edtf runs");
    assert!(!too_large.success);
    assert!(
        too_large
            .stderr
            .contains("year past the supported range of 18 digits"),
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

/// A bad line is never skipped without a word. Before #552 it ended the
/// reading, and `1991` was not read.
#[test]
fn a_non_utf8_line_is_reported_and_the_rest_are_read() {
    let run = edtf_reading(&["canonical"], b"1990\n\xff\n1991\n").expect("edtf runs");
    assert_eq!(run.code, Some(1_i32), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "\u{fffd}: not valid UTF-8\n");
    assert_eq!(run.stdout, "1990\n1991\n");
}

#[test]
fn info_covers_every_kind_and_bound_shape() {
    for (input, field, expected) in [
        // Open start: earliest is -infinity.
        ("../1985", "earliest", "-infinity".into()),
        // Unknown end (empty endpoint): latest is null.
        ("1985/", "latest", Value::Null),
        // Datetime, set and range kinds.
        ("1985-04-12T10:00:00Z", "kind", "datetime".into()),
        ("1985-04-12T10:00:00Z", "precision", "day".into()),
        ("[1985,1987]", "kind", "set".into()),
        ("1985..1987", "kind", "range".into()),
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

#[test]
fn normalize_prints_a_normalized_object() {
    let run = edtf(&["normalize", "circa 1920"]).expect("edtf runs");
    assert_eq!(run.code, Some(0_i32), "stderr: {}", run.stderr);
    assert_eq!(
        objects(&run).expect("JSON lines"),
        [json!({
            "input": "circa 1920",
            "kind": "normalized",
            "edtf": "1920~",
            "level": 1_i32,
            "notes": [],
        })]
    );
}

#[test]
fn normalize_prints_both_readings_and_succeeds() {
    let run = edtf(&["normalize", "12/04/1985"]).expect("edtf runs");
    assert_eq!(run.code, Some(0_i32), "stderr: {}", run.stderr);
    let object: Value = serde_json::from_str(run.stdout.trim()).expect("one JSON object");
    assert_eq!(object.get("kind"), Some(&"ambiguous".into()));
    let readings: Vec<_> = object
        .get("interpretations")
        .and_then(Value::as_array)
        .expect("an ambiguous object lists its readings")
        .iter()
        .map(|reading| {
            ["/edtf", "/notes/0/name", "/notes/0/decision"]
                .map(|path| reading.pointer(path).and_then(Value::as_str))
        })
        .collect();
    assert_eq!(
        readings,
        ["1985-04-12", "1985-12-04"].map(|edtf| [edtf, "numericOrderAmbiguous", "N5"].map(Some))
    );
}

/// A `noMatch` is printed with the other answers, and shows in the exit
/// code alone.
#[test]
fn normalize_fails_on_prose_it_does_not_read() {
    let run = edtf(&["normalize", "no idea", "circa 1920"]).expect("edtf runs");
    assert_eq!(run.code, Some(1_i32));
    assert_eq!(run.stderr, "");
    let printed = objects(&run).expect("JSON lines");
    assert_eq!(
        printed.first(),
        Some(&json!({
            "input": "no idea",
            "kind": "noMatch",
            "reason": "outOfGrammar",
            "decision": "N11",
        }))
    );
    assert_eq!(
        printed.get(1).and_then(|object| object.get("edtf")),
        Some(&"1920~".into()),
        "the inputs after it are still read"
    );
}

#[test]
fn normalize_takes_its_options() {
    for (args, expected) in [
        (["normalize", "--lang=en", "circa 1920"], "1920~"),
        (["normalize", "--lang=ru", "около 1920 г."], "1920~"),
        (
            ["normalize", "--order=day-first", "12/04/1985"],
            "1985-04-12",
        ),
        (
            ["normalize", "--order=month-first", "12/04/1985"],
            "1985-12-04",
        ),
        (["normalize", "--century=1900", "the 80s"], "198X"),
    ] {
        assert_eq!(
            normalized(&args).expect("one reading"),
            expected,
            "{args:?}"
        );
    }
    let all = [
        "normalize",
        "--century=1800",
        "--order=month-first",
        "--lang=ru",
        "80-е",
    ];
    assert_eq!(normalized(&all).expect("one reading"), "188X");
}

/// One to four digits name a century, leading zeros among them.
#[test]
fn normalize_reads_a_century_of_one_to_four_digits() {
    for (option, expected) in [
        ("--century=0900", "098X"),
        ("--century=900", "098X"),
        ("--century=0", "008X"),
        ("--century=0000", "008X"),
    ] {
        assert_eq!(
            normalized(&["normalize", option, "the 80s"]).expect("one reading"),
            expected,
            "{option}"
        );
    }
}

/// Before the first input, `--` and `-0500` both end the options; after it
/// nothing is an option.
#[test]
fn normalize_reads_options_only_before_the_first_input() {
    assert_eq!(
        normalized(&["normalize", "--lang=en", "-0500"]).expect("one reading"),
        "-0500"
    );
    for (args, inputs) in [
        (
            ["normalize", "--lang=ru", "--", "--order=x"].as_slice(),
            ["--order=x"].as_slice(),
        ),
        (&["normalize", "--", "--lang=ru"], &["--lang=ru"]),
        (&["normalize", "1985", "--lang=ru"], &["1985", "--lang=ru"]),
        (&["normalize", "--language=ru"], &["--language=ru"]),
    ] {
        let run = edtf(args).expect("edtf runs");
        assert_eq!(run.stderr, "", "{args:?}");
        let printed: Vec<_> = objects(&run)
            .expect("JSON lines")
            .iter()
            .map(|object| object.get("input").cloned())
            .collect();
        let expected: Vec<_> = inputs.iter().map(|&input| Some(input.into())).collect();
        assert_eq!(printed, expected, "{args:?}");
    }
}

#[test]
fn normalize_reads_stdin_after_its_options() {
    for args in [
        ["normalize", "--lang=ru"].as_slice(),
        &["normalize", "--lang=ru", "-"],
        &["normalize", "--lang=ru", "--", "-"],
    ] {
        let run = edtf_reading(args, "около 1920 г.\n\nXIX век\n".as_bytes()).expect("edtf runs");
        assert_eq!(run.code, Some(0_i32), "stderr: {}", run.stderr);
        let printed: Vec<_> = objects(&run)
            .expect("JSON lines")
            .iter()
            .map(|object| object.get("edtf").cloned())
            .collect();
        assert_eq!(
            printed,
            [Some("1920~".into()), Some("18XX".into())],
            "{args:?}"
        );
    }
}

/// An option error is reported with the usage, and nothing is normalised.
#[test]
fn normalize_refuses_a_bad_option() {
    let lang = "expected --lang=en|ru";
    let order = "expected --order=day-first|month-first";
    let century =
        "expected --century=<FIRST YEAR>, one to four digits, a multiple of 100 from 0 to 9900";
    let twice = "the option is given twice";
    for (options, refused, why) in [
        // A value the option does not take.
        (["--lang=tlh"].as_slice(), "--lang=tlh", lang),
        (&["--lang="], "--lang=", lang),
        (&["--order=dayFirst"], "--order=dayFirst", order),
        (&["--century=1950"], "--century=1950", century),
        (&["--century=10000"], "--century=10000", century),
        (&["--century=19th"], "--century=19th", century),
        (&["--century="], "--century=", century),
        // Numbers, but not one to four digits (#559).
        (&["--century=+1900"], "--century=+1900", century),
        (&["--century=01900"], "--century=01900", century),
        (&["--century=+0"], "--century=+0", century),
        (&["--century=-0"], "--century=-0", century),
        // No `=`: the next argument is not its value.
        (&["--lang", "ru"], "--lang", lang),
        (&["--order", "day-first"], "--order", order),
        (&["--century", "1900"], "--century", century),
        // Twice, whether or not the values agree.
        (&["--lang=en", "--lang=ru"], "--lang=ru", twice),
        (&["--lang=ru", "--lang=ru"], "--lang=ru", twice),
        (
            &["--order=day-first", "--lang=ru", "--order=month-first"],
            "--order=month-first",
            twice,
        ),
        (
            &["--century=1900", "--century=1900"],
            "--century=1900",
            twice,
        ),
    ] {
        let run = edtf(&[&["normalize"], options, &["около 1920 г."]].concat()).expect("edtf runs");
        assert_eq!(run.code, Some(1_i32), "{options:?}");
        assert_eq!(run.stdout, "", "{options:?}");
        assert!(
            run.stderr
                .starts_with(&format!("edtf: {refused}: {why}\n\nedtf ")),
            "{options:?} got {:?}",
            run.stderr
        );
        assert!(run.stderr.contains("USAGE"), "{options:?}");
    }
}

#[cfg(unix)]
#[test]
fn normalize_refuses_bytes_that_are_not_utf8() {
    let command = OsStr::new("normalize");
    let input =
        edtf(&[command, OsStr::from_bytes(b"\xff"), OsStr::new("1985")]).expect("edtf runs");
    assert_eq!(input.code, Some(1_i32));
    assert_eq!(input.stderr, "\u{fffd}: not valid UTF-8\n");
    assert_eq!(objects(&input).expect("JSON lines").len(), 1);

    let option = edtf(&[
        command,
        OsStr::from_bytes(b"--lang=\xff"),
        OsStr::new("1985"),
    ])
    .expect("edtf runs");
    assert_eq!(option.code, Some(1_i32));
    assert_eq!(option.stdout, "");
    assert!(
        option
            .stderr
            .starts_with("edtf: --lang=\u{fffd}: expected --lang=en|ru\n"),
        "got {:?}",
        option.stderr
    );
}

/// One definition, two surfaces: the input apart, the command prints the
/// object the wasm binding returns.
#[test]
fn normalize_prints_the_wasm_object() {
    let russian = "{\"language\":\"ru\"}";
    let day_first = "{\"numericOrder\":\"dayFirst\"}";
    let nineteen_hundreds = "{\"defaultCentury\":1900}";
    for (option, wasm_options, input, kind) in [
        (None, None, "circa 1920", "normalized"),
        (None, None, "12/04/1985", "ambiguous"),
        (None, None, "no idea", "noMatch"),
        (Some("--lang=ru"), Some(russian), "XIX век", "normalized"),
        (Some("--lang=ru"), Some(russian), "80-е", "ambiguous"),
        (Some("--lang=ru"), Some(russian), "без даты", "noMatch"),
        (
            Some("--order=day-first"),
            Some(day_first),
            "12/04/1985",
            "normalized",
        ),
        (
            Some("--century=1900"),
            Some(nineteen_hundreds),
            "the 80s",
            "normalized",
        ),
    ] {
        let mut args = vec!["normalize"];
        args.extend(option);
        args.push(input);
        let run = edtf(&args).expect("edtf runs");
        let mut printed: Value = serde_json::from_str(run.stdout.trim()).expect("one JSON object");
        let object = printed.as_object_mut().expect("one JSON object");
        assert_eq!(object.remove("input"), Some(input.into()), "{args:?}");
        assert_eq!(object.get("kind"), Some(&kind.into()), "{args:?}");
        let returned = edtf_wasm::normalize(input, wasm_options.map(str::to_owned))
            .expect("the options are valid");
        let expected: Value = serde_json::from_str(&returned).expect("the binding returns JSON");
        assert_eq!(printed, expected, "{args:?}");
    }
}

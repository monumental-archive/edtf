// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Whether a command of `edtf` became much slower than in the last
//! release.
//!
//! The release and this tree are each built by the compiler they pin, on
//! one machine, and read the same input. A time alone says nothing about a
//! machine nobody knows; the ratio of two taken in one run does. The
//! command line is what is timed because it stays the same across
//! releases, where the library's interface changes with a major.

use alloc::collections::BTreeSet;
use core::{
    fmt::{self, Display, Formatter},
    time::Duration,
};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Instant,
};

use edtf_core::Edtf;
use serde_json::Value;
use toml::Table;

/// The input of the commands that read EDTF, in the scratch directory.
const EXPRESSIONS: &str = "expressions.txt";

/// The input of `from-julian`, in the scratch directory.
const JULIAN_DATES: &str = "julian-dates.txt";

/// The commands timed, in the order of their lines, each with its input.
const CASES: [Case; 5] = [
    Case {
        command: "validate",
        input: EXPRESSIONS,
    },
    Case {
        command: "canonical",
        input: EXPRESSIONS,
    },
    Case {
        command: "level",
        input: EXPRESSIONS,
    },
    Case {
        command: "info",
        input: EXPRESSIONS,
    },
    Case {
        command: "from-julian",
        input: JULIAN_DATES,
    },
];

/// Where a build leaves `edtf`, in its tree.
const BINARY: &str = "target/release/edtf";

/// How often the expressions are repeated, so that a run is mostly their
/// reading and not the start of a process.
const REPEATS: usize = 40;

/// How many runs a time is the fastest of. Only the fastest repeats from
/// one measurement to the next on a busy machine.
const SAMPLES: usize = 15;

/// How `edtf` begins its answer to a command it does not have.
const UNKNOWN_COMMAND: &[u8] = b"edtf: unknown command";

/// What runs a process: [`System`], or a test's recorded answers.
pub trait Processes {
    /// Run `command` to its end, whatever its exit status, with the file
    /// `input` as its standard input, or none. What it prints on its
    /// standard output is not kept.
    ///
    /// Returns what became of it, and how long it took.
    ///
    /// # Errors
    ///
    /// The input cannot be opened, or the program cannot be started.
    fn run(&self, command: &mut Command, input: Option<&Path>) -> io::Result<(Output, Duration)>;
}

/// The processes of this machine.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct System;

impl Processes for System {
    fn run(&self, command: &mut Command, input: Option<&Path>) -> io::Result<(Output, Duration)> {
        let stdin = match input {
            Some(path) => File::open(path)?.into(),
            None => Stdio::null(),
        };
        command.stdin(stdin).stdout(Stdio::null());
        let started = Instant::now();
        let output = command.output()?;
        Ok((output, started.elapsed()))
    }
}

/// One command of `edtf`, on one input.
struct Case {
    /// The command, which is also the name of its line.
    command: &'static str,
    /// The file it reads, in the scratch directory.
    input: &'static str,
}

/// How long one command takes in the last release and in this tree.
struct Timing {
    /// The command.
    command: &'static str,
    /// The release's fastest run; none where it lacks the command.
    release: Option<Duration>,
    /// This tree's fastest run.
    tree: Duration,
}

impl Timing {
    /// Whether this tree takes more than twice as long as the release.
    fn collapsed(&self) -> bool {
        self.release
            .is_some_and(|release| self.tree > release.saturating_mul(2))
    }
}

impl Display for Timing {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let millisecond = Duration::from_millis(1);
        let command = self.command;
        let tree = self.tree.div_duration_f64(millisecond);
        match self.release {
            Some(release) => write!(
                f,
                "{command}: {:.1} ms in the last release, {tree:.1} ms in this tree, ratio {:.2}",
                release.div_duration_f64(millisecond),
                self.tree.div_duration_f64(release),
            ),
            None => write!(
                f,
                "{command}: {tree:.1} ms in this tree, and the last release lacks the command",
            ),
        }
    }
}

/// Build the release `version` and the tree at `root`, time every command
/// of [`CASES`] on both, and write a line for each to `out` and to the end
/// of the file `summary`, where there is one.
///
/// # Errors
///
/// The release has no tag, either side cannot be built, they accept no
/// expression in common, a command does not end well, or the report cannot
/// be written. Or a command takes more than
/// twice as long as in the release: the message then has a line for each
/// that does.
pub fn run(
    processes: &dyn Processes,
    root: &Path,
    version: &str,
    out: &mut dyn Write,
    summary: Option<&Path>,
) -> Result<(), String> {
    let comparison = Comparison {
        processes,
        root,
        scratch: root.join("target/compare-speed"),
    };
    let timings = comparison.timings(version)?;
    report(&timings, out, summary).map_err(|err| format!("cannot write the report: {err}"))?;
    let findings: Vec<_> = timings
        .iter()
        .filter(|timing| timing.collapsed())
        .map(|timing| {
            format!(
                "{} takes more than twice as long as in the last release",
                timing.command
            )
        })
        .collect();
    if findings.is_empty() {
        Ok(())
    } else {
        Err(findings.join("\n"))
    }
}

/// Write a line for each of `timings` to `out`, and to the end of the file
/// `summary`, where there is one.
///
/// # Errors
///
/// Either cannot be written.
fn report(timings: &[Timing], out: &mut dyn Write, summary: Option<&Path>) -> io::Result<()> {
    for timing in timings {
        writeln!(out, "{timing}")?;
    }
    if let Some(path) = summary {
        let mut file = File::options().append(true).create(true).open(path)?;
        for timing in timings {
            writeln!(file, "- {timing}")?;
        }
    }
    Ok(())
}

/// The two trees compared, and where.
struct Comparison<'run> {
    /// What runs git, rustup, cargo and the two binaries.
    processes: &'run dyn Processes,
    /// This tree, where every command runs.
    root: &'run Path,
    /// Holds the release's tree and the inputs, and nothing else.
    scratch: PathBuf,
}

impl Comparison<'_> {
    /// Build both sides and time every one of [`CASES`].
    ///
    /// # Errors
    ///
    /// As [`run`], short of its report.
    fn timings(&self, version: &str) -> Result<Vec<Timing>, String> {
        if self.scratch.exists() {
            fs::remove_dir_all(&self.scratch).map_err(at(&self.scratch))?;
        }
        fs::create_dir_all(&self.scratch).map_err(at(&self.scratch))?;
        let release = self.release(version)?;
        self.step(
            "build this tree",
            Command::new("cargo").args(["build", "--release", "--locked", "-p", "edtf-cli"]),
        )?;
        self.write_inputs(&release)?;
        CASES
            .iter()
            .map(|case| {
                Ok(Timing {
                    command: case.command,
                    release: self.fastest(&release, case)?,
                    tree: self
                        .fastest(self.root, case)?
                        .ok_or_else(|| format!("{}: this tree lacks the command", case.command))?,
                })
            })
            .collect()
    }

    /// Fetch the release `version`, unpack its tree and build it with its
    /// own compiler. Returns where its tree is.
    ///
    /// By `rustup`, not by a plain `cargo` in that tree: mise refuses the
    /// configuration it would find there.
    ///
    /// # Errors
    ///
    /// `origin` has no such tag, or the tree cannot be unpacked or built.
    fn release(&self, version: &str) -> Result<PathBuf, String> {
        let tag = format!("v{version}");
        let archive = self.scratch.join("release.tar");
        let tree = self.scratch.join("release");
        self.step(
            &format!("fetch the last release's tag, {tag}, from origin"),
            Command::new("git").args(["fetch", "--no-tags", "origin", "tag", &tag]),
        )?;
        self.step(
            "export the last release",
            Command::new("git")
                .args(["archive", "--prefix=release/", "--output"])
                .args([archive.as_os_str(), tag.as_ref()]),
        )?;
        self.step(
            "unpack the last release",
            Command::new("tar")
                .arg("-xf")
                .arg(&archive)
                .arg("-C")
                .arg(&self.scratch),
        )?;
        let manifest = tree.join("mise.toml");
        let rust = fs::read_to_string(&manifest)
            .map_err(at(&manifest))
            .and_then(|pins| pinned_rust(&pins).map_err(at(&manifest)))?;
        self.step(
            &format!("install the last release's Rust, {rust}"),
            Command::new("rustup")
                .args(["toolchain", "install", &rust])
                .args(["--profile", "minimal", "--no-self-update"]),
        )?;
        self.step(
            "build the last release",
            Command::new("rustup")
                .args(["run", &rust, "cargo", "build", "--release", "--locked"])
                .args(["-p", "edtf-cli", "--manifest-path"])
                .arg(tree.join("Cargo.toml")),
        )?;
        Ok(tree)
    }

    /// Write the inputs of [`CASES`] into the scratch directory: the
    /// expressions, [`REPEATS`] times over, and the Julian dates.
    ///
    /// # Errors
    ///
    /// As [`Self::expressions`], or an input cannot be written.
    fn write_inputs(&self, release: &Path) -> Result<(), String> {
        let expressions = self.expressions(release)?.repeat(REPEATS);
        for (name, lines) in [
            (EXPRESSIONS, expressions),
            (JULIAN_DATES, julian_dates().collect()),
        ] {
            let path = self.scratch.join(name);
            fs::write(&path, lines).map_err(at(&path))?;
        }
        Ok(())
    }

    /// A line for each EDTF string of `tests/fixtures` that the binary
    /// built in `release` accepts too. One that only this tree accepts
    /// would fail the release's run for a reason that is not speed.
    ///
    /// # Errors
    ///
    /// A fixture cannot be read, the binary cannot be started, or no
    /// string is left.
    fn expressions(&self, release: &Path) -> Result<String, String> {
        let mut found = BTreeSet::new();
        collect_fixtures(&self.root.join("tests/fixtures"), &mut found)?;
        let binary = release.join(BINARY);
        let mut lines = String::new();
        for text in found {
            let (output, _) = self
                .processes
                .run(Command::new(&binary).args(["validate", &text]), None)
                .map_err(at(&binary))?;
            if output.status.success() {
                lines.push_str(&text);
                lines.push('\n');
            }
        }
        if lines.is_empty() {
            Err("no EDTF string of tests/fixtures is accepted by both sides".to_owned())
        } else {
            Ok(lines)
        }
    }

    /// Run `command`, which does what `step` says, in this tree.
    ///
    /// # Errors
    ///
    /// It cannot be started or does not exit 0; the message names `step`.
    fn step(&self, step: &str, command: &mut Command) -> Result<(), String> {
        self.processes
            .run(command.current_dir(self.root), None)
            .map_err(|err| err.to_string())
            .and_then(|(output, _)| succeeded(&output))
            .map_err(|failure| format!("cannot {step}: {failure}"))
    }

    /// The fastest of [`SAMPLES`] runs of `case` by the binary built in
    /// `tree`, after one that is not counted; none where that binary lacks
    /// the command.
    ///
    /// # Errors
    ///
    /// A run cannot be started or does not exit 0; the message names the
    /// case.
    fn fastest(&self, tree: &Path, case: &Case) -> Result<Option<Duration>, String> {
        let binary = tree.join(BINARY);
        let input = self.scratch.join(case.input);
        let named = |failure: String| format!("{}: {}: {failure}", case.command, binary.display());
        let attempt = || {
            self.processes
                .run(Command::new(&binary).arg(case.command), Some(&input))
                .map_err(|err| named(err.to_string()))
        };
        let (first, _) = attempt()?;
        if first.stderr.starts_with(UNKNOWN_COMMAND) {
            return Ok(None);
        }
        succeeded(&first).map_err(named)?;
        (0..SAMPLES)
            .try_fold(Duration::MAX, |fastest, _| {
                let (output, took) = attempt()?;
                succeeded(&output).map_err(named)?;
                Ok(fastest.min(took))
            })
            .map(Some)
    }
}

/// Whether the process that left `output` exited 0.
///
/// # Errors
///
/// It did not; the message is its status and what it said.
fn succeeded(output: &Output) -> Result<(), String> {
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Names `path` in an error, which does not carry it itself.
fn at<E>(path: &Path) -> impl Fn(E) -> String + '_
where
    E: Display,
{
    move |err| format!("{}: {err}", path.display())
}

/// The Rust that the `mise.toml` in `pins` builds with: the first one it
/// lists, which is the one mise puts on the path.
///
/// # Errors
///
/// It is not TOML, or it names no Rust version there.
fn pinned_rust(pins: &str) -> Result<String, String> {
    let document: Table = pins.parse().map_err(|err| format!("not TOML: {err}"))?;
    let rust = document
        .get("tools")
        .and_then(|tools| tools.get("rust"))
        .ok_or("no tools.rust")?;
    let first = match rust.as_array() {
        Some(entries) => entries.first().ok_or("tools.rust is empty")?,
        None => rust,
    };
    first
        .get("version")
        .unwrap_or(first)
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "the first entry of tools.rust names no version".to_owned())
}

/// Add every EDTF string of every JSON file under `dir` to `found`.
///
/// # Errors
///
/// A directory or a file cannot be read, or a file is not JSON.
fn collect_fixtures(dir: &Path, found: &mut BTreeSet<String>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(at(dir))? {
        let path = entry.map_err(at(dir))?.path();
        if path.is_dir() {
            collect_fixtures(&path, found)?;
        } else if path.extension().is_some_and(|kind| kind == "json") {
            let text = fs::read_to_string(&path).map_err(at(&path))?;
            let document: Value = serde_json::from_str(&text).map_err(at(&path))?;
            collect_edtf(&document, found);
        }
    }
    Ok(())
}

/// Add every string of `document` that is EDTF to `found`, the keys of its
/// objects included: the golden snapshot is keyed by expression.
fn collect_edtf(document: &Value, found: &mut BTreeSet<String>) {
    let mut keep = |text: &str| {
        if Edtf::parse(text).is_ok() {
            found.insert(text.to_owned());
        }
    };
    match document {
        Value::String(text) => keep(text),
        Value::Array(items) => {
            for item in items {
                collect_edtf(item, found);
            }
        }
        Value::Object(fields) => {
            fields.keys().for_each(|key| keep(key));
            for field in fields.values() {
                collect_edtf(field, found);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// A line for every day of every third Julian year from 1500 to 1917.
fn julian_dates() -> impl Iterator<Item = String> {
    (1500..=1917_i64).step_by(3).flat_map(|year| {
        (1..=12_u8).flat_map(move |month| {
            (1..=31_u8)
                .filter(move |&day| edtf_calendars::convert(year, Some(month), Some(day)).is_ok())
                .map(move |day| format!("{year}-{month:02}-{day:02}\n"))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the shell script `script` with `input` on this machine.
    fn sh(script: &str, input: Option<&Path>) -> (Output, Duration) {
        System
            .run(Command::new("sh").args(["-c", script]), input)
            .expect("sh runs")
    }

    #[test]
    fn a_process_reads_the_input_and_only_its_errors_are_kept() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let (output, _) = sh("echo printed; head -n 1 >&2; exit 3", Some(&input));
        assert_eq!(output.status.code(), Some(3_i32));
        assert_eq!(output.stdout, b"");
        assert_eq!(output.stderr, b"[package]\n");
    }

    #[test]
    fn a_process_without_an_input_reads_nothing() {
        let (output, _) = sh("cat >&2", None);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stderr, b"");
    }

    #[test]
    fn the_time_is_the_whole_run() {
        let (_, took) = sh("sleep 0.1", None);
        assert!(took >= Duration::from_millis(100), "{took:?}");
    }

    #[test]
    fn a_program_or_an_input_that_is_not_there_is_an_error() {
        let missing = Path::new("no-such-file");
        for (program, input) in [("no-such-program", None), ("sh", Some(missing))] {
            let failure = System
                .run(&mut Command::new(program), input)
                .expect_err("it is not there");
            assert_eq!(failure.kind(), io::ErrorKind::NotFound);
        }
    }
}

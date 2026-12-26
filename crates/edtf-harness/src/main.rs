// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `compare-speed`: how fast the `edtf` commands of this tree are beside
//! the last release's, both built and timed here. A command more than
//! twice as slow is a failure.

use core::time::Duration;
use std::{
    env,
    fs::File,
    io::{self, Write as _},
    path::Path,
    process::{Command, ExitCode, Output, Stdio},
    time::Instant,
};

use edtf_harness::speed::{self, Processes};

/// The processes of this machine.
struct System;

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

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let summary = env::var_os("GITHUB_STEP_SUMMARY");
    let done = if env::args_os().nth(1).is_some() {
        Err("usage: compare-speed".to_owned())
    } else {
        speed::run(
            &System,
            &root,
            env!("CARGO_PKG_VERSION"),
            &mut io::stdout().lock(),
            summary.as_deref().map(Path::new),
        )
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            // The run fails whether or not its reason can be written.
            let _unwritten = writeln!(io::stderr().lock(), "{failure}");
            ExitCode::FAILURE
        }
    }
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

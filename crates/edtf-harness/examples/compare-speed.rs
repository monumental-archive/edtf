// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `compare-speed`: how fast the `edtf` commands of this tree are beside
//! the last release's, both built and timed here. A command more than
//! twice as slow is a failure.
//!
//! An example and not a binary, because a package's binaries are what it
//! delivers: the release would ship this one beside `edtf`.

use std::{
    env,
    io::{self, Write as _},
    path::Path,
    process::ExitCode,
};

use edtf_harness::speed::{self, System};

fn main() -> ExitCode {
    let summary = env::var_os("GITHUB_STEP_SUMMARY");
    let done = speed::run(
        &System::default(),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        env!("CARGO_PKG_VERSION"),
        &mut io::stdout().lock(),
        summary.as_deref().map(Path::new),
    );
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            // The run fails whether or not its reason can be written.
            let _unwritten = writeln!(io::stderr().lock(), "{failure}");
            ExitCode::FAILURE
        }
    }
}

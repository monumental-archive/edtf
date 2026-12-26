// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The command line of `compare-speed`, which takes no arguments.

use std::process::Command;

#[test]
fn an_argument_is_refused_with_the_usage() {
    let output = Command::new(env!("CARGO_BIN_EXE_compare-speed"))
        .arg("--help")
        .output()
        .expect("compare-speed runs");
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, b"usage: compare-speed\n");
}

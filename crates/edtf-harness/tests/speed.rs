// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The comparison of speed, over recorded answers in place of processes.

use core::{
    cell::{Cell, RefCell},
    iter,
    time::Duration,
};
use std::{
    fs, io,
    os::unix::process::ExitStatusExt as _,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Output},
};

use edtf_harness::speed::{self, Processes};

/// The pins of a release, its Rust first of several.
const PINS: &str = r#"
[tools]
rust = [
  { version = "1.97.1", components = "clippy" },
  { version = "nightly-2026-07-20" },
]
"#;

/// The five commands, in the order of their lines.
const COMMANDS: [&str; 5] = ["validate", "canonical", "level", "info", "from-julian"];

/// The answer to a command, by the words of its command line.
type Answers<'test> = &'test dyn Fn(&str) -> (Output, Duration);

/// Answers every command, and records it.
struct Recorded<'test> {
    /// The tree compared.
    root: PathBuf,
    /// The `mise.toml` that unpacking the release leaves.
    pins: &'test str,
    /// What each command leaves, and after how long.
    answers: Answers<'test>,
    /// The command lines run, the root written `ROOT`.
    ran: RefCell<Vec<String>>,
    /// The build steps that were not run in the root.
    elsewhere: RefCell<Vec<String>>,
}

impl<'test> Recorded<'test> {
    /// Nothing run yet, in the tree at `root`.
    fn new(root: &Path, pins: &'test str, answers: Answers<'test>) -> Self {
        Self {
            root: root.to_owned(),
            pins,
            answers,
            ran: RefCell::default(),
            elsewhere: RefCell::default(),
        }
    }
}

/// What an exit with `status`, a wait status, after saying `words` leaves.
fn ended(status: i32, words: &str) -> Output {
    Output {
        status: ExitStatus::from_raw(status),
        stdout: Vec::new(),
        stderr: words.into(),
    }
}

/// An exit 0 after `ms` milliseconds.
fn after(ms: u64) -> (Output, Duration) {
    (ended(0, ""), Duration::from_millis(ms))
}

/// The ordinary answer, whatever the command.
fn ordinary(_: &str) -> (Output, Duration) {
    after(10)
}

/// An exit 1 after saying `words`.
fn failed(words: &str) -> (Output, Duration) {
    (ended(0x100, words), Duration::ZERO)
}

impl Processes for Recorded<'_> {
    fn run(&self, command: &mut Command, input: Option<&Path>) -> io::Result<(Output, Duration)> {
        let mut line = iter::once(command.get_program())
            .chain(command.get_args())
            .map(|word| word.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(path) = input {
            line.push_str(" < ");
            line.push_str(&path.to_string_lossy());
        } else if !line.contains("/edtf validate ")
            && command.get_current_dir() != Some(self.root.as_path())
        {
            self.elsewhere.borrow_mut().push(line.clone());
        }
        line = line.replace(&*self.root.to_string_lossy(), "ROOT");
        if line.starts_with("tar ") {
            let release = self.root.join("target/compare-speed/release");
            fs::create_dir_all(&release)?;
            fs::write(release.join("mise.toml"), self.pins)?;
        }
        let answer = (self.answers)(&line);
        self.ran.borrow_mut().push(line);
        Ok(answer)
    }
}

/// As the other, but the binary asked to `validate` a string is not there.
struct Unstarted<'test>(Recorded<'test>);

impl Processes for Unstarted<'_> {
    fn run(&self, command: &mut Command, input: Option<&Path>) -> io::Result<(Output, Duration)> {
        if command
            .get_args()
            .next()
            .is_some_and(|word| word == "validate")
        {
            Err(io::Error::new(io::ErrorKind::NotFound, "not there"))
        } else {
            self.0.run(command, input)
        }
    }
}

/// What became of one comparison.
struct Done {
    /// Its verdict.
    verdict: Result<(), String>,
    /// The report it printed.
    printed: String,
    /// The command lines it ran.
    ran: Vec<String>,
    /// The build steps that were not run in the tree.
    elsewhere: Vec<String>,
}

/// A directory for the test `name`, holding one fixture and nothing else.
///
/// # Errors
///
/// It cannot be emptied or made.
fn scratch(name: &str) -> io::Result<PathBuf> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if root.exists() {
        fs::remove_dir_all(&root)?;
    }
    let fixtures = root.join("tests/fixtures");
    fs::create_dir_all(fixtures.join("nested"))?;
    fs::write(fixtures.join("years.json"), r#"["1985"]"#)?;
    Ok(root)
}

/// Compare the tree at `root` with the release 9.9.9, which pins `pins`.
///
/// # Errors
///
/// The report is not UTF-8.
fn compared(
    root: &Path,
    pins: &str,
    answers: Answers<'_>,
    summary: Option<&Path>,
) -> io::Result<Done> {
    let processes = Recorded::new(root, pins, answers);
    let mut out = Vec::new();
    let verdict = speed::run(&processes, root, "9.9.9", &mut out, summary);
    Ok(Done {
        verdict: verdict.map_err(|failure| failure.replace(&*root.to_string_lossy(), "ROOT")),
        printed: String::from_utf8(out).map_err(io::Error::other)?,
        ran: processes.ran.into_inner(),
        elsewhere: processes.elsewhere.into_inner(),
    })
}

/// Compare in the directory of the test `name`, without a summary.
///
/// # Errors
///
/// The directory cannot be made, or as [`compared`].
fn compare(name: &str, pins: &str, answers: Answers<'_>) -> io::Result<Done> {
    compared(&scratch(name)?, pins, answers, None)
}

/// The line of `command` where both sides take 10 ms.
fn even(command: &str) -> String {
    format!("{command}: 10.0 ms in the last release, 10.0 ms in this tree, ratio 1.00\n")
}

#[test]
fn each_side_is_built_by_its_own_compiler_then_every_case_is_timed() {
    let done = compare("speed-order", PINS, &ordinary).expect("the comparison runs");
    assert_eq!(done.verdict, Ok(()));
    assert_eq!(done.printed, COMMANDS.map(even).concat());

    let mut expected = [
        "git fetch --no-tags origin tag v9.9.9",
        "git archive --prefix=release/ --output ROOT/target/compare-speed/release.tar v9.9.9",
        "tar -xf ROOT/target/compare-speed/release.tar -C ROOT/target/compare-speed",
        "rustup toolchain install 1.97.1 --profile minimal --no-self-update",
        "rustup run 1.97.1 cargo build --release --locked -p edtf-cli \
         --manifest-path ROOT/target/compare-speed/release/Cargo.toml",
        "cargo build --release --locked -p edtf-cli",
        "ROOT/target/compare-speed/release/target/release/edtf validate 1985",
    ]
    .map(str::to_owned)
    .to_vec();
    for command in COMMANDS {
        let input = if command == "from-julian" {
            "julian-dates.txt"
        } else {
            "expressions.txt"
        };
        for tree in ["ROOT/target/compare-speed/release", "ROOT"] {
            let line =
                format!("{tree}/target/release/edtf {command} < ROOT/target/compare-speed/{input}");
            // One that is not counted, then the fifteen.
            expected.extend(vec![line; 16]);
        }
    }
    assert_eq!(done.ran, expected);
    assert!(done.elsewhere.is_empty(), "{:?}", done.elsewhere);
}

#[test]
fn a_ratio_of_exactly_two_is_not_a_finding_and_one_above_it_is() {
    let done = compare("speed-ratio", PINS, &|line| {
        if line.contains("compare-speed/release/target") {
            after(100)
        } else if line.starts_with("ROOT/target/release/edtf level") {
            after(200)
        } else if line.starts_with("ROOT/target/release/edtf info") {
            after(201)
        } else if line.starts_with("ROOT/target/release/edtf from-julian") {
            after(1_000)
        } else {
            after(10)
        }
    })
    .expect("the comparison runs");
    assert_eq!(
        done.verdict,
        Err(
            "info takes more than twice as long as in the last release\n\
             from-julian takes more than twice as long as in the last release"
                .to_owned()
        )
    );
    assert_eq!(
        done.printed,
        "validate: 100.0 ms in the last release, 10.0 ms in this tree, ratio 0.10\n\
         canonical: 100.0 ms in the last release, 10.0 ms in this tree, ratio 0.10\n\
         level: 100.0 ms in the last release, 200.0 ms in this tree, ratio 2.00\n\
         info: 100.0 ms in the last release, 201.0 ms in this tree, ratio 2.01\n\
         from-julian: 100.0 ms in the last release, 1000.0 ms in this tree, ratio 10.00\n"
    );
}

#[test]
fn the_first_run_is_not_counted_and_the_fastest_is_the_time() {
    let level = Cell::new(0_u32);
    let done = compare("speed-fastest", PINS, &|line| {
        if !line.starts_with("ROOT/target/release/edtf level") {
            return after(10);
        }
        level.set(level.get() + 1);
        after(match level.get() {
            1 => 1,
            9 => 12,
            _ => 15,
        })
    })
    .expect("the comparison runs");
    assert!(
        done.printed
            .contains("level: 10.0 ms in the last release, 12.0 ms in this tree, ratio 1.20\n"),
        "{}",
        done.printed
    );
}

#[test]
fn a_version_with_no_tag_is_refused_naming_the_tag() {
    let done = compare("speed-no-tag", PINS, &|line| {
        if line.starts_with("git fetch") {
            failed("fatal: couldn't find remote ref refs/tags/v9.9.9\n")
        } else {
            after(10)
        }
    })
    .expect("the comparison runs");
    assert_eq!(
        done.verdict,
        Err(
            "cannot fetch the last release's tag, v9.9.9, from origin: exit status: 1: \
             fatal: couldn't find remote ref refs/tags/v9.9.9"
                .to_owned()
        )
    );
    assert_eq!(done.ran, ["git fetch --no-tags origin tag v9.9.9"]);
}

#[test]
fn the_rust_version_is_read_from_a_string_a_table_and_a_list_of_either() {
    for (pins, version) in [
        ("rust = \"1.99.1\"", "1.99.1"),
        ("rust = { version = \"1.99.0\" }", "1.99.0"),
        ("rust = [\"1.98.0\", \"1.96.0\"]", "1.98.0"),
        ("rust = [{ version = \"1.97.0\" }, \"1.96.0\"]", "1.97.0"),
    ] {
        let done = compare("speed-pins", &format!("[tools]\n{pins}"), &ordinary)
            .expect("the comparison runs");
        assert_eq!(done.verdict, Ok(()));
        let install =
            format!("rustup toolchain install {version} --profile minimal --no-self-update");
        assert!(done.ran.contains(&install), "{pins}: {:?}", done.ran);
    }
}

#[test]
fn a_release_that_pins_no_rust_is_refused() {
    let names_none = "the first entry of tools.rust names no version";
    for (pins, said) in [
        ("", "no tools.rust"),
        ("[tools]\nnode = \"26\"", "no tools.rust"),
        ("[tools]\nrust = []", "tools.rust is empty"),
        ("[tools]\nrust = 1", names_none),
        (
            "[tools]\nrust = [{ profile = \"minimal\" }, \"1.96.0\"]",
            names_none,
        ),
    ] {
        let done = compare("speed-no-pin", pins, &ordinary).expect("the comparison runs");
        assert_eq!(
            done.verdict,
            Err(format!(
                "ROOT/target/compare-speed/release/mise.toml: {said}"
            ))
        );
    }
    let failure = compare("speed-no-pin", "[tools", &ordinary)
        .expect("the comparison runs")
        .verdict
        .expect_err("the table is not closed");
    assert!(
        failure.starts_with("ROOT/target/compare-speed/release/mise.toml: not TOML: "),
        "{failure}"
    );
}

#[test]
fn a_build_that_fails_is_an_error_naming_the_step() {
    for (begins, step) in [
        ("git archive", "export the last release"),
        ("tar", "unpack the last release"),
        (
            "rustup toolchain install",
            "install the last release's Rust, 1.97.1",
        ),
        ("rustup run", "build the last release"),
        ("cargo build", "build this tree"),
    ] {
        let done = compare("speed-step", PINS, &|line| {
            if line.starts_with(begins) {
                failed("the reason\n")
            } else {
                after(10)
            }
        })
        .expect("the comparison runs");
        assert_eq!(
            done.verdict,
            Err(format!("cannot {step}: exit status: 1: the reason"))
        );
        assert_eq!(done.printed, "");
    }
}

#[test]
fn a_run_that_does_not_exit_0_is_an_error_naming_the_case() {
    // The run that is not counted, and one that is.
    for failing in [1, 7] {
        let runs = Cell::new(0_u32);
        let done = compare("speed-run", PINS, &|line| {
            if !line.starts_with("ROOT/target/release/edtf info") {
                return after(10);
            }
            runs.set(runs.get() + 1);
            if runs.get() == failing {
                failed("2004-99: month is out of range\n")
            } else {
                after(10)
            }
        })
        .expect("the comparison runs");
        assert_eq!(
            done.verdict,
            Err(
                "info: ROOT/target/release/edtf: exit status: 1: 2004-99: month is out of range"
                    .to_owned()
            )
        );
        assert_eq!(done.printed, "");
    }
}

#[test]
fn a_command_the_release_lacks_is_reported_without_a_ratio() {
    let done = compare("speed-lacks", PINS, &|line| {
        if line.contains("compare-speed/release/target/release/edtf level") {
            failed("edtf: unknown command \"level\"\n\nUSAGE:\n")
        } else {
            after(10)
        }
    })
    .expect("the comparison runs");
    assert_eq!(done.verdict, Ok(()));
    assert!(
        done.printed
            .contains("\nlevel: 10.0 ms in this tree, and the last release lacks the command\n"),
        "{}",
        done.printed
    );
}

#[test]
fn a_command_this_tree_lacks_is_an_error() {
    let done = compare("speed-gone", PINS, &|line| {
        if line.starts_with("ROOT/target/release/edtf level") {
            failed("edtf: unknown command \"level\"\n")
        } else {
            after(10)
        }
    })
    .expect("the comparison runs");
    assert_eq!(
        done.verdict,
        Err("level: this tree lacks the command".to_owned())
    );
}

#[test]
fn the_report_adds_a_line_a_case_to_the_summary() {
    let root = scratch("speed-summary").expect("a scratch directory");
    let summary = root.join("summary.md");
    fs::write(&summary, "before\n").expect("the summary is written");
    let done =
        compared(&root, PINS, &ordinary, Some(summary.as_path())).expect("the comparison runs");
    assert_eq!(done.verdict, Ok(()));
    assert_eq!(done.printed, COMMANDS.map(even).concat());
    let lines = COMMANDS.map(|command| format!("- {}", even(command)));
    assert_eq!(
        fs::read_to_string(&summary).expect("the summary is read"),
        format!("before\n{}", lines.concat())
    );
}

#[test]
fn a_report_that_cannot_be_written_is_an_error() {
    let root = scratch("speed-unwritten").expect("a scratch directory");
    // A directory is no file to add to.
    let done = compared(&root, PINS, &ordinary, Some(root.as_path())).expect("the comparison runs");
    let failure = done.verdict.expect_err("the summary is a directory");
    assert!(
        failure.starts_with("cannot write the report: "),
        "{failure}"
    );
}

#[test]
fn the_inputs_are_the_fixtures_edtf_and_the_julian_dates() {
    let root = scratch("speed-inputs").expect("a scratch directory");
    let fixtures = root.join("tests/fixtures");
    for (name, text) in [
        (
            "nested/golden.json",
            r#"{"1984?": {"level": 1, "valid": true, "none": null}, "a note": ["2004-06/2006-08", "1985-13"]}"#,
        ),
        ("cases.json", r#"[{"edtf": "1984?"}, "156X"]"#),
        ("README.md", "\"1999\""),
    ] {
        fs::write(fixtures.join(name), text).expect("a fixture is written");
    }
    // Twice, so that the second finds what the first left.
    for _ in 0..2_u8 {
        let done = compared(&root, PINS, &ordinary, None).expect("the comparison runs");
        assert_eq!(done.verdict, Ok(()));
    }
    let read = |name: &str| {
        fs::read_to_string(root.join("target/compare-speed").join(name)).expect("an input is read")
    };
    assert_eq!(
        read("expressions.txt"),
        "156X\n1984?\n1985\n2004-06/2006-08\n".repeat(40)
    );

    let dates = read("julian-dates.txt");
    assert!(dates.starts_with("1500-01-01\n1500-01-02\n"));
    assert!(dates.ends_with("\n1917-12-30\n1917-12-31\n"));
    // 140 years, 35 of them leap years, 1500 among them.
    assert_eq!(dates.lines().count(), 140 * 365 + 35);
    assert!(dates.contains("\n1500-02-29\n1500-03-01\n"));
    assert!(dates.contains("\n1500-12-31\n1503-01-01\n"));
}

#[test]
fn a_fixture_that_is_not_json_is_refused() {
    let root = scratch("speed-not-json").expect("a scratch directory");
    fs::write(root.join("tests/fixtures/broken.json"), "[").expect("a fixture is written");
    let done = compared(&root, PINS, &ordinary, None).expect("the comparison runs");
    let failure = done.verdict.expect_err("the list is not closed");
    assert!(
        failure.starts_with("ROOT/tests/fixtures/broken.json: "),
        "{failure}"
    );
}

#[test]
fn a_string_the_release_refuses_is_left_out() {
    let root = scratch("speed-refused").expect("a scratch directory");
    fs::write(root.join("tests/fixtures/new.json"), r#"["1984", "1986"]"#)
        .expect("a fixture is written");
    let done = compared(
        &root,
        PINS,
        &|line| {
            if line.ends_with("compare-speed/release/target/release/edtf validate 1985") {
                failed("1985: refused\n")
            } else {
                after(10)
            }
        },
        None,
    )
    .expect("the comparison runs");
    assert_eq!(done.verdict, Ok(()));
    let written = fs::read_to_string(root.join("target/compare-speed/expressions.txt"))
        .expect("the input is read");
    assert_eq!(written, "1984\n1986\n".repeat(40));
}

#[test]
fn an_empty_list_of_expressions_is_refused() {
    let done = compare("speed-empty", PINS, &|line| {
        if line.ends_with("edtf validate 1985") {
            failed("1985: refused\n")
        } else {
            after(10)
        }
    })
    .expect("the comparison runs");
    assert_eq!(
        done.verdict,
        Err("no EDTF string of tests/fixtures is accepted by both sides".to_owned())
    );
    assert_eq!(done.printed, "");
}

#[test]
fn a_release_binary_that_cannot_be_started_is_an_error() {
    let root = scratch("speed-unstarted").expect("a scratch directory");
    let processes = Unstarted(Recorded::new(&root, PINS, &ordinary));
    let failure = speed::run(&processes, &root, "9.9.9", &mut Vec::new(), None)
        .expect_err("the binary is not there");
    let binary = root.join("target/compare-speed/release/target/release/edtf");
    assert_eq!(failure, format!("{}: not there", binary.display()));
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `edtf` — command-line EDTF (ISO 8601-2:2019 Annex A) validator.
//!
//! ```text
//! edtf validate <EXPR>...     exit 0 if all valid; prints one line per input
//! edtf canonical <EXPR>...    print the spec-preferred form of each input
//! edtf level <EXPR>...        print the conformance level (0/1/2) of each text
//! edtf info <EXPR>...         print a JSON summary of each input
//! edtf relation <A> <B>       three-valued temporal relation between A and B
//! edtf from-julian <DATE>...  Julian (O.S.) date to proleptic-Gregorian EDTF
//! edtf normalize <PROSE>...   print the EDTF of each prose date, as JSON
//! ```
//!
//! A `-` among the inputs stands for the newline-separated inputs on
//! stdin, read in its place; a second `-` adds nothing. With no inputs at
//! all, stdin is read. Handy for validating whole data files:
//! `cut -f3 dates.tsv | edtf validate -`. `relation` reads no stdin.
//!
//! An input that is not UTF-8, argument or line of stdin, is reported and
//! fails the run, and the inputs after it are still read.
//!
//! A leading `--` after the command is skipped; inputs that begin with
//! `-` need no `--`.
//!
//! `normalize` prints the object the wasm binding's `normalize` returns,
//! with the input added, and fails if any input is a `noMatch`. It alone
//! takes options, before its first input: `--lang=en|ru`,
//! `--order=day-first|month-first` and `--century=<FIRST YEAR>`. There a
//! leading `--` ends the options.
//!
//! What a command prints for an input an earlier release accepted is
//! public API: changing one is a major version ([Stability]).
//!
//! [Stability]: https://github.com/monumental-archive/edtf#stability

extern crate alloc;

use alloc::borrow::Cow;
use core::fmt::Arguments;
use std::{
    env::args_os,
    ffi::{OsStr, OsString},
    io::{BufRead, Write, stderr, stdin, stdout},
    process::ExitCode,
};

use edtf_core::Edtf;
use edtf_normalize::{Century, Language, NumericOrder, Options, Outcome, normalize_with};
use serde_json::{Value, json};

/// The `--help` text, and the usage line every argument error prints.
const USAGE: &str = "\
edtf \u{2014} EDTF (ISO 8601-2:2019 Annex A) validator, levels 0-2

USAGE:
    edtf <COMMAND> [EXPR]...      operate on arguments
    edtf <COMMAND> [EXPR]... - [EXPR]...
                                  at '-', read newline-separated inputs
                                  from stdin; a second '-' adds nothing
    edtf <COMMAND>                (with piped stdin) same as '-'
    edtf relation <A> <B>         compare exactly two expressions
    edtf normalize [OPTION]... [PROSE]...
                                  options come before the first input

    a leading '--' after the command is skipped; inputs that begin with
    '-' need no '--'. For normalize a leading '--' ends the options.

    an input that is not UTF-8, argument or line of stdin, is reported
    and fails the run; the inputs after it are still read.

COMMANDS:
    validate     check inputs; exit 0 only if every input is valid EDTF
    canonical    print the spec-preferred form of each valid input
    level        print the conformance level (0, 1 or 2) of each text as
        given: '?1985' is 2, and its canonical form '1985?' is 1
    info         print a JSON summary (kind, precision, bounds, flags);
        its level is that of the canonical form
    relation     three-valued temporal relation between two expressions
        (e.g. 'definitely before', 'possibly overlaps, ...')
    from-julian  convert proleptic Julian (Old Style) dates to Gregorian
        EDTF; input Y, Y-MM or Y-MM-DD (astronomical years). Year/month
        precision prints an interval, never a bare 'converted' year \u{2014}
        Julian 1917 is 1917-01-14/1918-01-13. A result outside the
        years -9999 to 9999 has a 'Y' year: 9999-12-31 is Y10000-03-13.
        Only a year of more than 18 digits is refused
    normalize    read prose dates ('circa 1920'); print one JSON object
        per input: normalized, ambiguous (every reading) or noMatch;
        exit 0 only if no input is a noMatch

OPTIONS:
    -h, --help       show this help
    -V, --version    show version

NORMALIZE OPTIONS:
    --lang=en|ru                    language of the prose (default en)
    --order=day-first|month-first   how to read 12/04/1985
    --century=<FIRST YEAR>          century of 'the 80s': one to four
        digits, a multiple of 100 from 0 to 9900, e.g. 1900
";

fn main() -> ExitCode {
    let arguments: Vec<OsString> = args_os().skip(1).collect();
    run(
        &arguments,
        stdin().lock(),
        &mut stdout().lock(),
        &mut stderr().lock(),
    )
}

/// The whole program: the arguments after the program name, a reader for
/// stdin and writers for stdout and stderr, to the exit code.
///
/// `main` hands it the process's own; the tests hand it their own.
fn run(
    args: &[OsString],
    stdin: impl BufRead,
    out: &mut impl Write,
    err: &mut impl Write,
) -> ExitCode {
    let ok = match Command::parse(args) {
        Command::Help => write!(out, "{USAGE}").is_ok(),
        Command::Version => writeln!(out, "edtf {}", env!("CARGO_PKG_VERSION")).is_ok(),
        Command::Unknown(other) => refuse(
            err,
            format_args!(
                "edtf: unknown command {:?}\n\n{USAGE}",
                other.to_string_lossy()
            ),
        ),
        Command::BadOption(error) => refuse(err, format_args!("edtf: {error}\n\n{USAGE}")),
        Command::Relation(rest) => relation(rest, out, err),
        Command::Each(each, []) => each_line(each, stdin, out, err),
        Command::Each(each, inputs) => each_operand(each, inputs, stdin, out, err),
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The command line, parsed once: what to do, and what it acts on.
enum Command<'args> {
    /// `-h`, `--help`, `help`, or no command at all.
    Help,
    /// `-V` or `--version`.
    Version,
    /// A command applied to each input in turn, with its operands: an
    /// input each, or `-` for the lines of stdin. None at all is stdin too.
    Each(Each, &'args [OsString]),
    /// `relation`, with every argument after the command.
    Relation(&'args [OsString]),
    /// `normalize` with an option it cannot take, and why.
    BadOption(String),
    /// Anything else in the command's place.
    Unknown(&'args OsStr),
}

/// The commands that handle each input on its own.
#[derive(Clone, Copy)]
enum Each {
    /// `validate`: report the level of each input's text, or refuse it.
    Validate,
    /// `canonical`: print each input's spec-preferred form.
    Canonical,
    /// `level`: print the conformance level of each input's text.
    Level,
    /// `info`: print each input's JSON summary.
    Info,
    /// `from-julian`: convert each Julian date to Gregorian EDTF.
    FromJulian,
    /// `normalize`: print each prose date's JSON summary.
    Normalize(Options),
}

impl<'args> Command<'args> {
    /// Parse the arguments after the program name.
    fn parse(args: &'args [OsString]) -> Self {
        let Some((command, after)) = args.split_first() else {
            return Self::Help;
        };
        let each = match command.to_str() {
            Some("-h" | "--help" | "help") => return Self::Help,
            Some("-V" | "--version") => return Self::Version,
            Some("relation") => return Self::Relation(operands(after)),
            Some("validate") => Each::Validate,
            Some("canonical") => Each::Canonical,
            Some("level") => Each::Level,
            Some("info") => Each::Info,
            Some("from-julian") => Each::FromJulian,
            Some("normalize") => {
                return match leading_options(after) {
                    Ok((options, rest)) => Self::Each(Each::Normalize(options), operands(rest)),
                    Err(error) => Self::BadOption(error),
                };
            }
            _ => return Self::Unknown(command),
        };
        Self::Each(each, operands(after))
    }
}

/// The operands among the arguments after a command and its options.
///
/// Every one is an operand, verbatim, except one leading `--`
/// end-of-options marker, which is dropped (#329). No other argument is an
/// option: `-0500` and `-` (stdin) stay operands.
fn operands(args: &[OsString]) -> &[OsString] {
    match args {
        [marker, tail @ ..] if marker == "--" => tail,
        _ => args,
    }
}

/// The options that lead `normalize`'s arguments, and the arguments after
/// them. The first argument that is not one of the three names, with or
/// without a `=`, ends them.
///
/// # Errors
///
/// An option with no value, with one it does not take, or given twice.
fn leading_options(mut args: &[OsString]) -> Result<(Options, &[OsString]), String> {
    let (mut language, mut numeric_order, mut century) = (None, None, None);
    while let [first, rest @ ..] = args {
        // An option that is not UTF-8 keeps its name here, and U+FFFD is in
        // no value an option takes. An input is decoded by `text`.
        let argument = first.to_string_lossy();
        let (name, value) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (&*argument, None),
        };
        match name {
            "--lang" => set(
                &mut language,
                value.and_then(read_language),
                &argument,
                "--lang=en|ru",
            )?,
            "--order" => set(
                &mut numeric_order,
                value.and_then(read_numeric_order),
                &argument,
                "--order=day-first|month-first",
            )?,
            "--century" => set(
                &mut century,
                value.and_then(read_century),
                &argument,
                "--century=<FIRST YEAR>, one to four digits, a multiple of 100 from 0 to 9900",
            )?,
            _ => break,
        }
        args = rest;
    }
    let mut options = Options::default();
    options.language = language.unwrap_or_default();
    options.numeric_order = numeric_order;
    options.default_century = century;
    Ok((options, args))
}

/// Set one option to the `value` read from its `argument`.
///
/// # Errors
///
/// There is no value, because the argument is not of the form `expected`;
/// or the option is already set.
fn set<T>(
    option: &mut Option<T>,
    value: Option<T>,
    argument: &str,
    expected: &str,
) -> Result<(), String> {
    let read = value.ok_or_else(|| format!("{argument}: expected {expected}"))?;
    if option.replace(read).is_some() {
        return Err(format!("{argument}: the option is given twice"));
    }
    Ok(())
}

/// The value of `--lang`.
fn read_language(value: &str) -> Option<Language> {
    match value {
        "en" => Some(Language::English),
        "ru" => Some(Language::Russian),
        _ => None,
    }
}

/// The value of `--order`.
fn read_numeric_order(value: &str) -> Option<NumericOrder> {
    match value {
        "day-first" => Some(NumericOrder::DayFirst),
        "month-first" => Some(NumericOrder::MonthFirst),
        _ => None,
    }
}

/// The value of `--century`: one to four ASCII digits. The integer parser
/// alone would also take a sign, and any number of leading zeros.
fn read_century(value: &str) -> Option<Century> {
    if value.len() > 4 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Century::new(value.parse().ok()?)
}

impl Each {
    /// Handle one input: its line to `out`, or its diagnostic to `err`.
    /// Returns false if the input was refused, its line not written, or its
    /// prose a `noMatch`.
    fn apply(self, input: &str, out: &mut impl Write, err: &mut impl Write) -> bool {
        let result = match self {
            // A Julian date, not an EDTF expression: `edtf-calendars` reads it.
            Self::FromJulian => edtf_calendars::parse_julian(input)
                .and_then(|(year, month, day)| edtf_calendars::convert(year, month, day))
                .map(|value| value.to_string())
                .map_err(|error| error.to_string()),
            Self::Validate => text_level(input).map(|level| format!("{input}: ok (level {level})")),
            Self::Canonical => parsed(input, Edtf::to_string),
            Self::Level => text_level(input).map(|level| level.to_string()),
            Self::Info => parsed(input, |edtf| json_line(input, json!(edtf.summary()))),
            Self::Normalize(options) => return normalize(input, options, out),
        };
        match result {
            Ok(line) => writeln!(out, "{line}").is_ok(),
            Err(error) => refuse(err, format_args!("{input}: {error}")),
        }
    }
}

/// What `print` makes of the EDTF expression `input`.
///
/// # Errors
///
/// The parser's words, when `input` is not one.
fn parsed(input: &str, print: impl FnOnce(&Edtf) -> String) -> Result<String, String> {
    match &Edtf::parse(input) {
        Ok(edtf) => Ok(print(edtf)),
        Err(error) => Err(error.to_string()),
    }
}

/// The level of the text `input`, as written.
///
/// # Errors
///
/// The parser's words, when `input` is not EDTF: a text has no level exactly
/// where the parser refuses it.
fn text_level(input: &str) -> Result<u8, String> {
    edtf_core::level(input).ok_or_else(|| {
        Edtf::parse(input)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default()
    })
}

/// The text of one input, or its diagnostic to `err` if it is not UTF-8.
///
/// `decoded` is the input as a lossy decoder of the standard library gives
/// it, which borrows an input that is UTF-8, and owns the text of one in
/// which it had to put a U+FFFD.
fn text<'input>(decoded: Cow<'input, str>, err: &mut impl Write) -> Option<&'input str> {
    match decoded {
        Cow::Borrowed(input) => Some(input),
        Cow::Owned(lossy) => {
            refuse(err, format_args!("{lossy}: not valid UTF-8"));
            None
        }
    }
}

/// Apply `each` to every operand in order: an input verbatim, or, at a `-`,
/// the lines of `stdin`. The first `-` takes `stdin`, so a later one adds
/// nothing. An empty operand is an error, and so is one that is not UTF-8.
fn each_operand(
    each: Each,
    operands: &[OsString],
    stdin: impl BufRead,
    out: &mut impl Write,
    err: &mut impl Write,
) -> bool {
    let mut unread = Some(stdin);
    let mut ok = true;
    for operand in operands {
        ok &= if operand == "-" {
            unread
                .take()
                .is_none_or(|lines| each_line(each, lines, out, err))
        } else {
            text(operand.to_string_lossy(), err).is_some_and(|input| each.apply(input, out, err))
        };
    }
    ok
}

/// Apply `each` to every non-empty line of `stdin`. A line ends at a line
/// feed, or at a carriage return and a line feed. One that is not UTF-8 is
/// an error, as such an operand is, and the next line is read. A read that
/// fails ends the reading and fails the run.
fn each_line(
    each: Each,
    mut stdin: impl BufRead,
    out: &mut impl Write,
    err: &mut impl Write,
) -> bool {
    let mut ok = true;
    let mut read = Vec::new();
    loop {
        read.clear();
        match stdin.read_until(b'\n', &mut read) {
            Ok(0) => return ok,
            Ok(_) => {}
            Err(error) => return refuse(err, format_args!("edtf: stdin: {error}")),
        }
        let ([line @ .., b'\r', b'\n'] | [line @ .., b'\n'] | line) = read.as_slice();
        if !line.is_empty() {
            ok &= text(String::from_utf8_lossy(line), err)
                .is_some_and(|input| each.apply(input, out, err));
        }
    }
}

/// `edtf relation <A> <B>`: print the three-valued temporal relation.
fn relation(rest: &[OsString], out: &mut impl Write, err: &mut impl Write) -> bool {
    let [first, second] = rest else {
        return refuse(
            err,
            format_args!("edtf: relation takes exactly two expressions\n\n{USAGE}"),
        );
    };
    let mut parse = |operand: &OsStr| {
        let input = text(operand.to_string_lossy(), err)?;
        match Edtf::parse(input) {
            Ok(parsed) => Some(parsed),
            Err(error) => {
                refuse(err, format_args!("{input}: {error}"));
                None
            }
        }
    };
    let (Some(earlier), Some(later)) = (parse(first), parse(second)) else {
        return false;
    };
    writeln!(out, "{}", earlier.relation(&later)).is_ok()
}

/// Write one diagnostic line to `err`, and fail.
///
/// Every diagnostic accompanies a failure, so one that cannot be written
/// changes nothing: the run fails either way.
fn refuse(err: &mut impl Write, message: Arguments<'_>) -> bool {
    let _unwritten = writeln!(err, "{message}");
    false
}

/// `edtf normalize`, for one input: print the normaliser's summary of it.
///
/// Returns false if the prose is a `noMatch`, which is an answer and so
/// goes to `out`, or if the line is not written.
fn normalize(input: &str, options: Options, out: &mut impl Write) -> bool {
    let outcome = normalize_with(input, options);
    let written = writeln!(out, "{}", json_line(input, json!(outcome.summary()))).is_ok();
    written && !matches!(outcome, Outcome::NoMatch { reason: _ })
}

/// The JSON object a command prints for one input: its `summary`, which is
/// an object, with the input added.
fn json_line(input: &str, mut summary: Value) -> String {
    if let Some(object) = summary.as_object_mut() {
        object.insert("input".into(), input.into());
    }
    summary.to_string()
}

#[cfg(test)]
mod tests {
    use core::iter::repeat_n;
    use std::io::{self, BufReader, Read};

    use proptest::prelude::*;

    use super::*;

    /// What one run of the program did.
    #[derive(Debug, PartialEq)]
    struct Ran {
        success: bool,
        out: String,
        err: String,
    }

    /// Run the program on `args` with `stdin`, capturing both writers.
    fn edtf(args: &[impl AsRef<OsStr>], stdin: &[u8]) -> Ran {
        edtf_reading(args, stdin)
    }

    /// The same, with any reader for stdin.
    fn edtf_reading(args: &[impl AsRef<OsStr>], stdin: impl BufRead) -> Ran {
        let owned: Vec<OsString> = args.iter().map(|arg| arg.as_ref().to_owned()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&owned, stdin, &mut out, &mut err);
        Ran {
            success: code == ExitCode::SUCCESS,
            out: String::from_utf8(out).expect("stdout is UTF-8"),
            err: String::from_utf8(err).expect("stderr is UTF-8"),
        }
    }

    /// A reader that fails once, and is at its end after that.
    struct FailsOnce(Option<io::Error>);

    impl Read for FailsOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.take().map_or(Ok(0), Err)
        }
    }

    /// A stdin that gives `before`, fails to read once, and would then give
    /// `behind`.
    fn failing_between(before: &[u8], behind: &[u8]) -> impl BufRead {
        let failure = FailsOnce(Some(io::Error::other("the disk is gone")));
        before.chain(BufReader::new(failure)).chain(behind)
    }

    /// `cmd` followed by `before`, then `inputs`, as one argument list.
    fn argv<'args>(
        cmd: &'args str,
        before: &[&'args str],
        inputs: &'args [impl AsRef<OsStr>],
    ) -> Vec<&'args OsStr> {
        let mut args = vec![OsStr::new(cmd)];
        args.extend(before.iter().map(|&arg| OsStr::new(arg)));
        args.extend(inputs.iter().map(AsRef::as_ref));
        args
    }

    /// The same inputs as stdin lines.
    fn lines(inputs: &[impl AsRef<OsStr>]) -> Vec<u8> {
        inputs
            .iter()
            .flat_map(|input| [input.as_ref().as_encoded_bytes(), b"\n"].concat())
            .collect()
    }

    /// The commands that take each input on its own.
    const EACH: [&str; 6] = [
        "validate",
        "canonical",
        "level",
        "info",
        "from-julian",
        "normalize",
    ];

    /// Inputs that exercise every command's success path, and a near miss.
    const SAMPLES: [&str; 18] = [
        "1985",
        "1985-04-12",
        "-0500",
        "1985-04-12/..",
        "2004-06~",
        "156X-12-25",
        "2001-21",
        "?2004-?06-?11",
        "[1667,1668]",
        "Y-170000002",
        "1917-10-25",
        "-0044-03-15",
        "+1917-10-25",
        "1985-02-30",
        "circa 1920",
        "12/04/1985",
        "the 80s",
        "около 1920 г.",
    ];

    fn command() -> impl Strategy<Value = &'static str> {
        prop::sample::select(&EACH[..])
    }

    /// One non-empty input that can also be a stdin line: valid and
    /// near-valid EDTF and Julian text, option-shaped strings, and
    /// anything else without a line break.
    fn input() -> impl Strategy<Value = String> {
        prop_oneof![
            prop::sample::select(&SAMPLES[..]).prop_map(str::to_owned),
            "-?[0-9X]{1,5}(-[0-9]{1,2}){0,2}[?~%]?",
            Just("--".to_owned()),
            Just("-".to_owned()),
            "-{1,2}[^\n\r]{0,8}",
            "[^\n\r]{1,12}",
        ]
    }

    /// `texts` but a `-`, which as an operand is stdin and as a stdin line
    /// is an input.
    fn verbatim(texts: impl Strategy<Value = String>) -> impl Strategy<Value = String> {
        texts.prop_filter("a `-` operand is stdin", |text| text != "-")
    }

    /// Inputs that may follow a `--` marker, each read as it stands.
    fn marked_inputs() -> impl Strategy<Value = Vec<String>> {
        prop::collection::vec(verbatim(input()), 1..6)
    }

    /// Inputs that may be the arguments as they stand: also not led by
    /// `--`, which is the marker.
    fn inputs() -> impl Strategy<Value = Vec<String>> {
        marked_inputs().prop_filter("a leading `--` is the marker", |inputs| {
            inputs.first().is_some_and(|first| first != "--")
        })
    }

    /// The same, and among them inputs that are not UTF-8, where an
    /// argument can be one.
    fn encoded_inputs() -> impl Strategy<Value = Vec<OsString>> {
        let encoded = prop_oneof![
            input().prop_map(OsString::from),
            any_arg().prop_filter("no argument and no line", |arg| {
                !arg.is_empty()
                    && !arg
                        .as_encoded_bytes()
                        .iter()
                        .any(|byte| b"\n\r\0".contains(byte))
            }),
        ]
        .prop_filter("a `-` operand is stdin", |arg| arg != "-");
        prop::collection::vec(encoded, 1..6).prop_filter("a leading `--` is the marker", |inputs| {
            inputs.first().is_some_and(|first| first != "--")
        })
    }

    /// Whether `cmd` reads the first of `inputs` as an option: `normalize`
    /// alone has any, and only before its first input.
    fn leads_with_an_option(cmd: &str, inputs: &[impl AsRef<OsStr>]) -> bool {
        cmd == "normalize"
            && inputs.first().is_some_and(|first| {
                let argument = first.as_ref().to_string_lossy();
                let name = argument
                    .split_once('=')
                    .map_or(&*argument, |(name, _)| name);
                ["--lang", "--order", "--century"].contains(&name)
            })
    }

    /// What one option of `normalize` is given as, if at all: its argument,
    /// and the member of the wasm binding's options that says the same, or
    /// `None` where the argument is refused.
    type Given = Option<(OsString, Option<(String, Value)>)>;

    /// The option `name`: absent, a name with no `=`, or a name and a value.
    /// The value is a `documented` spelling, one with a character too many,
    /// or anything an argument can hold. It is taken if and only if it is
    /// documented, and is then the member `key` of the wasm binding's
    /// options, with the value beside the spelling.
    fn normalize_option(
        name: &'static str,
        key: &'static str,
        documented: Vec<(String, Value)>,
    ) -> impl Strategy<Value = Given> {
        let spellings: Vec<String> = documented
            .iter()
            .map(|(spelling, _)| spelling.clone())
            .collect();
        let spelling = prop::sample::select(spellings);
        let value = prop_oneof![
            6 => spelling.clone().prop_map(OsString::from),
            1 => ("[-+0 ]?", spelling, "[0 ]?")
                .prop_map(|(before, middle, after)| format!("{before}{middle}{after}").into()),
            1 => any::<String>().prop_map(OsString::from),
            1 => any_arg(),
        ];
        prop_oneof![
            4 => Just(None),
            1 => Just(Some((name.into(), None))),
            9 => value.prop_map(move |given| {
                let meaning = documented
                    .iter()
                    .find(|(word, _)| given == word.as_str())
                    .map(|(_, meaning)| (key.to_owned(), meaning.clone()));
                let mut argument = OsString::from(format!("{name}="));
                argument.push(given);
                Some((argument, meaning))
            }),
        ]
    }

    /// The options of `normalize` in any order, each at most once: their
    /// arguments, and the wasm binding's options that say the same, or
    /// `None` where one of them is refused.
    fn normalize_options() -> impl Strategy<Value = (Vec<OsString>, Option<String>)> {
        let words = |pairs: [(&str, &str); 2]| {
            pairs
                .map(|(spelling, meaning)| (spelling.to_owned(), meaning.into()))
                .to_vec()
        };
        let centuries = (0_u16..=9900)
            .step_by(100)
            .flat_map(|year| (1..=4).map(move |width| (format!("{year:0width$}"), year.into())))
            .collect();
        [
            normalize_option("--lang", "language", words([("en", "en"), ("ru", "ru")])),
            normalize_option(
                "--order",
                "numericOrder",
                words([("day-first", "dayFirst"), ("month-first", "monthFirst")]),
            ),
            normalize_option("--century", "defaultCentury", centuries),
        ]
        .prop_map(|options| options.into_iter().flatten().collect::<Vec<_>>())
        .prop_shuffle()
        .prop_map(|given| {
            let (args, members): (Vec<_>, Vec<_>) = given.into_iter().unzip();
            let options: Option<serde_json::Map<_, _>> = members.into_iter().collect();
            (args, options.map(|json| Value::Object(json).to_string()))
        })
    }

    /// The JSON object on each line of `out`.
    ///
    /// # Errors
    ///
    /// A line is not JSON.
    fn objects(out: &str) -> serde_json::Result<Vec<Value>> {
        out.lines().map(serde_json::from_str).collect()
    }

    /// Whether a printed summary is a `noMatch`.
    fn is_no_match(summary: &Value) -> bool {
        summary.get("kind") == Some(&"noMatch".into())
    }

    /// Julian text, well and badly formed.
    fn julian_input() -> impl Strategy<Value = String> {
        prop_oneof!["[-+]?[0-9]{1,6}(-[0-9]{1,2}){0,2}", "[^\n\r]{1,12}",]
    }

    /// Any argument the process can receive: on Unix, any bytes at all.
    #[cfg(unix)]
    fn any_arg() -> impl Strategy<Value = OsString> {
        use std::os::unix::ffi::OsStringExt as _;

        prop::collection::vec(any::<u8>(), 0..32).prop_map(OsString::from_vec)
    }

    /// Any argument that is text, where no other can be built from bytes.
    #[cfg(not(unix))]
    fn any_arg() -> impl Strategy<Value = OsString> {
        any::<String>().prop_map(OsString::from)
    }

    /// An argument list of any shape: command words, markers, the options
    /// of `normalize`, inputs and anything else an argument can hold.
    fn any_args() -> impl Strategy<Value = Vec<OsString>> {
        let word = prop_oneof![
            prop::sample::select(
                &[
                    "validate",
                    "canonical",
                    "level",
                    "info",
                    "from-julian",
                    "normalize",
                    "relation",
                    "help",
                    "-h",
                    "--help",
                    "-V",
                    "--version",
                    "--",
                    "-",
                ][..]
            )
            .prop_map(OsString::from),
            input().prop_map(OsString::from),
            any_arg(),
        ];
        let words = prop_oneof![
            4 => word.prop_map(|arg| vec![arg]),
            1 => normalize_options().prop_map(|(args, _)| args),
        ];
        prop::collection::vec(words, 0..6).prop_map(|args| args.concat())
    }

    /// What `edtf-calendars` returns for one Julian date's text.
    ///
    /// # Errors
    ///
    /// Whatever `parse_julian` or `convert` refuses the text with.
    fn julian(input: &str) -> Result<Edtf, edtf_calendars::CalendarError> {
        let (year, month, day) = edtf_calendars::parse_julian(input)?;
        edtf_calendars::convert(year, month, day)
    }

    proptest! {
        /// It returns, for any arguments and any stdin bytes, and fails
        /// exactly when it reports something on stderr or, for `normalize`
        /// alone, prints a `noMatch`.
        #[test]
        fn returns_for_any_arguments_and_stdin(
            args in any_args(),
            stdin in prop_oneof![
                prop::collection::vec(any::<u8>(), 0..64),
                inputs().prop_map(|inputs| lines(&inputs)),
            ],
        ) {
            let run = edtf(&args, &stdin);
            let no_match = args.first().is_some_and(|command| command == "normalize")
                && objects(&run.out).expect("each line is JSON").iter().any(is_no_match);
            prop_assert_eq!(run.success, run.err.is_empty() && !no_match, "{}", run.err);
        }

        /// `validate` exits success exactly when every input is valid EDTF.
        #[test]
        fn validate_succeeds_exactly_when_every_input_is_valid(inputs in inputs()) {
            let run = edtf(&argv("validate", &[], &inputs), b"");
            prop_assert_eq!(
                run.success,
                inputs.iter().all(|input| edtf_core::is_valid(input))
            );
        }

        /// The same non-empty inputs as arguments and as stdin lines (after
        /// `-`, or after the bare command) print the same and exit alike,
        /// UTF-8 or not.
        #[test]
        fn arguments_and_stdin_lines_agree(
            cmd in command(),
            inputs in encoded_inputs(),
            dash in any::<bool>(),
        ) {
            prop_assume!(!leads_with_an_option(cmd, &inputs));
            let stdin_args: &[&str] = if dash { &[cmd, "-"] } else { &[cmd] };
            prop_assert_eq!(
                edtf(&argv(cmd, &[], &inputs), b""),
                edtf(stdin_args, &lines(&inputs))
            );
        }

        /// One leading `--` after the command is dropped; a second is an
        /// input, and so is any input beginning with `-`: after the marker
        /// the arguments do exactly what the same stdin lines do.
        #[test]
        fn one_leading_double_dash_is_dropped(cmd in command(), inputs in marked_inputs()) {
            let marked = edtf(&argv(cmd, &["--"], &inputs), b"");
            let from_stdin = edtf(&[cmd], &lines(&inputs));
            prop_assert_eq!(marked, from_stdin);
        }

        /// A `-` stands for the lines of stdin wherever it is: `before`,
        /// `-`, `after` do exactly what `before`, the lines, `after` do,
        /// with and without the marker.
        #[test]
        fn a_dash_is_the_lines_of_stdin_in_its_place(
            cmd in command(),
            marker in any::<bool>(),
            before in prop::collection::vec(verbatim(input()), 0..4),
            piped in prop::collection::vec(verbatim(input()), 0..4),
            after in prop::collection::vec(verbatim(input()), 0..4),
        ) {
            let spliced = [before.as_slice(), &piped, &after].concat();
            prop_assume!(
                marker
                    || !(leads_with_an_option(cmd, &spliced)
                        || spliced.first().is_some_and(|first| first == "--"))
            );
            let dash = ["-".to_owned()];
            let dashed = [before.as_slice(), &dash, &after].concat();
            let lead: &[&str] = if marker { &["--"] } else { &[] };
            prop_assert_eq!(
                edtf(&argv(cmd, lead, &dashed), &lines(&piped)),
                edtf(&argv(cmd, lead, &spliced), b"")
            );
        }

        /// `relation` skips the same marker before its two expressions.
        #[test]
        fn relation_drops_one_leading_double_dash(first in input(), second in input()) {
            prop_assume!(first != "--");
            prop_assert_eq!(
                edtf(&["relation", "--", &first, &second], b""),
                edtf(&["relation", &first, &second], b"")
            );
        }

        /// `info` prints one JSON object per valid input, equal to core's
        /// summary with the input added, and exits success exactly when
        /// every input is valid.
        #[test]
        fn info_prints_the_core_summary_of_each_valid_input(inputs in inputs()) {
            let run = edtf(&argv("info", &[], &inputs), b"");
            let printed = objects(&run.out).expect("each line is JSON");
            let expected: Vec<Value> = inputs
                .iter()
                .filter_map(|input| Edtf::parse(input).ok().map(|parsed| (input, parsed)))
                .map(|(input, parsed)| {
                    let mut json = json!(parsed.summary());
                    json.as_object_mut()
                        .expect("a summary is a JSON object")
                        .insert("input".into(), input.as_str().into());
                    json
                })
                .collect();
            prop_assert_eq!(run.success, expected.len() == inputs.len());
            prop_assert_eq!(printed, expected);
        }

        /// An option's value is taken if and only if it is a documented
        /// spelling. Then `normalize` prints one JSON object per input,
        /// equal to the wasm binding's under the same options with the
        /// input added, and exits success exactly when none is a `noMatch`.
        /// Otherwise it fails, and prints the usage on stderr alone.
        #[test]
        fn normalize_prints_what_the_wasm_binding_returns(
            (options, meaning) in normalize_options(),
            inputs in marked_inputs(),
        ) {
            let mut args = options;
            args.push("--".into());
            args.extend(inputs.iter().map(OsString::from));
            let run = edtf(&argv("normalize", &[], &args), b"");
            let Some(json) = meaning else {
                prop_assert!(!run.success);
                prop_assert_eq!(run.out, "");
                prop_assert!(run.err.ends_with(&format!("\n\n{USAGE}\n")), "{}", run.err);
                return Ok(());
            };
            let expected: Vec<Value> = inputs
                .iter()
                .map(|input| {
                    let returned = edtf_wasm::normalize(input, Some(json.clone()))
                        .expect("the options are valid");
                    let mut object: Value =
                        serde_json::from_str(&returned).expect("the binding returns JSON");
                    object
                        .as_object_mut()
                        .expect("a summary is a JSON object")
                        .insert("input".into(), input.as_str().into());
                    object
                })
                .collect();
            prop_assert_eq!(run.success, !expected.iter().any(is_no_match));
            prop_assert_eq!(objects(&run.out).expect("each line is JSON"), expected);
            prop_assert_eq!(run.err, "");
        }

        /// `from-julian` prints what `edtf-calendars` returns for each
        /// input, and exits success exactly when it returns a value for all.
        #[test]
        fn from_julian_prints_what_calendars_returns(
            inputs in prop::collection::vec(verbatim(julian_input()), 1..6)
                .prop_filter("a leading `--` is the marker", |inputs| {
                    inputs.first().is_some_and(|first| first != "--")
                }),
        ) {
            let run = edtf(&argv("from-julian", &[], &inputs), b"");
            let converted: Vec<_> = inputs.iter().map(|input| julian(input)).collect();
            let expected: Vec<String> =
                converted.iter().flatten().map(ToString::to_string).collect();
            let printed: Vec<String> = run.out.lines().map(str::to_owned).collect();
            prop_assert_eq!(run.success, converted.iter().all(Result::is_ok));
            prop_assert_eq!(printed, expected);
        }

        /// An empty stdin line is skipped: blank lines anywhere change
        /// nothing.
        #[test]
        fn empty_stdin_lines_are_skipped(
            cmd in command(),
            inputs in inputs(),
            blanks in prop::collection::vec(0_usize..3, 1..7),
        ) {
            let mut padded = Vec::new();
            for (index, blank) in blanks.iter().enumerate() {
                padded.extend(repeat_n(b'\n', *blank));
                if let Some(input) = inputs.get(index) {
                    padded.extend_from_slice(input.as_bytes());
                    padded.push(b'\n');
                }
            }
            for input in inputs.iter().skip(blanks.len()) {
                padded.extend_from_slice(input.as_bytes());
                padded.push(b'\n');
            }
            prop_assert_eq!(edtf(&[cmd], &padded), edtf(&[cmd], &lines(&inputs)));
        }

        /// An empty argument is an error, wherever it stands: a diagnostic,
        /// or `normalize`'s `noMatch`.
        #[test]
        fn an_empty_argument_is_an_error(
            cmd in command(),
            inputs in inputs(),
            at in any::<prop::sample::Index>(),
        ) {
            let mut with_empty = inputs;
            with_empty.insert(at.index(with_empty.len().saturating_add(1)), String::new());
            prop_assume!(!leads_with_an_option(cmd, &with_empty));
            let run = edtf(&argv(cmd, &[], &with_empty), b"");
            prop_assert!(!run.success);
            if cmd == "normalize" {
                let printed = objects(&run.out).expect("each line is JSON");
                prop_assert!(
                    printed
                        .iter()
                        .any(|object| object.get("input") == Some(&"".into()) && is_no_match(object)),
                    "{}",
                    run.out
                );
            } else {
                prop_assert!(run.err.lines().any(|line| line.starts_with(": ")), "{}", run.err);
            }
        }
    }

    /// The case of #523: a `-` beside another input was read as a date.
    #[test]
    fn a_dash_beside_another_input_is_stdin() {
        assert_eq!(
            edtf(&["validate", "1985", "-"], b"1990\n"),
            Ran {
                success: true,
                out: "1985: ok (level 0)\n1990: ok (level 0)\n".to_owned(),
                err: String::new(),
            }
        );
    }

    /// Also where the first ended at a read error, with lines left behind it.
    #[test]
    fn a_second_dash_adds_nothing() {
        for cmd in EACH {
            assert_eq!(
                edtf(&[cmd, "1985", "-", "-"], b"1990\n"),
                edtf(&[cmd, "1985", "-"], b"1990\n"),
                "{cmd}"
            );
            assert_eq!(
                edtf_reading(
                    &[cmd, "1985", "-", "-"],
                    failing_between(b"1990\n", b"1991\n")
                ),
                edtf_reading(&[cmd, "1985", "-"], failing_between(b"1990\n", b"1991\n")),
                "{cmd}"
            );
        }
    }

    /// The inputs after the `-` are still handled, as after any other
    /// input that fails; the line the failure cut short and those behind
    /// it are not.
    #[test]
    fn a_read_error_fails_the_run_and_ends_stdin_alone() {
        assert_eq!(
            edtf_reading(
                &["canonical", "1985", "-", "1992"],
                failing_between(b"1990\n1991", b"\n1993\n")
            ),
            Ran {
                success: false,
                out: "1985\n1990\n1992\n".to_owned(),
                err: "edtf: stdin: the disk is gone\n".to_owned(),
            }
        );
    }

    /// The case of #552: a line that is not UTF-8 ended the reading.
    #[test]
    fn a_line_that_is_not_utf8_is_reported_and_the_next_is_read() {
        assert_eq!(
            edtf(&["canonical", "1985", "-", "1992"], b"1990\n\xff\n1991\n"),
            Ran {
                success: false,
                out: "1985\n1990\n1991\n1992\n".to_owned(),
                err: "\u{fffd}: not valid UTF-8\n".to_owned(),
            }
        );
    }

    /// One carriage return before a line feed ends the line with it; any
    /// other is the line's own. The last line needs no line feed.
    #[test]
    fn a_line_ends_at_a_line_feed_or_crlf() {
        assert_eq!(
            edtf(&["canonical"], b"1990\r\n\r\n1991\r\n1992"),
            Ran {
                success: true,
                out: "1990\n1991\n1992\n".to_owned(),
                err: String::new(),
            }
        );
        for stdin in [&b"1990\r\r\n"[..], b"1990\r"] {
            assert_eq!(
                edtf(&["canonical"], stdin),
                edtf(&["canonical", "1990\r"], b""),
                "{stdin:?}"
            );
        }
    }

    /// A `-` that is not an operand of a list command is an expression,
    /// and refused as one: on a line of stdin, and in `relation`.
    #[test]
    fn a_dash_elsewhere_is_an_expression() {
        let refused = Ran {
            success: false,
            out: String::new(),
            err: "-: invalid EDTF at offset 0: year must have exactly four digits (or X)\n"
                .to_owned(),
        };
        assert_eq!(edtf(&["validate", "-"], b"-\n"), refused);
        assert_eq!(edtf(&["relation", "-", "1985"], b"1990\n"), refused);
    }

    /// `tests/cli.rs` pins the same outputs through the real binary; these
    /// go through the same function with writers of our own, which is what
    /// pins that it writes where it is told rather than to the process's.
    #[test]
    fn every_command_writes_to_the_supplied_writers() {
        let ok = |out: &str| Ran {
            success: true,
            out: out.to_owned(),
            err: String::new(),
        };
        assert_eq!(
            edtf(&["validate", "1985-04-12"], b""),
            ok("1985-04-12: ok (level 0)\n")
        );
        assert_eq!(
            edtf(&["canonical", "?2004-?06-?11"], b""),
            ok("2004-06-11?\n")
        );
        assert_eq!(edtf(&["level", "156X-12-25"], b""), ok("2\n"));
        // Each is of the text given, not of its value.
        assert_eq!(edtf(&["level", "?1985", "1985?"], b""), ok("2\n1\n"));
        assert_eq!(
            edtf(&["validate", "?1985"], b""),
            ok("?1985: ok (level 2)\n")
        );
        assert_eq!(
            edtf(&["from-julian", "1917-10-25"], b""),
            ok("1917-11-07\n")
        );
        assert_eq!(
            edtf(&["relation", "1985~", "199X"], b""),
            ok("definitely before\n")
        );
        assert_eq!(
            edtf(&["normalize", "unknown"], b""),
            Ran {
                success: false,
                out: "{\"decision\":\"N12\",\"input\":\"unknown\",\"kind\":\"noMatch\",\
                    \"reason\":\"explicitNoDate\"}\n"
                    .to_owned(),
                err: String::new(),
            }
        );
        let info = edtf(&["info", "1985"], b"");
        assert!(info.success);
        let json: Value = serde_json::from_str(info.out.trim()).expect("info prints JSON");
        assert_eq!(json.get("kind").and_then(Value::as_str), Some("date"));
        let invalid = edtf(&["validate", "1985-02-30"], b"");
        assert!(!invalid.success);
        assert_eq!(invalid.out, "");
        assert!(invalid.err.starts_with("1985-02-30: "), "{}", invalid.err);
    }
}

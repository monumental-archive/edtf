// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The committed fuzz corpus holds every seed the fixtures define (#302).
//!
//! The EDTF seed set is every `edtf` string in the legacy conformance
//! corpus, every key of the golden snapshot, every example and invalid case
//! of the `LoC` interop corpus, and every example of ISO 8601 that is EDTF:
//! the inputs the rest of this suite already knows are interesting. A seed
//! of the normaliser's target is a text and the options it is read under, in
//! the form `normalize_input` defines (#558): each EDTF string under the
//! defaults of each language, and every `input` of the normaliser's outputs
//! record, read or refused, under the language and options of its line
//! (#525), so the record and the corpus hold the same prose. Each target in
//! [`TARGETS`] must carry each seed of its set as the exact content of some
//! file in `fuzz/corpus/<target>/`; files beyond the seed set (crash
//! regressions and inputs the fuzzer found) are allowed.
//!
//! Run with `EDTF_WRITE_FUZZ_CORPUS=1` and this test is also the writer:
//! it adds each missing seed, named by the FNV-1a 64 hash of its bytes, and
//! never overwrites a file holding other bytes. Rewrite the outputs record
//! first (`EDTF_WRITE_OUTPUTS=1`): its lines are read here.

extern crate alloc;

#[path = "support/corpus.rs"]
pub mod corpus;
#[path = "support/normalize_input.rs"]
pub mod normalize_input;
#[path = "support/normalize_options.rs"]
pub mod normalize_options;
#[path = "support/seeds.rs"]
pub mod seeds;

use alloc::collections::BTreeSet;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use arbitrary::{self, Arbitrary as _, Unstructured};
use corpus::at;
use normalize_input::Input;
use normalize_options::{LANGUAGES, NUMERIC_ORDERS, centuries};
use seeds::{edtf_strings, iso_examples};
use serde::Deserialize;

/// Which seed set a fuzz target's corpus must hold.
#[derive(Clone, Copy)]
enum Seeds {
    /// EDTF strings: the targets that drive the parser.
    Edtf,
    /// EDTF strings and natural-language prose, each with the options it is
    /// read under: the normaliser's target.
    Prose,
}

/// The fuzz targets under `fuzz/fuzz_targets/` and the seed set each one
/// holds; a target added later gets its corpus directory by joining this
/// list.
const TARGETS: [(&str, Seeds); 3] = [
    ("roundtrip", Seeds::Edtf),
    ("relate", Seeds::Edtf),
    ("normalize", Seeds::Prose),
];

/// Held while the committed corpus is read or written, so the scratch
/// tests never copy a corpus the writer is halfway through filling.
static COMMITTED: Mutex<()> = Mutex::new(());

/// The command that rewrites missing seeds, quoted in every failure.
const REMEDY: &str = "EDTF_WRITE_FUZZ_CORPUS=1 MISE_ENV=rust mise x -- cargo test \
                      -p edtf-core --test fuzz_corpus";

/// The committed corpora, one directory per target.
fn committed_corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus")
}

/// The EDTF seed set.
///
/// # Errors
///
/// A fixture cannot be read or does not have its known shape.
fn edtf_seeds() -> io::Result<BTreeSet<String>> {
    let mut seeds = edtf_strings()?;
    seeds.extend(iso_examples()?);
    Ok(seeds)
}

/// A line of the normaliser's outputs record: what was read, and not what it
/// gave.
#[derive(Deserialize)]
struct RecordLine {
    /// The language's tag.
    lang: String,
    /// The prose.
    input: String,
    /// The options, where they are not the defaults.
    #[serde(default)]
    options: Choices,
}

/// The options of a line, by the wasm binding's names.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choices {
    /// The name of the numeric order.
    numeric_order: Option<String>,
    /// The first year of the default century.
    default_century: Option<u16>,
}

/// The seed a line of the outputs record holds.
///
/// # Errors
///
/// The line is not JSON, or it names a language or an option that
/// [`Input`] does not have; the error quotes the line.
fn record_seed(line: &str) -> io::Result<Vec<u8>> {
    let case: RecordLine =
        serde_json::from_str(line).map_err(|err| io::Error::other(format!("{err}: {line}")))?;
    Input {
        language: &case.lang,
        numeric_order: case.options.numeric_order.as_deref(),
        default_century: case.options.default_century,
        text: &case.input,
    }
    .bytes()
    .ok_or_else(|| io::Error::other(format!("no such language, order or century: {line}")))
}

/// The prose seed set: each EDTF seed under the defaults of each language,
/// and every line of the normaliser's outputs record.
///
/// # Errors
///
/// A file of the record cannot be read, or one of its lines gives no seed
/// ([`record_seed`]); the error names the file.
fn prose_seeds(edtf: &BTreeSet<String>) -> io::Result<BTreeSet<Vec<u8>>> {
    let outputs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/outputs");
    let mut seeds = BTreeSet::new();
    for language in LANGUAGES {
        for text in edtf {
            let input = Input {
                language,
                numeric_order: None,
                default_century: None,
                text,
            };
            seeds.extend(input.bytes());
        }
    }
    for name in ["normalize.snapshot.jsonl", "normalize-refused.jsonl"] {
        let path = outputs.join(name);
        for line in fs::read_to_string(&path).map_err(at(&path))?.lines() {
            seeds.insert(record_seed(line).map_err(at(&path))?);
        }
    }
    Ok(seeds)
}

/// FNV-1a, 64-bit: the corpus file name of a seed's bytes.
fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.iter().fold(OFFSET_BASIS, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

/// The file in `dir` that the writer gives `seed`.
fn seed_path(dir: &Path, seed: &[u8]) -> PathBuf {
    dir.join(format!("{:016x}", fnv1a64(seed)))
}

/// The contents of every file in `dir`; empty when `dir` does not exist.
///
/// # Errors
///
/// A listed file cannot be read.
fn contents(dir: &Path) -> io::Result<BTreeSet<Vec<u8>>> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(BTreeSet::new());
    };
    entries
        .map(|entry| {
            let path = entry.map_err(at(dir))?.path();
            fs::read(&path).map_err(at(&path))
        })
        .collect()
}

/// Hold `corpus` (a `fuzz/corpus` directory) to `seeds`. With `write`, a
/// missing seed is written instead of reported; a name already taken by
/// other bytes is reported either way.
///
/// The verdict is the inner result: `Err` is a report naming every missing
/// seed and its directory (or every name taken by other bytes), ending in
/// the command that writes them.
///
/// # Errors
///
/// The outer result: a corpus or fixture file cannot be read or written,
/// which is a broken test environment and no verdict on the corpus.
fn check(corpus: &Path, seeds: &BTreeSet<String>, write: bool) -> io::Result<Result<(), String>> {
    let prose = prose_seeds(seeds)?;
    let edtf: BTreeSet<Vec<u8>> = seeds.iter().map(|seed| seed.clone().into_bytes()).collect();
    let mut errors = Vec::new();
    for (target, set) in TARGETS {
        let wanted = match set {
            Seeds::Edtf => &edtf,
            Seeds::Prose => &prose,
        };
        let dir = corpus.join(target);
        let present = contents(&dir)?;
        for seed in wanted.difference(&present) {
            let shown = String::from_utf8_lossy(seed);
            if !write {
                errors.push(format!("seed {shown:?} is missing from {}", dir.display()));
                continue;
            }
            let path = seed_path(&dir, seed);
            if let Ok(held) = fs::read(&path) {
                errors.push(format!(
                    "{} holds {:?}, not seed {shown:?}; refusing to overwrite",
                    path.display(),
                    String::from_utf8_lossy(&held),
                ));
                continue;
            }
            fs::create_dir_all(&dir).map_err(at(&dir))?;
            fs::write(&path, seed).map_err(at(&path))?;
        }
    }
    Ok(if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("{}\nremedy: {REMEDY}", errors.join("\n")))
    })
}

/// A fresh copy of the committed corpus under the target's scratch space.
///
/// # Errors
///
/// The committed corpus cannot be read, or the copy cannot be written.
fn scratch_copy(name: &str) -> io::Result<PathBuf> {
    let _guard = COMMITTED.lock().unwrap_or_else(PoisonError::into_inner);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if root.exists() {
        fs::remove_dir_all(&root).map_err(at(&root))?;
    }
    for (target, _) in TARGETS {
        let from = committed_corpus().join(target);
        let to = root.join(target);
        fs::create_dir_all(&to).map_err(at(&to))?;
        for listed in fs::read_dir(&from).map_err(at(&from))? {
            let entry = listed.map_err(at(&from))?;
            fs::copy(entry.path(), to.join(entry.file_name())).map_err(at(&entry.path()))?;
        }
    }
    Ok(root)
}

#[test]
fn committed_corpus_holds_every_seed() {
    let write = env::var_os("EDTF_WRITE_FUZZ_CORPUS").is_some_and(|value| value == "1");
    let seeds = edtf_seeds().expect("the fixtures read");
    let _guard = COMMITTED.lock().unwrap_or_else(PoisonError::into_inner);
    let verdict = check(&committed_corpus(), &seeds, write).expect("the corpus is readable");
    let report = verdict.err().unwrap_or_default();
    assert!(report.is_empty(), "{report}");
}

#[test]
fn a_deleted_seed_is_named_then_rewritten() {
    let seeds = edtf_seeds().expect("the fixtures read");
    let corpus = scratch_copy("fuzz-corpus-deleted").expect("the corpus copies");
    let seed = seeds.first().expect("the fixtures define seeds");
    let [(target, _), ..] = TARGETS;
    let dir = corpus.join(target);
    let path = seed_path(&dir, seed.as_bytes());
    fs::remove_file(&path).expect("delete one seed file");

    let report = check(&corpus, &seeds, false)
        .expect("the copy is readable")
        .expect_err("a missing seed fails");
    assert!(report.contains(&format!("{seed:?}")), "{report}");
    assert!(report.contains(&dir.display().to_string()), "{report}");
    assert!(report.contains(REMEDY), "{report}");

    check(&corpus, &seeds, true)
        .expect("the copy is writable")
        .expect("the writer restores the seed");
    assert_eq!(fs::read(&path).expect("rewritten seed"), seed.as_bytes());
    check(&corpus, &seeds, false)
        .expect("the copy is readable")
        .expect("the restored corpus passes");
}

#[test]
fn a_taken_name_is_never_overwritten() {
    let seeds = edtf_seeds().expect("the fixtures read");
    let corpus = scratch_copy("fuzz-corpus-taken").expect("the corpus copies");
    let seed = seeds.first().expect("the fixtures define seeds");
    let [(target, _), ..] = TARGETS;
    let path = seed_path(&corpus.join(target), seed.as_bytes());
    fs::write(&path, "not the seed").expect("plant other bytes");

    let report = check(&corpus, &seeds, true)
        .expect("the copy is readable")
        .expect_err("a taken name fails");
    assert!(report.contains(&path.display().to_string()), "{report}");
    assert!(report.contains("not the seed"), "{report}");
    assert!(report.contains(&format!("{seed:?}")), "{report}");
    assert_eq!(fs::read(&path).expect("planted file"), b"not the seed");
}

#[test]
fn every_option_is_read_as_it_is_written() {
    for language in LANGUAGES {
        for numeric_order in NUMERIC_ORDERS {
            for default_century in centuries() {
                let input = Input {
                    language,
                    numeric_order,
                    default_century,
                    text: "circa 1920\n\u{437}\u{438}\u{43c}\u{430}",
                };
                let bytes = input.bytes().expect("the century is one");
                assert_eq!(Input::arbitrary(&mut Unstructured::new(&bytes)), Ok(input));
            }
        }
    }
    assert_eq!(centuries().len(), 101, "none, and a hundred");
    assert_eq!(centuries().last(), Some(Some(9900)));
}

#[test]
fn a_text_that_is_not_utf8_is_no_input() {
    assert_eq!(
        Input::arbitrary(&mut Unstructured::new(b"\0\0\x001985\xff")),
        Err(arbitrary::Error::IncorrectFormat)
    );
}

#[test]
fn a_line_of_the_record_is_a_seed_under_its_options() {
    for (line, seed) in [
        (r#"{"lang":"en","input":"1985","out":[]}"#, "\0\0\x001985"),
        (
            r#"{"lang":"ru","input":"x","reason":"outOfGrammar"}"#,
            "\u{1}\0\0x",
        ),
        (
            r#"{"lang":"en","input":"x","options":{"numericOrder":"dayFirst"}}"#,
            "\0\u{1}\0x",
        ),
        (
            r#"{"lang":"en","input":"x","options":{"numericOrder":"monthFirst","defaultCentury":1900}}"#,
            "\0\u{2}\u{14}x",
        ),
    ] {
        assert_eq!(
            record_seed(line).expect("the line is known"),
            seed.as_bytes()
        );
    }
}

#[test]
fn a_line_the_corpus_cannot_write_is_an_error() {
    for (line, finding) in [
        (
            r#"{"lang":"fr","input":"x"}"#,
            "no such language, order or century",
        ),
        (
            r#"{"lang":"en","input":"x","options":{"numericOrder":"yearFirst"}}"#,
            "no such language, order or century",
        ),
        (
            r#"{"lang":"en","input":"x","options":{"defaultCentury":1950}}"#,
            "no such language, order or century",
        ),
        (
            r#"{"lang":"en","input":"x","options":{"calendar":"julian"}}"#,
            "unknown field `calendar`",
        ),
        (r#"{"lang":"en"}"#, "missing field `input`"),
    ] {
        let report = record_seed(line).expect_err("no seed").to_string();
        assert!(
            report.contains(finding) && report.contains(line),
            "{report}"
        );
    }
}

#[test]
fn fnv1a64_matches_the_published_vectors() {
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

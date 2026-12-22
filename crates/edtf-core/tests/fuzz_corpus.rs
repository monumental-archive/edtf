// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The committed fuzz corpus holds every seed the fixtures define (#302).
//!
//! The EDTF seed set is every `edtf` string in the legacy conformance
//! corpus, every key of the golden snapshot, and every example and invalid
//! case of the `LoC` interop corpus: the inputs the rest of this suite
//! already knows are interesting. The prose seed set adds every `input` of
//! the natural-language corpus, for the normaliser. Each target in
//! [`TARGETS`] must carry each seed of its set as the exact content of some
//! file in `fuzz/corpus/<target>/`; files beyond the seed set (crash
//! regressions and inputs the fuzzer found) are allowed.
//!
//! Run with `EDTF_WRITE_FUZZ_CORPUS=1` and this test is also the writer:
//! it adds each missing seed, named by the FNV-1a 64 hash of its bytes, and
//! never overwrites a file holding other bytes.

#![expect(
    clippy::missing_panics_doc,
    reason = "a test's panic is its failure signal"
)]

extern crate alloc;

use alloc::collections::BTreeSet;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::Value;

/// Which seed set a fuzz target's corpus must hold.
#[derive(Clone, Copy)]
enum Seeds {
    /// EDTF strings: the targets that drive the parser.
    Edtf,
    /// EDTF strings and natural-language prose: the normaliser's target.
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
const REMEDY: &str = "EDTF_WRITE_FUZZ_CORPUS=1 cargo test -p edtf-core --test fuzz_corpus";

/// Names `path` in an I/O error, which does not carry it itself.
fn at(path: &Path) -> impl Fn(io::Error) -> io::Error + use<'_> {
    move |err| io::Error::new(err.kind(), format!("{}: {err}", path.display()))
}

/// The JSON fixture at `name`, a path under the repository's
/// `tests/fixtures`.
///
/// # Errors
///
/// The file cannot be read or is not JSON; the error names it.
fn fixture(name: &str) -> io::Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name);
    let json = fs::read_to_string(&path).map_err(at(&path))?;
    serde_json::from_str(&json).map_err(|err| at(&path)(err.into()))
}

/// The committed corpora, one directory per target.
fn committed_corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus")
}

/// Every case's `field` in the named lists of a corpus.
///
/// # Errors
///
/// A list is missing, or one of its cases has no such text.
fn listed(corpus: &Value, lists: &[&str], field: &str) -> io::Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    for list in lists {
        let listed = corpus
            .get(list)
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other(format!("the corpus has no {list} array")))?;
        for case in listed {
            let value = case
                .get(field)
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::other(format!("a {list} case has no {field} text")))?;
            found.insert(value.to_owned());
        }
    }
    Ok(found)
}

/// The seed set, collected from the three fixture files.
///
/// # Errors
///
/// A fixture cannot be read or does not have its known shape.
fn seeds() -> io::Result<BTreeSet<String>> {
    let conformance = fixture("legacy/edtf-conformance-corpus.json")?;
    let sections = conformance
        .as_object()
        .ok_or_else(|| io::Error::other("the conformance corpus is not an object"))?;
    // Non-array values are metadata keys, not case lists.
    let mut seeds: BTreeSet<String> = sections
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|case| case.get("edtf")?.as_str())
        .map(str::to_owned)
        .collect();

    let golden = fixture("legacy/edtf-golden.json")?;
    let snapshots = golden
        .as_object()
        .ok_or_else(|| io::Error::other("the golden snapshot is not an object"))?;
    seeds.extend(snapshots.keys().cloned());

    let loc = fixture("loc/loc-edtf-examples.json")?;
    seeds.extend(listed(&loc, &["examples", "invalid"], "edtf")?);
    Ok(seeds)
}

/// The prose seed set: the EDTF seeds plus every input of the
/// natural-language corpus, matched or not.
///
/// # Errors
///
/// The natural-language corpus cannot be read or lacks a list.
fn prose_seeds(edtf: &BTreeSet<String>) -> io::Result<BTreeSet<String>> {
    let natlang = fixture("natlang/python-edtf-natlang.json")?;
    let lists = ["agreements", "agreements_no_match", "divergences"];
    let mut seeds = listed(&natlang, &lists, "input")?;
    seeds.extend(edtf.iter().cloned());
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
fn seed_path(dir: &Path, seed: &str) -> PathBuf {
    dir.join(format!("{:016x}", fnv1a64(seed.as_bytes())))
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
    let mut errors = Vec::new();
    for (target, set) in TARGETS {
        let wanted = match set {
            Seeds::Edtf => seeds,
            Seeds::Prose => &prose,
        };
        let dir = corpus.join(target);
        let present = contents(&dir)?;
        for seed in wanted
            .iter()
            .filter(|seed| !present.contains(seed.as_bytes()))
        {
            if !write {
                errors.push(format!("seed {seed:?} is missing from {}", dir.display()));
                continue;
            }
            let path = seed_path(&dir, seed);
            if let Ok(held) = fs::read(&path) {
                errors.push(format!(
                    "{} holds {:?}, not seed {seed:?}; refusing to overwrite",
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
    let seeds = seeds().expect("the fixtures read");
    let _guard = COMMITTED.lock().unwrap_or_else(PoisonError::into_inner);
    let verdict = check(&committed_corpus(), &seeds, write).expect("the corpus is readable");
    let report = verdict.err().unwrap_or_default();
    assert!(report.is_empty(), "{report}");
}

#[test]
fn a_deleted_seed_is_named_then_rewritten() {
    let seeds = seeds().expect("the fixtures read");
    let corpus = scratch_copy("fuzz-corpus-deleted").expect("the corpus copies");
    let seed = seeds.first().expect("the fixtures define seeds");
    let [(target, _), ..] = TARGETS;
    let dir = corpus.join(target);
    let path = seed_path(&dir, seed);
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
    let seeds = seeds().expect("the fixtures read");
    let corpus = scratch_copy("fuzz-corpus-taken").expect("the corpus copies");
    let seed = seeds.first().expect("the fixtures define seeds");
    let [(target, _), ..] = TARGETS;
    let path = seed_path(&corpus.join(target), seed);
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
fn fnv1a64_matches_the_published_vectors() {
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

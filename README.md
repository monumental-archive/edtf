# edtf

<!-- badges:begin -->
[![ci](https://github.com/monumental-archive/edtf/actions/workflows/ci.yml/badge.svg)](https://github.com/monumental-archive/edtf/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/monumental-archive/edtf/badge)](https://scorecard.dev/viewer/?uri=github.com/monumental-archive/edtf)
[![SLSA build](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fmonumental-archive%2Fedtf%2Flevels%2Fedtf%2Fbuild.shield.json)](https://raw.githubusercontent.com/monumental-archive/edtf/levels/edtf/build.report.json)
[![SLSA source](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fmonumental-archive%2Fedtf%2Flevels%2Fedtf%2Fsource.shield.json)](https://raw.githubusercontent.com/monumental-archive/edtf/levels/edtf/source.report.json)
[![SLSA dependency](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fmonumental-archive%2Fedtf%2Flevels%2Fedtf%2Fdependency.shield.json)](https://raw.githubusercontent.com/monumental-archive/edtf/levels/edtf/dependency.report.json)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/13992/badge)](https://www.bestpractices.dev/projects/13992)
[![OpenSSF Baseline](https://www.bestpractices.dev/projects/13992/baseline)](https://www.bestpractices.dev/projects/13992)
[![REUSE status](https://api.reuse.software/badge/github.com/monumental-archive/edtf)](https://api.reuse.software/info/github.com/monumental-archive/edtf)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSES/)
[![coverage](https://codecov.io/gh/monumental-archive/edtf/branch/main/graph/badge.svg)](https://codecov.io/gh/monumental-archive/edtf)
[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.24268583.svg)](https://doi.org/10.5281/zenodo.24268583)
[![release](https://img.shields.io/github/v/release/monumental-archive/edtf)](https://github.com/monumental-archive/edtf/releases/latest)
[![crates.io](https://img.shields.io/crates/v/edtf-core.svg)](https://crates.io/crates/edtf-core)
[![docs.rs](https://img.shields.io/docsrs/edtf-core)](https://docs.rs/edtf-core)
[![npm](https://img.shields.io/npm/v/%40monumental-archive%2Fedtf-wasm.svg)](https://www.npmjs.com/package/@monumental-archive/edtf-wasm)
[![ghcr edtf-postgres](https://img.shields.io/badge/ghcr.io-monumental--archive%2Fedtf--postgres-blue)](https://github.com/orgs/monumental-archive/packages/container/package/edtf-postgres)
[![fair-software](https://img.shields.io/badge/fair--software.eu-%E2%97%8F%20%E2%97%8F%20%E2%97%8F%20%E2%97%8F%20%E2%97%8F-green)](https://fair-software.eu)
<!-- badges:end -->

A complete, spec-exact Rust implementation of **EDTF** — the Extended
Date/Time Format, standardized as the profile in **ISO 8601-2:2019 Annex A**
— covering conformance **levels 0, 1 and 2 in full**.

One zero-dependency core, compiled into every layer that needs it, so a date
that is valid in your application is valid in your database — always:

| Crate | What it is |
| --- | --- |
| **`edtf-core`** | The implementation. `#![no_std]`, zero runtime dependencies. Parsing, validation, level classification, calendar bounds, three-valued temporal relations, value enumeration, canonical formatting, positioned errors. Validating constructors: a value that exists is valid. Optional `serde` feature (a value is its canonical string). |
| **`edtf-normalize`** | Deterministic prose-date → EDTF normalizer at the human input boundary: `"1980s"` → `198X`, `"circa 1920"` → `1920~`, `"около 1920 г."` → `1920~`. Honest ambiguity (`"12/04/1985"` returns both readings, never a guess), every output valid canonical EDTF by construction. English and Russian pattern tables; `no_std` + `alloc`, no third-party dependencies (only `edtf-core`). Optional `serde` feature (a result's summary as JSON). |
| **`edtf-calendars`** | Proleptic Julian (Old Style) → Gregorian conversion at the ingest boundary: day precision converts exactly, year/month precision returns an honest EDTF interval, and a result outside the years −9999 to 9999 is refused. `#![no_std]`, no third-party dependencies (only `edtf-core`). |
| **`edtf-wasm`** | WebAssembly bindings for JavaScript: `isValid`, `level` (of the text given), `canonical`, `parse` (JSON summary), `relation`, and `normalize` (prose → EDTF via `edtf-normalize`). |
| **`edtf-postgres`** | Postgres extension (via [pgrx], Postgres 15–19): `edtf_valid()`, `edtf_level()`, `edtf_canonical()`, `edtf_min()`, `edtf_max()`, `edtf_relation()` as SQL functions. Invalid input answers false from `edtf_valid()` and NULL from the rest. It needs a database whose encoding is UTF-8, because the functions read text as UTF-8: `CREATE EXTENSION` and `ALTER EXTENSION … UPDATE` refuse any other. |
| **`edtf-cli`** | The `edtf` command-line tool: `validate` / `canonical` / `level` / `info` over arguments, stdin or both, `normalize` (prose → EDTF via `edtf-normalize`, as JSON), plus `relation` (three-valued comparison of two expressions) and `from-julian` (Old Style → Gregorian EDTF). Installable anywhere via `cargo install edtf-cli` (or pin it with mise: `"cargo:edtf-cli"`). |

[pgrx]: https://github.com/pgcentralfoundation/pgrx

Contributions are welcome. The contributing guide, code of conduct,
governance and security policy are served org-wide from
[monumental-archive/.github](https://github.com/monumental-archive/.github)
rather than duplicated here. Repo-specific reading: the
[roadmap](docs/roadmap.md) and the
[security assurance case](docs/assurance-case.md).

## Why this exists

This replaces an EDTF layer that ran edtf.js inside Postgres under plv8. It
worked, but plv8 compiles V8 from source — a database build took **40
minutes** — and the standing cost was a JIT-ing JavaScript runtime, with its
own heap, GC and threads, resident in every Postgres backend.

That constraint is what the design answers. A Postgres backend is `fork()`ed
per connection, unwinds errors through `siglongjmp`, and allocates from
transaction-scoped memory contexts; nothing carrying its own runtime belongs
inside one. So `edtf-core` is `#![no_std]` with zero runtime dependencies —
which is also precisely what lets the same code become a small WebAssembly
bundle and a static CLI binary. One implementation, three deployment shapes,
no divergence to reconcile. Installing the extension is now a tarball
download and `CREATE EXTENSION`.

The old engine's behaviour was not discarded, but it is an oracle rather
than an authority: `tests/fixtures/legacy` pins its verdicts as a
cross-check, and where they disagree with the Annex A reading in
[docs/spec-notes.md](docs/spec-notes.md), the spec wins and the divergence
gets a documented note.

## What "complete" means here

- **Level 0**: calendar dates, reduced precision, date-times with UTC/shift,
  date intervals.
- **Level 1**: letter-prefixed (`Y…`) and negative years, seasons 21–24,
  whole-expression `?~%` qualification, the level 1 unspecified-digit shapes
  (`201X`, `2004-XX`, `1985-04-XX`, …), open (`..`) and unknown (empty)
  interval ends, interval endpoints that are qualified or carry those level 1
  unspecified-digit shapes.
- **Level 2**: exponential years, significant digits (`S`), sub-year codes
  25–41, sets (`{…}`/`[…]`), `..` ranges inside them and on their own
  (`..1984`, `1984..`, `1670..1673`) over any date or date-time
  (`1800~..1829~`, `198X..1990`), group and individual
  qualification, unspecified digits anywhere, `..`-bounded interval endpoints.
- **The level of a text, and of a value**: `level` answers for the text given,
  by the features it uses as written, on every surface. `?1985` qualifies the
  year alone, so it is level 2. Its value is level 1, the level of its
  canonical form `1985?`: that is what `Edtf::level` answers in Rust, and the
  `level` that `edtf info` and the wasm `parse` print.
- **Real calendar validation**: `1985-02-30` is rejected; `2000-02-29` is
  accepted and `1900-02-29` is not; `1985-02-3X` is rejected because no
  February day starts with 3; `X900-02-29` is rejected because no year ending
  in 900 is a leap year.
- **Bounds**: every expression maps to earliest/latest calendar days
  (`156X` → 1560-01-01…1569-12-31), the primitive for range queries.
- **Relations**: three-valued comparison under uncertainty — is `1985~`
  before `199X`? Definitely; is `198X` before `1985`? Possibly. Six
  coarsened Allen relations, each impossible / possible / definite, never
  over-asserting (semantics: D23 in the spec notes).
- **Value enumeration**: `values()` lazily yields the concrete calendar
  values an expression denotes — `{1667,1668,1670..1672}` expands exactly
  as ISO 8601-2 §6.4 does, `156X` yields its ten years, `1985-0X-31` its
  five valid months, `XXXX-XX-XX` streams ~3.65M days without allocating.
  Intervals, alone or in a set, `..`-open elements and ranges between
  anything but two plain dates of one precision are honestly `Unenumerable`
  (semantics: D24–D29 in the spec notes).
- **Canonical formatting**: `Display` renders the spec-preferred form
  (ISO 8601-2 §8.2.4) — `?2004-?06-?11` normalizes to `2004-06-11?`.
- **Strict profile boundaries**: everything Annex A excludes is rejected —
  basic format (`19850412`), week/ordinal dates, durations, and the entire
  explicit-form designator system are not EDTF and do not parse.

Every grammar production and every judgment call is documented with ISO
section citations in [docs/spec-notes.md](docs/spec-notes.md), including the
resolved decisions (D1 onward) and one identified erratum in the ISO text
itself (Annex A.6.3 Example 2, which contradicts its own normative clause).

## Usage

The published crates build with Rust 1.85 or newer, which is what Debian
stable ships; `edtf-postgres` needs 1.99.1, because [pgrx] does. The
repository itself is built and released with the newest stable Rust.

```rust
use edtf_core::{Edtf, Bound};

assert!(edtf_core::is_valid("2004-06~-11"));      // level 2, June ~2004, day 11
assert!(!edtf_core::is_valid("1985-02-30"));      // no such day

let d = Edtf::parse("156X-12-25").unwrap();
assert_eq!(d.level(), 2);
assert!(d.has_unspecified());
let b = d.bounds();                                // 1560-12-25 ..= 1569-12-25

use edtf_core::Relation;
let a = Edtf::parse("1985~").unwrap();
assert_eq!(a.relation(&Edtf::parse("199X").unwrap()).definite(),
           Some(Relation::Before));                // ~ never moves bounds
```

SQL, after `CREATE EXTENSION edtf_postgres`:

```sql
SELECT edtf_valid('1985-24');                        -- true (winter 1985)
SELECT edtf_min('156X'), edtf_max('156X');           -- 1560-01-01, 1569-12-31
SELECT edtf_relation('1985~', '199X');               -- {definitely_before}
-- e.g. as a consistency rule: born must not be after died
-- CHECK (NOT ('definitely_after' = ANY(edtf_relation(born, died))))
-- a NULL bound means that side is unknown; daterange reads it as unbounded
SELECT daterange(edtf_min(production_date),
                 edtf_max(production_date), '[]') @> DATE '1965-06-15'
FROM artworks;
```

### Installing the Postgres extension

Prebuilt, attested tarballs are attached to each release, so installing
needs no Rust toolchain and no `cargo-pgrx`. **Verify before extracting** —
the archive unpacks into `/` as root, so checking the signature afterwards
is a postmortem, not verification.

From **v1.3.4** on, releases are unified (one `v*` tag for the repository)
and are signed by the organisation's signer, not by this repository.
v1.3.0 to v1.3.3 were never published: nothing can be downloaded from
them.

```bash
VERSION=1.3.4
PG=18                 # v1.3.x: 14 to 18; from v2.0.0: 15 to 19
ARCH=amd64            # amd64 or arm64 — dpkg's spelling, not uname's
FILE="edtf_postgres-${VERSION}-pg${PG}-linux-${ARCH}.tar.gz"

gh release download "v${VERSION}" --repo monumental-archive/edtf \
  --pattern "${FILE}" --pattern checksums.txt

# <signer-commit> is looked up fresh: it is the sign.yml@<sha> `uses:` pin
# in the tree that produced this release — the tree's one statement of
# which signer it trusts.
gh attestation verify "${FILE}" --owner monumental-archive \
  --signer-workflow monumental-archive/signer/.github/workflows/sign.yml \
  --signer-digest <signer-commit> \
  --source-ref "refs/tags/v${VERSION}" \
  --deny-self-hosted-runners

sha256sum --check --ignore-missing checksums.txt

# The filesystem layout is the archive's pkgroot/ tree, installed here.
# (Releases up to v1.3.4 also carry a cnpgroot/ copy, which this skips.)
sudo tar -xzf "${FILE}" -C / --strip-components=1 pkgroot
```

Every release also carries a verification verdict (an artifact VSA) in the
attestation store, signed under a second, separate identity. The full
consumer recipe — verdicts, SBOMs and VEX included — is
[the organisation's runbook](https://github.com/monumental-archive/.github/blob/main/docs/runbook.md#verifying-as-a-consumer-would).

**Releases up to and including `edtf-*-v1.2.3` (2026-08-08) predate the
transfer** into `monumental-archive`, which happened on 2026-08-21. They
were per-crate, and they were signed by this repository's own
`publish.yml` under its former owner, so they verify with the older recipe
and not the one above:

```bash
gh attestation verify "${FILE}" --repo monumental-archive/edtf \
  --source-ref "refs/tags/edtf-postgres-v${VERSION}" \
  --signer-workflow CarlAllenn/edtf/.github/workflows/publish.yml
```

That identity is recorded here rather than removed: those artifacts are
immutable and were genuinely signed that way, and a consumer holding one
needs to be able to check it. Nothing new is signed under it.

Then, as any user with `CREATE` on the database — the extension is marked
`trusted`, so superuser is not required:

```sql
CREATE EXTENSION edtf_postgres;
```

Debug info depends on the release. v1.2.x shipped a stripped library and
a separate `edtf_postgres-dbgsym-…` tarball. **v1.3.4** ships the library
with its debug info inside and no debug tarball. Releases after v1.3.4
ship a stripped library carrying a `.gnu_debuglink`, with a
`…-linux-<arch>-debug.tar.gz` sibling beside each tarball, verified the
same way. Install it for a readable backend backtrace; gdb then finds it
through the debuglink:

```bash
sudo tar -xzf "${DEBUG_FILE}" -C / --strip-components=1 debugroot
```

Each release also attaches
one SPDX SBOM per Postgres major
(`sbom-pgrx-edtf-postgres-pg<major>-<version>.spdx.json`), listed in
`checksums.txt` beside the tarballs.

Upgrading a previously installed copy: extract the new tarball over the old
one, then `ALTER EXTENSION edtf_postgres UPDATE;`. Extracting without
running the update leaves the new library registered under the old version.
If you are running `pg_upgrade`, install the extension into the **new**
cluster before upgrading.

#### Support matrix

| Release | Postgres | `amd64` | `arm64` | glibc floor |
| --- | --- | --- | --- | --- |
| v1.3.5 | 14, 15, 16, 17, 18 | ✅ | ✅ | 2.36 |
| v2.0.0 on | 15, 16, 17, 18, 19 | ✅ | ✅ | 2.36 |

Built inside `postgres:<major>-bookworm` against that image's pgdg
`pg_config`, and installed-and-exercised on both bookworm and trixie before
release. The tested set and the shipped set are the same set.

glibc 2.36 is a floor, not a target: Debian 12, Debian 13 and Ubuntu 24.04
are all fine, Ubuntu 22.04 (2.35) is not. musl/Alpine is not covered — a
different libc entirely. The tarball assumes the Debian pgdg layout
(`/usr/lib/postgresql/<major>/lib`, `/usr/share/postgresql/<major>`); a
Postgres built from source under a different prefix needs the files placed
by hand from `pg_config --pkglibdir` and `--sharedir`.

A major enters the matrix at its upstream general release; Postgres 19
entered after its release on 2026-11-19. A major is dropped from the
matrix as it reaches end of life; Postgres 14 left the matrix at its
end of life (2026-11-12), and 15 reaches its end of life in November
2027. Removing the `pg14` feature
is a breaking change, released as 2.0.0; 1.3.5 is the last release
with it.

JavaScript, via the wasm package:

```js
import { isValid, parse, normalize } from "@monumental-archive/edtf-wasm";
isValid("2004-06~-11");            // true
JSON.parse(parse("1985-04-12/.."));// { kind: "interval", earliest: "1985-04-12", latest: "infinity", … }
JSON.parse(normalize("circa 1920"));// { kind: "normalized", edtf: "1920~", … }
```

## Stability

What a function returns is public API, as much as its name is. This holds
for every function that returns a value, on every surface: `edtf-core`,
`edtf-normalize`, `edtf-calendars`, `edtf-wasm`, `edtf-postgres` and the
`edtf` command. An archive may store a canonical form, hash it, or keep the
bounds in a generated column, and an update must not change them unseen.

- **A changed output is a major version.** If a release returns something
  else for an input an earlier release accepted, it is a major, and the
  changelog lists it under Breaking with the input and the output before
  and after.
- **A wrong output is still fixed**, in the same way: never silently.
- **A refused input is not promised.** An input that was refused and is now
  read is not a break, and neither is a reworded error.
- **A normaliser note's code is promised, its wording is not.** Match on
  the note's `name` and `decision`; its `message` may be reworded in any
  release.

`tests/fixtures/outputs/` records the outputs of parsing, bounds, relations
and normalising, one JSON object a line, for a set of inputs taken from the
test fixtures and from every row of the normaliser's language tables. The
promise covers every input, recorded or not. A changed line of a
`*.snapshot.jsonl` file there is a broken promise. The `*-refused.jsonl`
files beside them record the refusals, and promise nothing.

## Development

Toolchain and every linter are pinned via [mise](https://mise.jdx.dev) with a
checksum lockfile; git hooks (lefthook) and CI run the same gauntlet:

```sh
mise install       # what every task starts; a task installs the rest
mise run ci        # the org gate: every linter, then the test suite
mise run wasm:pack # build the WebAssembly artifact (npm package)
mise run test:wasm # build that package and run it in node
mise run test:pgrx # Postgres extension tests, every declared major
```

The parser is compared with a second reading of the standard: a reference
reader of Annex A (`crates/edtf-oracle`), one rule for each clause, in a crate
with no dependency, so it cannot call the parser it judges. The reader is
held to ISO's own examples (`tests/fixtures/iso`): every one in Annex A and in
the clauses it cites, with its level, and those the profile leaves out. The
two must agree on whether a text is EDTF and at what level, on those examples,
on texts the reader writes from each rule, on edits of them and on any text at
all.

The test suite also includes a 63-case conformance corpus, every example
from the Library of Congress EDTF specification page as an interop cross-check
(`tests/fixtures/loc`), a second interop corpus harvested from the edtf.js
and python-edtf test suites (`tests/fixtures/interop` — shared verdicts
enforced, implementation extensions pinned as must-rejects, every
divergence a documented decision), assertions for each D-decision, bounds
verification, a canonical-form round-trip property over all fixtures,
model-side property tests (proptest generates random valid values as
structured data and checks round-trip identity, the preferred writing of
a date, level stability, bounds ordering, the relation algebra,
upper-case letters, no whitespace, and qualification never moving
bounds), and string-side ones (grammar
soup, arbitrary text and mutated valid inputs; the parser must never
panic, and everything it accepts must keep the same rules). On top of
that, coverage-guided fuzzing (`fuzz/`, cargo-fuzz) runs nightly in CI
against the same never-panic property, the same rules over parsed
values and pairs of them, the same comparison with the reference reader,
and the normaliser (whatever prose and options it is given, its output
must be canonical EDTF). Each general rule is asserted once, in
`crates/edtf-core/src/properties.rs`, and every engine drives it.
Inside each Postgres major, a random test calls the SQL functions over
text it draws, and holds them to `edtf-core` and to Postgres's own dates.
Parse errors carry the byte offset of the problem:
`1985-02-30` → `invalid EDTF at offset 8: day is out of range for the month`.

### Performance

Criterion benchmarks live in `crates/edtf-core/benches/core.rs` (`mise run bench`).
Representative numbers, Apple M1 Pro, rustc 1.97.1, `--release`:

| Input | parse | canonicalize | bounds |
| --- | --- | --- | --- |
| `1985-04-12` | 187 ns | 283 ns | 190 ns |
| `1985-04-12T23:20:30+04:30` | 150 ns | 458 ns | 209 ns |
| `2004-06~` | 106 ns | 203 ns | 139 ns |
| `?2004-06-~11` | 192 ns | 295 ns | 199 ns |
| `156X-12-25` | 185 ns | 284 ns | 173 ns |
| `Y-17E7S3` | 74 ns | 178 ns | 15 ns |
| `{..1983-12-31,1984-10-10..1984-11-01,1984-11-05..}` | 1.25 µs | 1.20 µs | 795 ns |
| `1985-02-30` (rejected) | 189 ns | — | — |

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option (SPDX: `MIT OR Apache-2.0`).

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual-licensed as above, without any additional terms or
conditions.

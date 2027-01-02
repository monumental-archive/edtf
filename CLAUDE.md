# CLAUDE.md

Guidance for Claude Code (claude.ai/code) working in this repository.

## What this is

A spec-exact Rust implementation of EDTF (ISO 8601-2:2019 Annex A), levels
0–2 complete. One `#![no_std]`, zero-dependency core (`edtf-core`) compiled
into every deployment shape: a WebAssembly bundle (`edtf-wasm`), a Postgres
extension via pgrx (`edtf-postgres`), and a CLI (`edtf-cli`); plus
`edtf-normalize` (prose → EDTF, English + Russian tables) and
`edtf-calendars` (Julian → Gregorian) sitting on the same core.

The scanned ISO texts live in `spec/` (never committed). Every parsing
judgement call is a numbered D-decision in `docs/spec-notes.md`; every
normaliser judgement call is an N-decision in `docs/normalize-notes.md`.
When behaviour is in question those documents are the authority — cite and
extend them rather than deciding ad hoc in a code comment.

## The org toolbelt owns the tooling

This repository is part of `monumental-archive` and conforms to it. The
linters, their configs and the CI gate are **not defined here**: they arrive
from the org toolbelt (`monumental-archive/.github`), pinned by one SHA in
the workflows, `mise.toml` and each `mise.<env>.toml`. Read that
repository's CLAUDE.md and `docs/migration-playbook.md` before changing
anything under `.github/`.

Consequences worth knowing before you reach for a knob:

- `mise run ci` is the whole gate, and is exactly what CI runs — same tools,
  same versions, same order, from the same lockfiles.
- There is **no repo-local clippy or rustfmt config**, deliberately.
  `lint:rust` refuses one: the knobs are org policy, delivered at run time.
  A setting this repo genuinely needs is argued into the canon.
- `deny.toml` holds the lists of this dependency tree alone: the
  duplicates, build scripts, shipped scripts and licence exceptions it
  needs let through. The policy is the canon's, and `lint:deny` refuses
  any other key, and any entry nothing uses.
- Suppressions are `#[expect(..., reason = "…")]` at the narrowest scope the
  reason is true at, never `#[allow]` and never a whole clippy group. An
  `#[expect]` errors the moment it stops being needed, which is the point.
- `mise.toml` includes the belt and holds the `[env]` its tasks read. This
  repo's own pins sit in the environment file of the work that starts them:
  the toolchains, `cargo-auditable`, `cargo-hakari`, `wasm-pack`, the
  `wasm-bindgen` tool and binaryen that it starts, and node in
  `mise.rust.toml`, Postgres and `cargo-pgrx` in `mise.pgrx.toml`. Its own
  tasks are the files of `mise-tasks/`, each naming its environment in its
  header (`#MISE mise_env="rust"`).
- The workflows, `renovate.json`, `CODEOWNERS`, `lefthook.yml`,
  `.miserc.toml`, `mise.linux.toml`, `.config/mise/conf.d/canon.toml`,
  `.claude/settings.json`, `SECURITY-INSIGHTS.yml` and the "Code standard"
  section below are written by `mise run fix` from the canon and
  `.github/canon.toml`. Change a workflow's inputs there, never in the
  workflow. `.editorconfig`, `mise.toml` and each `mise.<env>.toml` are the
  canon's down to the marker line and this repository's below it.
- `THIRD-PARTY-LICENSES/<crate>@<version>/` holds the licence text of each
  crate compiled into the extension that ships none. `lint:notices` and the
  release refuse such a crate without one, so a bump of `pgrx` or `seahash`
  moves its directory too.

## Code standard

The org's code standard is `CONTRIBUTING.md` in
`monumental-archive/.github`, sections "Code standard" and
"Testing standard":
<https://github.com/monumental-archive/.github/blob/main/CONTRIBUTING.md>.
Read both before writing or reviewing code here. They are not
copied into this repository.

## Commands

A task installs the tools of its environment the first time it runs. A bare
`cargo` command below needs the `rust` environment: `export MISE_ENV=rust`
in the shell, or start it with `MISE_ENV=rust mise x --`.

- `mise run ci` — the full gate (every `lint:*`, then `test`)
- `mise run test` — `cargo nextest run --workspace --locked
  --all-features --exclude edtf-postgres`, after `test:doc` and
  `test:wasm`
- `mise run test:doc` — the doctests (`cargo test --doc`, same
  arguments), which nextest does not run
- `mise run test:wasm` — the JavaScript package, built by `wasm:pack` and
  run by `crates/edtf-wasm/tests/smoke.mjs`: the exported names and one
  answer of each. The release runs the same file on the tarball it
  publishes, so a new export is added there
- `mise run fix` — every write-mode fixer (`fix:rust`, `fix:markdown`,
  `fix:hakari`, …)
- `mise run lint:hakari` — every outside package is built with one set of
  features, whichever member but `edtf-postgres` is built; red where
  `crates/workspace-hack` lacks one, which `mise run fix:hakari` writes
- `cargo nextest run -p edtf-core parser::` — a single crate or test
  filter
- `EDTF_WRITE_OUTPUTS=1 cargo nextest run -p edtf-core -p edtf-normalize
  -E 'binary(outputs) + test(outputs::)'` — rewrite the outputs record
  (`tests/fixtures/outputs/`, and `crates/edtf-postgres/tests/outputs.sql`
  from it). A changed or removed line of a `*.snapshot.jsonl` file is a
  break; an added one is not. The checks are
  `crates/edtf-core/tests/outputs.rs` and
  `crates/edtf-normalize/src/outputs.rs`. Core's inputs are the strings of
  `tests/fixtures/inputs/edtf-strings.json` and of the Library of Congress
  fixture, ISO's own examples that are EDTF, and every qualification of a
  date, which `crates/edtf-core/tests/support/seeds.rs` builds. Each rule
  of the reference reader is used by an accepted one of them: a new rule
  that none uses takes a string in `edtf-strings.json`. The normaliser's
  inputs come from the language tables: a new table row adds its own lines.
  What no row yields goes in `tests/fixtures/natlang/normalize-inputs.json`.
  The fuzz corpus is written after it
- `mise run coverage:check` — the committed ratchet in `.coverage-floor`
- `mise run bench` — the criterion benchmarks the README points to
- `mise run audit:speed` — the belt's: each case of `speed.toml` timed
  against the last release, both built here; red above 1.25 times as
  long. Nightly, by the `deep-tests` workflow, never in the gate. Run
  nothing heavy beside it
- `mise run wasm:pack` — the wasm artifact, as the npm-ready package

### Postgres extension

`edtf-postgres` is a workspace member but **not a default member**: bare
`cargo build`/`test`/`clippy` skip it, because building it needs
`cargo pgrx init` and its `pg15`–`pg19` features are mutually exclusive, so
`--all-features` across it is a hard error. The belt handles it instead:
`lint:pg-clippy` lints it and `test:pgrx` runs its suite once per declared
Postgres major, both in the gate, and the release builds and tests it in
containers per major as well.

- `mise run test:pgrx` — the extension's suite at every declared Postgres
  major (the belt's, in the gate; the extension is linted by the belt's
  `lint:pg-clippy`)
- `mise run lint:pg-schema` — diff the generated SQL surface against
  `schema.snapshot.sql`, in the gate; `fix:pg-schema` rewrites it after
  a surface change you intend (read the diff first)
- `mise run lint:pg-upgrade-path` — every published extension version must
  still reach the current one by `ALTER EXTENSION UPDATE`. This one IS in
  the gate: it is a pure filename-graph walk, no pgrx and no database.

`fuzz/` is a workspace member but **not a default member**: its targets
import `cfg(fuzzing)` code, so they compile only with `--cfg fuzzing`,
which cargo-fuzz and the belt's lints add; it shares the root lockfile,
`deny.toml` and lint table. The gate's
`lint:fuzz-build` proves the targets still compile on stable and replays
their committed corpus; the nightly `deep-tests` workflow runs `audit:fuzz`
on each under AddressSanitizer on the dated nightly declared as
`FUZZ_TOOLCHAIN`. There are three targets: `roundtrip` (never panics on
any string, canonical form, bounds, enumeration, upper-case letters, no
whitespace, qualification never moving bounds, and the parser agreeing
with the reference reader on whether the string is EDTF and at what
level), `relate` (the relation
algebra, and for two dates order and interval, over two parsed values)
and `normalize` (its input is the options a caller gives, which are the
language, the numeric order and the default century, and a text; under
those options the normaliser's readings are honest, and with the text
split at a newline into A and B, ranges, "or" lists and before/after
compose, alternatives share a stated year, and every emitted string
re-reads as itself). No target holds an assertion of its own:
`roundtrip` and `relate` feed parsed values to the checks in
`crates/edtf-core/src/properties.rs`, `roundtrip` feeds every string to
the check of `crates/edtf-oracle` too, and `normalize` feeds prose to
those in `crates/edtf-normalize/src/properties.rs`; each crate's
proptest engine drives the same checks, so each general rule is asserted
once. The seed corpus is committed under `fuzz/corpus/<target>/`, and
`crates/edtf-core/tests/fuzz_corpus.rs` holds it to its seeds: every
input of core's outputs record must be a file there, and the `normalize`
corpus holds every input of the normaliser's outputs record too. A file
of the `normalize` corpus is one byte for each option, then the text:
`crates/edtf-core/tests/support/normalize_input.rs` defines that form
for the target and the writer both. An EDTF string is there under the
defaults of each language, and an input of the record under its line's
language and options.
`EDTF_WRITE_FUZZ_CORPUS=1 cargo test -p edtf-core --test fuzz_corpus`
writes any missing seed; a crash the fuzzer finds is committed beside them.

## Architecture notes

- `edtf-core/src`: `parser.rs` (grammar), `types.rs` (model), `bounds.rs`
  (earliest/latest calendar days — the primitive for range queries),
  `relation.rs` (three-valued Allen relations), `enumerate.rs` (lazy value
  enumeration), `display.rs` (canonical form). Every module is private and
  the crate exports named types only; downstream crates construct values
  through this model, so outputs are valid by construction. The one
  exception is `properties.rs`, the crate's general rules (each an
  observation and a pure check), which exists only under `cfg(test)` and
  cargo-fuzz's `cfg(fuzzing)`: no ordinary build or doc sees it. The
  workspace lints declare `cfg(fuzzing)` for that reason.
- `edtf-normalize` builds EDTF through `edtf-core`'s validating constructors
  (D31), so a refusal is its calendar check;
  ambiguous input (e.g. `12/04/1985`) returns every reading, never a guess,
  and one with more readings than can be listed is refused (N19).
- `edtf-calendars` computes in `i128`, so any `i64` year is safe.
- `crates/edtf-oracle` is the reference reader the parser is compared
  with, and is never published. It has no dependency, so it cannot call
  the parser. `grammar.rs` is Annex A as data, one rule for each clause
  or D-decision, with its level; `form.rs` reads a text by it and writes
  one from it; `compare.rs` is the check. A change to what the parser
  accepts, or at what level, changes the reader's rule in the same pull
  request, with the clause. `crates/edtf-core/tests/iso.rs` draws
  the texts, and `tests/fixtures/iso/examples.json` holds ISO's own
  examples.
- `crates/workspace-hack` holds no code and is never published. Its
  `Cargo.toml` names outside packages with the features the members ask
  for together, and every member but `edtf-postgres` has it as a
  development dependency, so a member built alone compiles no package
  again. The extension stays out because its Postgres majors exclude each
  other, and it is never built with the rest. cargo-hakari writes the
  crate from `.config/hakari.toml`; never edit its generated section by
  hand. A package `lint:machete` reports in this crate is added by hand to
  the list above that section, and no other.

## Conventions

- Spelling registers: **en-US in code and API identifiers** (`normalize`),
  **en-GB in prose and docs** (`normaliser`).
- Conventional commits, imperative and lowercase, enforced by the org's
  `committed` config at commit-msg, pre-push and in CI. Every commit carries
  a DCO sign-off (`git commit -s`); the gate refuses one without.
- A commit's scope names a shipped part: `core`, `calendars`, `normalize`,
  `cli`, `wasm` or `postgres`, or `deps` or `canon` for a dependency or
  canon bump. Internal work (tests, CI, the fuzz targets, the release path)
  takes a type and no scope: `test: …`, `ci: …`. The parts are listed in
  `ORG_COMMIT_SCOPES` in `mise.toml`, and the commit lint refuses any
  scope that is neither a part, `deps` nor `canon`.
- Branch from `origin/main`; PRs are squash-merged, so the PR title and body
  become the permanent commit.
- Releases go through the org's two-phase path: `release.yml` derives the
  version and opens a Release PR, and merging it mints the tag, which
  triggers `publish.yml`. The classes this repo publishes are declared on
  one line in `publish.yml`. Nothing here runs `cargo publish` by hand.

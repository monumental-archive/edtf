# Changelog

All notable changes to this project are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
over the public APIs of the crates this repository publishes.

## [3.0.0](https://github.com/monumental-archive/edtf/compare/v2.0.4...v3.0.0) - 2026-12-28

### Breaking

- these types are `#[non_exhaustive]`. In edtf-core: `Bounds`, `ParseError`, `Precision`, `SetElement` and `Unenumerable`. In ([#494](https://github.com/monumental-archive/edtf/pull/494))
- **cli:** `edtf-wasm` no longer exports the Rust types `NormalizeSummary`, `InterpretationJson` and `NoteJson`. Use `Summary`, `InterpretationSummary` and `NoteSummary` from `edtf-normalize`; `normalize_summary` now returns that `Summary`. The JSON that `normalize` returns does not change. ([#516](https://github.com/monumental-archive/edtf/pull/516))
- **normalize:** `normalize` refuses an input whose ambiguous parts combine in more than 64 ways, where it used to list every combination or not return. Seven ambiguous dates joined by "or" ("01/02/1910 or 01/02/1911 or …") gave `Ambiguous` with 128 readings and now give `NoMatch` with the new reason `NoMatchReason::TooManyReadings`; in edtf-wasm, `{"kind":"noMatch","reason":"tooManyReadings","decision":"N19"}`. Six such dates still give their 64 readings. Setting `numeric_order` or `default_century` settles the ambiguity, and the input then reads. ([#514](https://github.com/monumental-archive/edtf/pull/514))
- **normalize:** two answers of the normaliser change. The note `EdtfLettersNormalized` is given only when letters were changed. "until 198X," gave `../198X` with `EdtfLettersNormalized` and `BeforeAfter`, and now gives `../198X` with `BeforeAfter` alone. A Russian number with the suffix "-х" is one number and never the start of a range. "5-х век" gave `04XX/09XX` and is now refused as out of grammar; write "5 - х век" for the range. ([#520](https://github.com/monumental-archive/edtf/pull/520))
- **normalize:** a typographic dash (U+2012 to U+2015) is read only as a range sign, no longer inside a date, as a minus, as a joiner or before a Russian number suffix. Each of these gave a date and is now refused as out of grammar: `1985–04` gave `1985-04`, `–1000` gave `-1000`, `9–1989` gave `1989-09`, and `1980–е` in Russian gave `198X`. Write them with a hyphen. ([#521](https://github.com/monumental-archive/edtf/pull/521))

### Added

- **cli:** `edtf normalize` turns prose dates into EDTF, from arguments or stdin, one JSON object per input. `edtf normalize "circa 1920"` prints `{"edtf":"1920~","input":"circa 1920", "kind":"normalized","level":1,"notes":[]}`; before, it was an unknown command. `--lang=ru`, `--order=day-first` and `--century=1900` go before the first input. It exits non-zero when any input is a `noMatch`. ([#516](https://github.com/monumental-archive/edtf/pull/516))
- **normalize:** every note that `edtf normalize` and the wasm `normalize` print now carries its `name`, a stable code to match on. For `12/04/1985` a note was `{"decision":"N5","message":"day/month order unknowable from the input"}` and is now `{"name":"numericOrderAmbiguous","decision":"N5","message": "day/month order unknowable from the input"}`. In Rust it is `Note::name`. A message may be reworded in any release. ([#519](https://github.com/monumental-archive/edtf/pull/519))

### Changed

- answer the lints file-wide expectations hid ([#494](https://github.com/monumental-archive/edtf/pull/494))

### Fixed

- **cli:** `edtf` reports an argument that is not valid UTF-8 and reads the rest, instead of crashing. For `edtf validate $'\xff' 1985`, before: a Rust panic and exit 101. After: `�: not valid UTF-8` on stderr, `1985: ok (level 0)` on stdout, and exit 1. ([#510](https://github.com/monumental-archive/edtf/pull/510))
- **normalize:** the normaliser reads more spellings of before and after. "not before 1985" and "not earlier than 1985" give `[1985..]`, "not after 1985" and "not later than 1985" give `[..1985]`, and "prior to 1985" gives `[..1984]`. In Russian, "не позже 1985" gives `[..1985]`, "не раньше 1985" gives `[1985..]`, "раньше 1985" gives `[..1984]`, and "позже 1985" and "позднее 1985" give `[1986..]`. All were refused. ([#506](https://github.com/monumental-archive/edtf/pull/506))
- **normalize:** refuse more readings than can be listed ([#514](https://github.com/monumental-archive/edtf/pull/514))
- **normalize:** a before/after phrase inside another, such as "before before 31 February 1900", is refused as out of grammar, where it was refused as an impossible date; so is "80-х веков". Long inputs are read in time that grows with their length: 1,024 years joined by "or" took 14 seconds, and 4,096 now take a twentieth of one. Thousands of repeated "before" no longer abort the process. ([#520](https://github.com/monumental-archive/edtf/pull/520))
- **normalize:** Dates copied from typeset text read. ISO's hyphen and minus, their Unicode forms and full-width digits read as ASCII ones: `1985‐04` (U+2010), before: no match; after: `1985-04`. A range typed with any typographic dash reads: `1000–12 january 1914`, before: no match; after: `1000/1914-01-12`. ([#521](https://github.com/monumental-archive/edtf/pull/521))
- **normalize:** "1985 or later" and its like are read. `1985 or later`, before: no match; after: `[1985..]`. `on or before 1985`, before: no match; after: `[..1985]`. The same holds for "or earlier", "at the earliest", "at the latest" and "on or after", and in Russian for "или позже", "или позднее", "или раньше" and "или ранее". ([#522](https://github.com/monumental-archive/edtf/pull/522))
- **normalize:** read the composition rules from lexer tokens ([#524](https://github.com/monumental-archive/edtf/pull/524))

### Documentation

- rewrite the changelog by part and declare the parts ([#513](https://github.com/monumental-archive/edtf/pull/513))
- say the gate mutates what a change touches ([#528](https://github.com/monumental-archive/edtf/pull/528))
- **normalize:** write down three readings no decision states ([#503](https://github.com/monumental-archive/edtf/pull/503))

### Build

- keep each licence text in one file ([#504](https://github.com/monumental-archive/edtf/pull/504))
- allow cpufeatures' build script, drop ten stale entries ([#505](https://github.com/monumental-archive/edtf/pull/505))
- move the workspace to edition 2024 and resolver 3 ([#509](https://github.com/monumental-archive/edtf/pull/509))

### Dependencies

- lock file maintenance ([#467](https://github.com/monumental-archive/edtf/pull/467), [#533](https://github.com/monumental-archive/edtf/pull/533), [#536](https://github.com/monumental-archive/edtf/pull/536), [#537](https://github.com/monumental-archive/edtf/pull/537))

## [2.0.4](https://github.com/monumental-archive/edtf/compare/v2.0.3...v2.0.4) - 2026-12-10

### Build

- regenerate mise.lock to what mise lock writes today ([#460](https://github.com/monumental-archive/edtf/pull/460))

### Dependencies

- lock file maintenance ([#459](https://github.com/monumental-archive/edtf/pull/459))

## [2.0.3](https://github.com/monumental-archive/edtf/compare/v2.0.0...v2.0.3) - 2026-12-09

v2.0.1 and v2.0.2 were tagged and burned in their publish runs: nothing
under either version reached any registry. Every change they carried
ships here for the first time, so this is the release after 2.0.0.

### Documentation

- point CLAUDE.md at the org's code standard ([#442](https://github.com/monumental-archive/edtf/pull/442))

### Build

- fix the v2.0.1 burn forward on canon v1.82.1 ([#455](https://github.com/monumental-archive/edtf/pull/455))

### Dependencies

- lock file maintenance ([#433](https://github.com/monumental-archive/edtf/pull/433), [#447](https://github.com/monumental-archive/edtf/pull/447))
- update serde_json to 1.0.157 [security] ([#452](https://github.com/monumental-archive/edtf/pull/452))
- update serde to 1.0.230, off the yanked 1.0.229 ([#457](https://github.com/monumental-archive/edtf/pull/457))

## [2.0.2] - 2026-12-09 [BURNED]

Tagged, never published; its changes ship in 2.0.3.

## [2.0.1] - 2026-12-07 [BURNED]

Tagged, never published; its changes ship in 2.0.3.

## [2.0.0](https://github.com/monumental-archive/edtf/compare/v1.3.5...v2.0.0) - 2026-11-23

### Breaking

- **calendars:** `gregorian_to_julian` no longer returns `InvalidDate` ([#385](https://github.com/monumental-archive/edtf/pull/385))
- **calendars:** `convert` returns an `edtf_core::Edtf` and `Converted` is removed; `CalendarError` gains `Malformed`; a result EDTF cannot spell is refused with `OutOfRange` ([#391](https://github.com/monumental-archive/edtf/pull/391))
- **cli:** `from-julian` refuses a date whose result EDTF cannot spell: `edtf from-julian 10000-01-01` is an error, where it printed `10000-03-14`, which is not valid EDTF ([#391](https://github.com/monumental-archive/edtf/pull/391))
- **core:** `Y` years of 19 or more digits, in either spelling, no longer parse: `Y1E18` is refused with "year out of supported range" (was valid), and an oversized exponent such as `Y1E100001` reports the same error instead of "exponent out of supported range" ([#332](https://github.com/monumental-archive/edtf/pull/332))
- **core:** every public type with a rule has private fields and validating constructors, so an invalid value cannot be built; `SetElement::Range` holds a `SetRange`, `TimeShift` is a struct and `Unenumerable::YearRangeOverflow` is removed; under `serde`, `Edtf` is its canonical string and no other model type deserialises ([#385](https://github.com/monumental-archive/edtf/pull/385))
- **normalize:** EDTF letters are read in either case: `198x` is `198X` and `198x to 1995` is `198X/1995` (both were refused), and Russian `xxxx` is the masked year `XXXX` (was `39XX`); `Note` gains a variant for this, so an exhaustive match on `Note` must handle it ([#340](https://github.com/monumental-archive/edtf/pull/340))
- **normalize:** each part of a range or an "or" list is read as it would be alone, and a trailing qualifier covers every part: `1868-1871~` is `1868~/1871~` and `1914 or 1985~` is `[1914~,1985~]` (both were refused); a range ambiguous on both sides, such as `12/04/1985 - 05/06/1986`, reports every combination instead of being refused ([#374](https://github.com/monumental-archive/edtf/pull/374))
- **normalize:** vague dates are written as ISO's one-of sets: `before 1917` is `[..1916]` (was `../1917`), `after 1917` is `[1918..]` (was `1917/..`), `early 19th century` is `[1800..1829]` (was `1801/1830`), `2nd century BC` is `[-0199..-0100]` (was `-0199/-0100`) and `1863 or 1864` is `[1863,1864]` (was two readings); before or after a date with no year, such as `before June`, is refused (was `../XXXX-06`); `Note::OpenInterval` is renamed `Note::BeforeAfter`, `Note::CenturyPartInterval` is `Note::CenturyPart` and `Note::BcCenturyInterval` is `Note::BcCentury` ([#378](https://github.com/monumental-archive/edtf/pull/378))
- **normalize:** `Options::default_century` is an `Option<Century>`, built with `Century::new(first_year)`, which refuses a year that does not start a century: `1950` was read as `1900` and no longer constructs ([#382](https://github.com/monumental-archive/edtf/pull/382))
- **normalize:** Cyrillic letters that look like EDTF's are read as them in Russian: `хххх` is `XXXX` (was `39XX`) and `198х` is `198X` (was refused); the variant `Note` gained for EDTF letters is named `Note::EdtfLettersNormalized` ([#381](https://github.com/monumental-archive/edtf/pull/381))
- **postgres:** Postgres 14 support ends with its upstream end of life on 2026-11-12: the `pg14` feature is removed, and 1.3.5 is the last release that has it ([#289](https://github.com/monumental-archive/edtf/pull/289), [#316](https://github.com/monumental-archive/edtf/pull/316))
- **postgres:** `edtf_min` and `edtf_max` return `-infinity` or `infinity` for a day outside the Postgres date range, before 4714-11-24 BC or after 5874897-12-31 (was NULL), and bounds in years 0 and below are no longer a year late: `edtf_min('0000')` is `0001-01-01 BC` (was NULL) ([#334](https://github.com/monumental-archive/edtf/pull/334))
- **wasm:** the Rust `summarize` returns `edtf_core::Summary`, and `edtf_wasm::Summary` is removed; the fields, the JSON and the JS surface are unchanged ([#373](https://github.com/monumental-archive/edtf/pull/373))
- **wasm:** the `defaultCentury` option refuses a year that does not start a century: `1950` is an option error (was read as `1900`) ([#382](https://github.com/monumental-archive/edtf/pull/382))

### Added

- **calendars:** `parse_julian` reads a Julian date from text, as `Y`, `Y-MM` or `Y-MM-DD` ([#391](https://github.com/monumental-archive/edtf/pull/391))
- **core:** `BoundDate::julian_day_number` gives a day's Julian Day Number, for any `i64` year ([#334](https://github.com/monumental-archive/edtf/pull/334))
- **core:** `Edtf::summary` returns a `Summary`: the canonical form, level, kind, precision, bounds and flags that `edtf info` prints ([#373](https://github.com/monumental-archive/edtf/pull/373))
- **core:** `BoundDate::next_day` and `BoundDate::previous_day` step to the neighbouring calendar day ([#378](https://github.com/monumental-archive/edtf/pull/378))
- **postgres:** the extension builds for Postgres 19, and `pg19` is the default feature in place of `pg18` ([#353](https://github.com/monumental-archive/edtf/pull/353))

### Changed

- the crates' inner lint `allow`s are `expect`s; no behaviour changes ([#295](https://github.com/monumental-archive/edtf/pull/295))
- edtf-core, edtf-calendars, edtf-normalize, edtf-cli and edtf-wasm need Rust 1.85 (was 1.82) ([#313](https://github.com/monumental-archive/edtf/pull/313))
- **core:** a date whose parts all carry one qualifier is printed by the same code as every other date; no output changes ([#337](https://github.com/monumental-archive/edtf/pull/337))

### Fixed

- **calendars:** a `JulianDate` in the year `i64::MIN` prints as `-9223372036854775808-01-01`, where it panicked in a debug build and printed `--9223372036854775808-01-01` in a release build ([#333](https://github.com/monumental-archive/edtf/pull/333))
- **cli:** one `--` directly after the command is skipped as the end-of-options marker: `edtf validate -- 1985` succeeds, where the `--` was read as an input and failed the run ([#336](https://github.com/monumental-archive/edtf/pull/336))
- **core:** a `BoundDate` in the year `i64::MIN` prints as `-9223372036854775808-01-01`, where it panicked in a debug build and printed `--9223372036854775808-01-01` in a release build ([#333](https://github.com/monumental-archive/edtf/pull/333))
- **normalize:** ranges read the same inside an "or" list as alone, "or" takes any number of alternatives, and alternatives share a stated year: `1914 or 1915 or 1916` is `[1914,1915,1916]` and `0050 - 60` is `0050/0060` (both were refused), and `June or July 1940` is `[1940-06,1940-07]` (was `XXXX-06` or `1940-07`) ([#335](https://github.com/monumental-archive/edtf/pull/335))
- **normalize:** "before" and "after" take a span and read it by its near end: `before 1914-1918` is `[..1913]` (was refused) and `before early 19th century` is `[..1799]` (was `../18XX`); a sub-year code is read inside a phrase: `1985-21 to 1990` is `1985-21/1990` (was refused) ([#339](https://github.com/monumental-archive/edtf/pull/339))
- **normalize:** `0-19th centuries` is refused in every build, where a build with overflow checks panicked ([#346](https://github.com/monumental-archive/edtf/pull/346))
- **normalize:** an impossible date at one end of a range is reported as one: `1990 to February 30 1985` is `ImpossibleDate` (was `OutOfGrammar`) ([#385](https://github.com/monumental-archive/edtf/pull/385))
- **normalize:** a typed `XXXX` year takes the year stated beside it, as a month name does: `from XXXX-01 to 1985` is `1985-01/1985` (was refused) ([#399](https://github.com/monumental-archive/edtf/pull/399))
- **normalize:** a range is never split inside an ISO date: `1985-04-1990` is `1985-04/1990` (was `1985/1990-04`), and `1985-4-1990`, which splits two ways, reports both readings (was `1985/1990-04` alone) ([#403](https://github.com/monumental-archive/edtf/pull/403))
- **normalize:** "before" and "after" refuse a span only when the end they read has no year: `after xxxx to 1900` is `[1901..]` and `before 1900 to xxxx` is `[..1899]` (both were refused) ([#406](https://github.com/monumental-archive/edtf/pull/406))
- **normalize:** the rule that keeps an ISO date whole leaves a Russian number suffix alone: `1000-11-й век` is still `1000/10XX`, as in 1.3.5 ([#409](https://github.com/monumental-archive/edtf/pull/409))

### Documentation

- record the concept doi in the citation file ([#264](https://github.com/monumental-archive/edtf/pull/264))
- re-point carlallenn/edtf links to monumental-archive/edtf ([#287](https://github.com/monumental-archive/edtf/pull/287))
- correct the postgres matrix and three wrong doc comments ([#375](https://github.com/monumental-archive/edtf/pull/375))

### Dependencies

- lock file maintenance ([#352](https://github.com/monumental-archive/edtf/pull/352))
- **postgres:** move to pgrx 0.20.0; building the extension needs Rust 1.99.1 (was 1.96) ([#293](https://github.com/monumental-archive/edtf/pull/293))
- **postgres:** update pgrx to 0.20.1 ([#344](https://github.com/monumental-archive/edtf/pull/344))

## [1.3.5](https://github.com/monumental-archive/edtf/compare/v1.3.4...v1.3.5) - 2026-11-16

### Changed

- **postgres:** the released library is stripped, with its debug information in a `-debug.tar.gz` beside each tarball, and the tarball no longer carries the `cnpgroot/` copy; the image's `COPY --from` paths are `/lib/` and `/share/extension/`, a layout 1.3.4's image already had ([#256](https://github.com/monumental-archive/edtf/pull/256))

### Documentation

- **postgres:** correct the install recipes to what v1.3.4 ships ([#248](https://github.com/monumental-archive/edtf/pull/248))

### Dependencies

- lock file maintenance ([#258](https://github.com/monumental-archive/edtf/pull/258))

## [1.3.4](https://github.com/monumental-archive/edtf/compare/v1.3.3...v1.3.4) - 2026-11-14

### Dependencies

- update proptest to =1.12.0 ([#224](https://github.com/monumental-archive/edtf/pull/224))

## [1.3.3](https://github.com/monumental-archive/edtf/compare/v1.3.2...v1.3.3) - 2026-11-14

### Changed

- **postgres:** the crate's source is restructured to meet the org's lints: locals renamed, imports named and the test harness in its own file; the SQL surface and its results are unchanged ([#200](https://github.com/monumental-archive/edtf/pull/200))
- **postgres:** building the extension needs Rust 1.96 (was 1.82) ([#237](https://github.com/monumental-archive/edtf/pull/237))

### Documentation

- show the reuse badge now the org path is registered ([#239](https://github.com/monumental-archive/edtf/pull/239))

### Dependencies

- lock file maintenance ([#205](https://github.com/monumental-archive/edtf/pull/205), [#207](https://github.com/monumental-archive/edtf/pull/207), [#208](https://github.com/monumental-archive/edtf/pull/208), [#210](https://github.com/monumental-archive/edtf/pull/210), [#216](https://github.com/monumental-archive/edtf/pull/216), [#219](https://github.com/monumental-archive/edtf/pull/219), [#221](https://github.com/monumental-archive/edtf/pull/221), [#225](https://github.com/monumental-archive/edtf/pull/225), [#230](https://github.com/monumental-archive/edtf/pull/230))
- **postgres:** update pgrx to 0.19.3 ([#218](https://github.com/monumental-archive/edtf/pull/218))

## [1.3.2](https://github.com/monumental-archive/edtf/compare/v1.3.1...v1.3.2) - 2026-08-24

This version reached npm alone, as `@monumental-archive/edtf-wasm`: crates.io
has no 1.3.2.

### Dependencies

- lock file maintenance ([#195](https://github.com/monumental-archive/edtf/pull/195))

## [1.3.1](https://github.com/monumental-archive/edtf/compare/v1.3.0...v1.3.1) - 2026-08-21 [BURNED]

Tagged, never published. It was cut to replace 1.3.0, whose publish run failed,
and changed no published crate's behaviour. What it carried first shipped in
1.3.2 on npm and 1.3.3 on crates.io.

## [1.3.0](https://github.com/monumental-archive/edtf/compare/v1.2.3...v1.3.0) - 2026-08-21 [BURNED]

Tagged, never published. Its changes first shipped in 1.3.2 on npm and, on
crates.io, in 1.3.3 for edtf-core, edtf-calendars, edtf-normalize and
edtf-cli, 1.3.4 for edtf-wasm and 1.3.5 for edtf-postgres.

### Added

- **postgres:** an image per Postgres major, `:<version>-pg<major>-artifact`, that holds only the extension's files, for `COPY --from` in a build and for mounting as a CloudNativePG extension volume ([#156](https://github.com/monumental-archive/edtf/pull/156))

### Changed

- **postgres:** the image is at `ghcr.io/monumental-archive/edtf-postgres` (was `ghcr.io/carlallenn/edtf-postgres`), from 1.3.4 on; the old address stops at 1.2.3, its floating `pg<major>` tags included, and the new one holds only `<version>-pg<major>-artifact` tags, with no floating tag and no runnable image ([#170](https://github.com/monumental-archive/edtf/pull/170))
- **wasm:** the npm package is `@monumental-archive/edtf-wasm` (was `edtf-wasm`); the old name stops at 1.2.3 ([#170](https://github.com/monumental-archive/edtf/pull/170))

### Documentation

- correct the 1.2.x post-mortem with the actual root cause ([#137](https://github.com/monumental-archive/edtf/pull/137))
- let licence detection land on the real licence texts ([#139](https://github.com/monumental-archive/edtf/pull/139))
- storage.googleapis.com is proven, not assumed ([#148](https://github.com/monumental-archive/edtf/pull/148))
- tell COPY --from consumers to move to -artifact (#161) ([#165](https://github.com/monumental-archive/edtf/pull/165))
- **postgres:** the runnable image is a convenience, not an artifact ([#157](https://github.com/monumental-archive/edtf/pull/157))
- **postgres:** document verifying an image attestation (#159) ([#166](https://github.com/monumental-archive/edtf/pull/166))

## Earlier history lives per crate

Until the 2026-08-21 import into `monumental-archive` this repository
released each crate on its own version line, and release-plz wrote a
changelog per crate. Those files are kept with their text as it was:

- [`docs/changelog-before-1.3/edtf-core.md`](https://github.com/monumental-archive/edtf/blob/main/docs/changelog-before-1.3/edtf-core.md)
- [`docs/changelog-before-1.3/edtf-calendars.md`](https://github.com/monumental-archive/edtf/blob/main/docs/changelog-before-1.3/edtf-calendars.md)
- [`docs/changelog-before-1.3/edtf-normalize.md`](https://github.com/monumental-archive/edtf/blob/main/docs/changelog-before-1.3/edtf-normalize.md)
- [`docs/changelog-before-1.3/edtf-cli.md`](https://github.com/monumental-archive/edtf/blob/main/docs/changelog-before-1.3/edtf-cli.md)
- [`docs/changelog-before-1.3/edtf-wasm.md`](https://github.com/monumental-archive/edtf/blob/main/docs/changelog-before-1.3/edtf-wasm.md)
- [`docs/changelog-before-1.3/edtf-postgres.md`](https://github.com/monumental-archive/edtf/blob/main/docs/changelog-before-1.3/edtf-postgres.md)

From the first unified release the repository has one version, inherited
by every member, and this file is the changelog; every crate ships a copy
of it. Sections 1.3.0 to 2.0.4 were rewritten by hand on 2026-12-26, to
say which crate each entry is about and what its user observes. Sections
after 2.0.4 are derived from the commits in each release's range: edit
the commits, not this file.

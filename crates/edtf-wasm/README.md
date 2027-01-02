# edtf-wasm

WebAssembly bindings for [`edtf-core`](https://crates.io/crates/edtf-core)
and [`edtf-normalize`](https://crates.io/crates/edtf-normalize): EDTF
(ISO 8601-2:2019 Annex A) validation, canonicalization, level
classification, bounds, three-valued temporal relations, and deterministic
prose-date normalization ("circa 1920" → `1920~`) for JavaScript — the same
validator the Rust and Postgres layers run, so the stack can never diverge.

`level(input)` is the conformance level of the text given: `?1985` is 2. The
`level` that `parse` prints is of the value, by its canonical form: 1, for
`1985?`.

`normalize(input, options?)` takes its options as the text of a JSON
object, every key optional:
`{"language": "ru", "numericOrder": "dayFirst", "defaultCentury": 1900}`.
A key whose value is `null` is a key not given. Any JSON that is not an
object, an array or a bare `null` included, is an option error, as an
unknown key or value is, and the result is `undefined`.

What an export returns for an input an earlier release accepted is
public API: changing one is a major version
([Stability](https://github.com/monumental-archive/edtf#stability)).

Published on npm as `@monumental-archive/edtf-wasm` (built with
wasm-pack). Part of the
[`edtf`](https://github.com/monumental-archive/edtf) crate family.

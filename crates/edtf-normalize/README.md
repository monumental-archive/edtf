# edtf-normalize

Deterministic prose-date → EDTF normalizer: `"1980s"` → `198X`,
`"circa 1920"` → `1920~`, `"около 1920 г."` → `1920~` — instant, offline,
the same answer on every keystroke. `no_std` + `alloc`, no third-party
dependencies (only `edtf-core`) unless you turn on the optional `serde`
feature.

Built for the human input boundary: values are built through
[`edtf-core`](https://crates.io/crates/edtf-core)'s validating constructors and rendered by its
canonical `Display`, so **every output is valid, canonical EDTF by construction**.

The return type is honest — `Normalized { edtf, value, notes }`,
`Ambiguous { interpretations }`, or `NoMatch { reason }` — never a silent guess:

```rust
use edtf_normalize::{normalize, Outcome};

let Outcome::Normalized(n) = normalize("early 19th century") else { panic!() };
assert_eq!(n.edtf, "[1800..1829]");

// "12/04/1985" is DD/MM or MM/DD — the form gets both readings, not a guess.
assert!(matches!(normalize("12/04/1985"), Outcome::Ambiguous(_)));

// Freeform prose is the caller's problem, by design.
assert!(matches!(normalize("printed sometime after the war"), Outcome::NoMatch { .. }));
```

Pattern tables are per-language (English and Russian today); adding a locale
means adding one table struct, not touching the grammar. Every judgement call
— century arithmetic, BC year-zero handling, season codes, ambiguity policy —
is a numbered N-decision in
[`docs/normalize-notes.md`](https://github.com/monumental-archive/edtf/blob/main/docs/normalize-notes.md),
cited from the `Note` values attached to every result. Disagree with one?
File an issue against the N-number.

What the normaliser returns for prose an earlier release read is
public API: changing one is a major version
([Stability](https://github.com/monumental-archive/edtf#stability)).

`Outcome::summary()` is the result as a surface prints it: the EDTF, its
level, and each note's name, N-decision and words. With the `serde` feature it
serialises to the JSON that both
[`@monumental-archive/edtf-wasm`](https://www.npmjs.com/package/@monumental-archive/edtf-wasm)'s
`normalize()` and the `edtf normalize` command of
[`edtf-cli`](https://crates.io/crates/edtf-cli) return.

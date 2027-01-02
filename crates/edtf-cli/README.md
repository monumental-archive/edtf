# edtf-cli

Command-line EDTF (ISO 8601-2:2019 Annex A) toolbox over `edtf-core`:

- `validate` — parse/validate expressions, with positioned errors.
- `canonical` — spec-preferred rendering.
- `level` — conformance level (0/1/2) of each text as given: `?1985` is 2,
  and its canonical form `1985?` is 1. `validate` prints the same level.
- `info` — JSON summary of each input (kind, precision, bounds, flags). Its
  `level` is that of the value's canonical form.
- `relation` — three-valued temporal relations between two expressions.
- `from-julian` — proleptic Julian (Old Style) → Gregorian EDTF via
  `edtf-calendars`: `9999-12-31` is `Y10000-03-13`. Only a result in a year
  of more than 18 digits is refused.
- `normalize` — prose dates → EDTF via `edtf-normalize`, one JSON object
  per input: `normalized`, `ambiguous` with every reading, or `noMatch`.
  It exits non-zero if any input is a `noMatch`.

```console
$ edtf normalize "circa 1920"
{"edtf":"1920~","input":"circa 1920","kind":"normalized","level":1,"notes":[]}
$ cut -f3 dates.tsv | edtf normalize --lang=ru
```

Every command but `relation` takes a list of inputs. A `-` among them
stands for the lines of stdin, read in its place; with no inputs at all,
stdin is read.

`normalize` takes three options, before its first input:

- `--lang=en|ru` — the language of the prose; English by default.
- `--order=day-first|month-first` — how to read `12/04/1985`, which
  otherwise gives both readings.
- `--century=<FIRST YEAR>` — the century of "the 80s": one to four digits,
  a multiple of 100 from 0 to 9900, e.g. `1900`.

A `--` before the first input ends the options.

What a command prints for an input an earlier release accepted is
public API: changing one is a major version
([Stability](https://github.com/monumental-archive/edtf#stability)).

Run `edtf --help` for usage. Part of the
[`edtf`](https://github.com/monumental-archive/edtf) crate family.

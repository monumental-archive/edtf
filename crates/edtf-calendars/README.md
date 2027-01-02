# edtf-calendars

Proleptic **Julian (Old Style) ↔ Gregorian** conversion at the EDTF ingest
boundary. Deterministic day-number arithmetic, `#![no_std]`, no third-party
dependencies (only `edtf-core`) unless you turn on the optional `serde`
feature.

- `JulianDate` — a real day of the Julian calendar. `JulianDate::new` is
  the one way to build one, and refuses any other: `1900-02-29` is built,
  `1901-02-29` is `CalendarError::InvalidDate`.
- `julian_to_gregorian` / `gregorian_to_julian` — complete dates, both
  directions, each already valid under its own calendar's leap rule (Julian
  `1900-02-29` exists and converts; Gregorian `1900-02-29` never existed).
- `convert` — year / year-month / complete-date parts as they arrive from
  archival records, producing an EDTF value built through `edtf-core`'s
  constructors: a date for a complete date, an interval from the first to
  the last Gregorian day for a Julian year or month. A day beyond ±9999 is
  written under a `Y` year: Julian `9999-12-31` is `Y10000-03-13`. Only a
  Gregorian year of more than 18 digits is refused, with
  `CalendarError::OutOfRange`.
- `parse_julian` — the text forms `Y`, `Y-MM` and `Y-MM-DD` (astronomical
  year, optional `-`) read into the parts `convert` takes.
- Optional `serde` feature: a `JulianDate` serialises as the text it prints
  (`1700-02-29`, `-0044-03-15`) and deserialises by reading that text. One
  that names no day is refused.

```rust
use edtf_calendars::{convert, parse_julian};

let (year, month, day) = parse_julian("1917").unwrap();
assert_eq!(
    convert(year, month, day).unwrap().to_string(),
    "1917-01-14/1918-01-13"
);
```

What a function returns for an input an earlier release accepted is
public API: changing one is a major version
([Stability](https://github.com/monumental-archive/edtf#stability)).

Part of the [`edtf`](https://github.com/monumental-archive/edtf) crate family
(`edtf-core`, `edtf-normalize`, `edtf-calendars`, `edtf-cli`, `edtf-wasm`,
`edtf-postgres`).

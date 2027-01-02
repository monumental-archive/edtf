// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Postgres extension exposing [`edtf_core`] in SQL — the same validator the
//! application runs via WebAssembly, so the two layers can never diverge.
//!
//! SQL surface:
//! - `edtf_valid(text) → boolean`
//! - `edtf_level(text) → integer` (0/1/2), of the text given
//! - `edtf_canonical(text) → text` (spec-preferred form)
//! - `edtf_min(text) → date` / `edtf_max(text) → date` — earliest/latest
//!   calendar day, converted as a day count (the bound's Julian Day Number),
//!   so astronomical year 0 is 1 BC. Open ends map to `-infinity`/`infinity`;
//!   a day before Postgres's floor (4714-11-24 BC) saturates to `-infinity`
//!   and one past its ceiling (5874897-12-31) to `infinity`; an unknown end
//!   is NULL.
//! - `edtf_relation(text, text) → text[]` — three-valued temporal relation: one
//!   entry per non-impossible relation, `definitely_<r>` when it holds for
//!   every completion, `possibly_<r>` otherwise.
//!
//! For invalid input `edtf_valid` returns false and every other function
//! NULL.
//!
//! The extension needs a database whose encoding is UTF-8, because its
//! functions read text as UTF-8. `CREATE EXTENSION` and
//! `ALTER EXTENSION … UPDATE` refuse a database in any other encoding.
//!
//! What a function returns for an input an earlier release accepted is
//! public API: changing one is a major version ([Stability]).
//!
//! [Stability]: https://github.com/monumental-archive/edtf#stability

// Every suppression in this crate is an item-level `#[expect]`, never an
// inner one at the top of a module: an inner attribute does not survive
// `#[pg_schema]`, because syn re-emits it as an outer attribute and the
// build dies, while plain rustc accepts the same source (edtf#185).

#[cfg(any(test, feature = "pg_test"))]
extern crate alloc;

#[cfg(any(test, feature = "pg_test"))]
#[path = "../../edtf-core/tests/support/corpus.rs"]
pub mod corpus;
#[cfg(test)]
pub mod pg_test;
#[cfg(any(test, feature = "pg_test"))]
#[path = "../../edtf-core/tests/support/seeds.rs"]
pub mod seeds;

use edtf_core::{Bound, Edtf, Modality};
use pgrx::{datetime::Date, pg_extern, pg_sys};

::pgrx::pg_module_magic!(name, version);

/// True if the input is valid EDTF (ISO 8601-2:2019 Annex A, levels 0-2).
#[pg_extern(immutable, parallel_safe, strict)]
fn edtf_valid(input: &str) -> bool {
    edtf_core::is_valid(input)
}

/// The EDTF conformance level of the text given (0, 1 or 2); NULL if invalid.
///
/// It is the highest level among the features the text uses, as written. The
/// level of its value is that of `edtf_level(edtf_canonical(input))`.
#[pg_extern(immutable, parallel_safe, strict)]
fn edtf_level(input: &str) -> Option<i32> {
    edtf_core::level(input).map(i32::from)
}

/// Canonical (spec-preferred) rendering; NULL if invalid.
#[pg_extern(immutable, parallel_safe, strict)]
fn edtf_canonical(input: &str) -> Option<String> {
    Some(Edtf::parse(input).ok()?.to_string())
}

/// A bound as a Postgres `date`, converted day to day.
///
/// A Postgres `date` is a count of days from 2000-01-01, and an edtf-core
/// bound is a proleptic-Gregorian day with a Julian Day Number, so the
/// conversion is a subtraction, with no detour through year/month/day
/// notation and its BC numbering (astronomical year 0 is 1 BC, `-4712` is
/// 4713 BC).
///
/// Postgres holds 4714-11-24 BC (Julian day 0) to 5874897-12-31. A day
/// before that floor saturates to `-infinity` and one past that ceiling to
/// `infinity`, so the bound still compares, contains and overlaps correctly
/// against every date Postgres can hold. NULL means one thing: the bound is
/// unknown.
fn to_pg_date(bound: Bound) -> Option<Date> {
    match bound {
        Bound::NegativeInfinity => Some(Date::negative_infinity()),
        Bound::PositiveInfinity => Some(Date::positive_infinity()),
        Bound::Unknown => None,
        Bound::Date(date) => {
            let jdn = date.julian_day_number();
            if jdn < i128::from(pg_sys::DATETIME_MIN_JULIAN) {
                Some(Date::negative_infinity())
            } else if jdn >= i128::from(pg_sys::DATE_END_JULIAN) {
                Some(Date::positive_infinity())
            } else {
                let days = jdn.checked_sub(i128::from(pg_sys::POSTGRES_EPOCH_JDATE))?;
                Date::try_from(i32::try_from(days).ok()?).ok()
            }
        }
    }
}

/// Earliest calendar day the expression touches; `-infinity` for open
/// starts and for a day before the Postgres date range (4714-11-24 BC);
/// NULL when invalid or unknown.
#[pg_extern(immutable, parallel_safe, strict)]
fn edtf_min(input: &str) -> Option<Date> {
    to_pg_date(Edtf::parse(input).ok()?.bounds().earliest)
}

/// Latest calendar day the expression touches; `infinity` for open ends
/// and for a day past the Postgres date range (5874897-12-31); NULL when
/// invalid or unknown.
#[pg_extern(immutable, parallel_safe, strict)]
fn edtf_max(input: &str) -> Option<Date> {
    to_pg_date(Edtf::parse(input).ok()?.bounds().latest)
}

/// Three-valued temporal relation between two EDTF expressions.
///
/// Semantics: `docs/spec-notes.md` D23. One entry per relation that at least
/// some completion pair satisfies, in canonical order (before, after,
/// overlaps, contains, within, equal): `definitely_<r>` when every completion
/// pair satisfies it, else `possibly_<r>`. Unknown bounds yield all six as
/// `possibly_`. NULL if either input is invalid. A consistency rule reads:
/// `NOT ('definitely_after' = ANY(edtf_relation(born, died)))`.
#[pg_extern(immutable, parallel_safe, strict)]
fn edtf_relation(a: &str, b: &str) -> Option<Vec<String>> {
    let relations = Edtf::parse(a).ok()?.relation(&Edtf::parse(b).ok()?);
    Some(
        relations
            .possible()
            .map(|relation| {
                let adverb = match relations.modality(relation) {
                    Modality::Definite => "definitely",
                    // `possible()` yields only non-impossible relations, so
                    // this arm is reached for `Possible` alone; `Impossible`
                    // is named rather than wildcarded so a new variant is a
                    // compile error here.
                    Modality::Possible | Modality::Impossible => "possibly",
                };
                format!("{adverb}_{}", relation.as_str())
            })
            .collect(),
    )
}

#[cfg(any(test, feature = "pg_test"))]
#[pgrx::pg_schema]
mod tests {
    use edtf_core::{Bound, Edtf, Modality, Relation};
    use pgrx::{Spi, datetime::Date, pg_test};
    use pgrx_tests::proptest::PgTestRunner;
    use proptest::{
        prelude::*,
        sample::select,
        test_runner::{TestCaseError, TestCaseResult},
    };

    use crate::seeds::edtf_strings;

    /// The first day a Postgres `date` holds, 4714-11-24 BC, as
    /// astronomical year, month and day.
    const FLOOR: (i64, u8, u8) = (-4713, 11, 24);

    /// The last day a Postgres `date` holds.
    const CEILING: (i64, u8, u8) = (5_874_897, 12, 31);

    /// The shared conformance corpus (`tests/corpus.sql`), then the outputs
    /// record (`tests/outputs.sql`).
    ///
    /// The prebuilt-tarball smoke test also runs the corpus with `psql -f` against a
    /// real install. Running it from here too is what keeps the binary held
    /// to the same standard as the source: one set of assertions, two
    /// callers, nothing to drift. Each check is a plpgsql `ASSERT`, so a
    /// failure surfaces as an SPI error carrying the message.
    ///
    /// The record is generated from core's outputs by
    /// `crates/edtf-core/tests/outputs.rs`: the extension returns what core
    /// does for every EDTF string the fixtures define.
    ///
    /// A fixed SQL assertion is a row of `corpus.sql`, never a pgrx test of
    /// its own. The random test, [`any_text`], is the one pgrx test beside
    /// this one.
    #[pg_test]
    #[expect(
        clippy::expect_used,
        reason = "test code: a panic here is the failure signal, not a crash path"
    )]
    fn shared_corpus() {
        Spi::run(include_str!("../tests/corpus.sql")).expect("shared corpus");
        Spi::run(include_str!("../tests/outputs.sql")).expect("outputs record");
    }

    /// A date over every year core takes, weighted to the two ends of
    /// Postgres's range, each side of both. Not every one is valid.
    fn date_text() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<i64>().prop_map(|year| format!("Y{year}")),
            (10_000..=CEILING.0).prop_map(|year| format!("Y{year}")),
            "-?[0-9]{4}(-(0[1-9]|1[0-2])(-(0[1-9]|[12][0-9]|3[01]))?)?",
            "-471[2-5](-1[0-2])?",
            "-4713-11-2[2-6]",
            "Y587489[5-9]",
        ]
    }

    /// An end of an interval: a date, open or unknown.
    fn end_text() -> impl Strategy<Value = String> {
        prop_oneof![
            4 => date_text(),
            1 => Just(String::from("..")),
            1 => Just(String::new()),
        ]
    }

    /// The text a caller passes: one of `seeds`, any text, a date or an
    /// interval. Any text leaves out NUL alone, which no Postgres `text`
    /// holds.
    fn text(seeds: Vec<String>) -> impl Strategy<Value = String> {
        prop_oneof![
            select(seeds),
            "[^\\x00]*",
            date_text(),
            (end_text(), end_text()).prop_map(|(start, end)| format!("{start}/{end}")),
        ]
    }

    /// The `date` Postgres itself makes of a bound: its `make_date` inside
    /// its range, which numbers astronomical year 0 as -1, and an infinity
    /// outside it.
    ///
    /// # Errors
    ///
    /// Postgres makes no date of a day inside its range.
    fn postgres_date(bound: Bound) -> Result<Option<Date>, TestCaseError> {
        let day = match bound {
            Bound::Unknown => return Ok(None),
            Bound::NegativeInfinity => return Ok(Some(Date::negative_infinity())),
            Bound::PositiveInfinity => return Ok(Some(Date::positive_infinity())),
            Bound::Date(day) => day,
        };
        let parts = (day.year(), day.month(), day.day());
        if parts < FLOOR {
            return Ok(Some(Date::negative_infinity()));
        }
        if parts > CEILING {
            return Ok(Some(Date::positive_infinity()));
        }
        let made = Spi::get_one_with_args(
            "SELECT make_date(($1 - ($1 <= 0)::int)::int, $2, $3)",
            &[
                day.year().into(),
                i32::from(day.month()).into(),
                i32::from(day.day()).into(),
            ],
        )?;
        Ok(made)
    }

    /// Hold the five functions of one text to core and to Postgres's own
    /// dates.
    ///
    /// # Errors
    ///
    /// A function answers anything else.
    fn check_text(text: &str) -> TestCaseResult {
        let parsed = Edtf::parse(text).ok();
        let args = [text.into()];
        prop_assert_eq!(
            Spi::get_one_with_args("SELECT edtf_valid($1)", &args)?,
            Some(parsed.is_some()),
            "edtf_valid({:?})",
            text
        );
        prop_assert_eq!(
            Spi::get_one_with_args("SELECT edtf_level($1)", &args)?,
            edtf_core::level(text).map(i32::from),
            "edtf_level({:?})",
            text
        );
        prop_assert_eq!(
            Spi::get_one_with_args("SELECT edtf_canonical($1)", &args)?,
            parsed.as_ref().map(ToString::to_string),
            "edtf_canonical({:?})",
            text
        );
        let (earliest, latest) = parsed.map_or((Bound::Unknown, Bound::Unknown), |value| {
            let bounds = value.bounds();
            (bounds.earliest, bounds.latest)
        });
        prop_assert_eq!(
            Spi::get_one_with_args("SELECT edtf_min($1)", &args)?,
            postgres_date(earliest)?,
            "edtf_min({:?})",
            text
        );
        prop_assert_eq!(
            Spi::get_one_with_args("SELECT edtf_max($1)", &args)?,
            postgres_date(latest)?,
            "edtf_max({:?})",
            text
        );
        Ok(())
    }

    /// The words core's relation gives a pair, or none where either text
    /// does not parse.
    fn relation_words(a: &str, b: &str) -> Option<Vec<String>> {
        let relations = Edtf::parse(a).ok()?.relation(&Edtf::parse(b).ok()?);
        Some(
            Relation::ALL
                .into_iter()
                .filter_map(|relation| match relations.modality(relation) {
                    Modality::Definite => Some(format!("definitely_{}", relation.as_str())),
                    Modality::Possible => Some(format!("possibly_{}", relation.as_str())),
                    Modality::Impossible => None,
                })
                .collect(),
        )
    }

    /// Every function, called as a caller calls it, answers any text as
    /// core and Postgres's own dates have it, and raises no error.
    ///
    /// The seed is the run's: proptest reads `PROPTEST_RNG_SEED` in the
    /// server's process. A failure's message holds the smallest pair of
    /// texts that shows it.
    #[pg_test]
    #[expect(
        clippy::expect_used,
        reason = "test code: a panic here is the failure signal, not a crash path"
    )]
    fn any_text() {
        let seeds: Vec<String> = edtf_strings().expect("fixtures").into_iter().collect();
        PgTestRunner::default()
            .run(&(text(seeds.clone()), text(seeds)), |(a, b)| {
                check_text(&a)?;
                check_text(&b)?;
                prop_assert_eq!(
                    Spi::get_one_with_args(
                        "SELECT edtf_relation($1, $2)",
                        &[a.as_str().into(), b.as_str().into()]
                    )?,
                    relation_words(&a, &b),
                    "edtf_relation({:?}, {:?})",
                    a,
                    b
                );
                Ok(())
            })
            .expect("the SQL functions answer as core and Postgres do");
    }
}

// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The grammar of ISO 8601-2:2019 Annex A: a rule for each clause.
//!
//! Each rule names its ground and the level Annex A gives the feature, and
//! its doc comment gives the representation in the standard's own notation:
//! `[!]` is an empty place, `[Q]` a qualification symbol, `[i]` a positive
//! integer and `[negi]` one that may be negative. A clause with no other
//! document named is one of ISO 8601-2. A D-decision is the ground where
//! both parts are silent (`docs/spec-notes.md` §9).

use crate::{
    calendar,
    form::{Condition, Form, Ground, Rule},
};

// ------------------------------------------------------------- the whole

/// A text of the profile: a date, a date and time of day, a time interval, a
/// set, or a range standing alone.
///
/// A text that no rule here reads is refused, and some refusals are a
/// decision to have no rule: an interval with no dated end (D6), a year of
/// more than four digits without its `Y` (D13) and a letter in lower case
/// (D32).
pub(crate) static EDTF: Form = Form::Any(&[
    DATE,
    DATE_AND_TIME,
    INTERVAL,
    Form::Rule(&ALL_MEMBERS),
    Form::Rule(&ONE_MEMBER),
    Form::Rule(&RANGES),
]);

// ------------------------------------------------------------ characters

/// The digits. The first is what a writer with no choices left writes, and
/// with it each rule writes a text that meets its conditions: 4444 is a leap
/// year, and `Y4444E4` is beyond four digits.
const DIGITS: &str = "4567890123";

/// A digit, or the character that leaves it open: `["X"]` (4.6.3).
const DIGIT_OR_X: Form = Form::One("X4567890123");

/// Nothing, `[!]`, where a part may be left out.
const NOTHING: Form = Form::Text("");

/// A qualification symbol, `[Q]` (4.5).
const QUALIFIER: Form = Form::One("?~%");

/// A qualification symbol or nothing, `[!][Q]`.
const MAYBE_QUALIFIER: Form = Form::Any(&[NOTHING, QUALIFIER]);

/// A minus sign or nothing, `[!]["-"]`.
const MAYBE_MINUS: Form = Form::Any(&[NOTHING, Form::Text("-")]);

// -------------------------------------------------------------- the year

/// `[YYYY]`.
pub static YEAR: Rule = Rule {
    name: "year",
    ground: Ground::Clause("8601-1 4.3.2 a"),
    level: 0,
    form: Form::All(&[
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::One(DIGITS),
    ]),
    conditions: &[],
};

/// `year(m) = [!]["-"][year]`.
pub static NEGATIVE_YEAR: Rule = Rule {
    name: "negative-year",
    ground: Ground::Annex {
        entry: "A.5.2",
        clause: "4.4.1.2 a",
    },
    level: 1,
    form: Form::All(&[
        Form::Text("-"),
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::One(DIGITS),
    ]),
    conditions: &[&NOT_YEAR_ZERO],
};

/// Year zero is `0000`, and `-0000` is no year.
static NOT_YEAR_ZERO: Condition = Condition {
    ground: Ground::Decision("D2"),
    holds: |text| text != "-0000",
};

/// `[year(m)]` with a month after it.
pub static NEGATIVE_YEAR_OF_DATE: Rule = Rule {
    name: "negative-year-of-date",
    ground: Ground::Decision("D17"),
    level: 1,
    form: Form::Rule(&NEGATIVE_YEAR),
    conditions: &[],
};

/// `year(p) = ["Y"][negi]`.
pub static PREFIXED_YEAR: Rule = Rule {
    name: "prefixed-year",
    ground: Ground::Annex {
        entry: "A.5.2",
        clause: "4.7.2",
    },
    level: 1,
    form: Form::All(&[Form::Text("Y"), MAYBE_MINUS, Form::Rule(&SIGNIFICAND)]),
    conditions: &[&BEYOND_FOUR_DIGITS, &IN_RANGE],
};

/// `year(e) = ["Y"][negi]["E"][i]`.
pub static EXPONENTIAL_YEAR: Rule = Rule {
    name: "exponential-year",
    ground: Ground::Annex {
        entry: "A.6.2",
        clause: "4.7.3",
    },
    level: 2,
    form: Form::All(&[
        Form::Text("Y"),
        MAYBE_MINUS,
        Form::Rule(&SIGNIFICAND),
        Form::Text("E"),
        Form::Rule(&EXPONENT),
    ]),
    conditions: &[&BEYOND_FOUR_DIGITS, &IN_RANGE],
};

/// `[i]`, after the `Y` and its sign: no zero leads it.
///
/// The two forms read one text in two parts; the longer is first, so that
/// the first choices write a year beyond four digits.
pub static SIGNIFICAND: Rule = Rule {
    name: "significand",
    ground: Ground::Decision("D20"),
    level: 0,
    form: Form::Any(&[
        Form::All(&[
            Form::One(NOT_ZERO),
            Form::One(DIGITS),
            Form::One(DIGITS),
            Form::One(DIGITS),
            Form::One(DIGITS),
            Form::Run(DIGITS),
        ]),
        Form::All(&[Form::One(NOT_ZERO), Form::Run(DIGITS)]),
    ]),
    conditions: &[],
};

/// The digits that can lead a number.
const NOT_ZERO: &str = "456789123";

/// `[i]`, after the `E`: D20 refuses a leading zero in the significand alone.
///
/// An exponent above 17 puts every year out of range (D30).
pub static EXPONENT: Rule = Rule {
    name: "exponent",
    ground: Ground::Decision("D20"),
    level: 0,
    form: Form::Any(&[
        Form::All(&[Form::Run("0"), Form::One(NOT_ZERO)]),
        Form::All(&[Form::Run("0"), Form::Text("1"), Form::One("01234567")]),
        Form::All(&[Form::Text("0"), Form::Run("0")]),
    ]),
    conditions: &[],
};

/// A `Y` year has more than four digits.
static BEYOND_FOUR_DIGITS: Condition = Condition {
    ground: Ground::Decision("D1"),
    holds: calendar::is_beyond_four_digits,
};

/// A year has at most 18 digits.
static IN_RANGE: Condition = Condition {
    ground: Ground::Decision("D30"),
    holds: calendar::is_in_range,
};

/// `[year(s)]`.
pub static SIGNIFICANT_YEAR: Rule = Rule {
    name: "significant-year",
    ground: Ground::Annex {
        entry: "A.6.3",
        clause: "4.7.4 a",
    },
    level: 2,
    form: Form::All(&[
        Form::Any(&[Form::Rule(&YEAR), Form::Rule(&NEGATIVE_YEAR)]),
        Form::Text("S"),
        Form::Rule(&PRECISION),
    ]),
    conditions: &[&WITHIN_ITS_DIGITS],
};

/// `[year(p, s)]`.
pub static SIGNIFICANT_PREFIXED_YEAR: Rule = Rule {
    name: "significant-prefixed-year",
    ground: Ground::Annex {
        entry: "A.6.3",
        clause: "4.7.4 b",
    },
    level: 2,
    form: Form::All(&[
        Form::Rule(&PREFIXED_YEAR),
        Form::Text("S"),
        Form::Rule(&PRECISION),
    ]),
    conditions: &[&WITHIN_ITS_DIGITS],
};

/// `[year(p, e, s)]`.
pub static SIGNIFICANT_EXPONENTIAL_YEAR: Rule = Rule {
    name: "significant-exponential-year",
    ground: Ground::Annex {
        entry: "A.6.3",
        clause: "4.7.4 c",
    },
    level: 2,
    form: Form::All(&[
        Form::Rule(&EXPONENTIAL_YEAR),
        Form::Text("S"),
        Form::Rule(&PRECISION),
    ]),
    conditions: &[&WITHIN_ITS_DIGITS],
};

/// `[year(p)]`, `[year(e)]`, `[year(p, s)]` or `[year(p, e, s)]` as a date.
///
/// A qualifier stands at its right only: `Y17000?` is read by 8.4.2 b, and no
/// rule puts `[Q]` at its left, so `?Y17000` is refused.
pub static PREFIXED_YEAR_ALONE: Rule = Rule {
    name: "prefixed-year-alone",
    ground: Ground::Decision("D1"),
    level: 1,
    form: Form::Any(&[
        Form::Rule(&PREFIXED_YEAR),
        Form::Rule(&EXPONENTIAL_YEAR),
        Form::Rule(&SIGNIFICANT_PREFIXED_YEAR),
        Form::Rule(&SIGNIFICANT_EXPONENTIAL_YEAR),
    ]),
    conditions: &[],
};

/// `[precision] = [i]`. Any zeros may lead it (D20 is of the significand)
/// and above 18 it is more than any year has (D30).
pub static PRECISION: Rule = Rule {
    name: "precision",
    ground: Ground::Clause("4.4.3"),
    level: 0,
    form: Form::Any(&[
        Form::All(&[Form::Run("0"), Form::One(NOT_ZERO)]),
        Form::All(&[Form::Run("0"), Form::Text("1"), Form::One("012345678")]),
    ]),
    conditions: &[],
};

/// No more digits are significant than the year has, and at least one is.
static WITHIN_ITS_DIGITS: Condition = Condition {
    ground: Ground::Decision("D7"),
    holds: calendar::has_its_significant_digits,
};

/// `year(m)` with `["X"]` for one digit of `[YYYY]` or more: the character
/// replaces any digit of a time scale component, and the sign is no digit.
pub static MASKED_YEAR: Rule = Rule {
    name: "masked-year",
    ground: Ground::Clause("4.6.3"),
    level: 2,
    form: Form::All(&[
        MAYBE_MINUS,
        Form::Any(&[
            Form::All(&[Form::Text("X"), DIGIT_OR_X, DIGIT_OR_X, DIGIT_OR_X]),
            Form::All(&[Form::One(DIGITS), Form::Text("X"), DIGIT_OR_X, DIGIT_OR_X]),
            Form::All(&[
                Form::One(DIGITS),
                Form::One(DIGITS),
                Form::Text("X"),
                DIGIT_OR_X,
            ]),
            Form::All(&[
                Form::One(DIGITS),
                Form::One(DIGITS),
                Form::One(DIGITS),
                Form::Text("X"),
            ]),
        ]),
    ]),
    conditions: &[],
};

// ---------------------------------------- the month and the day of month

/// `[MM]`, 01 to 12.
///
/// The first form reads `02` too. It is a form of its own so that the writer
/// draws 29 February, which the leap year decides, often enough to matter.
pub static MONTH: Rule = Rule {
    name: "month",
    ground: Ground::Clause("8601-1 4.3.3 a"),
    level: 0,
    form: Form::Any(&[
        Form::All(&[Form::Text("0"), Form::One(NOT_ZERO)]),
        Form::All(&[Form::Text("1"), Form::One("012")]),
        Form::Text("02"),
    ]),
    conditions: &[],
};

/// `[DD]`, 01 to 31.
///
/// The second form reads `29` too. It is a form of its own, as [`MONTH`]'s
/// `02` is, so that the writer often draws the days a month may not have.
pub static DAY: Rule = Rule {
    name: "day",
    ground: Ground::Clause("8601-1 4.3.5 a"),
    level: 0,
    form: Form::Any(&[
        Form::All(&[Form::Text("0"), Form::One(NOT_ZERO)]),
        Form::All(&[Form::One("12"), Form::One(DIGITS)]),
        Form::Text("29"),
        Form::Text("30"),
        Form::Text("31"),
    ]),
    conditions: &[],
};

/// `[MM]` with `["X"]` for one digit or both, which a month 01 to 12 completes.
pub static MASKED_MONTH: Rule = Rule {
    name: "masked-month",
    ground: Ground::Decision("D14"),
    level: 2,
    form: Form::Any(&[
        Form::All(&[Form::Text("X"), DIGIT_OR_X]),
        Form::All(&[Form::One("01"), Form::Text("X")]),
    ]),
    conditions: &[],
};

/// `[DD]` with `["X"]` for one digit or both.
pub static MASKED_DAY: Rule = Rule {
    name: "masked-day",
    ground: Ground::Clause("4.6.3"),
    level: 2,
    form: Form::Any(&[
        Form::All(&[Form::Text("X"), DIGIT_OR_X]),
        Form::All(&[Form::One(DIGITS), Form::Text("X")]),
    ]),
    conditions: &[],
};

/// `season = [AA]`, 21 to 24.
pub static SEASON: Rule = Rule {
    name: "season",
    ground: Ground::Clause("4.8.2 a"),
    level: 1,
    form: Form::All(&[Form::Text("2"), Form::One("1234")]),
    conditions: &[],
};

/// `ydivision = [AA]`, 25 to 41: 21 to 24 are [`SEASON`]'s, as 3.2.2 has them.
pub static DIVISION: Rule = Rule {
    name: "division",
    ground: Ground::Clause("4.8.2 b"),
    level: 2,
    form: Form::Any(&[
        Form::All(&[Form::Text("2"), Form::One("56789")]),
        Form::All(&[Form::Text("3"), Form::One(DIGITS)]),
        Form::All(&[Form::Text("4"), Form::One("01")]),
    ]),
    conditions: &[],
};

/// A month, whether its digits are written or not.
const ANY_MONTH: Form = Form::Any(&[Form::Rule(&MONTH), Form::Rule(&MASKED_MONTH)]);

/// A day of month, whether its digits are written or not.
const ANY_DAY: Form = Form::Any(&[Form::Rule(&DAY), Form::Rule(&MASKED_DAY)]);

/// The rules of the calendar, which a complete date meets.
const CALENDAR: &[&Condition] = &[&IN_MONTH, &IN_YEAR, &A_COMPLETION];

/// Calendar months: the month has the day.
static IN_MONTH: Condition = Condition {
    ground: Ground::Clause("8601-1 4.2.1 Table 1"),
    holds: calendar::is_in_month,
};

/// Leap years: the year has the day.
static IN_YEAR: Condition = Condition {
    ground: Ground::Clause("8601-1 3.1.1.21"),
    holds: calendar::is_in_year,
};

/// Some completion of the unspecified digits is a day.
static A_COMPLETION: Condition = Condition {
    ground: Ground::Decision("D11"),
    holds: calendar::has_a_completion,
};

// ---------------------------------------- dates with every digit written

/// The year of a date with a month.
const YEAR_OF_DATE: Form = Form::Any(&[Form::Rule(&YEAR), Form::Rule(&NEGATIVE_YEAR_OF_DATE)]);

/// `[year]["-"][month]["-"][day]`.
pub static COMPLETE_DATE: Rule = Rule {
    name: "complete-date",
    ground: Ground::Annex {
        entry: "A.4.2",
        clause: "8601-1 5.2.2.1 b",
    },
    level: 0,
    form: Form::All(&[
        YEAR_OF_DATE,
        Form::Text("-"),
        Form::Rule(&MONTH),
        Form::Text("-"),
        Form::Rule(&DAY),
    ]),
    conditions: CALENDAR,
};

/// `[year]["-"][month]`.
pub static YEAR_AND_MONTH: Rule = Rule {
    name: "year-and-month",
    ground: Ground::Annex {
        entry: "A.4.2",
        clause: "8601-1 5.2.2.2 a",
    },
    level: 0,
    form: Form::All(&[YEAR_OF_DATE, Form::Text("-"), Form::Rule(&MONTH)]),
    conditions: &[],
};

/// `[year]`.
pub static YEAR_ALONE: Rule = Rule {
    name: "year-alone",
    ground: Ground::Annex {
        entry: "A.4.2",
        clause: "8601-1 5.2.2.2 b",
    },
    level: 0,
    form: Form::Any(&[Form::Rule(&YEAR), Form::Rule(&NEGATIVE_YEAR)]),
    conditions: &[],
};

/// `[year]["-"][season]`.
pub static YEAR_AND_SEASON: Rule = Rule {
    name: "year-and-season",
    ground: Ground::Annex {
        entry: "A.5.3",
        clause: "4.8.3 a",
    },
    level: 1,
    form: Form::All(&[YEAR_OF_DATE, Form::Text("-"), Form::Rule(&SEASON)]),
    conditions: &[],
};

/// `[year]["-"][ydivision]`.
pub static YEAR_AND_DIVISION: Rule = Rule {
    name: "year-and-division",
    ground: Ground::Annex {
        entry: "A.6.4",
        clause: "4.8.3 b",
    },
    level: 2,
    form: Form::All(&[YEAR_OF_DATE, Form::Text("-"), Form::Rule(&DIVISION)]),
    conditions: &[],
};

// ----------------------------------------- dates with unspecified digits

/// `[year]["-"][month]["-"]["XX"]`.
pub static DAY_UNSPECIFIED: Rule = Rule {
    name: "day-unspecified",
    ground: Ground::Annex {
        entry: "A.5.5",
        clause: "9.2.1.1 a",
    },
    level: 1,
    form: Form::All(&[
        YEAR_OF_DATE,
        Form::Text("-"),
        Form::Rule(&MONTH),
        Form::Text("-XX"),
    ]),
    conditions: &[],
};

/// `[year]["-"]["XX"]["-"]["XX"]`.
pub static MONTH_AND_DAY_UNSPECIFIED: Rule = Rule {
    name: "month-and-day-unspecified",
    ground: Ground::Annex {
        entry: "A.5.5",
        clause: "9.2.1.1 b",
    },
    level: 1,
    form: Form::All(&[YEAR_OF_DATE, Form::Text("-XX-XX")]),
    conditions: &[],
};

/// `[year]["-"]["XX"]`.
pub static MONTH_UNSPECIFIED: Rule = Rule {
    name: "month-unspecified",
    ground: Ground::Annex {
        entry: "A.5.5",
        clause: "9.2.1.2 a",
    },
    level: 1,
    form: Form::All(&[YEAR_OF_DATE, Form::Text("-XX")]),
    conditions: &[],
};

/// `[YYY]["X"]`, with the sign of `year(m)` or none.
pub static ONE_YEAR_DIGIT_UNSPECIFIED: Rule = Rule {
    name: "one-year-digit-unspecified",
    ground: Ground::Annex {
        entry: "A.5.5",
        clause: "9.2.1.2 c 1",
    },
    level: 1,
    form: Form::All(&[
        MAYBE_MINUS,
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::Text("X"),
    ]),
    conditions: &[],
};

/// `[YY]["XX"]`, with the sign of `year(m)` or none.
pub static TWO_YEAR_DIGITS_UNSPECIFIED: Rule = Rule {
    name: "two-year-digits-unspecified",
    ground: Ground::Annex {
        entry: "A.5.5",
        clause: "9.2.1.2 c 2",
    },
    level: 1,
    form: Form::All(&[
        MAYBE_MINUS,
        Form::One(DIGITS),
        Form::One(DIGITS),
        Form::Text("XX"),
    ]),
    conditions: &[],
};

/// `[Y]["XXX"]` and `["XXXX"]` (9.2.1.2 c 3 and 4), with the sign of
/// `year(m)` or none.
pub static MORE_YEAR_DIGITS_UNSPECIFIED: Rule = Rule {
    name: "more-year-digits-unspecified",
    ground: Ground::Decision("D5"),
    level: 2,
    form: Form::All(&[MAYBE_MINUS, DIGIT_OR_X, Form::Text("XXX")]),
    conditions: &[],
};

/// `[year]["-"][month]["-"][day]` with `["X"]` for any digit.
pub static DIGIT_OF_DATE_UNSPECIFIED: Rule = Rule {
    name: "digit-of-complete-date-unspecified",
    ground: Ground::Annex {
        entry: "A.6.7",
        clause: "9.2.2",
    },
    level: 2,
    form: Form::Any(&[
        Form::All(&[
            Form::Rule(&MASKED_YEAR),
            Form::Text("-"),
            ANY_MONTH,
            Form::Text("-"),
            ANY_DAY,
        ]),
        Form::All(&[
            YEAR_OF_DATE,
            Form::Text("-"),
            Form::Rule(&MASKED_MONTH),
            Form::Text("-"),
            ANY_DAY,
        ]),
        Form::All(&[
            YEAR_OF_DATE,
            Form::Text("-"),
            Form::Rule(&MONTH),
            Form::Text("-"),
            Form::Rule(&MASKED_DAY),
        ]),
    ]),
    conditions: CALENDAR,
};

/// `[year]["-"][month]` with `["X"]` for any digit.
pub static DIGIT_OF_MONTH_UNSPECIFIED: Rule = Rule {
    name: "digit-of-year-and-month-unspecified",
    ground: Ground::Annex {
        entry: "A.6.7",
        clause: "9.2.2",
    },
    level: 2,
    form: Form::Any(&[
        Form::All(&[Form::Rule(&MASKED_YEAR), Form::Text("-"), ANY_MONTH]),
        Form::All(&[YEAR_OF_DATE, Form::Text("-"), Form::Rule(&MASKED_MONTH)]),
    ]),
    conditions: &[],
};

/// `year(m)` with `["X"]` for a digit that has one written after it.
pub static DIGIT_OF_YEAR_UNSPECIFIED: Rule = Rule {
    name: "digit-of-year-unspecified",
    ground: Ground::Annex {
        entry: "A.6.7",
        clause: "9.2.2",
    },
    level: 2,
    form: Form::All(&[
        MAYBE_MINUS,
        Form::Any(&[
            Form::All(&[Form::Text("X"), Form::One(DIGITS), DIGIT_OR_X, DIGIT_OR_X]),
            Form::All(&[DIGIT_OR_X, Form::Text("X"), Form::One(DIGITS), DIGIT_OR_X]),
            Form::All(&[DIGIT_OR_X, DIGIT_OR_X, Form::Text("X"), Form::One(DIGITS)]),
        ]),
    ]),
    conditions: &[],
};

/// `[year]["-"][ydivision]` with `["X"]` for any digit of the year.
pub static SEASON_OF_MASKED_YEAR: Rule = Rule {
    name: "season-of-masked-year",
    ground: Ground::Decision("D22"),
    level: 2,
    form: Form::All(&[
        Form::Rule(&MASKED_YEAR),
        Form::Text("-"),
        Form::Any(&[Form::Rule(&SEASON), Form::Rule(&DIVISION)]),
    ]),
    conditions: &[],
};

// ------------------------------------------------------- qualified dates

/// A complete date with every digit written.
const COMPLETE_SPECIFIED: Form = Form::Rule(&COMPLETE_DATE);

/// A complete date with digits unspecified.
const COMPLETE_MASKED: Form = Form::Any(&[
    Form::Rule(&DAY_UNSPECIFIED),
    Form::Rule(&MONTH_AND_DAY_UNSPECIFIED),
    Form::Rule(&DIGIT_OF_DATE_UNSPECIFIED),
]);

/// A year and month with every digit written.
const MONTH_SPECIFIED: Form = Form::Any(&[
    Form::Rule(&YEAR_AND_MONTH),
    Form::Rule(&YEAR_AND_SEASON),
    Form::Rule(&YEAR_AND_DIVISION),
]);

/// A year and month with digits unspecified.
const MONTH_MASKED: Form = Form::Any(&[
    Form::Rule(&MONTH_UNSPECIFIED),
    Form::Rule(&DIGIT_OF_MONTH_UNSPECIFIED),
    Form::Rule(&SEASON_OF_MASKED_YEAR),
]);

/// A year with every digit written.
const YEAR_SPECIFIED: Form = Form::Any(&[
    Form::Rule(&YEAR_ALONE),
    Form::Rule(&SIGNIFICANT_YEAR),
    Form::Rule(&PREFIXED_YEAR_ALONE),
]);

/// A year with digits unspecified.
const YEAR_MASKED: Form = Form::Any(&[
    Form::Rule(&ONE_YEAR_DIGIT_UNSPECIFIED),
    Form::Rule(&TWO_YEAR_DIGITS_UNSPECIFIED),
    Form::Rule(&MORE_YEAR_DIGITS_UNSPECIFIED),
    Form::Rule(&DIGIT_OF_YEAR_UNSPECIFIED),
]);

/// A date with every digit written, and no qualifier.
const SPECIFIED: Form = Form::Any(&[COMPLETE_SPECIFIED, MONTH_SPECIFIED, YEAR_SPECIFIED]);

/// A date with digits unspecified, and no qualifier.
const MASKED: Form = Form::Any(&[COMPLETE_MASKED, MONTH_MASKED, YEAR_MASKED]);

/// A date qualified as a whole.
const QUALIFIED: Form = Form::Any(&[
    Form::Rule(&QUALIFIED_COMPLETE_DATE),
    Form::Rule(&QUALIFIED_YEAR_AND_MONTH),
    Form::Rule(&QUALIFIED_YEAR),
]);

/// A date as it stands alone, and as a member of a set.
const DATE: Form = Form::Any(&[
    SPECIFIED,
    MASKED,
    QUALIFIED,
    Form::Rule(&PARTLY_QUALIFIED_DATE),
]);

/// `dateI(q) = [dateI][Q]`. 8.4.4 a writes the same text at level 2, and a
/// text has the lowest level of its readings, so 8.4.4 a has no rule.
pub static QUALIFIED_COMPLETE_DATE: Rule = Rule {
    name: "qualified-complete-date",
    ground: Ground::Annex {
        entry: "A.5.4",
        clause: "8.4.1 a",
    },
    level: 1,
    form: Form::All(&[Form::Any(&[COMPLETE_SPECIFIED, COMPLETE_MASKED]), QUALIFIER]),
    conditions: &[],
};

/// `[year]["-"][month][Q]`.
pub static QUALIFIED_YEAR_AND_MONTH: Rule = Rule {
    name: "qualified-year-and-month",
    ground: Ground::Annex {
        entry: "A.5.4",
        clause: "8.4.2 a",
    },
    level: 1,
    form: Form::All(&[Form::Any(&[MONTH_SPECIFIED, MONTH_MASKED]), QUALIFIER]),
    conditions: &[],
};

/// `[year][Q]`.
pub static QUALIFIED_YEAR: Rule = Rule {
    name: "qualified-year",
    ground: Ground::Annex {
        entry: "A.5.4",
        clause: "8.4.2 b",
    },
    level: 1,
    form: Form::All(&[Form::Any(&[YEAR_SPECIFIED, YEAR_MASKED]), QUALIFIER]),
    conditions: &[],
};

/// The year of a partly qualified date.
const ANY_YEAR: Form = Form::Any(&[
    Form::Rule(&YEAR),
    Form::Rule(&NEGATIVE_YEAR_OF_DATE),
    Form::Rule(&MASKED_YEAR),
]);

/// The last component of a partly qualified year and month, which may be a
/// sub-year grouping (D22).
const ANY_MONTH_OR_SEASON: Form =
    Form::Any(&[ANY_MONTH, Form::Rule(&SEASON), Form::Rule(&DIVISION)]);

/// The day of a partly qualified date, and what may stand around it.
const LAST_DAY: Form = Form::All(&[Form::Text("-"), MAYBE_INDIVIDUAL, ANY_DAY, MAYBE_QUALIFIER]);

/// Individual qualification, or none.
const MAYBE_INDIVIDUAL: Form = Form::Any(&[NOTHING, Form::Rule(&INDIVIDUAL)]);

/// Qualification of the year as a group, or none.
const MAYBE_YEAR_GROUP: Form = Form::Any(&[NOTHING, Form::Rule(&YEAR_GROUP)]);

/// Qualification of the year and month as a group, or none.
const MAYBE_MONTH_GROUP: Form = Form::Any(&[NOTHING, Form::Rule(&MONTH_GROUP)]);

/// `[year(q)]["-"][month(q)]["-"][day(q)]` with `[Q]` right of the year or the
/// month too.
///
/// At least one of them is not at the right end. The forms are one for each
/// precision and each place the first of them can stand.
pub static PARTLY_QUALIFIED_DATE: Rule = Rule {
    name: "partly-qualified-date",
    ground: Ground::Clause("8.4.6"),
    level: 2,
    form: Form::Any(&[
        Form::All(&[
            Form::Rule(&INDIVIDUAL),
            Form::Any(&[
                Form::Rule(&YEAR),
                Form::Rule(&NEGATIVE_YEAR),
                Form::Rule(&MASKED_YEAR),
                Form::Rule(&SIGNIFICANT_YEAR),
            ]),
            MAYBE_QUALIFIER,
        ]),
        Form::All(&[
            Form::Rule(&INDIVIDUAL),
            ANY_YEAR,
            MAYBE_YEAR_GROUP,
            Form::Text("-"),
            MAYBE_INDIVIDUAL,
            ANY_MONTH_OR_SEASON,
            MAYBE_QUALIFIER,
        ]),
        Form::All(&[
            ANY_YEAR,
            Form::Rule(&YEAR_GROUP),
            Form::Text("-"),
            MAYBE_INDIVIDUAL,
            ANY_MONTH_OR_SEASON,
            MAYBE_QUALIFIER,
        ]),
        Form::All(&[
            ANY_YEAR,
            Form::Text("-"),
            Form::Rule(&INDIVIDUAL),
            ANY_MONTH_OR_SEASON,
            MAYBE_QUALIFIER,
        ]),
        Form::All(&[
            Form::Rule(&INDIVIDUAL),
            ANY_YEAR,
            MAYBE_YEAR_GROUP,
            Form::Text("-"),
            MAYBE_INDIVIDUAL,
            ANY_MONTH,
            MAYBE_MONTH_GROUP,
            LAST_DAY,
        ]),
        Form::All(&[
            ANY_YEAR,
            Form::Rule(&YEAR_GROUP),
            Form::Text("-"),
            MAYBE_INDIVIDUAL,
            ANY_MONTH,
            MAYBE_MONTH_GROUP,
            LAST_DAY,
        ]),
        Form::All(&[
            ANY_YEAR,
            Form::Text("-"),
            Form::Rule(&INDIVIDUAL),
            ANY_MONTH,
            MAYBE_MONTH_GROUP,
            LAST_DAY,
        ]),
        Form::All(&[
            ANY_YEAR,
            Form::Text("-"),
            ANY_MONTH,
            Form::Rule(&MONTH_GROUP),
            LAST_DAY,
        ]),
        Form::All(&[
            ANY_YEAR,
            Form::Text("-"),
            ANY_MONTH,
            Form::Text("-"),
            Form::Rule(&INDIVIDUAL),
            ANY_DAY,
            MAYBE_QUALIFIER,
        ]),
    ]),
    conditions: CALENDAR,
};

/// `[Q]` in `[year(q)]["-"][month(q)]["-"][day(q)]`: directly left of a component.
pub static INDIVIDUAL: Rule = Rule {
    name: "individual-qualification",
    ground: Ground::Annex {
        entry: "A.6.6",
        clause: "8.4.5",
    },
    level: 2,
    form: QUALIFIER,
    conditions: &[],
};

/// `[Q]` in `[year][Q]["-"][month]["-"][day]`.
pub static YEAR_GROUP: Rule = Rule {
    name: "year-group-qualification",
    ground: Ground::Annex {
        entry: "A.6.6",
        clause: "8.4.4 c",
    },
    level: 2,
    form: QUALIFIER,
    conditions: &[],
};

/// `[Q]` in `[year]["-"][month][Q]["-"][day]`.
pub static MONTH_GROUP: Rule = Rule {
    name: "month-group-qualification",
    ground: Ground::Annex {
        entry: "A.6.6",
        clause: "8.4.4 b",
    },
    level: 2,
    form: QUALIFIER,
    conditions: &[],
};

// -------------------------------------------------- date and time of day

/// A date and time of day, the four forms of A.4.3.
const DATE_AND_TIME: Form = Form::Any(&[
    Form::Rule(&LOCAL_DATE_AND_TIME),
    Form::Rule(&UTC_DATE_AND_TIME),
    Form::Rule(&DATE_AND_TIME_WITH_SHIFT),
    Form::Rule(&DATE_AND_TIME_WITH_HOUR_SHIFT),
]);

/// `[dateI]["T"][timeI]`.
pub static LOCAL_DATE_AND_TIME: Rule = Rule {
    name: "local-date-and-time",
    ground: Ground::Annex {
        entry: "A.4.3",
        clause: "a",
    },
    level: 0,
    form: Form::All(&[
        Form::Rule(&DATE_OF_TIME),
        Form::Text("T"),
        Form::Rule(&TIME),
    ]),
    conditions: &[],
};

/// `[dateI]["T"][timeI]["Z"]`.
pub static UTC_DATE_AND_TIME: Rule = Rule {
    name: "utc-date-and-time",
    ground: Ground::Annex {
        entry: "A.4.3",
        clause: "b",
    },
    level: 0,
    form: Form::All(&[
        Form::Rule(&DATE_OF_TIME),
        Form::Text("T"),
        Form::Rule(&TIME),
        Form::Text("Z"),
    ]),
    conditions: &[&LEAP_SECOND_ENDS_A_UTC_DAY],
};

/// `[dateI]["T"][timeI][shiftX]`.
pub static DATE_AND_TIME_WITH_SHIFT: Rule = Rule {
    name: "date-and-time-with-shift",
    ground: Ground::Annex {
        entry: "A.4.3",
        clause: "c",
    },
    level: 0,
    form: Form::All(&[
        Form::Rule(&DATE_OF_TIME),
        Form::Text("T"),
        Form::Rule(&TIME),
        Form::Rule(&SHIFT),
    ]),
    conditions: &[&LEAP_SECOND_ENDS_A_UTC_DAY],
};

/// `[dateI]["T"][timeI][shiftH]`.
pub static DATE_AND_TIME_WITH_HOUR_SHIFT: Rule = Rule {
    name: "date-and-time-with-hour-shift",
    ground: Ground::Annex {
        entry: "A.4.3",
        clause: "d",
    },
    level: 0,
    form: Form::All(&[
        Form::Rule(&DATE_OF_TIME),
        Form::Text("T"),
        Form::Rule(&TIME),
        Form::Rule(&HOUR_SHIFT),
    ]),
    conditions: &[&LEAP_SECOND_ENDS_A_UTC_DAY],
};

/// A positive leap second is inserted after `[23:59:59Z]`. A local time with
/// no shift does not say where it is from UTC, so its rule has no such
/// condition.
static LEAP_SECOND_ENDS_A_UTC_DAY: Condition = Condition {
    ground: Ground::Clause("8601-1 3.1.1.24"),
    holds: |text| !text.contains(":60") || utc_minute(text) == Some(minutes("23:59")),
};

/// The minute of the day of UTC in which the date and time `text` is.
fn utc_minute(text: &str) -> Option<i32> {
    let (_, time) = text.split_once('T')?;
    let (local, shift) = time.split_at_checked("hh:mm:ss".len())?;
    let ahead = shift.strip_prefix('-').map_or_else(
        || minutes(shift.trim_start_matches('+')),
        |behind| minutes(behind).saturating_neg(),
    );
    Some(minutes(local).saturating_sub(ahead).rem_euclid(24 * 60))
}

/// The minutes in the hour and minute `clock` starts with, either of which
/// it may leave out. They are at most those of `23:59`.
fn minutes(clock: &str) -> i32 {
    clock
        .split(':')
        .zip([60_i32, 1_i32])
        .filter_map(|(part, unit)| Some(part.parse::<i32>().ok()?.saturating_mul(unit)))
        .sum()
}

/// `[dateI]`: the date of a date and time is complete, and A.4.3 lists it
/// unqualified and with every digit written.
pub static DATE_OF_TIME: Rule = Rule {
    name: "date-of-time",
    ground: Ground::Clause("8601-1 5.4.1"),
    level: 0,
    form: Form::All(&[
        YEAR_OF_DATE,
        Form::Text("-"),
        Form::Rule(&MONTH),
        Form::Text("-"),
        Form::Rule(&DAY),
    ]),
    conditions: CALENDAR,
};

/// `[hour][":"][min][":"][sec]`.
pub static TIME: Rule = Rule {
    name: "time",
    ground: Ground::Clause("8601-1 5.3.1.2 b"),
    level: 0,
    form: Form::All(&[
        Form::Rule(&HOUR),
        Form::Text(":"),
        Form::Rule(&MINUTE),
        Form::Text(":"),
        Form::Any(&[Form::Rule(&SECOND), Form::Rule(&LEAP_SECOND)]),
    ]),
    conditions: &[],
};

/// `[hh]`, 00 to 23.
pub static HOUR: Rule = Rule {
    name: "hour",
    ground: Ground::Clause("8601-1 4.3.8 a"),
    level: 0,
    form: Form::Any(&[
        Form::All(&[Form::One("01"), Form::One(DIGITS)]),
        Form::All(&[Form::Text("2"), Form::One("0123")]),
    ]),
    conditions: &[],
};

/// `[mm]`, 00 to 59.
pub static MINUTE: Rule = Rule {
    name: "minute",
    ground: Ground::Clause("8601-1 4.3.9 a"),
    level: 0,
    form: Form::All(&[Form::One("012345"), Form::One(DIGITS)]),
    conditions: &[],
};

/// `[ss]`, 00 to 59.
pub static SECOND: Rule = Rule {
    name: "second",
    ground: Ground::Clause("8601-1 4.3.10 a"),
    level: 0,
    form: Form::All(&[Form::One("012345"), Form::One(DIGITS)]),
    conditions: &[],
};

/// `[ss]`, 60: the last second of a minute with a leap second.
pub static LEAP_SECOND: Rule = Rule {
    name: "leap-second",
    ground: Ground::Clause("8601-1 4.3.10 a"),
    level: 0,
    form: Form::Text("60"),
    conditions: &[],
};

/// `shiftX = [±][hour][":"][min]`.
pub static SHIFT: Rule = Rule {
    name: "shift",
    ground: Ground::Clause("8601-1 4.3.13 c"),
    level: 0,
    form: Form::All(&[
        Form::One("+-"),
        Form::Rule(&HOUR),
        Form::Text(":"),
        Form::Rule(&MINUTE),
    ]),
    conditions: &[&NO_NEGATIVE_ZERO],
};

/// `shiftH = [±][hour]`.
pub static HOUR_SHIFT: Rule = Rule {
    name: "hour-shift",
    ground: Ground::Clause("8601-1 4.3.13 b"),
    level: 0,
    form: Form::All(&[Form::One("+-"), Form::Rule(&HOUR)]),
    conditions: &[&NO_NEGATIVE_ZERO],
};

/// A shift of zero is no negative one.
static NO_NEGATIVE_ZERO: Condition = Condition {
    ground: Ground::Decision("D4"),
    holds: |text| !matches!(text, "-00" | "-00:00"),
};

// -------------------------------------------------------- time intervals

/// A time interval, standing alone or as a member of a set.
const INTERVAL: Form = Form::Any(&[
    Form::Rule(&DATED_INTERVAL),
    Form::Rule(&OPEN_END),
    Form::Rule(&OPEN_START),
    Form::Rule(&UNKNOWN_END),
    Form::Rule(&UNKNOWN_START),
    Form::Rule(&BEFORE_OR_AFTER),
]);

/// The start or end date of an interval, `[intexpr]`.
const ENDPOINT: Form = Form::Any(&[
    SPECIFIED,
    Form::Rule(&UNSPECIFIED_ENDPOINT),
    Form::Rule(&QUALIFIED_ENDPOINT),
    Form::Rule(&PARTLY_QUALIFIED_ENDPOINT),
]);

/// `[intexpr]["/"][intexpr]`.
pub static DATED_INTERVAL: Rule = Rule {
    name: "interval",
    ground: Ground::Annex {
        entry: "A.4.4",
        clause: "8601-1 5.5.1 a",
    },
    level: 0,
    form: Form::All(&[ENDPOINT, Form::Text("/"), ENDPOINT]),
    conditions: &[&IN_ORDER],
};

/// The end is not before the start.
static IN_ORDER: Condition = Condition {
    ground: Ground::Decision("D18"),
    holds: calendar::is_in_order,
};

/// `[intexpr]["/"][".."]`.
pub static OPEN_END: Rule = Rule {
    name: "open-end",
    ground: Ground::Annex {
        entry: "A.5.6",
        clause: "10.2 a",
    },
    level: 1,
    form: Form::All(&[ENDPOINT, Form::Text("/..")]),
    conditions: &[],
};

/// `[".."]["/"][intexpr]`.
pub static OPEN_START: Rule = Rule {
    name: "open-start",
    ground: Ground::Annex {
        entry: "A.5.6",
        clause: "10.2 b",
    },
    level: 1,
    form: Form::All(&[Form::Text("../"), ENDPOINT]),
    conditions: &[],
};

/// `[intexpr]["/"]`.
pub static UNKNOWN_END: Rule = Rule {
    name: "unknown-end",
    ground: Ground::Annex {
        entry: "A.5.6",
        clause: "10.2 c",
    },
    level: 1,
    form: Form::All(&[ENDPOINT, Form::Text("/")]),
    conditions: &[],
};

/// `["/"][intexpr]`.
pub static UNKNOWN_START: Rule = Rule {
    name: "unknown-start",
    ground: Ground::Annex {
        entry: "A.5.6",
        clause: "10.2 d",
    },
    level: 1,
    form: Form::All(&[Form::Text("/"), ENDPOINT]),
    conditions: &[],
};

/// `[intexpr]` with the unspecified digits of 4.6, qualified as a whole or not.
pub static UNSPECIFIED_ENDPOINT: Rule = Rule {
    name: "unspecified-endpoint",
    ground: Ground::Annex {
        entry: "A.5.6",
        clause: "10.3.2",
    },
    level: 1,
    form: Form::Any(&[MASKED, Form::All(&[MASKED, QUALIFIER])]),
    conditions: &[],
};

/// `[intexpr][Q]`, the qualification of 4.5.
pub static QUALIFIED_ENDPOINT: Rule = Rule {
    name: "qualified-endpoint",
    ground: Ground::Annex {
        entry: "A.5.6",
        clause: "10.3.2",
    },
    level: 1,
    form: QUALIFIED,
    conditions: &[],
};

/// `[intexpr]` with a part of it qualified.
pub static PARTLY_QUALIFIED_ENDPOINT: Rule = Rule {
    name: "partly-qualified-endpoint",
    ground: Ground::Annex {
        entry: "A.6.6",
        clause: "10.3.3",
    },
    level: 2,
    form: Form::Rule(&PARTLY_QUALIFIED_DATE),
    conditions: &[],
};

/// `[".."][intexpr]` as the start, `[intexpr][".."]` as the end, or both (6.3).
pub static BEFORE_OR_AFTER: Rule = Rule {
    name: "before-or-after",
    ground: Ground::Annex {
        entry: "A.6.6",
        clause: "10.6",
    },
    level: 2,
    form: Form::Any(&[
        Form::All(&[
            Form::Text(".."),
            ENDPOINT,
            Form::Text("/"),
            Form::Any(&[
                ENDPOINT,
                NOTHING,
                Form::Text(".."),
                Form::All(&[ENDPOINT, Form::Text("..")]),
            ]),
        ]),
        Form::All(&[
            Form::Any(&[ENDPOINT, Form::Text(".."), NOTHING]),
            Form::Text("/"),
            ENDPOINT,
            Form::Text(".."),
        ]),
    ]),
    conditions: &[],
};

// ------------------------------------------------------- sets and ranges

/// A member of a set: any date and time expression (3.2.2), or a range.
const MEMBER: Form = Form::Any(&[
    DATE,
    RANGE,
    Form::Rule(&DATE_AND_TIME_MEMBER),
    Form::Rule(&INTERVAL_MEMBER),
]);

/// The three forms of a range.
const RANGE: Form = Form::Any(&[
    Form::Rule(&ON_OR_BEFORE),
    Form::Rule(&ON_OR_AFTER),
    Form::Rule(&BETWEEN),
]);

/// `["{"][expr1][","][expr2] ... ["}"]`.
pub static ALL_MEMBERS: Rule = Rule {
    name: "all-members",
    ground: Ground::Annex {
        entry: "A.6.5",
        clause: "6.1",
    },
    level: 2,
    form: Form::All(&[Form::Text("{"), Form::List(&MEMBER), Form::Text("}")]),
    conditions: &[],
};

/// `["["][expr1][","][expr2] ... ["]"]`.
pub static ONE_MEMBER: Rule = Rule {
    name: "one-member",
    ground: Ground::Annex {
        entry: "A.6.5",
        clause: "6.2",
    },
    level: 2,
    form: Form::All(&[Form::Text("["), Form::List(&MEMBER), Form::Text("]")]),
    conditions: &[],
};

/// `[expr]`, a time.
pub static DATE_AND_TIME_MEMBER: Rule = Rule {
    name: "date-and-time-member",
    ground: Ground::Clause("8601-1 3.1.3.1"),
    level: 2,
    form: DATE_AND_TIME,
    conditions: &[],
};

/// `[expr]`, a time interval.
pub static INTERVAL_MEMBER: Rule = Rule {
    name: "interval-member",
    ground: Ground::Clause("8601-1 3.1.3.1"),
    level: 2,
    form: INTERVAL,
    conditions: &[],
};

/// `[".."][expr]`, whose operand is a date.
pub static ON_OR_BEFORE: Rule = Rule {
    name: "on-or-before",
    ground: Ground::Annex {
        entry: "A.6.5",
        clause: "6.3 a",
    },
    level: 2,
    form: Form::All(&[Form::Text(".."), DATE]),
    conditions: &[],
};

/// `[expr][".."]`, whose operand is a date.
pub static ON_OR_AFTER: Rule = Rule {
    name: "on-or-after",
    ground: Ground::Annex {
        entry: "A.6.5",
        clause: "6.3 b",
    },
    level: 2,
    form: Form::All(&[DATE, Form::Text("..")]),
    conditions: &[],
};

/// `[expr1][".."][expr2]`.
pub static BETWEEN: Rule = Rule {
    name: "between",
    ground: Ground::Annex {
        entry: "A.6.5",
        clause: "6.3 c",
    },
    level: 2,
    form: Form::Rule(&SINGLE_VALUES),
    conditions: &[&IN_ORDER],
};

/// `[expr1][".."][expr2]`, each a date of one value, and both of one precision.
pub static SINGLE_VALUES: Rule = Rule {
    name: "single-values",
    ground: Ground::Decision("D27"),
    level: 2,
    form: Form::Any(&[
        Form::All(&[
            Form::Any(&[
                Form::Rule(&YEAR_ALONE),
                Form::Rule(&PREFIXED_YEAR),
                Form::Rule(&EXPONENTIAL_YEAR),
            ]),
            Form::Text(".."),
            Form::Any(&[
                Form::Rule(&YEAR_ALONE),
                Form::Rule(&PREFIXED_YEAR),
                Form::Rule(&EXPONENTIAL_YEAR),
            ]),
        ]),
        Form::All(&[
            Form::Rule(&YEAR_AND_MONTH),
            Form::Text(".."),
            Form::Rule(&YEAR_AND_MONTH),
        ]),
        Form::All(&[
            Form::Rule(&COMPLETE_DATE),
            Form::Text(".."),
            Form::Rule(&COMPLETE_DATE),
        ]),
    ]),
    conditions: &[],
};

/// Any combination of `[".."][expr]`, `[expr][".."]` and
/// `[expr1][".."][expr2]`, standing alone.
pub static RANGES: Rule = Rule {
    name: "ranges",
    ground: Ground::Annex {
        entry: "A.6.5",
        clause: "6.3 d",
    },
    level: 2,
    form: Form::List(&RANGE),
    conditions: &[],
};

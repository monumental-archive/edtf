// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Russian-language acceptance traps: the same N-decisions exercised through
//! the RU table set — Roman-numeral centuries, multi-token eras ("до н. э."),
//! grammatical-case month/season forms, year-marker noise ("гг."), and the
//! locale-implied day-first numeric order (N5).

#[path = "support/outcome.rs"]
pub mod outcome;
#[path = "support/russian.rs"]
pub mod russian;

use edtf_core::level;
use edtf_normalize::{NoMatchReason, Note, NumericOrder, Outcome, normalize_with};
use outcome::{assert_ambiguous, assert_no_match, assert_normalized};
use russian::ru;

#[track_caller]
fn ok(input: &str, expected: &str, want: u8) {
    assert_normalized(input, ru(), expected);
    assert_eq!(level(expected), Some(want), "level of {expected:?}");
}

#[track_caller]
fn ambiguous(input: &str, expected: &[&str]) {
    assert_ambiguous(input, ru(), expected);
}

#[track_caller]
fn no_match(input: &str) {
    assert_no_match(input, ru());
}

#[test]
fn years_with_markers() {
    ok("1985", "1985", 0);
    ok("1985 г.", "1985", 0);
    ok("в 1985 году", "1985", 0);
    ok("1985 год", "1985", 0);
}

/// N3: a year without an era is a number of three or four digits, whatever its
/// value.
#[test]
fn year_zero_is_a_year_beside_a_word() {
    ok("июнь 0000 года", "0000-06", 0);
    ok("июнь 000 года", "0000-06", 0);
    ok("1 июня 0000 г.", "0000-06-01", 0);
}

#[test]
fn qualifiers() {
    ok("около 1920", "1920~", 1);
    ok("около 1920 г.", "1920~", 1);
    ok("ок. 1920", "1920~", 1);
    ok("ок.1920", "1920~", 1);
    ok("примерно 1920", "1920~", 1);
    ok("возможно 1920", "1920?", 1);
    ok("возможно около 1920", "1920%", 1);
    ok("1920?", "1920?", 1); // valid EDTF passthrough
    // N8, N10: a symbol before a date is the word it stands for, and in EDTF is
    // on its part.
    ok("~XIX век", "18XX~", 1);
    ok("до ~1985-04", "[..1985~-03]", 2);
}

#[test]
fn bc_years_are_astronomical() {
    // N3: 500 до н. э. = astronomical -0499.
    ok("500 до н. э.", "-0499", 1);
    ok("500 до н.э.", "-0499", 1);
    ok("500 до нашей эры", "-0499", 1);
    ok("20000 г. до н. э.", "Y-19999", 1);
    ok("79 н. э.", "0079", 0);
    ok("около 64 до н. э.", "-0063~", 1);
}

#[test]
fn edtf_letters_read_in_either_case() {
    // A whole input is tried as EDTF before it is read as prose: "xxxx" is
    // the masked year, not the 40th century; forty is XL (N18).
    ok("xxxx", "XXXX", 2);
    ok("xxxx век", "39XX", 1);
    ok("xix", "18XX", 1);
    // Inside a phrase a one-token atom is tried as EDTF first too (N18).
    // "до" is strictly before (N8). The year-less XXXX has no unit of its
    // own, so it is refused; the 40th century reads.
    no_match("до xxxx");
    ok("до xxxx века", "[..3899]", 2);
    // An EDTF token keeps its letter case; a Roman numeral reads in either.
    ok("до XXXX века", "[..3899]", 2);
}

#[test]
fn cyrillic_lookalikes_read_as_edtf_letters() {
    // Russian х, у, е, т (either case) stand for X, Y, E, T: a row of the
    // language's table, folded only where the result parses (N18).
    ok("\u{445}\u{445}\u{445}\u{445}", "XXXX", 2); // хххх
    ok("\u{425}\u{425}\u{425}\u{425}", "XXXX", 2); // ХХХХ
    ok("198\u{445}", "198X", 1); // 198х
    ok("\u{443}17\u{435}7", "Y17E7", 2); // у17е7
    ok("1985-04-12\u{442}23:20:30", "1985-04-12T23:20:30", 0); // т
    ok("1914 \u{438}\u{43b}\u{438} 198\u{445}", "[1914,198X]", 2); // или
    let outcome = normalize_with("198\u{445}", ru());
    assert!(
        matches!(&outcome, Outcome::Normalized(n) if n.notes == [Note::EdtfLettersNormalized]),
        "got {outcome:?}"
    );
    assert_eq!(Note::EdtfLettersNormalized.decision(), Some("N18"));
    // Unchanged: a two-letter numeral is a century; so is a four-letter one
    // with a century word, from the Roman-digit row (N15).
    ok("\u{445}\u{445}", "19XX", 1); // хх
    ok(
        "\u{445}\u{445}\u{445}\u{445} \u{432}\u{435}\u{43a}",
        "39XX",
        1,
    ); // хххх век
    ok("\u{425}\u{406}\u{425} \u{432}\u{435}\u{43a}", "18XX", 1); // ХІХ век
}

#[test]
fn a_range_word_inside_an_era_phrase_is_not_the_split() {
    // "до" is both the range word and the start of "до н. э.": every
    // position is tried, left to right, and the first whose two sides
    // read wins (N3, N4).
    ok("от 44 г. до н. э. до 1914", "-0043/1914", 1);
    ok("от 100 г. до н. э. до 44 г. до н. э.", "-0099/-0043", 1);
}

#[test]
fn roman_centuries() {
    ok("XIX век", "18XX", 1);
    ok("XIX в.", "18XX", 1);
    ok("xix век", "18XX", 1);
    ok("19 век", "18XX", 1);
    ok("19-й век", "18XX", 1);
    ok("I век", "00XX", 1);
    // Cyrillic lookalike letters (Х is Cyrillic here).
    ok("ХIХ век", "18XX", 1);
    // A BC century is a mask from the 2nd back, and the 1st a set (N2).
    ok("II век до н. э.", "-01XX", 1);
    ok("около II века до н. э.", "-01XX~", 1);
    ok("I век до н. э.", "[-0099..0000]", 2);
    // Numerals STARTING with a subtractive pair (N15 — the underflow trap).
    ok("IV век", "03XX", 1);
    ok("IX век", "08XX", 1);
    ok("XL век", "39XX", 1);
    ok("IX-X вв.", "08XX/09XX", 1);
    // Roman provenance is citable (N15).
    let outcome = normalize_with("XIX век", ru());
    assert!(
        matches!(&outcome, Outcome::Normalized(n) if n.notes.contains(&Note::RomanCentury)),
        "got {outcome:?}"
    );
    assert_eq!(Note::RomanCentury.decision(), Some("N15"));
}

#[test]
fn century_word_forms() {
    // Genitive plural, prepositional, and the "ст." abbreviation.
    ok("XIX-XX веков", "18XX/19XX", 1);
    ok("конец XIX - начало XX веков", "18XX/19XX", 1);
    ok("в XIX столетии", "18XX", 1);
    ok("XIX ст.", "18XX", 1);
    ok("в XIX-XX веках", "18XX/19XX", 1);
}

#[test]
fn prepositional_months() {
    // "в мае 1945 года" is the most common Russian month-year prose form.
    ok("в мае 1945 года", "1945-05", 0);
    ok("в январе 1985 году", "1985-01", 0);
    ok("в сентябре 1939 г.", "1939-09", 0);
    ok("в августе 1991", "1991-08", 0);
}

#[test]
fn an_era_belongs_to_the_year_of_any_date() {
    // N3, past the year marker as beside the year alone.
    ok("15 марта 44 г. до н. э.", "-0043-03-15", 1);
    ok("июнь 500 г. до н. э.", "-0499-06", 1);
    ok("весна 500 до нашей эры", "-0499-21", 1);
    ok("15.03.44 г. до н. э.", "-0043-03-15", 1);
    ok("12 января 85 г. н. э.", "0085-01-12", 0);
    ok("до июня 500 г. до н. э.", "[..-0499-05]", 2);
    // A Russian era stands after its year only.
    no_match("н. э. 500");
    no_match("до н. э. 500");
}

/// N20: an era after the end of a range is the start's too.
#[test]
fn an_era_after_a_range_scopes_both_ends() {
    ok("500–400 гг. до н. э.", "-0499/-0399", 1);
    ok("с 500 по 400 г. до н. э.", "-0499/-0399", 1);
    ok("V–IV вв. до н. э.", "-04XX/-03XX", 1);
    // A numeral of two letters reads alone as a century after year zero.
    ok("VII–VI вв. до н. э.", "-06XX/-05XX", 1);
    // A decade has no reading before year one, so "10-е" is an ordinal.
    ok("10-е–5 вв. до н. э.", "-09XX/-04XX", 1);
    // "хххх" is EDTF's masked year, and no numeral 40 (N18).
    no_match("хххх - 500 до н. э.");
    no_match("хххх - 5 век до н. э.");
}

/// N2, N20: and so is one after a list every alternative's, with the century
/// word.
#[test]
fn what_follows_a_list_holds_for_every_item() {
    ok("500 или 490 гг. до н. э.", "[-0499,-0489]", 2);
    ok("V или IV вв. до н. э.", "[-04XX,-03XX]", 2);
    ok("начало или середина XIX века", "[1800..1829,1830..1869]", 2);
    ok(
        "первая или вторая половина XIX века",
        "[1800..1849,1850..1899]",
        2,
    );
    // One text reads one form one way: "-е" is the last item's (N2, N6).
    ok("10-е или 11-е века", "[09XX,10XX]", 2);
    ok("20-е или 21-е века", "[19XX,20XX]", 2);
    ok("10-е - 11-е века", "09XX/10XX", 1);
    ok("80-е или 90-е годы XX века", "[198X,199X]", 2);
    ok("80-е годы или 90-е годы XX века", "[198X,199X]", 2);
    ok("80-е - 90-е годы XX века", "198X/199X", 1);
    // In any case: "с … по …" takes two.
    ok("с 10-х по 11-е века", "09XX/10XX", 1);
    ok("с 80-х по 90-е годы XX века", "198X/199X", 1);
    ok("80-х - 90-х годов XX века", "198X/199X", 1);
    ok("80-х или 90-е годы XX века", "[198X,199X]", 2);
    // A decade that states its century has it, and no ordinal is a decade.
    ok("1880-е или 90-е годы XX века", "[188X,199X]", 2);
    no_match("5-е или 90-е годы XX века");
    // Beside a number without a decade suffix it keeps its readings (N6).
    for input in ["80-е или XIX век", "80-е или 19-й век"] {
        ambiguous(input, &["[188X,18XX]", "[198X,18XX]"]);
    }
    // "хххх" is EDTF's masked year beside a century too (N18).
    ok("хххх или 5 век", "[XXXX,04XX]", 2);
}

#[test]
fn year_marker_before_era() {
    // "44 г. до н. э." — the standard textbook form (N3).
    ok("44 г. до н. э.", "-0043", 1);
    ok("44 г. до н.э.", "-0043", 1);
    ok("79 г. н. э.", "0079", 0);
    ok("около 44 г. до н.э.", "-0043~", 1);
    ok("в 44 году до н. э.", "-0043", 1);
}

#[test]
fn decade_of_century() {
    // "60-е годы XIX века" — the idiom behind «шестидесятники» (N6).
    ok("60-е годы XIX века", "186X", 1);
    ok("20-е годы XX века", "192X", 1);
    ok("в 60-х годах XIX века", "186X", 1);
    ok("60-е гг. XIX в.", "186X", 1);
}

#[test]
fn century_parts() {
    // N1: начало/середина/конец are thirds, rounded to decades; halves are
    // halves; each is one year of its span (ISO 8601-2 6.2).
    ok("начало XIX века", "[1800..1829]", 2);
    ok("в начале XIX века", "[1800..1829]", 2);
    ok("середина XIX века", "[1830..1869]", 2);
    ok("конец XIX века", "[1870..1899]", 2);
    ok("первая половина XVIII века", "[1700..1749]", 2);
    ok("вторая половина XVIII века", "[1750..1799]", 2);
    // A qualified part keeps its part, and the 1st century BC its set (N1).
    ok("около начала XIX века", "[1800~..1829~]", 2);
    ok("около I века до н. э.", "[-0099~..0000~]", 2);
}

/// N1: a part word before a year, a month or a decade is dropped.
#[test]
fn a_part_of_a_shorter_period_is_dropped() {
    ok("начало 1850 г.", "1850", 0);
    ok("конец 1850 года", "1850", 0);
    ok("в начале июня 1940 года", "1940-06", 0);
    ok("конец 60-х годов XIX века", "186X", 1);
    // Two parts of one period (N1), all that follows the second.
    ok("начало или конец 60-х годов XIX века", "186X", 1);
    // A decade's century is its range's start's too (N6).
    ok(
        "80-е или 90-е годы XX века - 10-е годы XXI века",
        "[198X,199X/201X]",
        2,
    );
    ok("начало 80-х или конец 90-х годов XX века", "[198X,199X]", 2);
    // "с" opens a range here, and is no "since".
    ok(
        "начало или с середины XIX по начало XX века",
        "[1800..1829,18XX/19XX]",
        2,
    );
}

#[test]
fn decades() {
    ok("1980-е", "198X", 1);
    ok("1980-е годы", "198X", 1);
    ok("1980-х годов", "198X", 1);
    ok("около 1920-х", "192X~", 1);
    ambiguous("80-е", &["188X", "198X"]);
    ambiguous("1900-е", &["190X", "19XX"]);
}

#[test]
fn months_and_days() {
    ok("январь 1985", "1985-01", 0);
    ok("января 1985", "1985-01", 0);
    ok("12 апреля 1985", "1985-04-12", 0);
    ok("12-го апреля 1985 года", "1985-04-12", 0);
    ok("апрель", "XXXX-04", 2);
}

#[test]
fn seasons() {
    ok("весна 2001", "2001-21", 1);
    ok("весной 2001", "2001-21", 1);
    ok("летом 1872", "1872-22", 1);
    ok("осенью 1916", "1916-23", 1);
    ok("зимой 1872", "1872-24", 1);
    // Without a year too, which a year beside it gives (N9, N16).
    ok("весна", "XXXX-21", 2);
    ok("весна-лето 1940", "1940-21/1940-22", 1);
}

#[test]
fn numeric_dates_use_locale_day_first() {
    // N5: DD.MM.YYYY is the Russian convention — resolved, with the note.
    let outcome = normalize_with("12.04.1985", ru());
    assert!(
        matches!(&outcome, Outcome::Normalized(n)
            if n.edtf == "1985-04-12"
                && n.notes.contains(&Note::NumericResolvedByLocale)),
        "got {outcome:?}"
    );
    // An explicit option still overrides the locale.
    let mut opts = ru();
    opts.numeric_order = Some(NumericOrder::MonthFirst);
    let overridden = normalize_with("12.04.1985", opts);
    assert!(
        matches!(&overridden, Outcome::Normalized(n) if n.edtf == "1985-12-04"),
        "got {overridden:?}"
    );
}

#[test]
fn ranges() {
    ok("1914-1918", "1914/1918", 0);
    ok("1914\u{2013}1918 гг.", "1914/1918", 0);
    ok("с 1914 по 1918", "1914/1918", 0);
    ok("с 1914 по 1918 год", "1914/1918", 0);
    ok("XVII-XIX вв.", "16XX/18XX", 1);
    // There is no century 0 (found by the normalize fuzz target).
    no_match("0-1в");
    no_match("0-XIX вв.");
    // Modifiers on range endpoints collapse to the whole century (N1 scope).
    ok("конец XIX - начало XX века", "18XX/19XX", 1);
}

#[test]
fn before_after() {
    // N8: standing alone, "до" is exclusive ("по" is the inclusive end).
    ok("до 1917", "[..1916]", 2);
    ok("ранее 1917", "[..1916]", 2);
    ok("до 1917 года", "[..1916]", 2);
    ok("не позднее 1917", "[..1917]", 2);
    ok("после 1917", "[1918..]", 2);
    ok("не ранее 1917", "[1917..]", 2);
    ok("начиная с 1917", "1917/..", 1);
    ok("с 1917", "1917/..", 1);
    ok("до июня 1940", "[..1940-05]", 2);
    // A season has no predecessor (ISO 8601-2 4.8.1).
    no_match("до весны 1920");
    // "до" as before-marker vs "до н. э." as era: both at once.
    ok("до 500 до н. э.", "[..-0500]", 2);
    // Inside a range "с … до …" and "от … до …" stay range words.
    ok("с 1914 до 1918", "1914/1918", 0);
    ok("от 1914 до 1918", "1914/1918", 0);
}

#[test]
fn everyday_spellings_read_as_their_meaning() {
    // N8: a row per plain spelling, each with its meaning's output.
    ok("не позже 1985", "[..1985]", 2);
    ok("не раньше 1985", "[1985..]", 2);
    ok("раньше 1985", "[..1984]", 2);
    ok("позже 1985", "[1986..]", 2);
    ok("позднее 1985", "[1986..]", 2);
    ok("не позже 12 мая 1871 г.", "[..1871-05-12]", 2);
    ok("по 1985 г.", "../1985", 1);
    ok("по июнь 1940 г.", "../1940-06", 1);
    // After "с" it is the range's.
    ok("с 1914 по 1918", "1914/1918", 0);
    ok("1900 г. -", "1900/..", 1);
    ok("с 1900 по настоящее время", "1900/..", 1);
    ok("1900 г. — настоящее время", "1900/..", 1);
    no_match("настоящее время");
}

#[test]
fn phrases_holding_or_read_as_their_meaning() {
    // N8: a postfix phrase follows its operand, and its "или" is no
    // alternative (N14).
    ok("1985 или позже", "[1985..]", 2);
    ok("1985 или позднее", "[1985..]", 2);
    ok("1985 или раньше", "[..1985]", 2);
    ok("1985 или ранее", "[..1985]", 2);
    ok("1985 г. или позже", "[1985..]", 2);
    ok("1985 или позже?", "[1985?..]", 2);
    // "с" is "since" and also opens a range: the text is read under each
    // row, and gives what "не ранее с 1914 по 1918" does.
    ok("с 1914 по 1918 или позже", "[1914..]", 2);
    ok("с 1914 до 1918 или позже", "[1914..]", 2);
    ok("с 1914 по 1918 или раньше", "[..1918]", 2);
    ok("не ранее с 1914 по 1918", "[1914..]", 2);
    ok("не позднее с 1914 по 1918", "[..1918]", 2);
    // A phrase inside another reads under neither.
    no_match("с 1914 или позже");
    no_match("до 1914 или позже");
    no_match("не ранее 1914 или позже");
    // Before a date the same words are an alternative and a prefix phrase.
    ok("1985 или позже 1990", "[1985,1991..]", 2);
    ok("1985 или раньше 1980", "[1985,..1979]", 2);
    ok("1985 или позже, 1990", "[1985,1991..]", 2);
    ok("1985 или раньше, 1980", "[1985,..1979]", 2);
}

#[test]
fn alternatives() {
    // N14: one one-of set (ISO 8601-2 6.2) when every alternative can be
    // a member of a set, a period among them.
    ok("1863 или 1864", "[1863,1864]", 2);
    // Each side is a whole reading; a stated year scopes the others (N14, N16).
    ok("с 1914 по 1918 или 1920", "[1914/1918,1920]", 2);
    ok("1914 — 1918 или 1920", "[1914/1918,1920]", 2);
    ok("июнь или июль 1940", "[1940-06,1940-07]", 2);
    ok("начало XIX века или 1850", "[1800..1829,1850]", 2);
    // A comma or a semicolon parts the items before the last.
    ok("1984, 1986 или 1988", "[1984,1986,1988]", 2);
    ok("1984 г.; 1986 г. или 1988 г.", "[1984,1986,1988]", 2);
    ok("июнь, июль или август 1940", "[1940-06,1940-07,1940-08]", 2);
    ok("XVII, XVIII или XIX вв.", "[16XX,17XX,18XX]", 2);
    // Russian writes no comma in a number (N3).
    ok("1984,500 или 1986", "[1984,0500,1986]", 2);
    // With no "or" the list may be of all of them.
    ambiguous("1984, 1986", &["[1984,1986]", "{1984,1986}"]);
    // "позже 1990" is a phrase across the comma, and not across a semicolon.
    ok("1985 или позже, 1990", "[1985,1991..]", 2);
    ok("1985 или позже; 1990 или 1995", "[1985..,1990,1995]", 2);
}

#[test]
fn explicit_no_date() {
    // N12: the form decides what "unknown" means — and the reason lets it.
    no_match("неизвестно");
    no_match("без даты");
    no_match("б.д.");
    no_match("не датировано");
    assert!(matches!(
        normalize_with("без даты", ru()),
        Outcome::NoMatch {
            reason: NoMatchReason::ExplicitNoDate
        }
    ));
}

#[test]
fn ranges_inherit_years_and_seasons_stay_honest() {
    // N16 / N17 through the Russian tables.
    ok("с июня по июль 1940", "1940-06/1940-07", 0);
    ambiguous("зима 1941-1942 гг.", &["1941-24/1942-24", "1941-24/1942"]);
    ambiguous("лето 1941-42 гг.", &["1941-22/1942-22", "1941-22/1942"]);
    // N4: BC starts refuse elided end years in Russian too.
    no_match("с 500 до н. э. по 18");
    // A typed `XXXX` year inherits as a prose month does (N9, N16), and
    // refuses beside an ambiguous decade as the prose month does.
    ok("с XXXX-01 по 1985", "1985-01/1985", 0);
    assert_eq!(
        normalize_with("с XXXX-01 по 1000-е", ru()),
        normalize_with("с января по 1000-е", ru())
    );
}

#[test]
fn a_day_alone_takes_its_month_and_year() {
    // N16, as in English.
    for input in [
        "12-13 января 1940 г.",
        "12–13 января 1940 г.",
        "с 12 по 13 января 1940 г.",
        "12-го - 13-го января 1940 г.",
    ] {
        ok(input, "1940-01-12/1940-01-13", 0);
    }
    ok("12 или 13 января 1940 г.", "[1940-01-12,1940-01-13]", 2);
    // One text reads one form one way: "-е" is the day's that has the month,
    // in any case (N2).
    ok("20-е или 21-е января 1940 г.", "[1940-01-20,1940-01-21]", 2);
    ok("20-е или 21-е января", "[XXXX-01-20,XXXX-01-21]", 2);
    ok("января 21-е или 20-х", "[XXXX-01-21,XXXX-01-20]", 2);
    ok(
        "10-х или 20-х или 21-е января 1940 г.",
        "[1940-01-10,1940-01-20,1940-01-21]",
        2,
    );
    ok(
        "10-е - 20-е или 21-е января 1940 г.",
        "[1940-01-10/1940-01-20,1940-01-21]",
        2,
    );
    ok("10-е - 11-е января 1940 г.", "1940-01-10/1940-01-11", 0);
    ok("с 10-х по 11-е января 1940 г.", "1940-01-10/1940-01-11", 0);
    ok(
        "10-е - 11-е января 5 г. до н. э.",
        "-0004-01-10/-0004-01-11",
        1,
    );
    // The end of a range too, where the month opens it.
    ok("январь 1-е - 30-е", "XXXX-01-01/XXXX-01-30", 2);
    ok("с январь 1-е по 30-х", "XXXX-01-01/XXXX-01-30", 2);
    ok("январь 1-е - 30-е 1940 г.", "1940-01-01/1940-01-30", 0);
    ok("10-е - 30-е января", "XXXX-01-10/XXXX-01-30", 2);
    ok("20-е января 1940 г.", "1940-01-20", 0);
    // Beside a day without that suffix, or a month with no day, it is a decade
    // (N6), and so is a number no month has a day for.
    for (input, day) in [
        ("20-е или 21 января 1940 г.", "1940-01-21"),
        ("20-е или январь 1940 г.", "1940-01"),
    ] {
        ambiguous(input, &[&format!("[182X,{day}]"), &format!("[192X,{day}]")]);
    }
    ok("1930-е или 21-е января 1940 г.", "[193X,1940-01-21]", 2);
}

#[test]
fn a_shortened_end_year_reads_in_every_form() {
    // N4, N13, as in English.
    for input in ["1911\u{2013}12", "с 1911 по 12", "1911\u{2013}12 гг."] {
        ambiguous(input, &["1911-12", "1911/1912"]);
    }
    for input in ["1939/40", "1939/40 гг."] {
        ambiguous(input, &["1939/1940", "[1939,1940]"]);
    }
}

#[test]
fn no_substring_extraction() {
    no_match("это не дата");
    no_match("1863, напечатано в 1870");
}

#[test]
fn a_hyphen_before_a_year_is_also_its_sign() {
    // N4, as in English.
    ambiguous("январь -0500", &["-0500-01", "0500-01/0500"]);
    ambiguous("12 января -0500 г.", &["-0500-01-12", "0500-01-12/0500"]);
    ok("январь - 0500", "0500-01/0500", 0);
    ambiguous("весна -0500", &["-0500-21", "0500-21/0500"]);
    ok("-0500 июнь", "-0500-06", 1);
}

#[test]
fn a_hyphen_number_suffix_is_not_the_end_of_a_date_unit() {
    // "-й" binds 11 as an ordinal, so "1000-11" is not a month here (N4).
    ok("1000-11-й век", "1000/10XX", 1);
    assert_eq!(
        normalize_with("январь 1000-11-й век", ru()),
        normalize_with("январь 1000 - 11-й век", ru())
    );
    ok("1000-1980-е", "1000/198X", 1);
}

/// N5, N10: the day after a year and a month's name, and a symbol in round
/// brackets, are no language's.
#[test]
fn a_year_first_and_a_bracketed_symbol_are_read() {
    ok("1940 января 12", "1940-01-12", 0);
    ok("500 июня 12 до н. э.", "-0499-06-12", 1);
    ok("XIX в. (?)", "18XX?", 1);
    ok("1980-е(?)", "198X?", 1);
    ok("1980-е(?)-1990", "198X?/1990", 1);
}

/// N21: the digits of a time of day are no language's. Its words, and those of
/// the parts of a year and of a clause about a date's parts, are the table's.
#[test]
fn a_time_of_day_has_no_words() {
    ok("12 апреля 1985 23:20:30", "1985-04-12T23:20:30", 0);
    ok("12 апреля 1985 г., 23:20:30", "1985-04-12T23:20:30", 0);
    for input in [
        "12 апреля 1985 at 23:20:30",
        "12 апреля 1985 23:20:30 UTC",
        "Q1 1985",
        "1985, the year uncertain",
    ] {
        no_match(input);
    }
}

/// N1, N7: one row says what a half is of a century and of a year.
#[test]
fn a_half_is_of_a_century_or_of_a_year() {
    ok("первая половина XIX века", "[1800..1849]", 2);
    ok("первая половина 1940 года", "1940-40", 2);
    ok("вторая половина 1940 г.", "1940-41", 2);
    ok("во второй половине 1940 г.", "1940-41", 2);
    // The table has no row for a quarter.
    no_match("первая четверть 1940 года");
}

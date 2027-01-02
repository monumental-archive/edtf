# Changelog

All notable changes to this project are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
over the public APIs of the crates this repository publishes.

## [3.0.0](https://github.com/monumental-archive/edtf/compare/v2.0.4...v3.0.0) - 2027-01-02

### Breaking

- these types are `#[non_exhaustive]`. In edtf-core: `Bounds`, `ParseError`, `Precision`, `SetElement` and `Unenumerable`. In ([#494](https://github.com/monumental-archive/edtf/pull/494))
- **calendars:** the fields of `JulianDate` are private: build one with `JulianDate::new` and read it with `year()`, `month()` and `day()`. `julian_to_gregorian` no longer returns `InvalidDate`. Under `serde` a `JulianDate` is a string, where it was an object of three numbers, and `CalendarError` neither serialises nor deserialises. ([#602](https://github.com/monumental-archive/edtf/pull/602))
- **cli:** `edtf-wasm` no longer exports the Rust types `NormalizeSummary`, `InterpretationJson` and `NoteJson`. Use `Summary`, `InterpretationSummary` and `NoteSummary` from `edtf-normalize`; `normalize_summary` now returns that `Summary`. The JSON that `normalize` returns does not change. ([#516](https://github.com/monumental-archive/edtf/pull/516))
- **core:** the level of an interval whose ends carry level 1 unspecified digits is 1 where it was 2, as in `2004-06-XX/2004-07-03`. ([#647](https://github.com/monumental-archive/edtf/pull/647))
- **core:** `Edtf` has a new variant, `Range`, so an exhaustive match on it needs an arm. `SetElement::OnOrBefore` and `OnOrAfter` are `SetElement::Range(RangeItem::OnOrBefore(_))` and `OnOrAfter`, and `SetElement::Range` holds a `RangeItem`, whose `Between` holds what `SetRange` was, now named `RangeSpan`. ([#648](https://github.com/monumental-archive/edtf/pull/648))
- **core:** The earliest and latest day of a season, codes 21 to 32, are the first and last day of its year, and its relation to a date in that year is never definite. `2001-21` was bounded 2001-03-01 to 2001-05-31 and is now 2001-01-01 to 2001-12-31. `2012-23/2012-21` was refused and is now read, and `1942/1941-24` was read and is now refused. ([#657](https://github.com/monumental-archive/edtf/pull/657))
- **core:** `edtf_core::level`, the CLI's `level` and `validate`, the wasm `level` and Postgres's `edtf_level` answer 2, and not 1, for a text with a qualifier on a part of a date where its canonical form has one for the whole date: `?1985`, `?1985-?04-?12`, `2015-02?-?28`. For the level of the value, use `Edtf::level` or ask for the level of the canonical form. ([#658](https://github.com/monumental-archive/edtf/pull/658))
- **core:** the canonical form changes for a date whose parts share one of uncertain and approximate, and not the other. `2004?-06-11~` was `2004%-~06-~11` and is now `2004?-06-11~`, and `2004?-06~-11` was `2004%-~06-11` and is now `2004?-06~-11`. A stored or hashed canonical form of such a date has to be made again. ([#659](https://github.com/monumental-archive/edtf/pull/659))
- **core:** a second of 60 with `Z` or a time shift is refused unless it falls at 23:59:60 UTC: `1985-04-12T12:00:60Z` was read, and is now refused, and `1985-04-12T23:59:60Z` is read, as before. `Time::with_shift` returns `Result<Time, ValueError>`, where it returned `Time`, and `Time::new` refuses the same times. ([#661](https://github.com/monumental-archive/edtf/pull/661))
- **core:** `RangeSpan::new` takes, and its `start` and `end` give, a `RangeOperand` where they had a `Date`. `RangeItem::OnOrBefore` and `RangeItem::OnOrAfter` hold one too. It is a date or a date and time, `RangeOperand::date` gives the date of either, and a `Date` converts with `into`. ([#663](https://github.com/monumental-archive/edtf/pull/663))
- **core:** an exponent or a count of significant digits that is zero or has a leading zero is refused (`Y17000E0`, `Y17E07`, `1950S02`). The years of a negative year whose kept digits are all zero stop at -0001, so the bounds and the values of `-0050S2` lose year zero, and an interval such as `0000/-0050S2` is refused. ([#665](https://github.com/monumental-archive/edtf/pull/665))
- **normalize:** `normalize` refuses an input whose ambiguous parts combine in more than 64 ways, where it used to list every combination or not return. Seven ambiguous dates joined by "or" ("01/02/1910 or 01/02/1911 or …") gave `Ambiguous` with 128 readings and now give `NoMatch` with the new reason `NoMatchReason::TooManyReadings`; in edtf-wasm, `{"kind":"noMatch","reason":"tooManyReadings","decision":"N19"}`. Six such dates still give their 64 readings. Setting `numeric_order` or `default_century` settles the ambiguity, and the input then reads. ([#514](https://github.com/monumental-archive/edtf/pull/514))
- **normalize:** two answers of the normaliser change. The note `EdtfLettersNormalized` is given only when letters were changed. "until 198X," gave `../198X` with `EdtfLettersNormalized` and `BeforeAfter`, and now gives `../198X` with `BeforeAfter` alone. A Russian number with the suffix "-х" is one number and never the start of a range. "5-х век" gave `04XX/09XX` and is now refused as out of grammar; write "5 - х век" for the range. ([#520](https://github.com/monumental-archive/edtf/pull/520))
- **normalize:** a typographic dash (U+2012 to U+2015) is read only as a range sign, no longer inside a date, as a minus, as a joiner or before a Russian number suffix. Each of these gave a date and is now refused as out of grammar: `1985–04` gave `1985-04`, `–1000` gave `-1000`, `9–1989` gave `1989-09`, and `1980–е` in Russian gave `198X`. Write them with a hyphen. ([#521](https://github.com/monumental-archive/edtf/pull/521))
- **normalize:** a mark on one end of an EDTF interval inside a phrase is no longer spread over the rest of the expression. "no earlier than 1914/1918~" was `[1914~..]` and is now `[1914..]`. ([#557](https://github.com/monumental-archive/edtf/pull/557))
- **normalize:** a string of Roman letters that is no numeral is refused in Russian. "IVX век" was `03XX` and is now out of grammar. ([#569](https://github.com/monumental-archive/edtf/pull/569))
- **normalize:** a field of three digits or more is no month and no day. "1985-04-0012" and "1985/04/0012" were `1985-04-12` and are refused; "0001-04-0012" was `0001-04-12` and is the range `0001-04/0012`. ([#604](https://github.com/monumental-archive/edtf/pull/604))
- **normalize:** a year with fewer significant digits than its digits is no longer read as one definite year. "June or 1950S2" was `[1950-06,1950S2]` and is refused; "from June to 1950S2" was `1950-06/1950S2` and is refused; "1950S2 - 60" was `1950S2/1960` and is refused; "winter 1941 - 1942S2" had the readings `1941-24` and `1941-24/1942S2` and is the second alone. The reason of a reversed range is `impossibleDate`, where it was `outOfGrammar`. ([#614](https://github.com/monumental-archive/edtf/pull/614))
- **normalize:** "1914-21?" gave the one reading `1914-21?` and now gives two, `1914-21?` and `1914?/1921?`; the same holds for `~` and `%`, and inside a phrase. "from 1914-21? to 1930" gave `1914-21?/1930` and is now refused. ([#621](https://github.com/monumental-archive/edtf/pull/621))
- **normalize:** a hyphen that touches a four-digit year is its minus sign too, so two kinds of input are now ambiguous. A month, or a day and its month, before the hyphen: "January -0500" gave `0500-01/0500` and now gives `-0500-01` and `0500-01/0500`. Write "January - 0500" for the range alone. And an all-numeric range that starts with a signed year: "-1985-9-1989" gave `-1985/1989-09` and now gives `-1985/1989-09` and `-1985-09/1989`. ([#669](https://github.com/monumental-archive/edtf/pull/669))
- **normalize:** a century from the 2nd BC back is a mask and not a one-of set. "2nd century BC" gave `[-0199..-0100]` with the note `bcCentury` and now gives `-01XX` with the note `centuryMask`, and "until 2nd century BC" gave `../-0100` and now gives `../-01XX`. The 1st century BC is still `[-0099..0000]` with `bcCentury`. ([#689](https://github.com/monumental-archive/edtf/pull/689))
- **normalize:** "since" and "until" over a span whose end is not fully stated give that end as written, and not its first or last year, month or day. "since xxxx to 1900" gave `0000/..` and now gives `XXXX/..`. "since 198X to 1995" gave `1980/..` and now gives `198X/..`. ([#690](https://github.com/monumental-archive/edtf/pull/690))
- **normalize:** an "or" list that holds a period or a date with a time of day is `Normalized`, as one set at level 2, where it was `Ambiguous` with a reading for each alternative. "from 1914 to 1918 or 1920" gave `1914/1918` and `1920` and now gives `[1914/1918,1920]`. A list that holds an all-members set (`{1667,1668}`) is `Ambiguous` as before. ([#697](https://github.com/monumental-archive/edtf/pull/697))
- **normalize:** "spring -0500", a season word and a year with a sign, was `-0500-21` alone and is now ambiguous: `-0500-21` or `0500-21/0500`. ([#694](https://github.com/monumental-archive/edtf/pull/694))
- **normalize:** "winter 1941-42" no longer gives `1941-24`: its one-winter reading is `1941-24/1942-24`. "summer 1941-42" is ambiguous, `1941-22/1942-22` or `1941-22/1942`, where it gave `1941-22/1942` alone. ([#696](https://github.com/monumental-archive/edtf/pull/696))
- **normalize:** a qualified part of a century is a one-of set and not the century's mask. "circa early 19th century" gave `18XX~` with the notes `centuryMask` and `modifierDropped`, and now gives `[1800~..1829~]` with `centuryPart` and `qualifierDistributed`. ([#698](https://github.com/monumental-archive/edtf/pull/698))
- **normalize:** All-numeric dates in one text are read in one order. "5/1/1972 or 6/2/1980" gave four readings and now gives two, `[1972-01-05,1980-02-06]` and `[1972-05-01,1980-06-02]`. "12/04/1985 - 15/04/1985" was refused and now gives `1985-04-12/1985-04-15`. Two dates that prove opposite orders, as in "13/04/1985 or 04/13/1985", are now refused as an impossible date. ([#700](https://github.com/monumental-archive/edtf/pull/700))
- **normalize:** `~1914-21` was normalised to `1914~-21`, and is now ambiguous between `1914~-21` and `1914~/1921~`; `?` and `%` likewise. `~1914-21 at the earliest` was `[1914-21~..]` or `[1914~..]`, and is now `[1914~-21..]` or `[1914~..]`. `from ~1914-21 to 1930` was `1914~-21/1930`, and is now refused as out of the grammar. ([#706](https://github.com/monumental-archive/edtf/pull/706))
- **normalize:** "500 or 490 BC" is `[-0499,-0489]`, where it was `[0500,-0489]`: an era after an "or" list is the era of every alternative that states a year or a century and no era. "19th or 20th century", refused before, is `[18XX,19XX]`. "10-е или 11-е века" is `[09XX,10XX]`, where it was `[181X,10XX]` or `[191X,10XX]`, and "80-е или 90-е годы XX века" is `[198X,199X]`, where it was `[188X,199X]` or `[198X,199X]`. ([#707](https://github.com/monumental-archive/edtf/pull/707))
- **normalize:** a period in a list takes the year the list states, and gives the one it is in. "June-July or September 1940" was `[XXXX-06/XXXX-07,1940-09]` and is now `[1940-06/1940-07,1940-09]`. A period open on one side takes it on the end it has: "since June or September 1940" was `[XXXX-06/..,1940-09]` and is now `[1940-06/..,1940-09]`. A number with a decade suffix is a day beside a day that has one: "20-е или 21-е января 1940 г." was `[182X,1940-01-21]` or `[192X,1940-01-21]` and is now `[1940-01-20,1940-01-21]`. A number of 1 to 31 beside a month is a day, and takes no era another item states. "April 31 - 5 BC" was `-0030-04/-0004` and is now refused as an impossible date. ([#715](https://github.com/monumental-archive/edtf/pull/715))
- **normalize:** "1911/12" had the one reading `1911-12` and has three, `1911-12`, `1911/1912` and `[1911,1912]`; "1066/7" had `1066-07` and has `1066-07`, `1066/1067` and `[1066,1067]`. "1904-5" had `1904-05` and has `1904-05` and `1904/1905`. So has any year first with a month in digits that may be a later year of its century, and so has a before/after phrase over such a text. "before 1911/12" was `[..1911-11]` and is `[..1911-11]`, `[..1910]` or `[..1910,1912]`. The date reading of "from circa 1914 to 21" was `1914-21~` and is `1914~-21`, and that of "1914 - circa 21" was `1914-21` and is `1914-~21`. The note of "AD 5 - 10" is `elidedEndYear`, where it was `eraDistributed`. ([#718](https://github.com/monumental-archive/edtf/pull/718))
- **normalize:** a mark before a date, or on one part of a date under a before or after phrase, is kept on the part it is written on. `before ~1985-04` was `[..1985-03~]` and is `[..1985~-03]`; `~1985-04 or 1990` was `[1985-04~,1990~]` and is `[1985~-04,1990]`; `?1985 or 1990` was `[1985?,1990]` and is `[1985?,1990?]`; `before 1985?-04` was `[..1985-03?]` and is `[..1985?-03]`. ([#712](https://github.com/monumental-archive/edtf/pull/712))
- **postgres:** in a database whose encoding is not UTF-8, `CREATE EXTENSION edtf_postgres` and an update to this version are refused, where the extension installed and raised an error on text that is not ASCII. Move the data to a UTF-8 database first. ([#603](https://github.com/monumental-archive/edtf/pull/603))
- **wasm:** the wasm `normalize` refuses options that are a JSON array. `normalize("12/04/1985", '["ru","dayFirst",1900]')` was `1985-04-12` and is `undefined`. Pass an object: `{"language":"ru","numericOrder":"dayFirst","defaultCentury":1900}`. ([#600](https://github.com/monumental-archive/edtf/pull/600))

### Added

- **calendars:** a date in a year beyond ±9999 is written with its month and day. `edtf from-julian 9999-12-31` was refused and is now `Y10000-03-13`. "after December 9999" was refused and is now `[Y10000-01..]`, "20000 BC" was refused and is now `Y-19999`, and "June or Y17000" was refused and is now `[Y17000-06,Y17000]`. ([#693](https://github.com/monumental-archive/edtf/pull/693))
- **cli:** `edtf normalize` turns prose dates into EDTF, from arguments or stdin, one JSON object per input. `edtf normalize "circa 1920"` prints `{"edtf":"1920~","input":"circa 1920", "kind":"normalized","level":1,"notes":[]}`; before, it was an unknown command. `--lang=ru`, `--order=day-first` and `--century=1900` go before the first input. It exits non-zero when any input is a `noMatch`. ([#516](https://github.com/monumental-archive/edtf/pull/516))
- **core:** `..1984`, `1984..`, `1670..1673` and `..1983-12-31,1984-10-10..1984-11-01,1984-11-05..` were refused and are now read, at level 2 and with the kind `range`. The normaliser reads them too, so "before 1670..1673" was refused and is now `[..1669]`. ([#648](https://github.com/monumental-archive/edtf/pull/648))
- **core:** a negative year is read wherever a year stands. `-01XX` (some year from -0199 to -0100) and `-1985-04-12T23:20:30` were refused and are now read, each at level 1. The normaliser refused "-XXXX-06 or 1985" and now gives `[-XXXX-06,1985]`. ([#653](https://github.com/monumental-archive/edtf/pull/653))
- **core:** a set may hold a time interval or a date and time of day. `{1985/1990,2000}` and `[1985-04-12T23:20:30,1990]` were refused, and are now read, at level 2. ([#655](https://github.com/monumental-archive/edtf/pull/655))
- **core:** a range may start and end on any date, or on a date with a time of day: qualified, with unspecified or significant digits, a season, or two of different precision. `[1800~..1829~]`, `[198X..1990]`, `[2001-21..2001-23]` and `[1985..1990-05]` were refused and are now read, at level 2. `values()` still expands only a range between two plain dates of one precision, and answers `Unenumerable::RangeWithoutValues` for any other. ([#663](https://github.com/monumental-archive/edtf/pull/663))
- **core:** a letter-prefixed year is read at any value and takes a month and a day. `Y1985` was refused and is now read as `1985`, and `Y12345-04-12` was refused and is now read. `Y17000E0` was read and is now refused. The latest day of `-0050S2` was 0000-12-31 and is now -0001-12-31. ([#665](https://github.com/monumental-archive/edtf/pull/665))
- **normalize:** every note that `edtf normalize` and the wasm `normalize` print now carries its `name`, a stable code to match on. For `12/04/1985` a note was `{"decision":"N5","message":"day/month order unknowable from the input"}` and is now `{"name":"numericOrderAmbiguous","decision":"N5","message": "day/month order unknowable from the input"}`. In Rust it is `Note::name`. A message may be reworded in any release. ([#519](https://github.com/monumental-archive/edtf/pull/519))
- **normalize:** an era is read with the year of any date, not of a bare year alone. "15 March 44 BC" was refused and is now `-0043-03-15`. "AD 500" was refused and is now `0500`. ([#667](https://github.com/monumental-archive/edtf/pull/667))
- **normalize:** a season with no year is read as a month with none is. "spring-summer 1940" was refused and is now `1940-21/1940-22`, and "spring" was refused and is now `XXXX-21`. ([#694](https://github.com/monumental-archive/edtf/pull/694))
- **normalize:** an era written after a range is read with both of its ends, for years, dates and centuries, in English and Russian. "500-400 BC" was refused as an impossible date and is now `-0499/-0399`, with the new note `eraDistributed`. ([#703](https://github.com/monumental-archive/edtf/pull/703))
- **normalize:** English prose gains words for a set of all its members, a range in a set and an unknown end. "1960 and 1961" was refused and is now `{1960,1961}`; "some year from 1670 to 1673" was refused and is now `[1670..1673]`; "500 and 490 BC" was refused and is now `{-0499,-0489}`; "from 1985, end unknown" was refused and is now `1985/`. ([#708](https://github.com/monumental-archive/edtf/pull/708))
- **normalize:** more wordings of a part of a century are read. "end of the 19th century" and "first quarter of the 19th century" were refused and are now `[1870..1899]` and `[1800..1824]`. "early 1850" and "early June 1940" were refused and are now `1850` and `1940-06`, with a note that the part was dropped. ([#710](https://github.com/monumental-archive/edtf/pull/710))
- **normalize:** The normaliser reads the parts of a year, a time of day, doubt about one part of a date, and "of" before a month. "the first quarter of 1939" is `1939-33` and "12th of April 1985" is `1985-04-12`; both were refused before. ([#714](https://github.com/monumental-archive/edtf/pull/714))
- **normalize:** a day written without its month in a range or a list takes the month and the year of the day it is joined to, and a period in a list shares the list's year. "12-13 January 1940" was refused and is now `1940-01-12/1940-01-13`. "June-July or September 1940" was `[XXXX-06/XXXX-07,1940-09]` and is now `[1940-06/1940-07,1940-09]`. ([#715](https://github.com/monumental-archive/edtf/pull/715))
- **normalize:** English prose gains words for a decade by its years, for an unknown month or day, for a year beyond four digits and for a year with an estimate. "the decade 1900 to 1909" was refused and is now `190X`; "an unknown day in April 1985" was refused and is now `1985-04-XX`; "the year 170,000,000" was refused and is now `Y170000000`; "some year from 1900 to 1999, estimated to be 1950" was refused and is now `1950S2`. ([#717](https://github.com/monumental-archive/edtf/pull/717))
- **normalize:** everyday spellings of a date that English prose uses are read. "June of 1940" was refused and is now `1940-06`; "1940 January 12" was refused and is now `1940-01-12`; "1850 (?)" was refused and is now `1850?`; "19th cent." was refused and is now `18XX`; "the 80s of the 19th century" was refused and is now `188X`. The day after a year and a month, and the bracketed symbol, are read in Russian too. ([#724](https://github.com/monumental-archive/edtf/pull/724))
- **normalize:** an open date reads in everyday words. "from 1900 onwards", "1900-" and "1900 to present" were refused and are `1900/..`; "up to 1985" is `../1985`, "1985 and later" is `[1985..]`, "pre-1850" is `[..1849]` and "after 1850 and before 1860" is `[1851..1859]`. ([#726](https://github.com/monumental-archive/edtf/pull/726))
- **normalize:** a hyphen for each unknown digit of a year is read, as libraries write it. "18--" was refused and is `18XX`; "185-" was refused and is `185X` or, as a date left open, `0185/..`. ([#731](https://github.com/monumental-archive/edtf/pull/731))

### Changed

- answer the lints file-wide expectations hid ([#494](https://github.com/monumental-archive/edtf/pull/494))

### Fixed

- **calendars:** a `JulianDate` is always a real day of the Julian calendar. `JulianDate::new(1900, 2, 29)` is built, and `JulianDate::new(1700, 99, 200)` is `CalendarError::InvalidDate`. Under `serde` it is stored as its text, `"1700-02-29"`, where it was `{"year":1700,"month":2,"day":29}`. ([#602](https://github.com/monumental-archive/edtf/pull/602))
- **cli:** `edtf` reports an argument that is not valid UTF-8 and reads the rest, instead of crashing. For `edtf validate $'\xff' 1985`, before: a Rust panic and exit 101. After: `�: not valid UTF-8` on stderr, `1985: ok (level 0)` on stdout, and exit 1. ([#510](https://github.com/monumental-archive/edtf/pull/510))
- **cli:** a `-` is standard input wherever it stands among the inputs. `echo 1990 | edtf validate 1985 -` checks both and succeeds, where the `-` was refused as a date and `1990` was never read. ([#547](https://github.com/monumental-archive/edtf/pull/547))
- **cli:** a line of standard input that is not UTF-8 is reported and the lines after it are still read. With `1990`, a line that is the byte 0xFF and `1991` piped in, `edtf canonical` prints `1990` and `1991` and fails, where it stopped at the bad line and never read `1991`. ([#573](https://github.com/monumental-archive/edtf/pull/573))
- **cli:** `edtf normalize --century=` takes one to four digits and nothing else: `900` and `0900` both name the 900s, and `+1900` and `01900` are refused with the usage. ([#599](https://github.com/monumental-archive/edtf/pull/599))
- **core:** a time shift of more than fourteen hours is read. `1985-04-12T23:20:30+15:00` was refused ("time shift exceeds ±14:00") and is now valid at level 0; shifts run from `-23:59` to `+23:59`. ([#646](https://github.com/monumental-archive/edtf/pull/646))
- **core:** an interval whose ends carry level 1 unspecified digits is level 1. `2004-06-XX/2004-07-03` was level 2 and is now level 1, and so is a normalised range of decades such as `186X/187X`. ([#647](https://github.com/monumental-archive/edtf/pull/647))
- **core:** A season is bounded by its whole calendar year, since ISO 8601-2 gives it no months. `2001-21` was bounded 2001-03-01 to 2001-05-31 and is now 2001-01-01 to 2001-12-31. `2012-23/2012-21` was refused and is now read. ([#657](https://github.com/monumental-archive/edtf/pull/657))
- **core:** the level of a text is that of the features it uses, as written. `?1985` was level 1 and is level 2 from `edtf_core::level`, the CLI's `level` and `validate`, the wasm `level` and Postgres's `edtf_level`. Its canonical form, `1985?`, is level 1 as before. ([#658](https://github.com/monumental-archive/edtf/pull/658))
- **core:** the canonical form of a date whose parts share one of uncertain and approximate, and not the other, is the one ISO 8601-2 8.2.4 prefers. `2004?-06-11~` was printed as `2004%-~06-~11`, and is now printed as `2004?-06-11~`. ([#659](https://github.com/monumental-archive/edtf/pull/659))
- **core:** a second of 60 with `Z` or a time shift is read only at 23:59 UTC, where a leap second falls. `1985-04-12T12:00:60Z` was read, and is now refused. `1985-04-12T23:59:60Z` is read, as before. ([#661](https://github.com/monumental-archive/edtf/pull/661))
- **normalize:** the normaliser reads more spellings of before and after. "not before 1985" and "not earlier than 1985" give `[1985..]`, "not after 1985" and "not later than 1985" give `[..1985]`, and "prior to 1985" gives `[..1984]`. In Russian, "не позже 1985" gives `[..1985]`, "не раньше 1985" gives `[1985..]`, "раньше 1985" gives `[..1984]`, and "позже 1985" and "позднее 1985" give `[1986..]`. All were refused. ([#506](https://github.com/monumental-archive/edtf/pull/506))
- **normalize:** refuse more readings than can be listed ([#514](https://github.com/monumental-archive/edtf/pull/514))
- **normalize:** a before/after phrase inside another, such as "before before 31 February 1900", is refused as out of grammar, where it was refused as an impossible date; so is "80-х веков". Long inputs are read in time that grows with their length: 1,024 years joined by "or" took 14 seconds, and 4,096 now take a twentieth of one. Thousands of repeated "before" no longer abort the process. ([#520](https://github.com/monumental-archive/edtf/pull/520))
- **normalize:** Dates copied from typeset text read. ISO's hyphen and minus, their Unicode forms and full-width digits read as ASCII ones: `1985‐04` (U+2010), before: no match; after: `1985-04`. A range typed with any typographic dash reads: `1000–12 january 1914`, before: no match; after: `1000/1914-01-12`. ([#521](https://github.com/monumental-archive/edtf/pull/521))
- **normalize:** "1985 or later" and its like are read. `1985 or later`, before: no match; after: `[1985..]`. `on or before 1985`, before: no match; after: `[..1985]`. The same holds for "or earlier", "at the earliest", "at the latest" and "on or after", and in Russian for "или позже", "или позднее", "или раньше" and "или ранее". ([#522](https://github.com/monumental-archive/edtf/pull/522))
- **normalize:** read the composition rules from lexer tokens ([#524](https://github.com/monumental-archive/edtf/pull/524))
- **normalize:** an EDTF interval inside a phrase keeps the `?`, `~` or `%` written on one of its ends. "the 1914/1918~" was `1914~/1918~` and is now `1914/1918~`. ([#557](https://github.com/monumental-archive/edtf/pull/557))
- **normalize:** letters that are no Roman numeral are no longer read as a century in Russian. "IVX век" was `03XX` and is now refused. "XIX век", "IIII век" and every other numeral read as before. ([#569](https://github.com/monumental-archive/edtf/pull/569))
- **normalize:** a month or a day in digits is one or two digits. "1985-04-0012" and "1985/04/0012" were `1985-04-12` and are now refused, as "1985-04 - 0012" already was. "1985-4-1" still reads as `1985-04-01`. ([#604](https://github.com/monumental-archive/edtf/pull/604))
- **normalize:** a year with fewer significant digits than its digits is no longer read as one definite year. "June or 1950S2" was `[1950-06,1950S2]` and "1950S2 - 60" was `1950S2/1960`; both are now refused. "winter 1941 - 1942S2" had two readings and is `1941-24/1942S2`. "from 1950S2 to 1940" and "1942 - winter 1941" were refused and are `1950S2/1940` and `1942/1941-24`. A reversed range such as "1918-1914" gives the reason `impossibleDate`, where it gave `outOfGrammar`. `edtf-core` gains `Year::exact`, the one year a year names, if it names one. ([#614](https://github.com/monumental-archive/edtf/pull/614))
- **normalize:** a season-or-range code with a mark written straight after it keeps both readings. "1914-21?" gave `1914-21?` alone and now gives `1914-21?` and `1914?/1921?`, as "1914-21 ?" does. "from 1914-21? to 1930" gave `1914-21?/1930` and is now refused, as the code without the mark is. ([#621](https://github.com/monumental-archive/edtf/pull/621))
- **normalize:** a hyphen that touches a four-digit year is read as its minus sign too. "January -0500" was `0500-01/0500` and now has two readings, `-0500-01` and `0500-01/0500`. "-0500 June" was refused and is now `-0500-06`. ([#669](https://github.com/monumental-archive/edtf/pull/669))
- **normalize:** a century before year zero is written as a mask from the 2nd century BC back, and takes a qualifier. "2nd century BC" was `[-0199..-0100]` at level 2 and is now `-01XX` at level 1. "circa 2nd century BC" was refused and is now `-01XX~`. ([#689](https://github.com/monumental-archive/edtf/pull/689))
- **normalize:** "since" and "until" over a span keep the end as written. "since xxxx to 1900" was `0000/..` and is now `XXXX/..`. "since 198X to 1995" was `1980/..` and is now `198X/..`. ([#690](https://github.com/monumental-archive/edtf/pull/690))
- **normalize:** an "or" list that holds a period or a date with a time of day is read as one set. "from 1914 to 1918 or 1920" had two readings, `1914/1918` and `1920`, and is now `[1914/1918,1920]`. ([#697](https://github.com/monumental-archive/edtf/pull/697))
- **normalize:** a winter or a summer named by two adjacent years is read as one season across the turn of the year, or as that season through the second year. "winter 1941-42" was `1941-24` or `1941-24/1942` and is now `1941-24/1942-24` or `1941-24/1942`. "summer 1941-42" was `1941-22/1942` and is now `1941-22/1942-22` or `1941-22/1942`. ([#696](https://github.com/monumental-archive/edtf/pull/696))
- **normalize:** a qualified part of a century keeps its part. "circa early 19th century" was `18XX~` at level 1 and is now `[1800~..1829~]` at level 2. "circa 1st century BC" was refused and is now `[-0099~..0000~]`. ([#698](https://github.com/monumental-archive/edtf/pull/698))
- **normalize:** All-numeric dates in one text are read in one order. "5/1/1972 or 6/2/1980" had four readings and now has two: `[1972-01-05,1980-02-06]` and `[1972-05-01,1980-06-02]`. "12/04/1985 - 15/04/1985" was refused and is now `1985-04-12/1985-04-15`. ([#700](https://github.com/monumental-archive/edtf/pull/700))
- **normalize:** a season-or-range code with `?`, `~` or `%` before it now reports both readings. `~1914-21` was `1914~-21`, and is now `1914~-21` or `1914~/1921~`. `~1914-21 at the earliest` was `[1914-21~..]` or `[1914~..]`, and is now `[1914~-21..]` or `[1914~..]`. As a range endpoint it is refused: `from ~1914-21 to 1930` was `1914~-21/1930`. ([#706](https://github.com/monumental-archive/edtf/pull/706))
- **normalize:** An era or the word "century" written once after an "or" list is read for every alternative. "500 or 490 BC" gave `[0500,-0489]` and gives `[-0499,-0489]`. "19th or 20th century" was refused and gives `[18XX,19XX]`. In Russian, "80-е или 90-е годы XX века" gave the 1880s beside the 1980s and gives `[198X,199X]`. ([#707](https://github.com/monumental-archive/edtf/pull/707))
- **normalize:** A shortened end year is read in every form of a range, and a solidus between two items is a range and an "or". "1911–12" was refused and gives `1911-12` or `1911/1912`. "1939/40" was refused and gives `1939/1940` or `[1939,1940]`. "1911/12" gave `1911-12` and gives `1911-12`, `1911/1912` or `[1911,1912]`, and "1066/7" likewise. "1904-5" gave `1904-05` and gives `1904-05` or `1904/1905`. The date in "1914 - circa 21" was `1914-21` and is `1914-~21`, and in "from circa 1914 to 21" it was `1914-21~` and is `1914~-21`. ([#718](https://github.com/monumental-archive/edtf/pull/718))
- **normalize:** a `?`, `~` or `%` before a date now means the same wherever the date stands. `before ~1985-04` was `[..1985-03~]` and is `[..1985~-03]`; `~1985-04 or 1990` was `[1985-04~,1990~]` and is `[1985~-04,1990]`; `?1985 or 1990` was `[1985?,1990]` and is `[1985?,1990?]`; `before 1985?-04` was `[..1985-03?]` and is `[..1985?-03]`. All three are read before a date in words too: `?June 1985`, refused before, is `1985-06?`. ([#712](https://github.com/monumental-archive/edtf/pull/712))
- **normalize:** a year 0 written without an era is read wherever any other year is. "June 0000" is `0000-06` and "spring 0000" is `0000-21`, where both were refused. "000" is `0000`, as "012" is `0012`. ([#722](https://github.com/monumental-archive/edtf/pull/722))
- **postgres:** `CREATE EXTENSION edtf_postgres` and an update to this version refuse a database whose encoding is not UTF-8, and the error names the encoding found. Before, the extension installed in a LATIN1 or SQL_ASCII database, and `edtf_valid('1985é')` raised an error there. ([#603](https://github.com/monumental-archive/edtf/pull/603))
- **wasm:** the options of the wasm `normalize` are read from a JSON object and nothing else. `normalize("12/04/1985", '["ru","dayFirst",1900]')` returned the reading `1985-04-12` and now returns `undefined`, as it does for any other JSON that is not an object. Options given as an object read as before. ([#600](https://github.com/monumental-archive/edtf/pull/600))

### Performance

- **core:** parsing a date, and `edtf validate`, `canonical`, `level`, `info` and `from-julian`, take no more work than in 2.0.4, and mostly less. What they answer is unchanged. ([#572](https://github.com/monumental-archive/edtf/pull/572))

### Documentation

- rewrite the changelog by part and declare the parts ([#513](https://github.com/monumental-archive/edtf/pull/513))
- say the gate mutates what a change touches ([#528](https://github.com/monumental-archive/edtf/pull/528))
- leave the serde_cbor advisory to the canon's decision ([#597](https://github.com/monumental-archive/edtf/pull/597))
- state only what the standard or a check holds ([#691](https://github.com/monumental-archive/edtf/pull/691))
- **normalize:** write down three readings no decision states ([#503](https://github.com/monumental-archive/edtf/pull/503))
- **wasm:** The READMEs name the npm package by its current name, `@monumental-archive/edtf-wasm`. The old name, `edtf-wasm`, stops at 1.2.3. ([#548](https://github.com/monumental-archive/edtf/pull/548))

### Build

- keep each licence text in one file ([#504](https://github.com/monumental-archive/edtf/pull/504))
- allow cpufeatures' build script, drop ten stale entries ([#505](https://github.com/monumental-archive/edtf/pull/505))
- move the workspace to edition 2024 and resolver 3 ([#509](https://github.com/monumental-archive/edtf/pull/509))
- drop the lint group for the move to edition 2024 ([#553](https://github.com/monumental-archive/edtf/pull/553))
- build each outside package with one set of features ([#596](https://github.com/monumental-archive/edtf/pull/596))
- build the npm package in the form a release ships ([#598](https://github.com/monumental-archive/edtf/pull/598))
- **wasm:** `edtf-wasm` now requires `wasm-bindgen` at exactly 0.2.131, where it took any 0.2. A Rust crate that depends on it and on another that asks for a later `wasm-bindgen` 0.2 no longer resolves. ([#618](https://github.com/monumental-archive/edtf/pull/618))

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

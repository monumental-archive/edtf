# EDTF implementation notes (from ISO 8601-1:2019 and ISO 8601-2:2019)

Working distillation for building `edtf-core`. Paraphrased from the ISO
documents in
`spec/` (never committed); section numbers cite ISO 8601-2:2019 unless prefixed
"P1"
(= ISO 8601-1:2019). It says what the parser accepts and rejects, and on what
ground; §1 says what decides.

## 1. The single most important fact

EDTF is **Annex A of ISO 8601-2** — an ISO 8601 *profile* (Clause 15) that
selects a
strict subset of the two documents. Everything we implement is defined by Annex
A's
feature list, not by ISO 8601-2 at large. Consequences:

- **Extended format only** (A.3): implicit form with separators (`1985-04-12`).
  Basic format (`19850412`) and the entire "explicit form" system (`1985Y4M12D`,
  designators K/O/J/C/L/N…) are **not EDTF** and must be rejected.
- Parties to the profile "must suppress" any features of ISO 8601-1 "that are not
  included in level 0" (A.2): ordinal dates (`1985-102`), week dates
  (`1985-W15-5`), durations (`P1Y…`) and recurring intervals (`R…`) are all
  invalid EDTF.
- Whole clauses of 8601-2 are not in the profile. Clause 7 (explicit
  representation), Clause 11 (explicit duration) and Clause 12 (selection rules)
  write the explicit form, which A.3 takes out: "explicit form representations
  are not used". Clause 5 (grouped units) and Clause 13 (repeat rules) have
  implicit forms too, and are out because the lists of A.5 and A.6, which name
  what levels 1 and 2 add, name neither. Clause 14 is arithmetic on durations:
  its dates are in explicit form (A.3), and those lists name none of it. The
  sentence of A.2 above is about ISO 8601-1 and takes none of these out. We do
  not implement them.
- Annex A is *informative* and is the ISO codification of Library of Congress
  EDTF 1.0 (2018-10-04) (Bibliography [4]).

**The authority is ISO 8601-1:2019 and ISO 8601-2:2019 as they stand in
`spec/`, and nothing else:** no amendment, no Library of Congress text and no
other implementation. Where a line of those texts answers a question, it
decides. Where they are silent, a D-decision of §9 decides, and says that it
is a decision.

**"Should" recommends and "shall" requires**, as in every ISO standard. The
parser reads what the standard admits, and the canonical form is the one it
recommends, where it recommends one. There are three cases. 4.7.2 says which
years "should" take the letter prefix: `Y1985` is read, and prints as `1985`
(D1). 8.2.4 says which writing of a qualifier "should" be preferred: every
writing is read, and the preferred one is printed (§4.5). 6.3 c says the two
ends of a range "should be of the same precision": ends of two are read, and no
other form is recommended for them (D27).

Conformance claims are per level, cumulative: L1 ⊃ L0, L2 ⊃ L1 (A.2).

## 2. Level 0 (A.4)

### 2.1 Date (A.4.2)

- `[year]-[month]-[day]` → `1985-04-12` (P1 5.2.2.1 b)
- `[year]-[month]` → `1985-04` (P1 5.2.2.2 a)
- `[year]` → `1985` (P1 5.2.2.2 b)

Rules inherited from Part 1:

- Year: exactly 4 digits `0000`–`9999` at L0; leading zeros mandatory (P1 4.5).
  Year 0000 exists (proleptic; P1 4.3.2).
- Month `01`–`12`; day `01`–`28/29/30/31` per month lengths in P1 4.2.1 Table 1.
- Leap year: divisible by 4 and not a centennial, or divisible by 400 (P1
  3.1.1.21).
- **Day-of-month must be validated against month+year** (`1985-02-30` invalid;
  `2001-02-29` invalid; `2000-02-29` valid).
- No space characters anywhere (P1 3.2.1).

### 2.2 Date and time (A.4.3)

`[date]T[hh]:[mm]:[ss]` with optional shift; date part must be complete (P1
5.4.1):

- `1985-04-12T23:20:30` (local)
- `1985-04-12T23:20:30Z` (UTC)
- `1985-04-12T23:20:30+04:30` / `-05:00` (hours+minutes shift, P1 4.3.13 c)
- `1985-04-12T23:20:30+04` (hour-only shift, P1 4.3.13 b)
- `-1985-04-12T23:20:30` (a negative year, which makes it level 1: A.5.2, D17)

Rules:

- Hour `00`–`23` — **`24:00` is explicitly disallowed** (P1 5.3.2); minute
  `00`–`59`;
  second `00`–`60`, where `60` is a positive leap second (P1 4.3.10) and is
  read only where it can be `23:59:60` in UTC (P1 3.1.1.24, D3).
- Time is always complete hh:mm:ss in the EDTF profile (A.4.3 shows only
  complete
  [timeI]); reduced-precision times (`T23:20`) and decimal fractions are not
  listed
  in Annex A → reject. (LoC EDTF agrees: complete time only.)
- Shift: an hour `00`–`23` and a minute `00`–`59` with a sign, so `-23:59` to
  `+23:59`, and `-23` to `+23` hours-only (P1 4.3.13, 4.3.8, 4.3.9).
- Shift sign: `+` for ahead-of/equal-to UTC, `-` behind (P1 4.3.13), so
  `-00:00` and `-00` are refused (D4).

### 2.3 Time interval (A.4.4)

`start/end` where **both sides are dates only** (no times, no durations):

- `1964/2008`, `2004-06/2006-08`, `2004-02-01/2005-02-08`
- Mixed precision endpoints allowed: `2004-02-01/2005`, `2005/2006-02` (A.4.4
  Examples 4–6; the interval's overall precision is then "undefined").
- Semantics: starts "sometime in" start, ends "sometime in" end.
- The Part 1 allowance to omit higher-order components from the end
  (`2018-01-15/02-20`, P1 5.5.1) is **not** in Annex A → reject (LoC agrees).
- The end must not precede the start when both resolve (P1 3.1.1.8, D18).

## 3. Level 1 (A.5)

### 3.1 Letter-prefixed ("extended") year (A.5.2, 4.7.2)

`Y[-]digits` — `Y170000002`, `Y-170000002`. It is "a substitute for the
[year] time scale component", so it stands wherever a year does: alone, with a
month, a sub-year code and a day after it (`Y12345-04-12`), and with a
qualifier on either side (`?Y17000`, level 2, is `Y17000?`, level 1).

4.7.2 recommends it for a year alone and for years beyond ±9999, and refuses
no other (§1, D1). A year within ±9999 is the year its four digits write, and
prints so: `Y1985` is `1985`, `Y12` is `0012`. A month under a year beyond
±9999 has no other form, and prints as written.

The number is a positive or negative integer, so `Y0` and `Y-0` are refused,
and no zero leads it (D20).

### 3.2 Negative calendar year (A.5.2, 4.4.1.2)

`-1985` (4 digits). `-0000` is not a thing: negative years count *before year
0*,
so the year before `0000` is `-0001` (4.4.1.2 Example 3). Reject `-0000` (D2).
It is the year component, so it stands wherever a four-digit year does, in a
date, an interval and a date and time (D17), and its digits may be unspecified:
`-01XX` is some year from -0199 to -0100 (4.6.3, D21).

### 3.3 Seasons (A.5.3, 4.8.1, 4.8.3 a)

Year + season code in the month slot: `2001-21`. L1 codes are **21–24**
(Spring/Summer/Autumn/Winter, location-independent). Season may not carry a
day component (`2001-21-05` invalid — 4.8.3 applies to year-and-month
expressions only).

### 3.4 Qualification — whole-expression only (A.5.4)

Qualifier symbols (3.2.6): `?` uncertain, `~` approximate, `%` both.
At L1 a single qualifier may appear **only at the rightmost end** of:

- complete date: `1985-04-12?` (8.4.1 a)
- year-month: `1985-04?` (8.4.2 a)
- year: `1985~` (8.4.2 b)
It qualifies the entire expression (8.2.1). By the NOTE of 8.4.2, an
approximate decade is one that might be another decade, and not an interval with
approximate ends. What that says of bounds is D23's.
(Decades/centuries as bare `198`/`19` are NOT EDTF — not listed in Annex A.)

### 3.5 Unspecified digits — restricted right-to-left set (A.5.5)

`X` replaces digits. L1 allows exactly these shapes:

- `1985-04-XX` (day unspecified, 9.2.1.1 a)
- `1985-XX-XX` (month+day unspecified, 9.2.1.1 b)
- `2004-XX` (month unspecified, reduced precision, 9.2.1.2 a)
- `201X`, `20XX` (1 or 2 rightmost year digits, 9.2.1.2 c 1–2)

NOT at L1: `XXXX`, `2XXX`, `XXXX-XX`, `156X-12-25`, `1560-X2`. They are L2
(§4.6); `XXXX` and `2XXX` are 9.2.1.2 c 3–4, which A.5.5 does not list (D5).
Semantics note (9.2.1.2 NOTE): `1985-XX-XX` has *day precision* (some day in
1985);
`1985` has year precision. Different meanings.

### 3.6 Extended intervals (A.5.6, 10.2, 10.3.2)

Interval endpoints gain two special values:

- `..` = **open** (unbounded): `1985-04-12/..`, `../1985-04-12` (10.2 a–b)
- empty = **unknown**: `1985-04/`, `/1985` (10.2 c–d)
- `/..`, `../`, and both-sides cases: `../..` and `/` are not exemplified
  anywhere —
  reject both (D6).
Endpoint dates may carry L1 whole-date qualification: `1984?/2004%`,
`1984-01-02~/2004-06-04`, `1984~/2004-06` (10.3.2), and combine with
open/unknown:
`../1985-04-12?`, `1985-04-12~/` (A.5.6 Examples 8–9, 10.5).

Endpoint dates may carry the L1 unspecified-digit shapes of §3.5 too, since
10.3.2 names 4.6 beside 4.5: `2004-06-XX/2004-07-03`, `201X/2020`, `/20XX`
(D16).

## 4. Level 2 (A.6)

### 4.1 Exponential year (A.6.2, 4.7.3)

`Y[-]significandE[exponent]`: `Y17E7` = 170 000 000; `Y-17E7`. Exponent is a
positive integer power of 10 (4.4.2), so `Y17000E0` is refused, and `Y17E07`
with its leading zero (D20). It is the year component as `Y17000` is:
`Y17E7-04`, `?Y17E7`. Within ±9999 it prints in four digits: `Y1E3` is `1000`.

### 4.2 Significant digits on years (A.6.3, 4.4.3, 4.7.4)

`S[precision]` suffix, three forms:

- `1950S2` — plain 4-digit year: some year 1900–1999, estimated 1950
- `Y171010000S3` — prefixed year: some year 171000000–171999999 (D19)
- `Y3388E2S3` — exponential year: some year 338000–338999, estimated 338800
Precision counts significant digits **from the left** of the resolved value
(4.4.3).
Precision must be ≥1 and ≤ number of digits of the value (D7), with no leading
zero (D20). A four-digit year counts the zeros it writes, so `Y12S1` is
`0012S3`, and both are 0010 to 0019.

A month and a day may follow: `1950S2-04-12` is 12 April of some year from 1900
to 1999. The date needs one valid completion among those years (D11), so
`1950S2-02-29` is valid and `1900S4-02-29` is not.

### 4.3 Extended sub-year groupings (A.6.4, 4.8.1)

Month-slot codes **25–41**: hemispheric seasons 25–32 (N-Spring…S-Winter),
quarters 33–36, quadrimesters 37–39, semestrals 40–41. So at L2 the month slot
accepts 01–12 and 21–41.

### 4.4 Sets (A.6.5, Clause 6)

- `{a,b,…}` = "all members" (6.1); `[a,b,…]` = "one member" (6.2).
- Elements are date and time expressions, and may differ in precision:
  `{1960, 1961-12}`.
- Range notation (6.3): prefix `..1984` (on or before), suffix `1984..` (on or
  after), infix `1670..1673` (all between, inclusive), and any combination of
  the three, separated by commas:
  `..1983-12-31,1984-10-10..1984-11-01,1984-11-05..` (6.3 d).
- What a `..` applies to, the operand of a prefix or a suffix and both ends of
  an infix, is a date or a date and time of day, each as the profile admits it
  on its own: `[1800~..1829~]`, `[198X..1990]`, `[2001-21..2001-23]`,
  `[..1985-04-12T23:20:30]`. The two ends of an infix should share precision,
  and need not: `[1985..1990-05]` (D27). The end is not before the start (D18).
- The three forms stand alone, as A.6.5 Examples 3 to 6 write them, and may be
  elements of a set (6.4). Standing alone they are a **range**, an expression
  of its own: it claims neither every member, as braces do, nor one, as square
  brackets do, and a plain date is never one of its items (D8).
- No spaces after commas (6.1 NOTE).
- What may be an element: a date, a date and time of day or a time interval,
  each as the profile admits it on its own, qualified and unspecified dates
  included (D9). An element that holds a solidus is an interval, so a `..`
  in it belongs to its endpoint (10.6): `[..1985/1990]` holds the interval
  `..1985/1990`. A set is never an element.

### 4.5 Group + individual qualification (A.6.6, 8.2–8.4)

Three placements now:

- **Complete** (L1): trailing `?~%` qualifies everything (8.2.1).
- **Group** (8.2.2): qualifier immediately *right* of a component qualifies that
  component **and everything to its left**: `2004-06~-11` (year+month approx),
  `2004?-06-11` (year only).
- **Individual** (8.2.3): qualifier immediately *left* of a component qualifies
  that component only: `?2004-06-~11` (year uncertain, day approx, month known),
  `2004-%06-11` (month uncertain+approx only).
- Mixing group and individual is legal: `2004-06?-~11` (8.4.6).
- Interval endpoints may carry partial qualification: `2004-06-~01/2004-06-~20`
  (10.3.3), and `..`-prefixed/suffixed endpoints combine with qualifiers:
  `..2004-06-01/2004-06-~20`, `2004-06-01~/2004-06-20..` (10.6) — i.e. at L2 an
  interval endpoint may be "before or on X" / "X or after". A.6.6 Example 6
  prints `..2004-06-01/~2004-06-20`, which is another value (D10).

**Preferred/canonical form (8.2.4).** A writing of a date places at most one of
`?`, `~` and `%` in each position the three placements give, and a component
carries all that the qualifiers over it say. The parser reads every writing.
The canonical form is the one that is first, among those that mean the same, by
these, in order:

1. the fewest qualification characters;
2. then the fewest individual qualifiers;
3. then the fewest group qualifiers;
4. then the fewest properties said over all its characters, `%` counting two, so
   that no character repeats what another says.

No two writings of one meaning tie. A `Y` year has one position, on its right.

| Year, month, day carry | Canonical |
| --- | --- |
| `%`, `~`, `~` | `2004?-06-11~` |
| `%`, `~`, none | `2004?-06~-11` |
| `?`, none, `~` | `2004?-06-~11` |
| `%`, `%`, `?` | `2004-06~-11?` |
| `%`, `?`, `%` | `2004~-06-~11?` |
| none, `%`, `%` | `2004-%06-%11` |

### 4.6 Unspecified digit anywhere (A.6.7, 9.2.2, 4.6.3)

`X` may replace **any** digit in year, month, or day: `156X-12-25`,
`15XX-12-25`,
`XXXX-12-XX`, `1XXX-XX`, `1XXX-12`, `1XX3`, `1560-XX-25`, `1560-X2` (= Feb or
Dec —
partially-specified components constrain the value set, 9.2.2 Example 6).
A partially specified date needs at least one valid completion: `1985-0X-31` is
valid and `1985-02-3X` is not (D11).

## 5. What is NOT EDTF (reject list)

Basic format `19850412`; ordinal dates `1985-102`; week dates `1985-W15`;
durations `P1Y2M`; recurring intervals `R12/…`; explicit-form designators
`Y/M/D/K/O/J/C/B` as component suffixes (`1985Y4M12D`, `12YB`); decade `198` and
century `19` as bare forms; grouped units `G…U`; selections `L…N`; repeat rules
`F…`; date arithmetic `+ - ×`; expanded `±YYYYYY` years (P1 5.2.2.3 — EDTF uses
`Y`-prefix instead); reduced-precision or fractional times; interval end
higher-order-component elision (`2018-01-15/02-20`); negative
week/day-of-month/day-of-year; `X*` (explicit-form-only construct, 4.6.2).

## 6. Semantics the API must expose (not just valid/invalid)

- **Precision** of every expression (year / month / season / day / datetime;
  intervals may have mixed or undefined precision, A.4.4 Ex. 4–5).
- **Qualification flags** per component (uncertain / approximate / both),
  derived
  from complete/group/individual placement.
- **Unspecified masks** per component (which digits are X).
- **Interval endpoint kinds**: date | open (`..`) | unknown (empty).
- **Set semantics**: all-members vs one-member; a range that stands alone
  states neither. Range notation expands only for enumeration purposes
  (6.3–6.4).
- For range queries (`edtf_min`/`edtf_max` style): every expression denotes a
  time
  interval on the axis (a year = its whole year, `1985-XX-XX` = the year's days,
  `195X` = 1950–1959, `2001-21` = somewhere in 2001 — a season is a division of
  its calendar year, and which days it has depends on location and custom,
  3.1.3.1, D12).

## 7. Validation rules checklist (drawn from both parts)

1. Extended-format separators exactly `-` between date components, `:` in time,
   `T` before time, `/` between interval endpoints (P1 3.2.6).
2. Fixed widths at L0/L1: year 4 (unless `Y`-prefixed or negative-4), month 2,
   day 2, hh/mm/ss 2 each; leading zeros required (P1 4.5).
3. Month/day range + calendar validity incl. leap rule (P1 4.2.1, 3.1.1.21).
4. Season codes 21–24 (L1) / 21–41 (L2) valid only in the month slot with no
day.
5. Hour ≤ 23 (never 24), minute ≤ 59, second ≤ 60, and 60 with a time shift
   only at 23:59 UTC (D3);
   a time shift's hour ≤ 23 and minute ≤ 59 (P1 4.3.13), never a negative
   zero (D4).
6. Qualifiers only `?` `~` `%`; at L1 trailing only; at L2 per 8.2 placements;
   at most one qualifier per position.
7. `X` placement per level (L1 restricted shapes; L2 anywhere in date
components;
   never in time-of-day components at any level — 9.3 is explicit-form-only and
   not in Annex A).
8. Interval endpoints: L0 plain dates; L1 + qualified dates, dates with an L1
   `X` shape, `..`, empty; L2 + partially qualified dates, `X` anywhere,
   `..`-bounded endpoints (10.6).
9. `Y`-prefix with any year but zero (D1); after the `Y`, the `E` and the `S`,
   a positive integer without leading zeros (D20). A month and a day may
   follow a year of any form.
10. Sets non-empty, comma-separated, no spaces, `..` per 6.3, before, after or
    between dates and dates with a time of day, never intervals, and the two
    in order (D27, D18); braces balanced.
    A range that stands alone: the same, with no braces, and every item one of
    the three forms of 6.3 (D8).
11. Reject whitespace anywhere in any expression.
12. Letters (`T` `Z` `X` `Y` `E` `S`) are upper case only (D32).

## 8. Level classification

There are two levels, and each is asked for by its own name:

- **The level of a text** is the highest level Annex A gives among the features
  the text uses, as written. `edtf_core::level` answers it, and so do the
  CLI's `level` and `validate`, the wasm `level` and Postgres's `edtf_level`.
  A system that supports that level (A.2) reads the text.
- **The level of a value** is the level of its canonical form. `Edtf::level`
  answers it, and so does the `level` of a summary, which the CLI's `info` and
  the wasm `parse` print beside that form.

The level of a text is never below that of its value. They differ in two places.
A text writes as group or individual qualification (8.4.4, 8.4.5: L2 by A.6.6)
what complete qualification (8.4.1, 8.4.2: L1 by A.5.4) can say: `?1985`,
`?1985-?04-?12` and `2015-02?-?28` are level 2 as texts and level 1 as values.
Or it writes with a `Y` (L1 by A.5.2), or a `Y` and an `E` (L2 by A.6.2), a year
that four digits can (D1): `Y1985` is level 1 and `Y1E3` level 2 as texts, and
both are level 0 as values. A text in canonical form has one level.

The features of each level:

- L0: plain date / date-time / plain-date interval.
- L1: `Y`-year, negative year, season 21–24, trailing qualifier, restricted `X`
  shapes, `..`/empty interval ends, whole-endpoint interval qualification,
  restricted `X` shapes in an interval endpoint.
- L2: exponential year, `S` significant digits, codes 25–41, sets, ranges that
  stand alone, group or individual qualifiers, `X` anywhere, partially
  qualified/`..`-bounded interval endpoints.
- An interval is at the highest level among its parts, and nothing more (D16).

## 9. Decisions

Where the ISO text is ambiguous or silent, these are the canonical behaviors
of this implementation. The tests in `crates/edtf-core/tests/` enforce them.

Every entry has the same three parts. **Decided** is what this implementation
does, or did while the decision stood. **Standard** is the line it rests on, by
its clause, or the statement that the texts are silent. **State** is "stands",
or "withdrawn, by" and the clause that answers in its place. What was rejected,
and how other implementations differ, follows where it is known.

- **D1 — a letter-prefixed year within ±9999, `Y1985`:**
  - **Decided:** to refuse it, and by D31 a month after one, reading the
    "should" of 4.7.2 as a requirement on the Library of Congress's wording.
  - **Standard:** a "should" recommends (§1). 4.7.2 admits the form, and says
    that the one of ISO 8601-1 "should be used" instead. So `Y1985` is the
    value `1985` and prints as it, and a year in any form is the year of a
    date: 4.7.2 defines "a substitute for the [year] time scale component", and
    4.7.3 and 4.7.4 each a year component. A month, a sub-year code and a day
    may follow it, a qualifier stands on either side of it (4.5, 8.4.5), and
    such a date is an interval's end, a range's end, a member of a set and the
    date of a date and time. `negi` is a positive or negative integer, so `Y0`
    is refused.
  - **State:** withdrawn, by 4.7.2 (#635).
  - **Rejected:** a value of its own for `Y1985`, which would make two texts of
    one year unequal; and no qualifier to the left, because 8.3.2 a writes
    `[YYYY]`, which is the component 4.7.2 substitutes for.
- **D2 — `-0000`:**
  - **Decided:** it is refused. The year before `0000` is `-0001`.
  - **Standard:** 4.4.1.2: a negative value is "the number of years prior to
    year zero (0)", and Example 3 gives `-0001` as the year "immediately
    preceding year zero". So `-0000` is not year zero by another name, and the
    texts give it no meaning of its own.
  - **State:** stands.
- **D3 — leap second `:60`:**
  - **Decided:** it is read only where it can be the last second of a day of
    UTC. With `Z` that is only `23:59:60Z`; with a numeric shift, only where the
    hour and minute less the shift are 23:59, counted round the day
    (`19:59:60-04:00`, `05:29:60+05:30`, `00:59:60+01`, and not
    `12:00:60+01:00`); and with no shift, any hour and minute, since the text
    does not say how far its time scale is from UTC (P1 5.3.1.1). The date is
    not checked.
  - **Standard:** P1 4.3.10 admits `60` as the last second of a clock minute
    "with a leap second", and P1 3.1.1.24, note 2, puts that second after
    `23:59:59Z`. Note 2 fixes the time of day, and says of the day only what is
    normal and what may be necessary.
  - **State:** stands.
  - **Interop:** edtf.js rejects `:60` outright; recorded as a documented
    divergence in the interop corpus.
  - **Rejected:** any minute, as first decided (#645; it reads a second the
    standard says cannot occur); never (4.3.10 admits it); the list of leap
    seconds that have occurred (not in the standard, and it grows, so a later
    date could not be judged); the four dates of note 2 (they describe
    practice); refusing `60` with no shift (every local minute is 23:59 UTC
    under some shift).
- **D4 — a negative shift of zero, `-00` and `-00:00`:**
  - **Decided:** it is refused.
  - **Standard:** P1 4.3.13: a shift "shall be expressed as positive" when it is
    ahead of or equal to UTC, and a shift of zero is equal to it.
  - **State:** stands.
- **D5 — the level of `XXXX` and `2XXX`:**
  - **Decided:** both are read, at level 2 and not at level 1.
  - **Standard:** A.5.5 lists 9.2.1.2 c 1 and c 2, "one or two rightmost
    calendar year digits unspecified", so three (c 3, `2XXX`) and four (c 4,
    `XXXX`) are not level 1. No entry of Annex A names c 3 or c 4. A.6.7 lists
    9.2.2, "unspecified digit anywhere in time scale component", at level 2.
    9.2.2 prints `1XXX` and adopts 4.6.3, by which an entire component is
    unspecified when the character "replaces every digit of that component":
    that is `XXXX`.
  - **State:** stands.
  - **Interop:** edtf.js classifies `XXXX`, `XXXX-XX` and `XXXX-XX-XX` at L1;
    the corpus records its claims as `their_level` and asserts ours.
- **D6 — intervals with no dated end, `../..`, `/`, `../` and `/..`:**
  - **Decided:** all four are refused. An interval needs at least one dated
    end.
  - **Standard:** 10.2 a to d each write a date, `[intexpr]`, on one side of the
    solidus. The clause is there so "that the start or end date is unknown or
    open", and the texts are silent on both being so, and print no example of
    it.
  - **State:** stands.
  - **Interop:** edtf.js accepts `/` and `../..`; must-rejects in the interop
    corpus.
- **D7 — how many digits can be significant, `1950S5` and `1950S0`:**
  - **Decided:** at least one, and no more than the value has digits:
    1 ≤ S ≤ digits(value). The years of a negative year stop at -0001, as they
    do for unspecified digits (D21): `-0050S2` is -0099 to -0001, and `0050S2`
    0000 to 0099.
  - **Standard:** 4.4.3 counts "the number of significant digits counting from
    the leftmost end of [value]" and writes the count as `[i]`, "a positive
    integer" (3.2.5), so it is at least one. The texts are silent on a count
    above the digits there are. 4.4.3 gives the value as `[negi]`, and 4.4.1.2
    makes a negative year a number of years prior to year zero, so year zero is
    none of its years.
  - **State:** stands.
- **D8 — range notation with no bracket around it:**
  - **Decided:** to require braces around `..1984`, `1984..`, `1670..1673` and a
    list of them, and to call the examples of A.6.5 shorthand, because the
    Library of Congress page shows braces.
  - **Standard:** 6.3 a, b and c each define a representation with no bracket in
    it, 6.3 d is any combination of those three, and A.6.5 lists 6.3 as a
    level 2 feature beside 6.1 and 6.2, with four examples written bare. 6.4
    then says that the expansion of 6.3 can be applied to the sets of 6.1 and
    6.2: that is a further step, not the only place for it. So:
    - a range is one or more items separated by commas, each `..date`, `date..`
      or `a..b`. A plain date is never an item, since 6.3 d combines the three
      forms and nothing else: `1984,1985` and `1984,1985..1990` are refused;
    - a text that holds a solidus is an interval, and its `..` is its end's
      (10.6): `..1985/1990`;
    - its items are what they are in a set (D18, D25, D27, D29), and it
      is at level 2;
    - its canonical form is its items as written. No bracket is added:
      `[..1984]` would add the one-member claim of 6.2 to a text that makes
      none.
  - **State:** withdrawn, by 6.3 (#625).
- **D9 — set element types:**
  - **Decided:** to hold a set's members to dates, since Annex A's examples show
    no other, and to settle the rest by the LoC tests.
  - **Standard:** 6.1 and 6.2, level 2 by A.6.5, take `[expr]`, which 3.2.2
    defines as any date and time expression, and 8601-1 3.1.3.1 defines that as
    one indicating a time, a time interval or a recurring time interval. 6.6
    Example 3, 12.11.3 Example 2 and 13.6.1 write sets of intervals, and 5.4.2
    Example 8 and 12.11.2 Example 2 sets of dates with a time. So a member is a
    date, a date and time of day (A.4.3) or a time interval (A.4.4), in any form
    of levels 0 to 2. A recurring interval is not in the profile, and a set is
    none of the expressions 3.1.3.1 names, so sets do not nest. What a `..`
    applies to is D27's.
  - **State:** withdrawn, by 6.1 and 6.2 (#626).
- **D10 — A.6.6 Example 6, `..2004-06-01/~2004-06-20`:**
  - **Decided:** the example is read as it is written: its end is 20 June of an
    approximate 2004. Its text and its gloss disagree, and the texts do not say
    which was meant. The gloss is the meaning of `..2004-06-01/2004-06-~20`,
    whose day is approximate. Both texts are read, and they are two values.
  - **Standard:** 8.2.3: an individual qualifier stands "immediately to the left
    of the time scale component" it applies to, and the component to the right
    of this `~` is the year, as 8.3.2 a gives `?1985` as "the calendar year 1985
    is uncertain". The gloss, "ending approximately the 20th", is that of 10.6
    Example 1, `..2004-06-01/2004-06-~20`, and 10.6 is the clause A.6.6 cites
    for the example.
  - **State:** stands.
  - **Rejected:** naming the gloss as the misprint. The gloss is 10.6's own, and
    the string is the part that differs from the clause the example cites;
    neither can be proved from the texts.
- **D11 — unspecified digits that no date completes, `1985-02-3X`:**
  - **Decided:** a date with unspecified digits needs at least one valid
    completion. `1985-0X-31` has five (X is 1, 3, 5, 7 or 8) and is read;
    `1985-02-3X` has none and is refused.
  - **Standard:** the texts are silent on a mask with no completion. 9.2.2
    Example 6 reads `1560-X2` as "either February or December", so a mask stands
    for the values that exist and not for every digit.
  - **State:** stands.
- **D12 — a season is bounded by its year, the other groupings by their
  months:**
  - **Decided:** a season, codes 21 to 32, runs from the first day of the
    calendar year it divides to the last, so `2001-21` and `2001-28` are each
    2001-01-01 to 2001-12-31. Codes 33 to 41 have the months the standard gives
    them. It follows that no relation of a season to a date in its year is
    definite (D23), and that `2012-23/2012-21` is in order while
    `2013-21/2012-23` is not (D18).
  - **Standard:** 3.1.3.1 defines a season as one of four intervals a calendar
    year is divided into, and notes that one date "may represent different
    seasons depending on local customs or location". 4.8.1 lists 21 to 24 as
    independent of location, and gives 25 to 32 a hemisphere and no months. So
    the year is the one bound that is false nowhere. Of 33 to 41, 4.8.1 states
    the lengths, 5.3 Example 4 makes `2018-34` the second three-month period of
    2018, and 5.4.1 Example 6 makes `2018-40` the interval
    `2018-01-01/2018-06-30`.
  - **State:** stands.
  - **Rejected:** months of the northern hemisphere for every season, as first
    decided (#636; they put a southern record in the wrong half of its year and
    stated relations as definite that were false); months by hemisphere for 25
    to 32, since the standard names neither the meteorological nor the
    astronomical reckoning; a winter that runs into the next year, which is no
    division of one calendar year and is written as an interval; an option that
    names the hemisphere, since a bound is a property of the text; and an
    unknown bound, since the year is known.
- **D13 — years beyond 4 digits without `Y`:**
  - **Decided:** `12345` and `-12345` are refused.
  - **Standard:** a year without the letter is `[YYYY]`, four digits (P1 4.3.2),
    and the negative year is that component with a sign (4.4.1.2 a). P1 4.4
    allows more digits by mutual agreement only, which no text of the profile
    states; 4.7.2 gives the longer year a form "not requiring mutual consent".
  - **State:** stands.
- **D14 — masked months match calendar months only:**
  - **Decided:** the months of an `X`-masked month are drawn from 01 to 12, and
    the sub-year codes 21 to 41 must be written out. So `2X` as a month is
    invalid: no calendar month matches.
  - **Standard:** 9.2.2 Example 6 reads `1560-X2` as "either February or
    December", and not as code 22 or 32. The texts are silent on a sub-year code
    with an unspecified digit.
  - **State:** stands.
- **D15 — time-shift bound:**
  - **Decided:** to limit a shift to ±14:00, from the test rows of another
    engine, on the ground that ISO gives no bound.
  - **Standard:** ISO 8601-1 gives one: a shift is an hour and a minute with a
    sign (P1 4.3.13), the hour `00`–`23` (P1 4.3.8) and the minute `00`–`59` (P1
    4.3.9), so it runs from `-23:59` to `+23:59`.
  - **State:** withdrawn, by P1 4.3.13 (#627).
  - **Interop:** edtf.js bounds shifts to the real-world range [-12:00, +14:00];
    `-12:01`, `-13:00`, `-14:00`, `+14:01` and `+15` are documented divergences
    in the interop corpus.
  - **Rejected:** ±14:00 as the real-world range (which offsets are in use is a
    fact about today's time zones); no bound, as in the explicit form's `Z28H`
    (7.4 Example 3), which the profile does not use (A.3).
- **D16 — the level of unspecified digits in an interval's end:**
  - **Decided:** level 2. It saw that 10.4 is listed in neither A.5 nor A.6 and
    took the level from LoC EDTF.
  - **Standard:** A.5.6 lists 10.3.2 at L1, and 10.3.2 reads "The start and end
    dates can be used in conjunction with usage specified in 4.5 and 4.6", where
    4.6 is unspecified digits. So an interval is at the highest level among its
    parts: each end's own level as a date, L1 for an open or unknown end (10.2),
    L2 for a `..`-bounded end (10.6). `2004-06-XX/2004-07-03`, `201X/2020`,
    `1985-XX-XX/..` and `/20XX` are L1, their masks being shapes of A.5.5;
    `1XX3/2020`, `156X-12-25/1570`, `XXXX/1990` and `../198X-01-02~` are L2,
    because a 9.2.2 shape is L2 wherever it stands (A.6.7).
  - **State:** withdrawn, by 10.3.2 (#628).
- **D17 — a negative year is the year component:**
  - **Decided:** every rule of a four-digit year is a negative year's rule,
    wherever the year stands: in a date (`-1985-04-12`), an interval
    (`-2005/-1999-02`) and a date and time (`-1985-04-12T23:20:30`, A.4.3 with
    A.5.2), and with unspecified digits (D21). It is a level 1 feature, and a
    value that holds one has the level of its parts, 1 at the least.
  - **Standard:** 4.4.1.2 a defines it as the year component itself,
    `year(m) = [!]["-"][year]`. The texts print no example with a month after a
    negative year.
  - **State:** stands.
  - **Interop:** python-edtf accepts `-2005/-1999-02`, a negative year and month
    as an interval's end; edtf.js has no test either way, and the Library of
    Congress page shows a negative year alone.
- **D18 — intervals and ranges must be ordered:**
  - **Decided:** an interval or an `a..b` range whose end cannot possibly reach
    its start, so that the start's earliest completion is later than the end's
    latest, is invalid (`2004/2003`, `{1672..1670}`, `[1990..198X]`). Overlap
    suffices: `2004-06/2004` and `198X/1985` are valid. Bounds are days (D23),
    so two dates with a time on one day are in order, whatever the times.
  - **Standard:** P1 3.1.1.8 makes a duration a "non-negative quantity of time
    equal to the difference between the final and initial instants" of a time
    interval, so an end before the start is no time interval, in any form. P1
    5.5 has no line on the order of the two ends. 7.14.2 Example 2 says the same
    of the explicit form, "an invalid expression" where the end "would be
    earlier than the start date". 6.3 c, "all elements between two date and time
    expressions, inclusive", says nothing of a reversed `a..b`, and this
    decision gives it the same rule.
  - **State:** stands.
- **D19 — `Y171010000S3`, printed at A.6.3 Example 2 and at 4.7.4 Example 2:**
  - **Decided:** the example is an erratum in both places. `Y171010000S3` is
    some year from 171000000 to 171999999.
  - **Standard:** 4.4.3 counts significant digits "from the leftmost end of
    [value]", and its own Example 2 makes `3141592653S4` "a value between
    3141000000 and 3141999999". A.6.3 Example 2 and 4.7.4 Example 2 both print
    "some year between 171010000 and 171010999", which is six significant digits
    and contradicts it.
  - **State:** stands.
  - **Interop:** python-edtf's expected range for `Y171010000S3` is 171000000 to
    171999999, and so is the Library of Congress's.
- **D20 — no leading zeros after `Y`, `E` or `S`:**
  - **Decided:** `Y018470`, `Y08470847E1`, `Y17E07` and `1950S02` are invalid,
    and so is `Y17000E0`.
  - **Standard:** an exponent is "a positive integer" (4.4.2) and a count of
    significant digits is `[i]` (4.4.3), so neither is zero. 4.3.2 allows zeros
    before `[i]` "in the explicit forms of time scale components", which the
    profile does not use (A.3). Leading zeros are mandatory padding for
    four-digit years (P1 4.5) but carry no information after `Y`, and they
    would part the digits written from the digits of the value, which are what
    significant digits count (4.4.3): `Y08470847E1S9` writes nine digits before
    the `S`, and its value without the zero, `Y8470847E1S9`, has only eight.
  - **State:** stands.
- **D21 — unspecified digits in a negative year:**
  - **Decided:** to refuse `-01XX`, because no example shows one and a
    completion of `-000X` could be `-0000`.
  - **Standard:** three clauses answer it: 4.6.3 lets the unspecified character
    replace "any digit in a time scale component", 9.2.2 (A.6.7) adopts 4.6.3
    for calendar dates, and 4.4.1.2 a defines the negative year as the year
    component (D17). A mask's completions are the years its digits admit, and
    `-0000` is none of them (D2), as an invalid day is none (D11): `-000X` is
    -0009 to -0001, and `-XXXX` is -9999 to -0001. The level is that of the
    parts: the sign is level 1 and the digits' shape is level 1 (A.5.5) or
    level 2 (A.6.7) as without it, so `-01XX` and `-201X` are level 1, and
    `-1XX3`, `-XXXX` and `-01XX-12-25` level 2.
  - **State:** withdrawn, by 4.6.3 (#631).
- **D22 — seasons are ordinary year-month expressions wherever a date may
  appear:**
  - **Decided:** a year with a sub-year code is qualified as a year and month is
    (`2001-33?`, 8.4.2), is an interval's end (`2012-21/2012-22`, 10.2) and
    combines with a masked year (`20XX-41`), at the level its parts imply.
  - **Standard:** the codes occupy the month slot (4.8.1). The texts are silent
    on these combinations: they neither exemplify nor forbid one.
  - **State:** stands.
  - **Interop:** edtf.js gates them all behind its non-standard "level 3"
    (rejecting them at spec levels); documented divergences in the interop
    corpus.
- **D23 — temporal relations use possible-completions semantics over bounds
  regions:**
  - **Decided:** `relation(a, b)` treats each expression as denoting some
    nonempty day-interval lying within its `bounds()` region: the "sometime
    during" reading, consistent with how masks bound to their completions
    (D11) and how D18 orders intervals. The six coarsened Allen relations
    (before / after / overlaps / contains / within / equal) are exhaustive and
    mutually exclusive over concrete day-intervals; each is reported as
    impossible / possible (some completion pair) / definite (every completion
    pair), so a lone possible relation is automatically definite. It follows
    that:
    - (a) qualification never moves bounds, so `1985?` relates
      exactly as `1985`;
    - (b) only before, after and equal can ever be definite, because any region
      wider than one day admits single-day completions, so containment and
      overlap can never be forced. `1985` against `1985-06` is
      possibly-contains, not definitely (the "sometime during" and "throughout"
      conflation, resolved in favor of never over-asserting);
    - (c) the link between an interval's two ends is coarsened away: `2004/2005`
      against `2004-06` reports possibly-before although every true completion
      straddles June 2004;
    - (d) unknown bounds are possible-everything and never definite, even where
      the other end could in principle constrain them (`1985/` against
      `../1980`);
    - (e) bounds are day-granular, so same-day datetimes are definitely equal.
  - **Standard:** the texts are silent: they define no relation between two
    expressions, and no bounds of a qualified one. The reading is the one A.4.4
    Example 1 gives `1964/2008`, "beginning sometime in 1964 and ending sometime
    in 2008". The NOTE of 8.4.2 says that an approximate decade might be another
    decade, and does not mean an interval with approximate ends. That rules out
    reading `~` as blurred edges; to keep the bounds as written is this
    decision.
  - **State:** stands. `tests/relation.rs` (pinned table) enforces it, and the
    rules in `src/properties.rs` (converse symmetry, soundness, D18 agreement,
    and qualification never moving bounds), driven by proptest and the fuzz
    targets alike.
- **D24 — enumeration domain (`values()`):**
  - **Decided:** `values()` enumerates the three value sets the standard
    constructs, and nothing else: range expansion (which ranges, D27),
    unspecified-digit completions and significant-digit year sweeps. Every other
    date expression is a singleton yielding itself verbatim, and so is a date
    and time whose year carries no significant digits (D26), in a set as alone.
    Intervals are never enumerable: an interval denotes one continuous extent,
    and `bounds()` serves who asks for it. A set with an interval member (D9) is
    `Unenumerable::Interval` for the same reason; where it holds an open-sided
    element (D25) or a range that does not expand (D27) too, the first of them
    in written order names the refusal.
  - **Standard:** 6.3 c and 6.4 construct the expansion of a range, 9.2.2 reads
    `1560-X2` as "either February or December", and 4.4.3 gives the values of a
    count of significant digits. Clause 10 is silent on the values of an
    interval: "the days inside it" would be invented semantics, of the kind of
    Clause 14, which is not in the profile (§1).
  - **State:** stands.
  - **Interop:** edtf.js iterates intervals at the lower bound's precision and
    yields the upper bound verbatim (a precision-inhomogeneous sequence), and
    steps masks as opaque blocks (`201X` → `202X`); both recorded as
    edtf.js-isms, not adopted.
- **D25 — unbounded set elements are not enumerable:**
  - **Decided:** a set, or a range that stands alone, containing `..1984` or
    `1984..` is `Unenumerable::UnboundedSetElement`. There is no ad-hoc infinite
    iteration on the bounded side, whatever the `..` applies to.
  - **Standard:** 6.3 calls only the infix form c an "expansion"; a and b are
    "indication" of on-or-before and on-or-after, and 6.4 Example 2 leaves
    `1760-12..` unexpanded ("or a later calendar month").
  - **State:** stands.
- **D26 — masks and S-years enumerate ascending at their own precision:**
  - **Decided:** `156X` yields 1560..=1569; `1985-0X-31` yields the five 31-day
    months among 01–09 (only valid completions, D11); `XXXX-XX-XX` streams every
    day of the years 0000 to 9999 lazily; `1950S2` yields 1900..=1999, and
    `1950S2-02-29` the leap days of those years. A date and time yields its time
    on each value of its date. Masked months draw from 01–12 (D14). A masked
    negative year ascends too, so its magnitudes fall: `-01XX` yields -0199 to
    -0100, and `-000X` and `-0009S3` end at -0001, since `-0000` is no year
    (D2).
  - **Standard:** which values there are is 9.2.2's for a mask and 4.4.3's for
    significant digits (D19). The texts are silent on the order they come in.
  - **State:** stands.
  - **Interop:** edtf.js's issue #19 loses the sign when it steps `-22XX`.
- **D27 — what a range applies to, and which ranges expand:** whether a range is
  EDTF and what it expands to are two questions, and the standard answers the
  first.
  - **Decided:** the validity, the bounds and the expansion of a range, by these
    rules.
    - **Validity.** Each operand, both ends of `a..b` among them, is a date or a
      date and time of day, in any form the profile admits on its own:
      qualified, with unspecified or significant digits, a sub-year code,
      negative or `Y`-prefixed. `[1985..1990-05]` is EDTF.
    - **An interval is not an operand**, so `1985/1990..2000` is no range.
    - **Order** is D18's rule, by days.
    - **Bounds** run from the earliest day of the start to the latest day of the
      end: `[198X..1990]` is 1980-01-01 to 1990-12-31.
    - **Expansion.** `values()` expands `a..b` when both ends are dates,
      unmasked, unqualified, not a sub-year code, without significant digits,
      and of one precision: those of 6.3 Examples 7 and 8 and 6.4 Example 1. A
      negative or `Y`-prefixed year is one such value, with a next one. Any
      other range is `Unenumerable::RangeWithoutValues`, and so is the
      expression that holds it.
    - **A qualifier on an end is that end's,** as on an interval's end (10.3.2).
      Nothing reads it as spread over what lies between.
  - **Standard:** 6.3 writes its three forms `[".."][expr]`, `[expr][".."]` and
    `[expr1][".."][expr2]`, and 3.2.2 defines `expr` as "any date and time
    expression". The two ends "should be of the same precision", which
    recommends and does not require. 10.6 gives a `..` beside an interval's
    endpoint a meaning of its own. The texts are silent on an expansion between
    two value sets, two precisions or two times of day, on a successor of a
    season (edtf.js invents cyclic season arithmetic behind its non-standard
    level 3, cf. D22) and on a spread of an end's qualifier, and none is
    invented.
  - **State:** stands.
  - **Rejected:** refusing what has no defined expansion, which this decision
    first did (#634): it answered a question of meaning by a verdict on
    validity, and read "should" as a requirement; spreading an end's qualifier
    to every value, or giving it to one; an expansion across seasons or
    precisions; an interval as an operand.
- **D28 — qualifiers copy through enumeration unchanged:**
  - **Decided:** expansion fills masked digits and sweeps significant-digit
    years while copying every component qualifier verbatim onto each yielded
    value: `156X~` yields `1560~` … `1569~` (under one-member semantics each
    candidate genuinely is approximate), and singleton elements pass through as
    pure identity. Stripping would destroy information the input carries. A
    range with a qualified end has no values to copy it to (D27).
  - **Standard:** the texts are silent on the qualifier of an enumerated value,
    and on the values of a qualified expression. That a qualifier leaves them as
    they are is D23's rule for bounds, applied to values.
  - **State:** stands.
- **D29 — enumeration order is written element order, ascending within each
  element, no cross-element dedup:**
  - **Decided:** a set yields its elements as written. A value written twice is
    yielded twice; within a single element values are strictly increasing and
    pairwise distinct. `[…]` one-member sets enumerate identically to `{…}`: the
    members are the candidates, and the set kind states which apply, not what
    they are.
  - **Standard:** 6.1 gives sets "no specified order", so written order is the
    only choice that invents nothing; 6.4 Example 1 expands elementwise.
  - **State:** stands.
- **D30 — one supported year range, enforced at construction:**
  - **Decided:** a year has at most 18 digits,
    `|year| ≤ 999 999 999 999 999 999`, whichever way it is spelled. `Y…`
    computes the year's value once for both forms (written out, or
    `significand × 10^exponent`) and refuses anything past the line with "year
    out of supported range": a written-out run too wide for `i64`, an exponent
    too wide for `u32` and a product past the limit are the same error (`Y1E18`,
    `Y1000000000000000000`, `Y1E19`, `Y1E100001`).
    - There is no separate exponent cap: two limits on one quantity let values
      through that the model could not hold, and "cannot compute" then travelled
      through the library disguised as "unknown". `Y1E30/1985` passed D18 though
      it ends before it starts, and `Y1E30` related to 1985 as
      possibly-everything.
    - Why 18 digits and not `i64::MAX`: with at most 18 digits a
      significant-digit sweep tops out at `10^18 − 1` (`Y9E17S1` →
      900000000000000000–999999999999999999), so every year that parses can be
      bounded, compared, ordered (D18) and enumerated, and its Julian Day Number
      fits `i128`; at `i64::MAX`, `Y9E18S1` would still sweep past it.
    - A value's bound is `Unknown` only on the side of an interval whose
      endpoint there is unknown, or of a set that holds such an interval (D9),
      whatever its other members are: `{1985/,2000}` has no known latest day. A
      date, a datetime or a range never has an unknown bound (asserted by the
      property tests and the fuzz targets). The line is the `Year` constructor's
      as well as the parser's (D31), so no value holds a year past it, and
      bounds, relations, D18 and enumeration keep no fallback for one.
  - **Standard:** the texts are silent: ISO 8601-2 sets no upper limit on a
    year. Every implementation has one, and this is where this one's single line
    is.
  - **State:** stands.
  - **Rejected:** a `Bound` variant for "beyond computable" (keeps unorderable
    years, so D18 and relations would need big-number comparison);
    arbitrary-precision years (`no_std`, zero dependencies, and a proleptic day
    at 10^30 years means nothing); and keeping the exponent cap as a second
    rule.
- **D31 — validity is a property of the value:**
  - **Decided:** a value that exists is valid. Every model type with a rule
    keeps its state private and is built only through a constructor that checks
    the rule and returns a `ValueError` naming it; the parser reads text and
    calls the same constructors, adding only the offset, so each rule's message
    is written once. A type whose every field combination is valid (`Qualifier`,
    `ParseError`, `Bounds`, the plain enums) keeps public fields, and `YearKind`
    is a description `Year::new` checks, not a value. The rules sit with the
    type that holds every field they read:
    - a year: digits 0–9, any of which may be unspecified, with a minus
      sign or without, and never `-0000`; a `Y` year is within D30's range,
      its significand and its exponent not zero, and one within ±9999 is built
      as the four-digit year it is (D1), so that a `Y` year in the model lies
      beyond; significant digits are 1–4 on a four-digit year and at most the
      digits of the value on a `Y` year (D20), and never on a masked one;
    - a date: its year takes any form; the month is 01–12 or a sub-year code
      21–41, a masked month matches a calendar month (D14); a day needs a month,
      never sits under a sub-year code, and has at least one valid calendar
      completion (D11);
    - a time and its shift: hour 00–23, minute 00–59, second 00–60, and 60
      under a shift only at 23:59 UTC (D3); a shift within ±23:59, an
      hours-only shift a whole number of hours;
    - a date-time: its date is complete, unqualified and without unspecified
      digits (A.4.3), its year in any form (D1, D17);
    - an interval: `date..` only at the end and `..date` only at the start
      (10.6), one end dated (D6), the end not before the start (D18);
    - a set: at least one element; a range that stands alone: at least one
      item, each of the three forms of 6.3 (D8); what a `..` applies to, in
      either: a date or a date and time, never an interval (D27), and the two of
      `a..b` in order (D18);
    - a bound day (`BoundDate`): a real proleptic-Gregorian day, so its
      field order and its Julian Day Number order agree;
    - a Julian day (`JulianDate`, in `edtf-calendars`): a real
      proleptic-Julian day, since a calendar date is first a particular
      calendar day (ISO 8601-1 3.1.2.7). Its constructor returns that
      crate's `CalendarError::InvalidDate`, and its conversions check
      nothing again;
    - under the optional `serde` feature an `Edtf` serialises as its canonical
      text and deserialises by parsing it: the string is the standard's own
      interchange form, so stored data survives any refactor of the model. A
      `JulianDate` likewise serialises as the text it prints (`1700-02-29`) and
      deserialises by reading that text, all three parts, through its
      constructor. No other model type deserialises, and no error type has
      `serde` at all. `Bound::Unknown` means an unknown interval end and nothing
      else.
  - **Standard:** the texts define representations and are silent on how a
    program holds a value. Each rule above rests on the clause or the decision
    it names.
  - **State:** stands.
  - **Rejected:** validating on deserialise only (leaves the Rust path as
    programmer error); total methods with a fallback for each impossible case
    (an invalid value would answer plausibly and wrongly, and every future
    method would have to remember); field-by-field serde behind `try_from`
    mirror types (publishes the internal structure as a wire format); a
    `deserialize` fuzz target (with serde as the string it is what `roundtrip`
    already searches, and the `constructors_build_only_valid_values` property
    covers the constructors).
- **D32 — EDTF letters are upper case only:**
  - **Decided:** `T`, `Z`, `X`, `Y`, `E` and `S` are written in upper case, and
    their lower-case forms are refused: `198x`, `y17e7`, `1950s2` and
    `1985-04-12t23:20:30z` are not EDTF. The normaliser reads lower case as
    prose input (N18, `docs/normalize-notes.md`); the core parser does not.
  - **Standard:** the texts are silent: neither ISO 8601-1 nor ISO 8601-2 (2019)
    gives a lower-case form of any of them.
  - **State:** stands. `tests/spec.rs` (the four rows above) enforces it, and
    the `letters_are_upper_case_only` property, which lowers each letter of
    every generated and fuzzed value in turn.

## 10. Test-suite sources

1. **ISO 8601's own examples**, `tests/fixtures/iso/examples.json`: every
   example of Annex A and of each clause it cites, with its clause, its level
   and the rule that must read it, and the examples the profile leaves out,
   each with the ground it is refused on. Those that are EDTF are seeds of the
   fuzz corpus.
2. **The reference reader**, `crates/edtf-oracle`: Annex A as a grammar, one
   rule for each clause or D-decision, in a crate with no dependency, so it
   cannot call the parser. It reads a text and gives its level, and writes
   texts from the same rules. `crates/edtf-core/tests/iso.rs` and the
   `roundtrip` fuzz target compare the parser with it, on whether a text is
   EDTF and at what level.
3. Every example on the LoC EDTF specification page
   (loc.gov/standards/datetime), transcribed verbatim into
   `tests/fixtures/loc/loc-edtf-examples.json` and enforced by
   `crates/edtf-core/tests/loc.rs` — the interop cross-check against the
   original the ISO profile codifies. ISO Annex A wins on disagreement.
4. Adversarial negatives from §5's reject list and every D-decision.
5. The test suites of the reference implementations the ecosystem runs —
   edtf.js (test/parser.js and companions) and python-edtf
   (tests/test_parser.py) — harvested verbatim into
   `tests/fixtures/interop/reference-impl-corpus.json` and enforced by
   `crates/edtf-core/tests/interop.rs`. Four buckets: shared accepts (with
   ISO-derived levels), shared rejects, implementation-isms (must-reject),
   and documented divergences where we accept with ISO backing (D3,
   D22, and P1 4.3.13 for a time shift). ISO Annex A wins every disagreement.

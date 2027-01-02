# edtf-normalize — decisions and scope

The authority document for `crates/edtf-normalize` (issue #20): a bounded,
deterministic pattern grammar over date prose. Companion to
`docs/spec-notes.md`, which governs what valid EDTF *is*; this document
governs how prose becomes EDTF. Every judgement call below has a numbered
**N-decision** id; `Note` values returned by the crate cite these ids, test
files reference them in doc comments, and the oracle fixture
(`tests/fixtures/natlang/python-edtf-natlang.json`) cites them per entry.
Disagree with one? Each is a single table row or match arm — file an issue
against the N-number.

## 1. Scope and architecture

- The grammar is **whole-input**: the entire (noise-stripped) input must match
  one pattern. There is no substring extraction (N11) — pulling dates out of
  running prose is the job of the caller (a human, or an LLM triage step for
  bulk imports whose no-match rows escalate to a human).
- Text is cut into tokens once, before any arm of the grammar runs.
  `lexer.rs` is the one source of boundaries: it holds the character
  repertoire (section 2), reads the language's words and suffixes from its
  table and asks core what one date is (N4). A token carries its kind, its
  text as typed and its folded text, and the arms in `engine.rs` read tokens
  only. A range separator is a token of its own, so a range is never cut
  inside a date or a suffixed number.
- Values are built through `edtf-core`'s validating constructors (D31) and
  rendered by core's canonical `Display`. A constructor's refusal is the
  calendar check: a February 31, a February 29 a stated year lacks, or a
  span that ends before it starts becomes an impossible reading, and the
  whole input fails closed (N14). A value core built is valid EDTF at a
  known level, so nothing is re-parsed.
- The return type is honest: `Normalized { edtf, value, notes }`,
  `Ambiguous { interpretations }`, or `NoMatch { reason }`. Nothing ever
  guesses silently; every non-obvious mapping carries a `Note` citing its
  N-decision, and `NoMatchReason` discriminates out-of-grammar (N11),
  explicitly-undated (N12), impossible-date (N14) and too-many-readings
  (N19) failures so a bulk-import triage step can route them differently.
- What a surface prints for an outcome is defined once, by
  `Outcome::summary()`: the wasm `normalize` and `edtf normalize` both
  serialise it.
- Pattern tables are per-language (`Language::English`, `Language::Russian`).
  The grammar in `engine.rs` is language-neutral; a locale is one `Lang`
  const in `tables.rs` (word tables, era phrases, modifier phrases, range
  words, numeric-order convention). Contributions add tables, not code.
- Already-valid EDTF passes through untouched (canonicalized only, noted) —
  with one deliberate exception, N13.

## 2. The character repertoire

One table, `class` in `lexer.rs`, says what each character is. A character
it does not name is a letter of a word.

| Character | Read as |
| --- | --- |
| `0` to `9`, full-width `０` to `９` (U+FF10 to U+FF19) | a digit |
| `-` (U+002D), `‐` (U+2010), `−` (U+2212), `‑` (U+2011), `﹣` (U+FE63), `－` (U+FF0D) | the hyphen |
| `‒` (U+2012), `–` (U+2013), `—` (U+2014), `―` (U+2015) | a typographic dash: a range sign, a word of its own (N4) |
| Unicode white space, the non-breaking space included | a space: separates words |
| `,` | a comma: separates words, as a space does, and parts the items of a list where the text does not read without that (N14); between a number's groups of three digits it is the number's ("170,000,000", N3); inside a set or a range (`..1850,1863..`) it is EDTF's own (N18) |
| `;` | a semicolon: parts the items of a list, and nothing reads across it (N14) |
| `/` | the solidus of a numeric date (N5) or an interval; between two other items, a range sign and an "or" (N4) |
| `.` | the separator of a numeric date (N5); else noise at the end of a word ("jan.") and anywhere in an era phrase ("b.c.") |
| `:` | the separator of a time of day (N21); else noise at the end of a leading word ("circa: 1920") |
| `'`, `’` (U+2019) | the apostrophe of a decade ("'80s", "1980's") |
| `?`, `~`, `%` | a qualification symbol (N10) |
| `(`, `)` | the brackets of one qualification symbol, "(?)" (N10); else letters |

The table is ISO's repertoire, extended by Unicode's own equivalences. ISO
8601-1 §3.2.1 names the hyphen and the minus as date characters and maps
both onto the hyphen-minus: U+2010, U+2212 and U+002D. Unicode gives U+2011,
U+FE63 and U+FF0D a compatibility mapping to the hyphen or the hyphen-minus,
and the full-width digits one to the ASCII digits. ISO 8601-1 §3.2.6 lists
every separator, and no typographic dash is among them. The digits of any
other script are letters here, because neither language writes dates with
them.

Letters are compared in lower case. Text is given to core as typed, its
hyphens and digits in ASCII, then with its letters folded (N18), and then, where
it is a year with a hyphen for each unknown digit, as that year (N2).

## 3. Decisions

- **N1 — parts of a century:** ISO 8601-2 is silent on prose; python-edtf
  silently *discards* these modifiers ("1857-mid 1860s" → `1857/186X` in its
  own tests). We map standalone part-of-century phrases to spans of years:
  for the century starting `s` (N2),
  **early** = `s..s+29`, **mid** = `s+30..s+69`, **late** = `s+70..s+99`,
  **first half** = `s..s+49`, **second half** = `s+50..s+99`, and the
  **quarters** = `s..s+24`, `s+25..s+49`, `s+50..s+74` and `s+75..s+99`.
  The English wordings (#684): "beginning of" and "start of" are early,
  "middle of" is mid and "end of" is late; a half and a quarter take their
  ordinal in words or in digits ("1st half of", "3rd quarter of"), and "last
  quarter" is the fourth. "of" and "the" may be left out. The phrase
  names one year somewhere in the span, so the output is ISO's one-of set
  over a range (ISO 8601-2 6.2, 6.3 c), not a period: "early 19th century"
  → `[1800..1829]` (`CenturyPart`). An interval `1800/1829` would say
  something began sometime in 1800 and ended sometime in 1829 (A.4.4); the
  repository already reads "19th century" as "some year during" (`18XX`,
  9.2.2), and a part reads the same way. Thirds, halves and quarters each
  partition the century exactly (property-tested). BC centuries take their
  parts chronologically: "late 2nd century BC" → `[-0129..-0100]`. Scope
  limits, each recorded with `Note::ModifierDropped`: on **decades** ("early
  1930s") and **months** ("early June 1940", "first half of June 1940" →
  `1940-06`) the part word is dropped, and on **years** a third is ("early
  1850", "mid-1850" → `1850`) — a third of a decade in years, of a year in
  months or any part of a month in days would be a precision the prose does
  not state. A half or a quarter of a year is not dropped, since ISO 8601-2
  4.8.1 names each exactly: "the first half of 1939" is `1939-40` and "fourth
  quarter of 1940" is `1940-36` (N7). A day, a season (N7) and a period have
  no part, so "early 12 June 1940" and "early spring 1940" are refused. And
  inside **range endpoints** ("конец XIX - начало XX века") a
  century modifier collapses to the whole century, because a range end is
  a "sometime in" date (A.4.4) and a part's edge would state a year the
  prose never gave. **A shortened text reads as its spelled-out form reads**:
  "late 19th to early 20th century" is what "late 19th century to early 20th
  century" is, `18XX/19XX`, and "early to mid 19th century" is `18XX/18XX`
  (N2 says which word is whose). Over a shorter period the first part word
  takes all that follows the second: "mid to late 1850s" is "mid 1850s to late
  1850s", `185X/185X`, and "early or mid June 1940" is `1940-06`. Where the
  last item of a list is a range, its start says what the part is of: "early or
  mid 19th to 20th century" is `[1800..1829,18XX/19XX]`. An ordinal and a decade
  take their century from that start too. Recorded so it is not re-proposed: a
  part kept as an interval's end (`1870/1929`) says that the period began in
  1870. A **qualified part keeps its part**: it is the same set with the
  qualifier on both ends of the range, by N10's rule that a qualifier scoping
  the whole phrase goes to every dated end. "circa early 19th century" →
  `[1800~..1829~]`, "early 19th century?" → `[1800?..1829?]`, and before year
  zero "circa early 2nd century BC" → `[-0199~..-0170~]`. The 1st century BC,
  which N2 writes as a set, takes one the same way: "circa 1st century BC" →
  `[-0099~..0000~]`. A whole century that has a mask keeps it, qualified or not
  (`18XX~`). Recorded so it is not re-proposed: the century's mask for a
  qualified part is true and says less than the prose; an interval
  (`1800~/1829~`) states a period that began and ended, where the prose names
  one year in the part; and the qualifier on one end, or after the set, is no
  form of this, since a set carries no qualifier and a phrase's goes on every
  dated end (N10); a third of a year as four months ("early 1850" as
  `[1850-01..1850-04]`) is refused as a third of a decade is; and "turn of the
  20th century" is refused, since no span is written down for it.

- **N2 — century arithmetic:** the *n*th century runs
  `(n-1)·100 ..= (n-1)·100+99`. ISO 8601-1 3.1.2.23 defines a century as
  beginning with a year divisible by 100 and gives the 19th century as 1800
  through 1899, so it masks as `(n-1)XX`, which says exactly that: "19th
  century" → `18XX`, "1st century" → `00XX` (years 0 to 99). **BC
  centuries are counted from 1 BC backwards**, as ISO 8601-2 4.4.1.8 does:
  the *n*th is the years `-(n·100-1)` to `-((n-1)·100)`, as its `-12C` is
  the years -1299 to -1200. **From the 2nd back each is a mask too**,
  `-(n-1)XX` (4.6.3 with 4.4.1.2): "2nd century BC" → `-01XX`, "13th
  century BC" → `-12XX`, carrying `CenturyMask` and N3's
  `AstronomicalYear`. It takes a qualifier ("circa 2nd century BC" →
  `-01XX~`) and stands as a range endpoint ("5th century BC to 3rd century
  BC" → `-04XX/-02XX`), as a century after year zero does. **The 1st is the
  one-of set of its years** (6.2, 6.3 c), `[-0099..0000]`, carrying
  `BcCentury`: it holds the year `0000` and ninety-nine negative years, and
  no mask covers both, since `-00XX` is -0099 to -0001. A qualifier goes on
  both ends of its range (N1), and a set is no endpoint (N18), so "2nd
  century BC to 1st century BC" is refused. python-edtf writes
  `-01XX` for the 2nd century BC too. Recorded so it is not re-proposed:
  every BC century as a set would be one form, kept by writing at level 2
  what a mask says at level 1;
  `-00XX` for the 1st leaves out the year 1 BC; and ISO's century form
  (`-01`, 4.4.1.8) is not in Annex A.
  In English the word is "century", "centuries", "cent" or "c", with a full stop
  or without: "19th cent." is `18XX`, as "19th c." is.
  **The word "century" after the last ordinal is the word of every earlier
  ordinal that lacks it**, in an "or" list as in a range, with or without a
  part before each: "19th-20th century" is `18XX/19XX`, "19th or 20th
  century" is `[18XX,19XX]`, and "5th or 4th century BC", with N20,
  `[-04XX,-03XX]`. A year is no ordinal and keeps its own reading ("1850 or
  19th century" is `[1850,18XX]`). **One text reads one written form one
  way**, as it does a numeric order (N5): Russian writes a decade suffix after
  a decade ("80-е", "80-х") and after an ordinal ("10-е века"). Where the
  last item's number has one, every earlier item whose number has one is read
  as the last is, and takes what follows it. The case does not count, since no
  agreement is checked (N4): "с … по …" takes two. So "10-е или 11-е века" is
  `[09XX,10XX]`, "10-е - 11-е века" and "с 10-х по 11-е века" are
  `09XX/10XX`, and the century of a decade is shared by the same rule (N6).
  Where the last item's number has no decade suffix, an earlier decade keeps
  its readings: "80-е или XIX век" and "80-е или 19-й век" are `[188X,18XX]`
  or `[198X,18XX]`. A part alone, beside an
  ordinal that has a part, takes the ordinal too: "early or mid 19th
  century" is `[1800..1829,1830..1869]`. So does one that leaves the end of
  its name to the other: in "first or second half of the 19th century"
  "first" is the first half, `[1800..1849,1850..1899]`, and no 1st century.
  Recorded so it is not re-proposed: "19th-20th century" as one year
  somewhere in the two centuries; "to" and a dash write a span and "or" writes
  one of its alternatives, and each is read as written; the suffix compared
  by its letters, which case changes within one form; a number with a
  decade's suffix as an ordinal wherever a century word ends the list ("80-е
  или XIX век" as `[79XX,18XX]`), where nothing in the text says the two are
  one form; both readings for "10-е или 11-е века", whose decades make the
  range an impossible date, which would refuse it (N14); and N6 left to decide
  the earlier item, which gives "the 1810s or the 11th century" for two
  centuries.
  **A decade, a century and a millennium are also named by their first and
  last years**: "the decade 1900 to 1909" is `190X`, "the century 1900 to
  1999" is `19XX` and "the millennium 1000 to 1999" is `1XXX`. The first
  decade of a century needs such words, since "the 1900s" is the century too
  (N6) and no other phrase says which is meant; the century and the millennium
  are written the same way. The name says that the two numbers are years, so
  they have any number of digits up to four ("the decade 980 to 989" is
  `098X`, "the century 0 to 99" is `00XX`), and any range sign stands between
  them ("the decade 1900-1909"). The first is a multiple of ten, a hundred or
  a thousand, and the second ends the run: any other pair ("the decade 1900
  to 1910", "the century 1950 to 2049") is refused, and so is one before year
  zero, whose masks count the other way. Recorded so it is not re-proposed:
  "the decade of the 1900s" does not say which ten years; and "1900 to 1909"
  alone is an interval, which begins in one year and ends in the other, where
  `190X` is one year of the ten.
  **A hyphen for each digit that is not known writes the same mask**, as a
  library catalogue does (#683). A year of four places, digits first and hyphens
  after, is the year with those digits unspecified: "18--" is `18XX`, "185-" is
  `185X` and "1---" is `1XXX`. It has one to three hyphens, each any hyphen of
  the repertoire (section 2); a dash is not one, so "18––" is refused. It is a
  year wherever `18XX` is read as one: with a qualifier ("18--?" is `18XX?`,
  "circa 18--" is `18XX~`), as an end of a range ("18-- to 1900" is `18XX/1900`,
  "185--1860" is `185X/1860`) and as an alternative ("18-- or 19--" is
  `[18XX,19XX]`). The text is not EDTF, so a solidus after it is N4's:
  "18--/19--" is `18XX/19XX` or `[18XX,19XX]`. **Three digits and one hyphen are
  also that year left open** (N8), and each reading is reported (N14), the mask
  first: "185-" is `185X` or `0185/..`. A qualifier lands in each as it does
  without the other: "circa 185-" is `185X~` or `0185~/..`. In a longer text
  only the reading that reads there is left: "185- to 1900" is `185X/1900` and
  "before 185-" is `[..1849]`, while both are an alternative, so "185- or 1860"
  is `[185X,1860]` or `[0185/..,1860]`. One text reads this form one way too, so
  "185- or 186-" is `[185X,186X]` or `[0185/..,0186/..]`, and "185-, 186- or
  1900" likewise: no reading has one year with an unknown digit and the other
  left open. **It reads where the year with an `X`
  reads, and nowhere else**: beside a month, a day, a season or an era that year
  is refused, so "June 18--" and "spring 18--" are, and with three digits the
  open reading is not reported alone, since the other has no form (N14): "June
  185-", "12 June 185-" and "spring 185-" are refused. Where a number follows
  the hyphen, spaced or not, the hyphen is a range sign: "185-190" and "185-
  190" are `0185/0190`. Four digits and a sign are not this form: "1900-" is an
  open date (N8) and "1900-05" a month. Recorded so it is not re-proposed: a
  hyphen for a digit anywhere in the year ("1-85"), since the convention writes
  the known digits first; and the square brackets a catalogue puts round a
  supplied date ("[18--]"), since `[` and `]` are EDTF's set.

- **N3 — an era belongs to the year, and BC years are astronomical:**
  EDTF/ISO 8601-2 uses astronomical numbering: year 0 exists and is 1 BC.
  Year *b* BC = `-(b-1)`: "500 BC" → `-0499`, "64 BCE" → `-0063`, each noted
  `AstronomicalYear`. **An era is read with the year wherever the year stands
  in a date of any precision**: "June 500 BC" → `-0499-06`, "15 March 44 BC" →
  `-0043-03-15`, "spring 500 BC" → `-0499-21`, "15 марта 44 г. до н. э." →
  `-0043-03-15`. A date that its year opens takes it beside the year or at its
  end: "500 BC June" and "500 June BC" are `-0499-06`, and "500 BC June 12" and
  "500 June 12 BC" are `-0499-06-12`. Year markers may sit
  between the year and the era ("44 г. до н. э.", the standard Russian
  textbook form). Every rule of a date holds: the calendar check ("30 February
  44 BC" is an impossible date), a qualifier ("circa June 500 BC" →
  `-0499-06~`), year inheritance (N16: "June-July 500 BC" →
  `-0499-06/-0499-07`), and before and after (N8: "before June 500 BC" →
  `[..-0499-05]`).
  **A number of any width is a year when an era is written beside it**, as in
  "44 BC", up to the last year core holds (D30). Beyond ±9999 it takes the `Y`
  form (ISO 8601-2 4.7.2): 10000 BC is `-9999`, "20000 BC" is `Y-19999`, "June
  20000 BC" is `Y-19999-06` and "100000 AD" is `Y100000`. Without an era a
  two-digit year stays refused ("12 January 85", N5), since its century is
  unknown, and in "12 January BC" the number is a day. In an all-numeric date
  the era comes last and the year is the field it is without one (N5),
  "1985/03/15 BC" → `-1984-03-15`, but the last of three fields is a year of
  any width: "15/03/44 BC" → `-0043-03-15`. **Two numbers joined by a solidus
  or a hyphen keep N5's rule, with an era or without: the year has four
  digits.** Two that N5 does not read are a range where a hyphen joins them
  ("44-3 BC"), a range or an "or" list where a solidus does ("10/9 BC", N4),
  and an era after the end of a range or a list is every item's
  (N20).
  **An era may stand before the year where the language writes it so**; each
  row of the table says whether its phrase may. In English the rows for AD
  (`ad`, `a d`, `anno domini`) may: "AD 500" and "A.D. 500" are `0500`, and
  "March 15, AD 44" is `0044-03-15`. It stands directly before a year that is
  a word of its own, so "AD 12 January 500" and "AD 12/04/1985" are refused.
  The BC, BCE and CE rows and every Russian row stand after only.
  The lexer makes a year and the era beside it one token, with the language's
  table, so every arm that reads a year reads its era and none has a rule for
  one. An era after a century is N2's. The calendar of a day before 1582 is
  not decided here: whether prose is Old Style is the question of #411, and no
  day is converted, before year one or after it.
  Recorded so it is not re-proposed: "BC" before the year is not written so,
  and a row that allowed it would read a typing slip as a date; an era arm
  beside each date arm would leave the next date form without one.
  **Without an era, a number of three or four digits is a year, whatever its
  value**, and year 0 is one: "June 0000" is `0000-06`, "1 June 0000" is
  `0000-06-01`, and "000" is `0000`, as "012" is `0012`. A number of one or two
  digits is none ("June 0", "the year 00"). An era has no year 0, so "0 BC",
  "June 0000 BC" and "AD 0" are refused, and core has no year -0000, so year 0
  takes no sign (N4). Recorded so it is not re-proposed: four digits alone for
  year 0, which would refuse one value of three digits and read every other.
  **Without an era, a number of more than four digits is a year after the word
  for one**: "the year 170000000" is `Y170000000`. A shorter number after the
  word reads as it does without it ("the year 1985" is `1985`). A range of
  years says so too: "some year from 12000 to 13000" is `[Y12000..Y13000]`
  (N8). **A comma may
  stand between the groups of three digits of a number**, in a language that
  writes it so: "the year 170,000,000" is `Y170000000`, and beside an era
  "1,000,000 BC" is `Y-999999`, "the year 170,000,000 BC" is `Y-169999999` and
  "12,500-10,000 BC" is `Y-12499/-9999` (N20). It stands between all the groups
  or none, so "the year 17,00" and "the year 1000,000" are refused, and a
  number so written is no year where nothing says that it is ("170,000,000").
  After a month that has no day, one comma separates a day and a year, as in
  "June 12, 500 BC": "June 12,500 BC" is `-0499-06-12`, while "12 June 1,500
  BC" is `-1499-06-12`.
  python-edtf applies the offset to centuries but *not* to years (its tests
  demand `c64 BCE` → `-0064~` yet `2nd century bc` → `-01XX` = −199..−100) —
  the internal inconsistency is recorded as an ism and its year outputs are
  not adopted.

- **N4 — elided end years** (amended, #671): in a range of years an end of one
  or two digits takes the start's leading digits: "1914-18" → `1914/1918`,
  "1851-52" → `1851/1852`, "1904–5" → `1904/1905`. The start is one year: a
  masked one ("195X - 60") or one with fewer significant digits than its
  digits ("1950S2 - 60") names several, so nothing can be elided after it,
  while "1950S4 - 60" is `1950S4/1960`. Each reading of a start with several
  takes the end ("1/2/1914 - 18" is `1914-02-01/1918` or `1914-01-02/1918`),
  since each states that one year. The year it makes must come after the
  start; otherwise no range reading exists ("1909–1", "1914-13"). One end is
  of the next century: 00 after a year that ends in 99 is the next year, up to
  9999, which is how a season, a school year or a financial year is written,
  so "1999–00" is `1999/2000`. No other is, so "1998–02" and "1985–03" are
  refused. An end of 1 to 12 is a month too, and one of 21 to 41 a sub-year
  code (N13) — and these limits apply identically to the spaced and range-word
  forms ("1914 - 21", "from 1914 to 21"), so spacing cannot smuggle a reading
  past them. **After a month or a day only an end from 13 on is a year**, and none
  after a day that its month's name stands before ("1910 January 12-13", N5): "24
  February 1941-42" is `1941-02-24/1942`, while "1911-04 - 12", "24 February
  1710–11" and "June 1911–12" are refused, because a number up to 12 after a
  month may be a day, and a double year on a date is Old Style dating, which
  is the question of #411. A season has no days, so "winter 1911–12" reads
  (N17). A **BC start refuses elision entirely** ("500 BC to 18" → `NoMatch`):
  no deterministic reading exists — the CE reading, the BC-ordinal reading,
  and truncating century arithmetic all disagree — so per the contract the
  normalizer refuses rather than fabricates. One implementation reads every
  form: the unspaced token, the spaced hyphen and the range words all go
  through the same endpoint pairing, so they cannot disagree. A range may
  start and end in the same year (`1914-1914` → `1914/1914`); only a reversed
  range is refused. Core's rule says which range is reversed, by the days each
  side can be (D18), and the normaliser has none of its own: "from 1950 to
  1940" is refused as an impossible date (N14), and "from 1950S2 to 1940" is
  `1950S2/1940`, since the start may be 1900. Year 0 is 1 BC, so it refuses
  elision too.
  **A solidus between two items that are not one date is a range sign and an
  "or"**, and both readings are reported (N14), the range first. ISO 8601-1
  3.2.6 makes it the sign that separates the start and the end of an interval,
  and prose writes it for "or" as often: "1939/40" is `1939/1940` or
  `[1939,1940]`, "June/July 1940" is `1940-06/1940-07` or `[1940-06,1940-07]`,
  "19th/20th century" is `18XX/19XX` or `[18XX,19XX]`, "10/9 BC" is
  `-0009/-0008` or `[-0009,-0008]`, and "12/13 January 1940" is
  `1940-01-12/1940-01-13` or `[1940-01-12,1940-01-13]` (N16). Each goes
  through the pairing its sign goes through, so a qualifier, a year, an era
  and the word "century" hold as they do in a hyphen range and in an "or"
  list; and where either has no reading the text is refused (N14). Under a
  before/after phrase each is what its sign gives there, so the phrase of an
  "or" is that of the alternative it stands beside: "no later than 1911/12" is
  `[..1911-12]`, `[..1912]` or `[..1911,1912]`, the last as "no later than
  1911 or 1912" is. Text that is EDTF as it stands is that alone
  ("1939/1945"), and so is an all-numeric date (N5). No shortened end follows
  a month or a day across a solidus ("June 1940/41"), and a number after a
  date that states its year is no day there, since it may be the second year
  of an Old Style date ("February 5, 1710/11").
  A month in digits is one case of a wider rule: **a date is one unit**. In
  ISO 8601 extended format the hyphen separates a date's own components
  (ISO 8601-1 §3.2.6), so a hyphen inside a run that core reads as one
  date with a month, season or sub-year code — masked digits and a
  leading minus included — is never a range separator: "1985-04-1990" →
  `1985-04/1990`, "1000-01-01-1000" → `1000-01-01/1000`,
  "1985-04-12–1986" → `1985-04-12/1986`. The unit is the longest such
  run from a token start or from just after a candidate hyphen, ending
  at a hyphen, a space or the end; core is the authority on what one
  date is, so the normaliser keeps no copy of the date grammar. An era after
  a sub-year code is the one exception ("1985-30 BC", N20). A bare
  year is not a unit, and a colliding sub-year token (N13) is not one
  either, since its hyphen is the very question N13 answers. Nor does a
  unit end at a hyphen that opens one of the language's number suffixes
  (any `ordinal_suffixes` or `decade_suffixes` entry starting with `-`,
  read from the tables): that hyphen is part of the number's token, so
  "1000-11-й век" is `1000/10XX`, not the month `1000-11`. Nor at one that
  stands for an unknown digit of a year (N2): "1018-10--" is `1018/10XX`, not
  the month `1018-10`, and no range is cut there. A word of the
  tables is read for its value, and neither its agreement with its
  neighbours nor an ordinal suffix against its number is checked:
  "12 августе 1985" is `1985-08-12`, and "19nd century" and "19-я век" are
  `18XX`. Cyrillic х is Roman ten as well as the suffix `-х` (N15), so
  "5-х век" is refused and not read as the 5th to the 10th century; a range
  with a separator of its own still reads ("5 - х век" → `04XX/09XX`). A hyphen
  inside a word of the tables ("twenty-first") is part of that word. Every
  other hyphen is a token of its own, and each is a candidate; one that
  reads is the answer, and several that read give every split's readings,
  left to right (N14). The lexer finds units, suffixes and separators in
  one pass over the text as typed, before any arm runs, so a unit beside a
  separator reads as it does alone (N18): "XXXX-01-1985" reads exactly as
  "XXXX-01 - 1985", notes included. ISO's `--`
  interval separator is not adopted ("by mutual agreement" only, and
  EDTF does not use it): "1985-04-12--1986" is refused.
  **A hyphen that touches a year of four digits is a candidate sign of it**,
  wherever a year is read: ISO 8601-2 4.4.1.2 writes a year before year zero
  with a minus sign. With a month, a day or a season to its left it is a
  candidate separator as well, and each reading that reads is reported
  (N14), the sign's first: "January -0500" and "January-0500" are `-0500-01`
  or `0500-01/0500`, "12 January -0500" is `-0500-01-12` or
  `0500-01-12/0500`, and "spring -0500" and "spring-0500" are `-0500-21` or
  `0500-21/0500`. Where either dies at the calendar check the input is
  refused ("30 February -0500"). After a comma it is no separator (N14):
  "January 12, -0500" is `-0500-01-12`. With nothing to its left, or a word of the
  tables, it is the sign alone, and the text reads as it does with the year
  unsigned, that year negative: "-0500 June" is `-0500-06`, "before -0500
  June" is `[..-0500-05]`, and "-1985/4" and "-1985-4" are `-1985-04`. The
  sign's reading is reported alone only where the hyphen is written as a
  sign, with a space or nothing to its left: "June-July -0500" is
  `-0500-06/-0500-07`, and "an unknown month in -0500" is `-0500-XX`. A
  hyphen that touches what stands on both sides is
  written as a joiner, and where it joins nothing the input is refused:
  "June-July-1940". A hyphen with a space after it is a separator alone,
  since a sign is not written apart from its number: "January - 0500" is
  `0500-01/0500`. Core has no year -0000, so "January -0000" is the range. An
  era says which side of year one its year is on, so that year takes no sign
  (N3): "-0500 BC" is refused, and "January -0500 BC" is the range
  `-0499-01/-0499`. Recorded so it is not re-proposed: the sign alone wherever
  the hyphen touches the year would misread a range, since "January-0500" and
  "June-July 1940" are one shape; the range alone drops a character the
  standard gives a meaning to; the sign's reading reported wherever it is the
  only one would make "June-July-1940" two months of the year -1940 with no
  second reading and no note; and the minus sign U+2212 as a sign only would
  make a reading depend on which of two lookalikes was typed (ISO 8601-1 3.2.1
  maps it onto the hyphen).
  **An end that is said to be unknown is left empty** (ISO 8601-2 10.2 c, d):
  "from 1985, end unknown" is `1985/` and "to 1985, start unknown" is
  `/1985`. The known end is any date that may end an interval, its own
  qualifier on it ("from circa 1985, end unknown" → `1985~/`), and the whole
  is an interval wherever one may stand (N14). An unknown end is not an open
  one: "since 1985" is `1985/..` (N8). English alone has the words.
  Recorded so it is not re-proposed: words for `..` beside an interval's end
  that differ from "since" and "until" are not in English.
  Each hyphen of the repertoire (section 2) reads exactly as U+002D does,
  inside a date and between two: "1985‐04" → `1985-04`, "−1000" →
  `-1000`, "January −0500" → both readings of "January -0500". A
  typographic dash is no ISO character, so it is a range sign and never
  part of a date: "1000–12 january 1914" → `1000/1914-01-12`.
  The rule that decides every case: **a typographic dash gives exactly
  what the spaced hyphen " - " gives in its place.** So "1914–18" is
  `1914/1918`, and "1914–21" keeps both readings N13 gives "1914 - 21". A
  dash is refused as a date's own separator ("1985–04", "1985–04–12"), as
  a minus ("–1000"), as a joiner ("9–1989", "mid–1930s") and before a
  Russian number suffix ("1980–е"); "1930–1940-е", whose suffix has its
  own hyphen, is `1930/194X`. Nor does a dash make a suffix of the letter
  after it: "5–х век" is the range `04XX/09XX`, as "5 - х век" is. After
  a month it is a separator alone: "January –0500" is `0500-01/0500`.
  Recorded so it is not re-proposed: an en dash read as a hyphen when the
  result parses would make a character's meaning depend on what follows
  it, and would report as valid EDTF an input that was not; "1985–04" read
  as April with a note would pick between that and a range.
  Recorded for the same reason (#671): the range alone where a month also
  reads, since "1911/12" is written for December 1911 too; "1911-12" with two
  readings, since it is how ISO writes a year and month, and every such date
  from 1900 to 1911 and 2000 to 2011 would come back ambiguous; a year counted
  across two as the set alone or the interval alone, or a solidus as the range
  alone, since it is written for a span and for "one of the two"; "1999–00"
  refused, since the next year is the one span it can mean; every two-digit
  end that is not later read in the next century ("1914-13" as `1914/2013`),
  since nothing there says that the end is a shortened year, and every
  sub-year code typed after a later year would have two readings; an end that
  opens with 0 read so ("1998–02" as `1998/2002`), since after a solidus the 0
  is how a month is padded, and "1985/03" and "2008/07" would each gain a span
  of years; and an end up to 12 after a month or a day, which would be one
  confident answer to a text with two readings.

- **N5 — all-numeric dates:** "12/04/1985" is DD/MM or MM/DD; without context
  the order is *unknowable* and the result is `Ambiguous` with both readings
  — never python-edtf's silent `dayfirst=False` guess.

  **One text has one numeric order:** one writer writes one order in one
  line, so every all-numeric date in a text is read day first, or every one
  month first. Resolution, in precedence order, each with its own note on
  each date: a field > 12 in any one of them proves the order of all, so
  "12/04/1985 - 15/04/1985" is `1985-04-12/1985-04-15`;
  `Options::numeric_order` (the form's locale) resolves it; the *language's*
  convention resolves it (Russian `12.04.1985` is day-first by national
  convention). Where nothing does, the readings are the two orders, each
  applied to every date: "5/1/1972 or 6/2/1980" is
  `[1972-01-05,1980-02-06]` or `[1972-05-01,1980-06-02]`, and
  "5/1/1972 - 6/2/1972" is `1972-01-05/1972-02-06` or
  `1972-05-01/1972-06-02`. Two dates that prove opposite orders
  ("13/04/1985 - 04/13/1985") refuse the text as an impossible date (N14).
  Equal fields make a date's own order irrelevant, and year-first
  (`1985/04/12`) is inherently unambiguous: such a date has no order to
  settle, and proves none for the others. Recorded so it is not
  re-proposed: each date with an order of its own multiplies the readings
  by mixtures nobody writes, and refuses a text whose mixture is reversed;
  and a proved order used only to drop the mixtures that die leaves two
  orders in those that live.

  A month and a day are one or two digits, in every order and beside a
  month's name: ISO 8601-1 4.3.5 writes the day of the month as "a two-digit
  ordinal number", and one digit is read because prose writes it ("1985-4-1"
  is `1985-04-01`). A field of three digits or more is neither, whatever its
  value, so "1985/04/0012" and "1985/0004/12" are refused. After a year and
  month it can be the end year of a range (N4): "0001-04-0012" is
  `0001-04/0012`, and "1985-04-0012", a reversed range, is refused as
  "1985-04 - 0012" is. Bare two-digit years ("12/04/85", "90") are not
  adopted without an era (N3): the century is unknowable. A month number and
  a four-digit year joined by a hyphen read as they do with a solidus, in
  either order: "9-1989", "09-1989" and "1989-9" are `1989-09`, as "9/1989"
  is. ISO 8601 writes the year first with a two-digit month, so these are
  prose, not ISO. With the year first the month may be a shortened end year
  too (N4), and then both are reported, the month first (N13): "1914-9" is
  `1914-09` or `1914/1919`, and "1911/12" is `1911-12`, `1911/1912` or
  `[1911,1912]`. Where no later year can be meant it is the month alone:
  "1989-9", "1999/12" and "1985/03". A first field over 12 ("13-1989") or a two-digit
  year ("9-89") is refused.

  **Between a day and a month's name English may write "of"**, a row of the
  language's table: "12th of April 1985", "the 12th of April 1985" and "12 of
  April 1985" are `1985-04-12`. It reads in every form the day before its
  month does: "12th of April" is `XXXX-04-12` (N9), and "12th of April to 15th
  of May 1985" is `1985-04-12/1985-05-15` (N16). **Between a month's name and
  its year it stands too**: "June of 1940" is `1940-06`, and "12 June of 1940"
  and "12th of June of 1940" are `1940-06-12`. It stands nowhere else in a
  date of a month: "April 12 of 1985" and "April of 12" are refused.

  **The day may stand after a year and a month's name**: "1940 January 12" is
  `1940-01-12`, as "1940 January" is `1940-01`. A number after that day is
  another day of the month and no shortened year (N4, N16): "1910 January
  12-13" is `1910-01-12/1910-01-13`, and "1910 January 12-45" is refused.
  Before the month's name a day after its year is refused ("1940 12 January").

- **N6 — decades:** "1980s"/"1980-е" → `198X`. Two forms are inherently
  ambiguous and reported as such: "**1900s**" is the 1900–1909 decade
  (`190X`) *or* the century (`19XX`); a **bare decade** ("the 80s", "80-е")
  could sit in any century — we offer the 1800s and 1900s readings, and
  `Options::default_century` resolves it for forms whose material has a
  known era. It holds a `Century` named by its first year: only a multiple
  of 100 from 0 to 9900 constructs (`Century::new(1900)` is the 1900s), so
  `1950` is refused rather than read as `1900`, and the wasm
  `defaultCentury` option and the CLI's `--century` report such a value as
  an option error. The two-digit ISO 8601-1 century (`19` for the 1900s) is
  rejected: it reads as "the 19th century", which is the 1800s. A decade
  tied to an explicit century is not ambiguous at all: "60-е годы XIX века" → `186X`
  (`DecadeOfCentury`), the idiom behind «шестидесятники». In English "of" stands
  between the two, with "the" or without: "the 80s of the 19th century" is `188X`
  and "the 00s of the 20th century" is `190X`. "In the" is not read for it. A
  century before year one is refused in both languages, since the ten years of its
  decade are no mask: "the 80s of the 2nd century BC" is 189 to 180 BC, -0188 to
  -0179. A century written
  once after the last decade is that of each earlier decade, in whatever case
  (N2): "80-е или 90-е годы XX века" is `[198X,199X]` and "с 80-х по 90-е годы
  XX века" is `198X/199X`. python-edtf is
  internally inconsistent here ("1800s" → `18XX` but "c1900s" → `190X~`) —
  recorded, not adopted. A decade and a century before the year 1000 take the
  plural as later ones do: "the 980s" is `098X`, and "the 500s" is `050X` or
  `05XX`. Words that mean one of the two alone are N2's.
  **A year known by an estimate is written in the standard's own words** (ISO
  8601-2 4.4.3, Example 1: "a value between 1200 and 1299, estimated to be
  1230"): "some year from 1900 to 1999, estimated to be 1950" is `1950S2`. The
  two years are the first and the last that a count of significant digits
  leaves the estimate, as core bounds it, and any other pair is refused ("some
  year from 1900 to 1998, estimated to be 1950"). Each is one year, of any
  number of digits since the phrase says that they are years: "some year from
  171,010,000 to 171,010,999, estimated to be 171,010,000" is `Y171010000S6`,
  six digits counted from the left. ISO prints `Y171010000S3` for those two
  years, which D19 (`spec-notes.md`) records as an erratum. The phrase is one
  date, so before and after take it as an operand (N8); it is no end of a
  range, whose words it is made of.
  Recorded so it is not re-proposed: an exponential year (`Y17E7`) and a mask
  of scattered digits (`1XX3`) have no words that differ from the plain year's
  or from the code.

- **N7 — seasons and the other parts of a year:** season names map to ISO
  8601-2 §4.8 sub-year grouping codes 21–24 (spring=21, summer=22,
  autumn/fall=23, winter=24; Russian весна/лето/осень/зима likewise), which
  4.8.1 lists as independent of location. **Codes 25–41 are read from the names
  4.8.1 gives them**, in English:

  | Phrase | Codes |
  | --- | --- |
  | "northern spring 1940" to "northern winter 1940" | `1940-25` to `1940-28` |
  | "southern spring 1940" to "southern winter 1940" | `1940-29` to `1940-32` |
  | "the first quarter of 1940" to "the fourth quarter of 1940", "Q1 1940" to "Q4 1940" | `1940-33` to `1940-36` |
  | "the first quadrimester of 1940" to "the third quadrimester of 1940" | `1940-37` to `1940-39` |
  | "the first half of 1940", "the second half of 1940" | `1940-40`, `1940-41` |

  A hemisphere stands before every season word of the table ("northern fall"
  is 27). Every rule of a season is theirs: each stands before its year or
  after it, takes a qualifier ("circa Q1 1940" → `1940-33~`) and an era ("the
  first half of 500 BC" → `-0499-40`), and is the end of a range ("the first
  quarter to the third quarter of 1940" → `1940-33/1940-35`). "Of" may stand
  between any of them and its year, a season included, which "the" may open
  ("summer of 1940" and "the summer of 1940" → `1940-22`).
  A part may stand without its year, as a month may (N9): "spring" is
  `XXXX-21`, "the first quarter" is `XXXX-33`, and "spring-summer 1940" is
  `1940-21/1940-22` (N16). It takes no day and no part, so "12 spring" and
  "early spring" are refused. A season has no dates (4.8.1), so it has no
  predecessor or successor: strictly before or after one has no form (N8), and
  the rule is one for every code.
  A half and a quarter are parts of a century too (N1), and one row of the
  language's table says what each is of both, so they have the same wordings
  ("1st half of 1940", "last quarter of 1940") and a language that has the row
  reads both («первая половина 1940 года» is `1940-40`). What follows says which:
  "the first half of the 19th century" is `[1800..1849]`. A half or a quarter of
  a year is never dropped as another part of a year is (N1), since 4.8.1 names
  each exactly.
  What a range or a list writes once follows the same rule: in "first half or
  second half of the 19th century" both are the century's, and in "first half or
  second half of 1940" both are the year's (N16).
  Recorded so it is not re-proposed: "the first third of 1940" for a
  quadrimester, because "the second third" and "the third third" are not
  written, and 4.8.1's own word is.

- **N8 — before and after take ISO's forms** (amended, #681): one table of
  phrases, each row carrying its meaning, matched longest phrase first. A
  prefix phrase is read before its operand, a postfix phrase after it:

  | Meaning | English | Russian | English postfix | Russian postfix | Output |
  | --- | --- | --- | --- | --- | --- |
  | strictly before | `earlier than`, `prior to`, `before`, `pre-`, `ante` | `ранее`, `раньше`, `до` | none | none | `[..pred(lo)]` |
  | on or before | `on or before`, `no later than`, `not later than`, `not after`, `by` | `не позднее`, `не позже` | `or earlier`, `and earlier`, `and before`, `at the latest` | `или раньше`, `или ранее` | `[..hi]` |
  | period ending | `until`, `up to`, `through`, `to` | `по` | none | none | `../X` |
  | strictly after | `later than`, `after`, `post-`, `post` | `после`, `позже`, `позднее` | none | none | `[succ(hi)..]` |
  | on or after | `on or after`, `no earlier than`, `not earlier than`, `not before` | `не ранее`, `не раньше` | `or later`, `and later`, `and after`, `at the earliest` | `или позже`, `или позднее` | `[lo..]` |
  | period starting | `since`, `from` | `начиная с`, `с` | `onwards`, `onward` | none | `X/..` |

  "from X onwards" and "from X onward" are phrases written around their
  operand, and mean what "X onwards" does. "pre-" and "post-" are written onto
  their operand with any hyphen of the repertoire: "pre-1850" is `[..1849]` and
  "post-June 1940" is `[1940-07..]`. With a space or a dash after them, and
  without their hyphen, they are no phrase ("pre 1850" is refused), while
  "post 1850" is a row of its own.

  **A range sign with nothing after it starts a period**, in every language:
  "1900-", "1900–" and "1900 -" are `1900/..`, and "June 1940 -" is
  `1940-06/..`. A date left open is still running, which 10.2 a writes `..`.
  A hyphen written onto a year of three digits is such a sign and also stands
  for the fourth digit: "185-" is `185X` or `0185/..` (N2). A dash, or a sign
  after a blank, is a range's alone: "185–" and "185 -" are `0185/..`.

  **"present" and "now" are the open end wherever the end of a range is read**,
  after a range word and after a range sign (N4): "1900 to present", "from 1900
  to present", "1900 through now", "1900-present" and "1900 – now" are
  `1900/..`. The Russian words are `настоящее время`: "с 1900 по настоящее
  время" is `1900/..`. The start is what the start of any range is. Alone or as
  a start they name no date, so "present" and "present to 1900" are refused,
  and so is "1900/present", which is an "or" too (N4).

  "from" and a sign with nothing after it open a range, so neither takes an
  operand that is a period, whose end is written: "from 1900 to 1950" is that
  range, and "from 1900-1950", "from 1914 through 1918" and "1900-1950 -" are
  refused. An interval that is the one element of a set is such a period too
  ("from [1914/1918]" is refused), and an `a..b` is none, since it is one date
  of several: "from early 19th century" is `1800/..`. "to" and `по` with a start
  before them are the range's too (N4).

  **A lower bound and an upper bound joined by "and" are the range between
  them**, one date of it (6.3 c): "after 1850 and before 1860" is
  `[1851..1859]` and "not before 1850 and not after 1860" is `[1850..1860]`.
  Each is a set row of the table, one of each direction, in either order, and
  it is the bound that its phrase gives alone: "1850 or later and pre-1860" is
  `[1850..1859]`. Where the two leave nothing between them the text is an
  impossible date (N14): "after 1860 and before 1850", "after 1850 and before
  1851". This comes before N14's "and", which holds for any other two sides:
  "since 1850 and until 1860" is the set `{1850/..,../1860}`, and "after 1850
  and after 1860" is refused, as is EDTF typed for a bound ("[1850..] and
  [..1860]"). Two bounds are no side of a longer list.

  Recorded so it is not re-proposed: "-1985" as a period ending in 1985, which
  is EDTF's year before year zero and is read as that; "X to date", since
  "date" after "to" is also the word for what follows; "1900-" as an
  interval with an unknown end (`1900/`), which says that the end is not known
  (N4), not that there is none; a row for each phrase with "present" ("X to
  present"), which leaves the next form refused; and "185–" refused as a slip
  for "185-", since it has one reading by the rules.

  **A range in a set has words by its unit**, in English: "some" makes the
  one-of set (6.2) and "every" the set of all members (6.1), and "year",
  "month" or "day" names the precision of the dates.

  | Phrase | Output |
  | --- | --- |
  | `some year from 1670 to 1673` | `[1670..1673]` |
  | `every year from 1670 to 1673` | `{1670..1673}` |
  | `every year up to 1985` | `{..1985}` |
  | `every year from 1985 onwards` | `{1985..}` |

  Each end is one unit: of that precision, with every digit specified and no
  qualifier. Any other is refused: "some year from 1670 to April 1673", "some
  month from 1670 to 1673", "some year from 167X to 1673", "some year from
  1670? to 1673". The two ends are read as those of any range, so a shortened
  end (N4), a shared year (N16) and a shared era (N20) hold: "some month from
  April to June 1985" is `[1985-04..1985-06]`. A qualifier of the whole goes on
  both ends (N10), and a range that ends before it starts is an impossible date
  (N14). A range is a side of a list as the set it is (N14): "1960 or some
  year from 1670 to 1673" is `[1960,1670..1673]`, and "1960 or every year from
  1670 to 1673" is `1960` or `{1670..1673}`. A range between two ends is a
  span, so it is an operand of the phrases above: "before some year from 1670
  to 1673" is `[..1669]`. One side is open after "every" alone, since "1985 or
  earlier" says it of one: "some year up to 1985" is refused. Recorded so it
  is not re-proposed: words for a range with no set around it (`1670..1673`),
  which English does not tell from the set.

  A postfix phrase ends an alternative (N14): it is one only when what
  follows it is the end of the expression, an "or" or "and" word, or a comma or
  a semicolon that ends an item ("1985 or later, 1990 or 1995" is
  `[1985..,1990,1995]`). A comma is passed over as a space is where the
  words after "or" open a phrase across it. So "1985 or later or 1990" is two
  alternatives, `[1985..,1990]`, while in "1985 or later than 1990" the
  "or" separates alternatives and "later than 1990" is its own row,
  `[1985,1991..]`, with a comma before "than" or without. A trailing
  qualifier comes after the expression (N10), so "1985 or later?" is
  `[1985?..]`, as "no earlier than 1985?" is. A text that starts with a
  prefix phrase and ends with a postfix phrase is read under each, and
  every reading is reported: "с 1914 по 1918 или позже" is `[1914..]`,
  because "с" opens the range there and is not "since". A postfix phrase
  before its operand ("at the earliest 1985") is refused. Both kinds of
  phrase treat their operand alike. "1984 or later" is ISO's own reading
  of `1984..`, 1984 or a year after it (ISO 8601-2 6.3 b).

  "before 1917" names one year before 1917, so it is the one-of set
  `[..1916]`: ISO 8601-2 6.3 a reads `..1984` as 1984 or a year before it,
  which is the claim "on or before" makes, and "strictly before" ends a
  unit earlier. "until", "since" and the other period rows state a period, so
  they stay open intervals with the current-spec `..` (never python-edtf's
  old-draft bare slash `/1928`). Standing alone, Russian `до` is exclusive (`по`
  is the inclusive end); inside a range `с … до …` and `от … до …` stay range
  words. `lo` and `hi` are the operand's earliest and latest day (`bounds()`),
  cut to the operand's own precision (year, month or day); `pred` and `succ`
  step one unit at that precision, through core's `BoundDate::previous_day` and
  `next_day`, so the leap rule lives in one place: "before 1 March 1900" →
  `[..1900-02-28]`, "before the 1980s" → `[..1979]`, "no later than the 1980s" →
  `[..1989]`. An unmasked date is
  its own `lo` and `hi`, as written ("no later than Y17E7" → `[..Y17E7]`);
  a stepped or cut unit takes the canonical year form of its value, four
  digits within ±9999 and `Y`-prefixed beyond (4.7.2):
  "before Y10000" → `[..9999]`, "after 9999" → `[Y10000..]`. A month and a
  day stand under either form (D1 in `spec-notes.md`): "after December 9999"
  → `[Y10000-01..]`, "after 31 December 9999" → `[Y10000-01-01..]`, "before
  January 10000 BC" → `[..Y-10000-12]`. Only a step past the last year core
  holds (D30) has no unit. The unit carries
  each qualifier on the part the operand has it on, its year what the operand's
  year has, its month the month's and its day the day's: "before 1985?-04" →
  `[..1985?-03]`, "after 1985?-04" → `[1985?-05..]`, "before 1985-?04" →
  `[..1985-?03]`, "before 1985-04-~12" → `[..1985-04-~11]`, and "before
  1985?-01" → `[..1984?-12]`. So one on the whole operand is on the whole unit
  ("before circa 1917" → `[..1916~]`, "before 1985-04?" → `[..1985-03?]`, "no
  later than early 19th century~" → `[..1829~]`). A span —
  one `a..b`, standing alone or in a
  set of either kind, or an interval with two dated ends, standing alone or as
  the one element of a set of either kind — gives the `lo` of its start and the
  `hi` of its end: "before 1914-1918" → `[..1913]`, "after early 19th century"
  → `[1830..]`, "before {1984..1986}" → `[..1983]`, "before 1670..1673"
  → `[..1669]`, "before [1914/1918]" → `[..1913]`. A set of one date, of either
  kind, is that date: "before [1667]" and "before {1667}" are `[..1666]`. The
  kind makes no difference here: braces mean all members of the set (ISO 8601-2
  6.1) and square brackets one member (6.2), and before every year of 1984 to
  1986 and before whichever one applies are both before 1984. A month before a
  year range belongs to the span's start ("June 1980-1984" is `1980-06/1984`),
  so "before June 1980-1984" is before that span, `[..1980-05]`. The two
  period rows take the end they read as written, whether the operand is one
  date or a span: "since" the start and "until" the end, each with its own
  qualifier and the phrase's ("until the 1980s" → `../198X`, "since 198X to
  1995" → `198X/..`, "until 1975 to 198X" → `../198X`, "since 1950S2 to 1990"
  → `1950S2/..`), since a day cut from it would state a year or a month the
  prose never gave. A season has no
  predecessor or successor (N7), so strictly before or after one is refused;
  the other rows use the season date itself ("no later than
  spring 1920" → `[..1920-21]`). A **year-less operand** — a year with no
  specified digit and no sign, as a standalone month or season reads under N9
  ("June" is `XXXX-06`, "spring" is `XXXX-21`) or `xxxx` — is refused for the
  four set rows: its units would be read off core's 0000–9999 bounds
  (`[..0000-05]` for "before June"), stating a year the prose never gave.
  The period rows take it as written ("until June" → `../XXXX-06`), and a
  span's year-less end too ("since xxxx to 1900" → `XXXX/..`, "until 1900 to
  xxxx" → `../XXXX`, "since June to July" → `XXXX-06/..`). A span is read by
  one end per set row, so a row refuses it only when the end the row reads is
  year-less ("xxxx to 1900" is `XXXX/1900`): "before" and "on or after" read
  the start, so "before xxxx to 1900" and "no earlier than xxxx to 1900" are
  refused; "on or before" and "after" read the end, so "after xxxx to
  1900" is `[1901..]` and "no later than 1900 to xxxx" is refused, while
  "before 1900 to xxxx" is `[..1899]`. A partly masked year still reads
  ("before 19XX" → `[..1899]`), and so does `-XXXX`, whose sign states a
  year before year zero ("before -XXXX-06" → `[..-9999-05]`, "after
  -XXXX-06" → `[-0001-07..]`). A set of several elements of either
  kind, a range of several items, an open range alone or in a set (`..1667`,
  `[..1667]`), a datetime and an interval with an open or unknown end, each
  alone or as a set's one element, are refused as operands. So is another
  before/after phrase: "before before 1900" is outside the grammar,
  and what it names is never read, so "before before 31 February 1900" is
  out of grammar and not an impossible date. An operand with
  several readings gives one output per reading, and a reading with no
  form refuses the input (N14). Recorded so it is not re-proposed: the
  open interval `../1917` was chosen first for every row, as "a single
  event somewhere in an open span", and overruled by 6.3, under which
  `../1917` includes the year "before" excludes and one output served
  three meanings. Recorded for the same reason: no reading distributes a
  month over each year of a range, with or without a before/after phrase.

- **N9 — missing years are masked:** a *standalone* month or season with no
  year ("January", "January 12", "апрель", "spring") gets year `XXXX`:
  `XXXX-01`, `XXXX-01-12`, `XXXX-04`, `XXXX-21`. Never an assumed current year
  — the normalizer has no clock on purpose (determinism: same input, same
  output, forever). Inside a range the year is elided, not missing — N16
  governs there, and `XXXX` never leaks into a range or "or" list that states
  its year, whether masked here or typed as EDTF. A bare `XXXX` year is not a
  year-less date: it has no month for a stated year to scope. Nor is a date
  under `-XXXX`: a year is missing only where nothing of it is stated, and the
  sign states that this one is before year zero. A year-less date is no
  operand for before, after, on or before, or on or after (N8): only the
  period rows, as "until" and "since", take it.
  **A part that the prose says is unknown is unspecified** (ISO 8601-2
  4.6.3): "an unknown year" is `XXXX`, "an unknown month in 1985" is
  `1985-XX`, "an unknown day in April 1985" is `1985-04-XX` and "an unknown day
  in 1985" is `1985-XX-XX`. The year and the month are whatever is read in that
  place: "an unknown day in June 500 BC" is `-0499-06-XX`, and "an unknown day
  in June" is `XXXX-06-XX`. A part is unknown in a date that does not state it,
  so "an unknown month in June 1985" is refused, and one unknown part inside
  another is not read. A season and every other part of a year take no day
  (N7), so "an unknown day in spring 1849", "an unknown day in Q1 1940" and
  "an unknown day in the first half of 1940" are refused too.
  In a list or a range the words belong to the item they open, as "before" and
  "early" do, since "or" separates whole alternatives (N14) and a range word
  two whole ends (N4). What stands once at the end is still every item's: the
  year in "an unknown day in April or May 1985", which is
  `[1985-04-XX,1985-05]`, and in "an unknown day in April to June 1985", which
  is `1985-04-XX/1985-06` (N16); and the era in "an unknown month in 500 or 490
  BC", `[-0499-XX,-0489]` (N20). A day of either month is "an unknown day in
  April or an unknown day in May 1985", `[1985-04-XX,1985-05-XX]`.
  python-edtf's broader masked-precision prose ("day in
  Spring 1849" → `1849-21-XX`) is not adopted: "a day in" is annotation, not a
  date. Recorded so it is not re-proposed: a season without a year read as a
  range end only would read "spring-summer 1940" and not "spring or summer
  1940", with no reason for the difference; and a hemisphere assumed for it
  would need a place, which the normaliser has no more than a clock (N7).

- **N10 — whole-expression qualifiers distribute:** a qualifier scoping the
  whole input applies to every component ("circa June 1940" → `1940-06~`,
  rendered in core's canonical trailing form) and, on intervals and on the
  spans of years N1 writes, to every dated end (`QualifierDistributed`):
  "circa 1914-1918" → `1914~/1918~`, "1868-1871?" → `1868?/1871?`, "circa
  early 19th century" → `[1800~..1829~]`. The symbols `?`, `~` and `%` scope
  alike, and like a trailing qualifier word: a trailing symbol on a range or
  an "or" list scopes all of it ("1868-1871~" → `1868~/1871~`, "1914 or 1985~"
  → `[1914~,1985~]`).
  **They scope alike before a date too, and a mark covers the whole expression
  only where it covers the whole of the date it is written on.** That is any
  mark after a date (ISO 8601-2 8.2.1), a mark before a year that stands alone,
  and any mark on a date in words: "~1985-1990" → `1985~/1990~`, "?1985 to
  1990" → `1985?/1990?`, "?1985 or 1990" → `[1985?,1990?]`. A mark on one part
  of a date of several parts is that part's (8.2.3) and goes no further:
  "~1985-04" is `1985~-04` wherever it stands, so "~1985-04 or 1990" →
  `[1985~-04,1990]`, "~1985-04 to 1990" and "~1985-04-1990" →
  `1985~-04/1990`, and "~1985-04 at the earliest" → `[1985~-04..]`. A mark
  inside the expression is its date's ("1980 or ?1985" → `[1980,1985?]`).
  **Before a date in words a symbol is the qualifier word it stands for**,
  attached or set off by a space: `~` approximate, `?` uncertain, `%` both.
  "~June 1985" → `1985-06~`, "?12 June 1985" → `1985-06-12?`, "? 1985" →
  `1985?`, "?1980s" → `198X?`, "~ 1985-04" → `1985-04~`, "~XIX век" →
  `18XX~`, and "?June 1985 or 1990" → `[1985-06?,1990?]`. So it is before a
  word that is no EDTF with it ("~1985-04-1" → `1985-04-01~`), as with an era
  ("~1985-04 BC" → `-1984-04~`). A letter prefix stands before a number only
  ("c1860"): "cJune" is a word nothing reads. No rule of the cataloguers'
  stands behind a mark before a date: they write the word, or a mark after
  (RDA 1.9.2.4, DACS 2.4). Recorded so it is not re-proposed: a mark before a
  year alone kept to that year ("~1985-1990" as `1985~/1990`) would part it
  from "circa 1985-1990" and "1985-1990~"; "~1985-04" read as "circa April
  1985" everywhere would change what EDTF says of its year; and both readings
  reported where a mark opens a phrase would leave open what one rule decides.
  Text that is valid EDTF as it stands carries its own qualifiers and passes
  through untouched ("1984?/2004~"), except
  N13's code. Inside a phrase EDTF is tried first, then prose: where an
  expression ends with an EDTF interval, a set or a range that stands alone,
  mark included, it is read with the mark that value's own, and only where
  that gives no reading is the mark the expression's. So "no earlier than
  1914/1918~" is `[1914..]`, "1863 or 1914/1918~" is `[1863,1914/1918~]`,
  "1914 or ..1985~" is `[1914,..1985~]`, and "the 1985-04/1990~" is
  `1985-04/1990~`, while in "June 1985-04/1990~" the same word is the end of
  a prose range, `1985-06~/1990-04~`. EDTF follows ISO's rule, where a mark
  in an interval belongs to the endpoint it follows (ISO 8601-2 Annex A),
  and prose the cataloguers', where one trailing mark is the range's (RDA
  1.9.2.4 writes "between 1846 and 1853?", DACS 2.4 "circa 1870-1879"). A
  qualifier outside the interval still scopes all of it: "circa 1914/1918"
  and "1914/1918 ~" are `1914~/1918~`. python-edtf attaches the trailing
  qualifier to the end year only (`1868/1871?`); prose uncertainty scopes
  the whole range, so we diverge. Endpoint-local qualifiers stay local:
  "1856-ca. 1865" → `1856/1865~`. Where the text reads as one date too (N13),
  the start's is the year's and the end's is the second number's: "1914 - circa
  21" is `1914-~21` or `1914/1921~`, and "from circa 1914 to 21" is `1914~-21`
  or `1914~/1921`. ISO 8601-2 gives each its place: a mark after the year is of
  the year only (8.4.4 c), and that of one component stands at its left
  (8.2.3).

  **Doubt about one part of a date is a clause after the date:** a comma, "the",
  the parts it is about ("year", "month", "day", joined by "and"), and
  "approximate", "uncertain" or "uncertain and approximate". More than one may
  follow. Each part named carries that qualifier as its own (ISO 8601-2 8.4.5),
  and core writes the canonical form: "11 June 2004, the day approximate" →
  `2004-06-~11`, "11 June 2004, the year and month uncertain" → `2004-06?-11`,
  "11 June 2004, the year uncertain, the day approximate" → `2004?-06-~11`. A
  part the date does not have is refused ("June 2004, the day approximate"), and
  so is one named twice. A season or another part of a year is no month, so
  "spring 2004, the month uncertain" is refused. A date with no year has the
  year `XXXX` (N9), which a clause may be about.
  The clause is the date's that stands before it, so in a range it is that
  end's: "1914 to 11 June 2004, the day approximate" → `1914/2004-06-~11`. A
  qualifier on the whole expression is merged with it: "circa 11 June 2004, the
  day uncertain" → `2004-06-?11~`. Only a date has parts: a time of day, a set
  or an interval takes no clause.
  The lexer makes the clause one token, so its "and" joins no list (N14) and its
  "uncertain" is no qualifier of the whole. It does so only after a date and a
  comma: "before, the year uncertain 1985" is a qualifier and its year.
  **A qualification symbol in round brackets is the symbol**, wherever a trailing
  one is read: "1850 (?)" and "1850(?)" are `1850?`, "1850 (~)" is `1850~` and
  "1850 (%)" is `1850%`. Text with the brackets is no EDTF, so the mark is the
  whole expression's: "1914/1918(~)" is `1914~/1918~`, as "1914/1918 ~" is.
  Brackets around anything but one symbol are an annotation (N11), and a symbol
  in brackets before a date is not read ("(?) 1850").
  Recorded so it is not re-proposed: doubt about one part written inside the
  date ("possibly June, 2004"), because which part a word before a date is about
  cannot be told from its place.

- **N11 — no substring extraction:** inputs with trailing annotations
  ("1861-67 (later print)", "1863, printed 1870", "birthday in 1872") are
  `NoMatch`, full stop. python-edtf extracts a date from all of these; that
  behavior is the single largest recorded ism family. The boundary is
  deliberate: deterministic keystroke normalization here, freeform
  extraction in the caller's triage layer.

- **N12 — "unknown" is the form's problem:** "unknown", "undated", "n.d.",
  "без даты", "не датировано" → `NoMatch` with
  `NoMatchReason::ExplicitNoDate` — distinguishable from out-of-grammar
  prose (`OutOfGrammar`, N11) so a triage step can route "explicitly
  undated" rows without re-reading the input. Whether that means an EDTF
  `XXXX`, an empty column, or a required-field error is form policy, not
  normalizer policy.

- **N13 — the sub-year-code / elided-range collision:** `NNNN-NN` with NN in
  21–41 is *valid EDTF* (a sub-year code: "1914-21" is spring 1914) **and**
  a plausible elided range (1914–1921). This is the one place already-valid
  EDTF does not pass through silently: when the elided reading is
  chronologically possible, both readings are reported. Elided ends 13–20
  and 42–99 are not valid codes, so only the range reading exists
  ("1914-18" → `1914/1918`). Inside a phrase the same holds: "no later
  than 1914-21" has two readings, `[..1914-21]` and `[..1921]`, while
  "before 1914-21" is refused, because strictly before a season has no
  form (N7, N8) and a reading with no form refuses the input (N14). Where
  no elided reading exists the token is simply the sub-year date ("no
  later than 1985-21" → `[..1985-21]`). As a range endpoint a colliding
  token is refused, with a symbol on either side of it too ("from ~1914-21 to
  1930"). After a part word the code is no reading, since a season has no part
  (N1, N7): "early 1914-21" is `1914/1921`. One qualification symbol written
  before or after the code hides neither reading. After it, "1914-21?" is
  `1914-21?` or `1914?/1921?`, as "1914-21 ?" is. Before it, the season has the
  symbol on its year (ISO 8601-2 8.2.3) and the range has it as any short range
  does: "~1914-21" is `1914~-21` or `1914~/1921~` (as "~1914-18" is
  `1914~/1918~`), and "?1914-21" is `1914?-21` or `1914?/1921?`. A phrase, a
  list and noise take each reading so: "~1914-21 at the earliest" is
  `[1914~-21..]` or `[1914~..]`, and "~1914-21 or 1930" is `[1914~-21,1930]` or
  `[1914~/1921~,1930~]`, since only the range's symbol is the whole
  expression's (N10). A symbol inside the text ("1914?-21") is EDTF's own, and
  the text passes through (N10).
  **A month number collides as a code does** (amended, #671), where the number
  is 1 to 12 and a later year can be meant: "1911–12", "1911 - 12" and "from
  1911 to 12" are `1911-12` or `1911/1912`, and "1904-5" and "1904–5" are
  `1904-05` or `1904/1905`. ISO's own writing is outside it: the token that
  core reads, "1911-12" with any hyphen of the repertoire, is that month and
  nothing else. A dash, a spaced hyphen and a range word are no date's own
  separator (N4), so in those forms the date is reported only beside a range:
  "1998–10" is refused. "1904-5" as the end of a range is its month ("1904-5
  to 1910" → `1904-05/1910`). Across a solidus the month comes before the two
  readings N4 gives it, and no sub-year code is read: "1939/40" is `1939/1940`
  or `[1939,1940]`.

- **N14 — alternatives are one set, and dead readings poison:** "1863 or 1864"
  ("1863 или 1864") → `[1863,1864]`, ISO's one-of set (ISO 8601-2 6.2), which
  says exactly what was written: one of these. python-edtf silently keeps the
  first. 6.2 takes any date and time expression as a member, so when every
  alternative is a date, a date and time, an interval, or a one-of set or a
  range that stands alone (whose elements are taken in place), the result is
  one set in written order, `Normalized`, with `OrAlternatives`: "from 1914 to
  1918 or 1920" → `[1914/1918,1920]`, "1914 or 1985-04-12T23:20:30" →
  `[1914,1985-04-12T23:20:30]`, "until 1900 or 1950" → `[../1900,1950]`, "1863
  or before 1850" → `[1863,..1849]`, "1863 or early 19th century" →
  `[1863,1800..1829]`, "1914 or [1667,1668]" → `[1914,1667,1668]`, "1914 or
  [1985/1990,2000]" → `[1914,1985/1990,2000]`, "1863 or ..1850" →
  `[1863,..1850]`. Equal elements are written once, and a list left with one
  date, date and time or interval is that value ("1914 or 1914" → `1914`,
  "1914/1918 or 1914/1918" → `1914/1918`). An element that another element
  contains is kept as written ("no later than 1914 or 1914" →
  `[..1914,1914]`): ISO 8601-2 6.2 asks only for "one member of the set",
  dropping a contained element would need a rule across precisions and
  qualifiers that ISO does not give, and the set says what the prose says.
  What is written once for the whole list is each alternative's: an era (N20),
  the word "century" (N2), the month of a day (N16), and, before the set is
  built, a year (N16) and a qualifier (N10) ("circa 1863 or 1864" →
  `[1863~,1864~]`, "circa 1914-1918 or 1920" → `[1914~/1918~,1920~]`). A
  period takes and gives a year as a date does; one across two years does
  neither ("June or 1914-1918" → `[XXXX-06,1914/1918]`, N16). An alternative
  with several readings gives one set per combination ("1863 or 1900s" →
  `[1863,190X]` or `[1863,19XX]`), up to the 64 combinations N19 lists. One
  case has no single expression: an all-members set is no date and time
  expression, so it is no
  member of a set (6.1, 6.2), and a list that holds one reports each
  alternative as a reading ("1914 or {1667,1668}" is `1914` or `{1667,1668}`).
  **"and" makes the set of all its members** (6.1) as "or" makes the set of
  one, in English: "1960 and 1961" is `{1960,1961}` and "1960 and 1961 and
  April 1962" is `{1960,1961,1962-04}`, with `AndMembers`. What is said here
  of "or" holds for it: a side is whatever an alternative may be, a stated
  year and a qualifier scope every side ("June and July 1940" →
  `{1940-06,1940-07}`), equal members are written once, and a set of all
  members or a range gives its elements in place ("1914 and {1667,1668}" →
  `{1914,1667,1668}`). An "and" that ends a range is the range's: "between
  1960 and 1961" is `1960/1961`, and "between 1960 and 1961 and 1965" is
  `{1960/1961,1965}`. What is written once is every side's (N2, N20): "500 and
  490 BC" is `{-0499,-0489}`, "AD 50 and 60" is `{0050,0060}`, and "19th and
  20th century" is `{18XX,19XX}`. A list with both words is refused ("1960 and
  1961 or 1962"), since nothing says which binds first. One rule differs, for
  a side that is a set of the other kind, which is no member: a member is a
  date and time expression, and a set is none (6.1, 6.2; ISO 8601-1 3.1.3.1;
  D9). Under "or" one side is the value, so each is reported (above). Under
  "and" every side is claimed and no side alone is what the text says, so the
  list is refused: "1863 and before 1850", "1863 and early 19th century",
  "early and mid 19th century", "1960 and [1670,1671]" and "1960 and some year
  from 1670 to 1673". The 1st century BC is such a set (N2), so "2nd and 1st
  century BC" is refused, as the range is. Two sides that are a lower and an
  upper bound are no list but the range between them (N8). Recorded so it is
  not re-proposed: "1960 and 1961" as the interval, which "to" and "between …
  and" say; a one-of side of "and" read as the set of all members of both
  (`{1863,..1849}`), which says every year up to 1849 where the text does not;
  each side of it reported as a reading, which gives as the answer half of
  what "and" claims.
  **A comma or a semicolon parts the items of a list** (amended, #680), where
  the text has no reading without it doing so. A text that reads without it
  reads as it does: "January 12, 1940" is one date, and "January 12, 1940 or
  1941" is `[1940-01-12,1941]`. The word before the last item says which set it
  is, as it does between two, with a comma before that word or without: "1984,
  1986 or 1988" is `[1984,1986,1988]`, and "1984, 1986 and 1988" is
  `{1984,1986,1988}`. **A comma stands for the word only before the word is
  written:** every later item is joined by the word too, so "1984, 1986 or 1988
  or 1990" is `[1984,1986,1988,1990]`, and "1984 or 1986, 1988" and "1984, 1986
  and 1988, 1990" are refused, as a list of both words is, since the comma says
  nothing of what it joins. A list with no such word has both readings, the one-of
  first: "1984, 1986" is `[1984,1986]` or `{1984,1986}`. Where it cannot be the
  set of all, since an item is a one-of set ("1863, before 1850"), that reading
  has no form and the list is refused, as below. Every rule for the sides of
  "or" holds for the items, and what is written once after the last is each
  item's: "June, July or August 1940" is `[1940-06,1940-07,1940-08]`.
  A comma is inside an item wherever the text around it reads as one, so a list
  has the fewest items it reads with: "January 12, 1940, 1941 or 1942" has
  three. Where several ways to part it have that many, each is reported, left
  to right: "1984, June, 1985 or 1986" is `[1984,1985-06,1986]` or
  `[1984-06,1985,1986]`; more than N19 lists are refused. The comma between a
  month or a day and its year is the date's, so it parts nothing where the
  number after that year is what refuses it: "February 5, 1710–11" stays refused
  (N16). Nor does a comma written onto two numbers, the second of three digits,
  in a language that groups digits so: "1000,000" stays refused (N3), and
  "1984,1986" is a list.
  **A range sign joins nothing across a comma or a semicolon.** A hyphen or a
  dash with one of them beside it, a blank or a mark between or none, has no end
  on that side, and what stands on each side of the comma is read as it is
  alone: "1900-, 1950" is the open date (N8) and a year, `[1900/..,1950]` or
  `{1900/..,1950}`, "1900, -1950" is 1900 and the year -1950, and "18--, 19-- or
  1950" is `[18XX,19XX,1950]`. Where a side does not read alone the text is
  refused ("1900, - 1950"). A range word is no sign and keeps its reading: "1900
  to, 1950" is `1900/1950`. Recorded so it is not re-proposed: a range read
  across the comma where the text has a reading so ("185-, 186-" as
  `0185/186X`). A library heading writes "1900-," for a date left open and then
  goes on, and nobody writes a range so.
  Nothing reads across a semicolon: "January 12; 1940" is two items. Nor does
  an interval open beside a comma: "1005/, 1254-05-10 or Q2" has three.
  Recorded so it is not re-proposed: a list with no word as the one-of set
  alone, since nothing in the text says which set it is; a comma after the word
  as one more item of its set, which the text does not state, or as either set,
  which contradicts the word that is written; and a comma as a
  separator wherever it can be one, which would give "January 12, 1940 or 1941"
  a reading with a day and no month.
  "or" separates whole alternatives, except inside a before/after phrase of
  N8's table, where no date follows the "or". It never binds inside a range,
  and any number of alternatives is read. When any reading of an input dies at
  the calendar check ("31 June 1940 or 1 July 1940", a reversed range like
  "1918-1914" or "1910s to 1900s"), or has no form, the whole input fails
  closed — promoting the survivor would fake certainty the prose never had.
  Recorded so it is not re-proposed: the set was first rejected here as "a
  different claim" from two plain readings; ISO 8601-2 6.2 and 6.3 make it the
  claim. Recorded for the same reason: a list that held a period or a date and
  time was reported as a reading for each alternative only while the core's
  sets held dates alone. Each of those readings is wrong by itself, since the
  prose claims one of them and not which, and the years of the period written
  out (`[1914..1918,1920]`) would name one year of the five, where the prose
  names the whole period.

- **N15 — Roman-numeral centuries (Russian):** "XIX век", "XIX в.",
  "XVII-XIX вв." parse as centuries, including with Cyrillic lookalike
  letters (Х/х for X, etc.), which real Russian sources routinely contain.
  Those letters are a row of the language's table (`roman_letters`: і, х,
  л, с for I, X, L, C), the same table that holds its EDTF lookalikes
  (N18); the grammar holds no Cyrillic. Numerals are read in either case.
  **A numeral is read by its form, not by adding its letters up.** It is a
  tens part, then a ones part, at least one of them. The tens are X, XX,
  XXX, XL or XXXX, L, LX, LXX, LXXX, XC or LXXXX; the ones are I, II, III,
  IV or IIII, V, VI, VII, VIII, IX or VIIII. That is the standard form,
  and beside it the additive fours, which clock faces and early imprints
  carry and which have one possible value: 143 forms for 1 to 99. Any
  other string of those letters is no numeral ("IVX век", "VV век" and
  "IC век" are refused): a typing slip is never a confident century. A
  century is 1 to 99, so no numeral holds D or M. A *bare*
  Roman numeral is accepted as a century only when it is at least two
  letters ("I" alone is too weak a signal; "I век" is fine). Roman
  provenance is cited on results as `Note::RomanCentury`.

- **N16 — range endpoints inherit the stated year, and a day alone its
  month** (amended, #679): "June-July 1940",
  "с июня по июль 1940", "12 January to 15 March 1940" — when exactly one
  endpoint lacks a year and the other states one, the year scopes both: the
  year-less endpoint inherits it (`EndpointYearDistributed`), symmetric to
  N4's century inheritance and direction-aware ("from January 1940 to June"
  fills rightward). The year brings its era ("June-July 500 BC" →
  `-0499-06/-0499-07`), and N20 says how two years share one. Emitting
  `XXXX` there would assert the year is unknown when the prose gives it.
  Reversed month ranges ("July-June 1940") fail
  closed at the calendar check. Both-endpoints-year-less ranges
  ("May-June") keep their masks: no year exists anywhere in the input. The
  same holds between alternatives: "June or July 1940" is
  `[1940-06,1940-07]`. A season takes the year as a month does: "spring-summer
  1940" is `1940-21/1940-22`, and "spring or summer 1940" is
  `[1940-21,1940-22]`. A bare year lends its year like any other stated
  year: "june or 1940" is `[1940-06,1940]`. When the alternatives that
  state a year disagree, or state one that is not fully specified, the
  input is refused.
  Year-less is a property of the value, not of how it was read: a month,
  a day or a season whose year is the fully masked `XXXX` inherits alike
  whether N9 masked it or the input typed it ("from XXXX-01 to 1985" →
  `1985-01/1985`, as "from January to 1985"). A bare `XXXX` is not
  year-less: it is a year that is unknown, with nothing for a stated year
  to scope, so "from XXXX to 1985" stays `XXXX/1985`. A partly masked
  year (`XX85`), a signed one with no specified digit (`-XXXX`), and a year
  with fewer significant digits than its digits
  (`1950S2`, some year from 1900 to 1999), is a stated year that is not
  fully specified, so it refuses as above: "June or 1950S2" has no answer.
  `1950S4` is 1950 and no other year, so "June or 1950S4" is
  `[1950-06,1950S4]`. A stated year beyond ±9999 is lent like any other:
  "June or Y17000" is `[Y17000-06,Y17000]`.
  **A period in a list takes and gives a year as a date does.** One whose ends
  state no year takes the one year the list states, on both ends: "June-July or
  September 1940" is `[1940-06/1940-07,1940-09]`, "June-July or 1940" is
  `[1940-06/1940-07,1940]`, and "since June or September 1940" is
  `[1940-06/..,1940-09]`. One that begins and ends in one year states it for
  the list: "June or July-September 1940" is `[1940-06,1940-07/1940-09]`. One
  across two years, or open on a side, is in no one year, so it states none
  ("June or 1914-1918" → `[XXXX-06,1914/1918]`). The same holds of "and".
  Recorded so it is not re-proposed: a period left out of the year a list
  shares, as N14 had it, writes `XXXX`, which says that the year is unknown,
  beside the year the text states.
  **A day written alone takes its month and its year from the day it is joined
  to**, in a range and in a list. It is a number of one or two digits,
  with an ordinal suffix or without: "12-13 January 1940" and "12th-13th
  January 1940" are `1940-01-12/1940-01-13`, "12 or 13 January 1940" is
  `[1940-01-12,1940-01-13]`, "12 and 13 January 1940" is
  `{1940-01-12,1940-01-13}`, and "12-13 January" is `XXXX-01-12/XXXX-01-13`.
  Where the month is written first, the days after it take it: "January 12-13,
  1940" and "January 12 or 13, 1940" are the same two. So in a list with two
  months the order of writing says whose a day is: in "12 January or 13 or 14
  February 1940" the 13th is of February, and in "January 12 or 13 or February
  2, 1940" of January. The two days stand together, before the year or with
  none ("January 12-13" is `XXXX-01-12/XXXX-01-13`). **After a year a number is
  not read as a day**: it may be a day, a shortened year or the second year of
  an Old Style date, and nothing in the text says which. So "February 5,
  1710–11", "February 5, 1940 or 6" and "January 12, 1940 - 13" are refused, as
  "24 February 1710–11" and "5 February 1940 or 6" are. Every rule of a date
  holds for the day it makes: "30-31 February 1940" and "13-12 January 1940"
  are impossible dates (N14), and a qualifier over the whole goes to each day
  (N10). A number with a decade suffix is a day where the day it is joined to has
  one too, in any case, as it is an ordinal beside one (N2): "20-е или 21-е
  января 1940 г." is `[1940-01-20,1940-01-21]` and "с 10-х по 11-е января 1940
  г." is `1940-01-10/1940-01-11`, while "20-е" beside "21 января" is the decade.
  A shortened year that N4 reads stays one: "February 5, 1941-42" is
  `1941-02-05/1942`. A number with an era is a year and no day: "12-13 BC" is a
  range of years (N20).
  Recorded so it is not re-proposed: a day that takes its month from a month
  alone ("12 or January 1940"). The month has no day, so nothing says that the
  number is one. Nor is the number after a complete date a day wherever the
  month is written first ("February 5, 1710–11" as the 5th to the 11th): the
  same date with its day first is refused, and the order of two words would
  decide. Nor only where it can be no year ("January 12, 1940 - 13"): no reader
  of the text could guess that rule.
  Recorded so it is not re-proposed: refusing "june or 1940" would need an
  exception for a bare year that this decision has no reason for, and
  leaving the month year-less (`[XXXX-06,1940]`) would say its year is
  unknown beside a stated one, which this decision exists to prevent.

- **N17 — a winter or a summer across two years is ambiguous** (amended,
  #637): "winter 1941-42" (also "-1942", "зима 1941-1942 гг.") names either
  ONE winter across the turn of the year, or winter 1941 through the whole
  of 1942. A season is a division of one calendar year (D12), so it is never
  written as reaching outside its year: the one winter is the interval from
  that season of the first year to that of the second, `1941-24/1942-24`,
  which begins sometime in the one and ends sometime in the other (A.4.4).
  The other reading is `1941-24/1942`. Both are reported
  (`CrossYearSeason`), N13-style.
  Winter lies across the turn of the year in the northern hemisphere and
  summer in the southern, and the codes are independent of location (4.8.1),
  so "summer 1941-42" (also "лето 1941-42 гг.") is `1941-22/1942-22` or
  `1941-22/1942`. Spring and autumn lie across it in neither, so they have
  the range alone ("spring 1941-42" → `1941-21/1942`). A season with its
  hemisphere says which it is: "northern winter 1941-42" and "southern summer
  1941-42" have both readings (`1941-28/1942-28` or `1941-28/1942`), and every
  other code from 25 to 41 has the range alone.
  The one-season reading needs the end to be the one year after the
  season's: an end year that is not the next ("winter 1941-45"), or one with
  fewer significant digits than its digits ("winter 1941 - 1942S2" →
  `1941-24/1942S2`), has only the range reading. A season with one year is
  that season ("winter 1941" → `1941-24`).
  Recorded so it is not re-proposed: `1941-24` was the one-winter reading
  while a season's bounds were northern months, and it names a division of
  1941 alone; the one-season reading for winter only is one hemisphere's
  calendar; for all four seasons it would be offered for prose that cannot
  mean it; and an option that names the hemisphere would ask for what the
  prose does not state, while both readings are honest without it.

- **N18 — EDTF letters in either case or script:** EDTF notation is read
  in either letter case, as a whole input and as a token inside a phrase
  ("198x" → `198X`; "until 198X" → `../198X`; "198X or 1990" →
  `[198X,1990]`).
  A whole input and a one-token part of a phrase alike are tried as EDTF
  before they are read as prose, with a mark attached or without one
  ("~1985-04 or 1990" → `[1985~-04,1990]`, N10), so Russian "xxxx" is the
  masked year `XXXX`, not a century, and "до xxxx" is refused, as any year-less
  operand of "before" is (N8); forty alone is written XL, and with a
  century word either way (N15: "до xxxx века", before the 40th century,
  is `[..3899]`). The one exception is a
  colliding sub-year token, which stays N13's question. Any EDTF value
  may be an alternative ("1914 or 1985/1990", "1914 or [1667,1668]"); an
  interval with two dated ends is a span, so it is a before/after operand
  by its start or its end (N8), and so is a range that stands alone when it
  is one `a..b` between two dates; a set or a range of several elements, an
  open-sided one, one with a time of day at an end, a datetime or an interval
  with an open or unknown end is no operand, and
  none of these, nor any range that stands alone, is a range end. Letters of the
  prose's script that look exactly like EDTF letters are read as those letters,
  from a row of the language's table (`edtf_letters`): Russian х, у, е, т in
  either case stand for X, Y, E, T, the Cyrillic letters Unicode's confusables
  table (18.0.0) lists for them, so "хххх" → `XXXX` and "198х" → `198X`. English
  has no such row, so English mode refuses both. The lexer is the one place text
  is given to core. It tries the fold only on a whole word or what a range's
  hyphen leaves of one, and takes it only when the folded text parses as EDTF,
  so prose is never rewritten; it records on the token whether the fold was
  needed. The note `EdtfLettersNormalized` is attached exactly when the fold (of
  case or script) changed the text, and `AlreadyValidEdtf` only when the EDTF
  token is the whole input, noise aside. What stands beside a token never
  changes its note: "until 198X," has the notes of "until 198X", and "198X,"
  those of "198X".

- **N19 — more readings than can be listed are refused:** a construct
  built from ambiguous parts has a reading for each combination of the
  parts' readings (N14), so their number doubles with each two-way part.
  Readings are for a person or a form to choose among: a range ambiguous on
  both sides ("1800s to 1900s") has 4, and three ambiguous decades in a list
  have 8. All-numeric dates share one order (N5), so any number of them is
  one two-way ambiguity. The most combined is 64, six independent two-way
  ambiguities ("1000s or 1100s or …", six of them). Above it nothing is read
  and the whole input is refused with `NoMatchReason::TooManyReadings`; no
  other reading of it is tried. A part's readings of one value count once, so
  "no earlier than winter 1941-42", which starts in one winter under both
  of N17's readings, adds no combination. The count comes before the
  calendar check and year inheritance: seven ambiguous decades beside
  "30 February 1985" are too many readings, not an impossible date, while
  a list with an alternative outside the grammar stays out of grammar
  (N11). What is counted is the combinations, not the distinct answers
  among them: seven copies of "1900s" are refused. A list that holds a
  period is counted as any list is: 65 periods, each with one reading, are one
  combination and one set. A list that holds an all-members set, and no other,
  reports each alternative as a reading (N14), so there the readings of each
  combination add up, and the sum is not held by the bound: 65 such sets give
  65 readings, each one written by the author. An option that settles the
  ambiguity (N5, N6) leaves one combination, and the input reads. Recorded so
  it is not re-proposed: producing readings lazily still needs every
  combination to know whether one fails (N14); one answer per kind of
  ambiguity, as N5 gives for the numeric order, would assume that a writer
  who means a century by "1900s" means one by "1800s" too; a limit the caller
  sets gives one input two answers; and the first 64 alone would drop readings
  without saying so.

- **N20 — an era after a range or a list scopes every item** (amended,
  #668): an era phrase written
  after the end of a range is the start's too when the start has none:
  "500-400 BC", "from 500 to 400 BC", "500–400 гг. до н. э." and "с 500 по
  400 г. до н. э." are `-0499/-0399`, N3's arithmetic on both ends, in every
  range form and for a date of any precision ("June 500 - 400 BC" →
  `-0499-06/-0399`). A number of any width is a year with an era (N3), so
  "10-5 BC" is `-0009/-0004`, "44-3 BC" is `-0043/-0002` and "20000-10000
  BC" is `Y-19999/-9999`. The start is
  noted `EraDistributed`, except where it reads the same without the era:
  "100-200 AD" is `0100/0200` with no note, and "10-50 AD", whose start is no
  year alone, is `0010/0050` with one. **No other reading is reported**: a
  start after year zero with an end before it ends before it starts, so the
  shared era is the one reading that can hold. Where it too is out of order
  ("400-500 BC") the input is an impossible date (N14).
  **What states its own era has nothing shared with it**: a start with a
  minus sign ("-1985-4 BC" → `-1985/-0003`), and a range with its era on the
  start alone ("500 BC to 400" → `-0499/0400`). Nor
  is an era shared with a start that states no year: the year N16 lends it has
  the era already ("January 12 - 5 BC" → `-0004-01-12/-0004`), and a bare
  number before an end with a month may be a day: "12-15 January 5 BC" is
  `-0004-01-12/-0004-01-15` (N16), and "12 - June 5 BC" is refused. **A number
  from 1 to 31 beside a month, with no era of its own, is a day whatever the
  calendar says of it**, so that item states no year either: "April 31 - 5 BC"
  and "April 31 or 5 BC" are impossible dates (N14), as "31 April - 5 BC" is,
  while "April 30 or 5 BC" is `[-0004-04-30,-0004]`. An era beside the number
  makes it the year (N3: "April 31 BC" is `-0030-04`), and a number above 31 is
  one ("April 45 - 5 BC" is `-0044-04/-0004`).
  **Centuries share it too**, with the century word: "3rd-2nd century BC" and
  "VII–VI вв. до н. э." are `-02XX/-01XX` and `-06XX/-05XX`, each end the mask
  N2 gives it. The 1st century BC is a set, which is no interval's end, so a
  range with it on either side has no form and is refused (N2, N14):
  "2nd-1st century BC", "1st century BC - 1st century AD".
  What N4, N5 and N10 say holds once the era is shared. An end of two digits
  that opens with 0, after a start of more than two, is a shortened year,
  which no BC start takes: "510-08 BC" is an impossible date, while "510-8 BC"
  is `-0509/-0007` and "106-43 BC" is `-0105/-0042`. "1985-4 BC" is a month
  (`-1984-04`); a sub-year code is EDTF's notation and no prose, so in
  "1985-30 BC" the second number is a year, `-1984/-0029`. A qualifier over
  the range goes to both ends ("circa 500-400 BC" → `-0499~/-0399~`).
  **The rule is one for a range and for a list**, joined by "or" or by "and".
  An era after the last alternative is that of every earlier one that states a
  year or a century and no era: "500 or 490 BC" is `[-0499,-0489]`, "June 500
  or July 490 BC" is
  `[-0499-06,-0489-07]` and "before 500 or 490 BC" is `[..-0500,-0489]`, each
  noted `EraDistributed` as in a range. An era on an earlier alternative alone
  is not shared forward: "500 BC or 490" is `[-0499,0490]`. **The era serves
  them whichever side of its year it is written on**: "40 or AD 50" is
  `[0040,0050]` and "10 - AD 50" is `0010/0050`, and the year may open its
  date ("500 or 490 BC June" → `[-0499,-0489-06]`). **An era that opens a list
  or a range serves all of it**: "AD 50 or 60" is `[0050,0060]` and "AD 5 - 10"
  is `0005/0010`, where an end that N4 reads as a shortened year stays one
  ("AD 1914 - 18" → `1914/1918`). **There is one reading**, as for a mark
  after a list (N10): a writer who means a year after year zero beside one
  before it writes its era.
  Recorded so it is not re-proposed: two readings, the shared era and the era
  on the last year alone, would make every BC list ambiguous.
  Recorded so it is not re-proposed: a number that is no day of its month read
  as the year of a shared era ("April 31 or 5 BC" as `[-0030-04,-0004]`).
  Nobody could tell from the text that 31 is a year where 30 is a day.
  Recorded so it is not re-proposed: an era on the start alone can mean a span
  across year zero, and nothing in the prose says it does not; the reversed
  reading cannot hold for any input, so it is not reported beside this one;
  and a form for a range that ends in the 1st century BC (`-01XX/0000`, or a
  year with significant digits) would state a year or an estimate the prose
  does not give.

- **N21 — a time of day follows a complete day:** "12 April 1985 at 23:20:30"
  and "12 April 1985 23:20:30" are `1985-04-12T23:20:30`. The time is complete,
  two digits each of hours, minutes and seconds, as the profile has it (A.4.3).
  After it may stand UTC, alone or with a shift written onto it: "… at 23:20:30
  UTC" is `…T23:20:30Z`, "… UTC+04:30" and "… UTC-05:00" are the shift of hours
  and minutes, and "… UTC+04" is the shift of hours. Each hyphen of the
  repertoire is its minus sign. The time and its UTC are one token, so that
  hyphen cuts no range.
  The day is any writing of a complete day, and each reading of it takes the
  time: "1985-04-12 at 23:20:30", "the 12th of April 1985 at 23:20:30", and
  "12/04/1985 at 23:20:30", which has two (N5). A date of less than a day, one
  with an unspecified digit or a qualifier, and anything else have no time of
  day (A.4.3): "April 1985 at 23:20:30" and "circa 12 April 1985 at 23:20:30"
  are refused. Core says which time exists, and one it refuses makes an
  impossible date, as a day does (N14): "12 April 1985 at 25:00:00".
  A date and time is an alternative (N14), and it is no operand (N8) and no end
  of a range (N18). "At" and "UTC" are rows of the language's table. The digits
  are no language's, so Russian, which has no such row, reads the plain time
  alone ("12 апреля 1985 23:20:30").
  Recorded so it is not re-proposed: a time without seconds, and one with a
  named zone ("23:20 CET"), because the profile has neither (A.4.3).

## 4. Test ceremony

- `tests/traps.rs` / `tests/traps_ru.rs` — the acceptance trap lists; every
  expected output is re-parsed in core and its level asserted.
- `src/properties.rs` — the composition rules, each asserted once
  (#368): range forms agree; "A or B", where every alternative reads alone,
  states its year and takes no era of another, is the one-of set of A and B
  (N14), each read in the numeric order the two settle together (N5), or is
  refused exactly when its
  readings are too many to list (N19);
  before and after compose: a form gives what its meaning gives over the
  operand's readings, each qualifier on the part of the date the reading has
  it on, and is refused where that has no form over any of them, a period
  takes the operand's start or end as
  written, and no form states a year where the end it reads states none (N8,
  N14); case
  and whitespace never change an answer (N18); every emitted string
  re-reads as itself (N13); an option changes only what it resolves,
  whatever the other options are (N5, N6); no `XXXX` beside a stated year
  (N9); every reading is canonical, reparses to its value and
  is reported once; letters beside a century word are a century exactly
  when they are a Roman numeral by its form (N15); and alternatives
  without a year, periods among them, take the one the others state, or the
  list is refused when those do not state one year (N16); a date with an era is
  that date in the year the era gives, for every era phrase in each place it may
  stand (N3); the day after a year and a month's name gives the date with the day
  before them (N5); a qualification symbol in round brackets gives what the bare
  one gives (N10); a hyphen that touches a year gives the date in the
  negative year and the range, each where N4 says it reads; every
  season word with two adjacent years has the readings of N17; two
  all-numeric dates in one text are read in one order (N5); a solidus between
  two items gives what a range sign gives there, then what an "or" gives, alone
  and under each before/after phrase (N4); a lower and an upper bound joined
  by "and" are the range between them (N8, N14);
  a year with any end of one or two digits has the range N4 reads, with the
  date N13 names beside it, in every range form and across a solidus; and a year
  with a hyphen for each unknown digit reads as the year with an `X` for each,
  and after that, where it has three known digits and the first reads, as that
  year left open, alone, at the end of every date form in words, and in every
  range form, list and before/after phrase, with every qualifier (N2); and a
  list of three items or more with commas or semicolons and one word is the
  list with that word between every two, and with no word is that list for "or"
  and then for "and" (N14). The rules
  of an era and of a hyphen run over every form of `year_forms`, the one
  list of the date forms that hold a year. A range or a list that writes an
  era, the word "century", a century's ordinal, a decade's century or the
  month and year of a day once is the text that writes it on every item, for
  every era phrase, century word, part of a century, decade, month, range
  form, "or" and "and" word (N1, N2, N6, N16, N20). A phrase written for a
  value has one reading, and it is the value: each list joined by "and" (N14),
  each range of units (N8), each interval with an unknown end (N4), each name
  of a part of a year (N7), each day with its time (N21), each choice of a
  qualifier for each part of a date (N10), each decade, century and millennium
  by its years (N2), each date with an unknown part (N9), each year beyond four
  digits (N3) and each year with an estimate (N6). The proptest engine
  (`src/properties/proptests.rs`) builds its atoms from every row of every
  language's tables and its compositions from every range pair, "or" and "and"
  word, before/after phrase and phrase around a date, so a new row or language
  is covered without a new test. Periods and dates with a time of day are
  drawn beside them. No rule has options of its own: each takes those it runs
  under, and the engine draws them whole, any language, any numeric order or
  none, and any of the
  hundred default centuries or none. The `normalize` fuzz target takes the
  same options from its input, with the text, and drives the same checks over
  them. The constructive tests live there too: for every century 1 to 99 on
  each side of year zero, century parts partition ISO's century exactly as
  one-of ranges, and a qualified part is that range with the qualifier on both
  ends (N1); for every century 2 to 99 BC, the mask holds exactly the
  century's years, and the 1st is the set of its own (N2); and BC years.
- `src/outputs.rs` — the outputs record (`tests/fixtures/outputs/`): what
  every row of every language's tables reads as, with the inputs no row
  yields from `tests/fixtures/natlang/normalize-inputs.json`. Every note,
  refusal reason, table row and option is in it, each held by a test.
- `tests/oracle.rs` over
  `tests/fixtures/natlang/python-edtf-natlang.json` — the python-edtf
  corpus, bucketed: `agreements` (enforced equal), `divergences` (enforced
  to OUR documented output, each citing an N-decision, each recording their
  ism), `not_adopted` (their extractions/guesses, enforced `NoMatch`).
  python-edtf is an **oracle, not an authority**: agreement is evidence,
  divergence is documented policy, and this crate takes precedence.

## 5. Non-goals

Freeform NLP, sentence extraction, multilingual guessing without tables,
wall-clock-relative dates ("last summer"), and any output that does not
parse in `edtf-core`.

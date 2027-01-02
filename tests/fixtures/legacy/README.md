# Legacy cross-check fixtures

Copied read-only from monument-legacy on 2026-07-25. These are **oracles for
cross-checking, not authorities** — where they disagree with `docs/spec-notes.md`
(our ISO 8601-2 Annex A reading), the spec wins and the disagreement gets a note.

- `edtf-conformance-corpus.json` — parser-agnostic corpus built from Annex A
  examples + adversarial cases (53 valid across levels 0–2, 9 invalid), with
  earliest/latest bounds conventions designed for the Postgres layer
  (open end `..` → ±infinity, unknown end → null, un-date-boundable years → null).
  `edtf-postgres` departs from the last of these: a day outside the Postgres
  date range saturates to `-infinity` / `infinity`, and NULL means only an
  unknown bound (#304).
- `edtf-golden.json` — behavior snapshot of the old edtf.js/plv8 engine
  (63 entries with min/max epoch-ms, type, qualification flags).

Known edtf.js-isms already spotted (do NOT carry over):

- `"198"` bare decade is valid in edtf-golden.json; bare decades are not in
  Annex A and we reject them (spec-notes §5).
- `"1985-04-12T23:20:30+15:00"` is a syntax error in edtf-golden.json, and was
  in the corpus's `invalid` list: edtf.js ends a shift at +14:00. ISO 8601-1
  4.3.13 makes a shift an hour of 00 to 23 and a minute of 00 to 59, so we
  accept it, and its row is no longer in that list.
- `"2001-21"` and `"2001-24"` have months in edtf-golden.json, and had those of
  the northern hemisphere in the corpus. ISO 8601-2 3.1.3.1 and 4.8.1 give a
  season none, so its bounds are its year's (spec-notes D12), and the corpus
  rows say so.

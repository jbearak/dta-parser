# Labels on `.`, casts that lose, views across calls: an eleventh round

Sonnet and GPT Astra read the code again after
[ADR 0060](0060-tenth-robustness-round.md). Sonnet ran about 43
million mutated files with overflow checks and debug assertions: 16.8
million through the Rust core, each accepted one compared across
serial, parallel, chunked, budgeted, single-column, preview and
listed-row reads; 21.6 million through npm, half with three-row blocks
and a tiny budget; and 4.8 million through R. Seeds included haven 14
and 15 files, pandas 114 and 117 to 119 files in both byte orders, and
files heavy in strLs and value labels. It found no crash, hang or wrong
value. Astra looked for wrong results.

## Reading

**A value label on `.` labels nothing.** No writer makes such a table,
and ADR 0060 left the damaged ones as they were: npm and dtatools
showed the label on `.`, dtaparser showed none. The core now drops the
entry, as it drops a set with no name, so all three show `.`
unlabelled and the file stays readable. A value past `.z` reads as
`.`, so a label on one is dropped too. dtaparser's check that a
categorical labels no `.` had nothing left to find and is gone; a
categorical whose `.r` label was moved to `.` now reads as a
categorical with `.r` unlabelled.

**npm's `readColumns()` refuses a range that is not an object.** A
number or an array, such as `readColumns(["x"], 1)`, had no `start` or
`count` and read every row.

**A read's parts are handed over without taking the reserve back.**
Every module call took back the 1 MiB reserve that an out-of-memory
failure frees, which can grow memory and so detach every view of it.
The package holds one part of a read while it asks for the next, so a
release at the wrong moment gave a dictionary column wrong values or
a plain string column a `TypeError`. Sonnet showed this with a test
build that released the reserve on purpose; in ordinary reads near the
memory cap, every read that freed the reserve failed with
`DTA_TOO_LARGE` first. `dta_column_part` and `dta_column_mode` only
look at what the read left, allocate nothing, and now leave the
reserve alone.

## Writing

- npm's `writeDta()` copies each variable's values as soon as it
  reads them (a binary strL's bytes and a dictionary's codes
  included), then reads the variable's other fields once, before it
  reads anything else it was given. The dataset's own fields follow,
  each read once, with each characteristic copied as it is read. Getters on values, names, labels
  or the dataset's fields ran between the checks: one that shortened
  an array, or a resizable buffer, wrote the rows past the new length
  as 0 or wrote a file of fewer rows. A string column's own iterator
  could put one row's bytes under another's text. Now a getter can
  change only what is not yet read, and a row it empties is an error.
  A `Float64Array` is copied by the typed arrays' own getters, so its
  values are those it held when read, not when the module copied it
  (ADR 0059 copied them later). The copies cost about 13% of a write
  from plain arrays (2 million rows each of numbers and strings), and
  a `Float64Array` column's size in memory while the write runs.
- `save_dta()` refuses a `Date` whose `format` is not a `%td` one, and
  a `POSIXct` whose format is not a `%tc` one. A `Date` given `%tc`
  was written as days under a format of milliseconds, so 1970-01-02
  read back as 3.654 seconds past 1960.

## dtatools

- Casting into a `float` column, as `rows_update()` does, refuses a
  number a float does not hold exactly, or one from 2^127 up, which a
  float keeps for missing codes. 16777217 was saved as 16777216.
- Casting a `dta_num` into another refuses a value the first labels
  and the second does not. The value arrived without its label. Labels
  on codes no row holds are left behind, as before.

## Other npm fixes

- `dtaKeys()` sizes its result by the array's own length, not a
  `length` property set on it.
- `formatValue()` shows a `%tc` past JavaScript's last millisecond as
  the plain number. It checked only the day, so a second past
  midnight of that day showed as a date.

## Left as they are

- A text strL holding a NUL inside reads with the NUL in npm. pandas
  writes such a file and reads it back the same way; haven cuts the
  text at the NUL, and dtaparser stops with an error because R strings
  cannot hold a NUL. npm's writer refuses the NUL because R and haven
  cannot read it back, not because the file is damaged.
- A variable named `""` and a NaN that is not a missing code are read
  as the file has them. R cannot reach a column named `""` by name and
  shows the NaN as `NA`.
- The npm publish workflow's token, as in
  [ADR 0056](0056-sixth-robustness-round.md).

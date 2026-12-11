# Surrogates, one path, labels that change in casts: a tenth round

Sonnet and GPT Astra read the code again after
[ADR 0059](0059-ninth-robustness-round.md). Sonnet read the unsafe
code, the bridges and the workflows, and found nothing high or medium.
Astra looked for wrong results.

## npm

- `writeDta()` refuses text holding half a UTF-16 surrogate pair, in
  string values, value labels, variable and data labels, notes and
  characteristics. The encoder wrote it as U+FFFD, so the file held
  other text than was given. Paths were already refused (ADR 0055).
- `writeDta()` copies a binary strL by the typed arrays' own getters,
  as it copies number columns since ADR 0059. A `Uint8Array` whose own
  `length` said 1 had one of its two bytes written.
- `missingCodes()` reads a `Float64Array` by the same getters. A view
  whose own `byteOffset` said 0 gave the codes of rows before it.
- `formatValue()` counts JavaScript's date range from 1970, as
  JavaScript does. It counted from 1960, so `%td` showed 275760-09-13,
  the last date, as a plain number, and accepted days before the
  first.

## R

- `save_dta()` and `read_dta()` take one path. Given two, `save_dta()`
  wrote the first and returned both.
- `read_dta()`'s `skip` and `n_max` take whole numbers, as npm's
  `start` and `count` and haven's do. R rounded `0.9` down.

## dtatools

- Casting a `dta_num` into another refuses a code the two label with
  different texts, as combining does since ADR 0059.
  `rows_update()` casts the update into the table's column, so an
  answer labelled "No" showed as the table's "Yes".
- `[<-` and `[[<-` on a `dta_num` refuse a factor, a `Date`, a list or
  text, as `c()` does, and a `dta_num` labelling a code otherwise. A
  factor was stored as its level positions: `x[1] <- factor("99")`
  saved 1.
- vctrs sees `.` as missing: `coalesce(x, 7)` fills it and
  `tidyr::drop_na()` drops it. `.a` to `.z` stay values, with their
  own keys. Ordering and comparisons are as before.
- `x == NA_character_` is `x == "."`, as `x == NA` is `x == .`. It gave
  `NA` for every row.
- `val_label(x, NULL)` gives `character(0)`, not an error from C.

## Left as they are

- A damaged file whose value label table labels `.` reads as before:
  npm and dtatools show the label on `.`, dtaparser does not. No
  writer makes such a table, and dtaparser's factor checks already
  treat it as a stale categorical.
- npm stores a string column's offsets in a `Uint32Array`. A column of
  4 GiB of text would wrap them, but its bytes cannot be copied into
  the module's 4 GiB memory first, so the write fails instead.

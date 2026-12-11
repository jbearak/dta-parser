# Malformed files and odd inputs: a fifth round

Sonnet and GPT Astra read the code again after
[ADR 0054](0054-fourth-robustness-round.md). Sonnet also ran 55,000
mutated and truncated copies of the fixtures through the npm package and
found no uncoded error, no `DTA_INTERNAL` and no read slower than two
seconds. Neither found a problem in the Rust core's handling of
truncated files, the wasm string code or the R C bridge.

## Paths

**A Node path with half a UTF-16 surrogate pair is `DTA_INVALID`.** Node
spells a lone surrogate as U+FFFD, so `writeDtaFile("a\uD800.dta")`
replaced `a�.dta`, another file. `openDtaFile` refuses such a path
too.

## Reading

**A sort key named again ends the sort list.** A list of `2, 1, 2, 0`
was read as sorted by the second, first and second variables, which the
writers then refused. The leading keys still say how the data is sorted,
so the list now stops at the first repeat.

**R's `read_dta()` refuses 2^31 rows or more before it reads them.** A
tibble cannot hold that many, and the rows were read before tibble said
so. The error suggests `skip` and `n_max`.

**`readRowsAt()` and `readColumns()` check their arguments.**
`readRowsAt(5)` read no rows, since `Float64Array.from(5)` is empty; a
list of rows must now be an array or typed array. A `strings` option
other than `"plain"` or `"dictionary"` read plain strings; it is now
`DTA_INVALID`. Columns asked for must be an array: `readColumns(5)` read
none. A hole in that array is `DTA_OUT_OF_RANGE`, as any other unknown
column is: `map` skipped it.

**`openDta()` takes only a `Uint8Array`.** `null` gave an uncoded
`TypeError`, and an array or a string gave `DTA_IO` at byte 0.

**`formatValue()` does not throw.** `null`, `undefined` or an object
that is not a missing value show as `.`, and when a lookup in the labels
throws, the value is formatted as if unlabelled.

## Writing

**`writeDta()` checks the shape of what it is given.** A name, label,
format or note that is not a string, notes or a sort order that is not
an array, a value label set that is not a `Map` (a `Set` was written as
an empty set), and a variable or
characteristic that is `null` or a hole each gave an uncoded
`TypeError` from inside the writer. Each is now `DTA_INVALID`. A string
`sortedBy` was read as the list of its characters. `null` for an
optional part is still taken as absent.

**`save_dta()` refuses metadata it would change.** The data label,
timestamp, a column label, a note or a characteristic that is `NA` was
written as `""`, and only the first of a data label or timestamp of
several was written. Each is now an error.

**`save_dta()` refuses value labels on strings, dates and date-times.**
A .dta file labels only numbers, and these labels were dropped without a
word. Recode the column as labelled numbers, or drop its labels.

**`as_dibble()` refuses a column without one value per row.** A matrix
column, or a data frame whose row names give fewer rows than its columns
hold, made a dibble of two rows with a column of four values.

**`-0` and `0` are one code to label.** `with_labels()` took them as two
codes, `val_label()` then gave the first label for both, and the writer
refused the pair. They are now one code, so giving both is an error.

## Left as they are

- `parts[[f()]][, x] := v` calls `f()` twice, once to read the target and
  once to assign it, as base R's `parts[[f()]]$x <- v` does.
- A variable may name a value label set the file does not define, and
  the writers take that name as given. Files hold such names, and a
  file read and written back keeps them.
- If the module cannot make room for the last of a write's metadata,
  the write's sink stays registered, and what it holds stays reachable. Seen in the
  code only.
- `characteristics()` checks for room for four times its section on
  wasm32, which may be short for a large file before release 110 of
  empty records. Seen in the code only.
- `formatValue()` keeps the missing-value keys it found in a label map
  while the map's size and those keys stay the same. A key for another
  missing value swapped in for an unrelated key at the same size is not
  seen until the map changes again. Looking again on each miss would
  rescan a large map for every unlabelled `.a`.
- Column objects (`{ kind: "number" }` and the like) whose arrays are
  missing, a `null` range or options object, and `type: null` on a
  string variable still give uncoded errors or `DTA_INVALID` as before.
  Typed callers cannot pass them.
- A characteristic value that is a one-row matrix of several texts is
  written as its first.
- `dibble()` gives a whole-number column `long` storage and a `Date`
  column `%td` with `long` storage, so `.Machine$integer.max` or a
  fractional day is an error on save. It is an error, not a change, and
  `save_dta()` on a plain data frame writes both as doubles.

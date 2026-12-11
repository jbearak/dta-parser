# Labels, dates and changing columns: an eighth round

Sonnet and GPT Astra read the code again after
[ADR 0057](0057-seventh-robustness-round.md). Sonnet read the unsafe
code, the bridges and the workflows, and found one way for a caller's
own code to change a column in the middle of a write. Astra looked for
wrong results: values that change in a write and a read, npm and R
reading one file or argument differently, and arguments that are
ignored.

## Reading

**A value label set with no name labels no variable.** A variable
without value labels names the set `""`. If a file held a set named
`""`, R gave its labels to every unlabelled numeric column, and npm's
`valueLabels(variable.valueLabels)` returned it for them. The reader
now drops such a set. No variable can name it.

**R prints a column whose label set is empty.** `val_label()` failed
with "replacement has length zero" on a column whose labels were
`numeric(0)` with no names, so `print()` and `str()` failed too. Such a
column comes from `with_labels(x, numeric())` or from a file with an
empty set.

## Writing

- `save_dta()` refuses value labels without names. `structure(1:2,
  labels = 1:2)` was written as an empty set.
- `save_dta()` treats a `format` of `""` as no format. A `Date` or
  `POSIXct` with `""` was written with a number's format, so it read
  back as a number.
- `save_dta()` writes two columns that share a set when they list its
  labels in different orders. Before, they were an error saying the
  labels differed.
- npm's `writeDta()` refuses value labels on a string column. It wrote
  the set's name on the column, but R reads the string without labels,
  and saving the data from R drops the name and the set. R's
  `save_dta()` already refused labels on strings. The Rust writer still
  allows them, and its pinned-bytes tests rely on that.
- npm's `writeDta()` checks each column's length again just before it
  copies the column into the module. A `values` getter that returns a
  shorter array on a later read, or a resizable `ArrayBuffer` shrunk by
  another field's getter, made the module read past the column, and
  other bytes from its memory were written as data.
- npm's `openDta()` and `writeDta()` take a `Uint8Array` subclass with
  its own `Symbol.toStringTag` as bytes. Before, both refused it.

## dtatools

`duplicated()` and `unique()` on a `dta_num` pass `fromLast` and
`incomparables` on. Before, they ignored both.

## Left as they are

- `save_dta()` writes the numbers of a column with a class it does not
  know, such as a `units` vector or a `ts`, and drops the class.
  Limiting the classes allowed could refuse columns that save now, so
  the documentation now says so instead.

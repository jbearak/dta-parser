# Files from others and the workflows: a seventh round

Sonnet and GPT Astra read the code again after
[ADR 0056](0056-sixth-robustness-round.md). This round asked what a
file someone else sent can do to the person who opens it, and what a
change to the workflows' actions could do to a release. Sonnet read
every `unsafe` block and the R and wasm bridges, and found them sound.
It ran about 48 million mutated files through the Rust core with
overflow checks, 9 million through npm and 3 million through R, and
630,000 random datasets through the writer. None crashed, hung or
disagreed with another read path. Astra looked for wrong results.

## Reading

**A release 119 file chooses its strL split once.** A 119 cell gives
3 bytes to the variable and 5 to the observation. haven 2.5.5 writes
2 and 6, as in 118 ([ADR 0005](0005-oracles.md)). The reader tried
3 and 5 first and fell back to 2 and 6 only when that found nothing.
But where an observation's low byte is 0, haven's cell for row 256
reads under 3 and 5 as row 1's, which exists. So rows 256, 512, ...
of a haven file showed the text of rows 1, 2, .... The reader now
chooses the split for the whole file, before any read. It reads the
cell where the first strL is stored, which names that strL under one
split only. If that cell does not, it reads the first 255 rows, whose
cells cannot be read both ways. Once the split is chosen, a cell it
does not find is an error, not a second try with the other split.

**A value label without its closing NUL is an error.** A damaged last
NUL in `Yes\0No\0` made the last label `No!`. A label at the very end
of the text, which is empty, still needs none.

**Before 117, a last characteristic record with a body is an error.**
Its length was not read, so the body was read as the first row.

## Printing

**R shows control characters in labels as escapes.** A variable label
or value label holding `ESC` sequences could retitle the terminal or
clear it when a `dta_num` column, a dtatools tibble or a dtaparser
labelled column was printed. C0 controls, DEL and C1 controls now print
as `\u001b` and the like. Other text, backslashes included, prints as
before. `print()` of the labels themselves, `str()` and `labelbook()`
already escaped them.

## Arguments

- `read_dta(factors = TRUE)` gives a code labelled twice its first
  label, as `val_label()` and npm do. It gave the last.
- `save_dta()` refuses a `format` that is not one string. A `Date` with
  an `NA` format was written with no format and came back as a number.
- `save_dta()` writes a column whose label set is empty.
  `with_labels(x, numeric())` made one, which it could not save.
- `read_dta()` and `read_meta()` refuse an `encoding` of more than one
  string. All but the first were ignored.
- npm's `formatValue()` shows a `Uint8Array` from another realm, or
  one with its own `Symbol.toStringTag`, as bytes, not as missing.
- `readRowsAt()` refuses a `DataView` from another realm, which read as
  no rows.
- `writeDta()` refuses `valueLabels` given as a `Set`, whose sets were
  dropped, as it already refused a `Map`.

## Workflows

**Every action is pinned to a commit.** Tags and branches such as
`@v4` and `dtolnay/rust-toolchain@stable` can be moved to other code,
and the publish jobs hold tokens that publish to npm and GitHub Pages.
Each `uses:` names the commit its tag pointed to on 2026-12-10, with the
tag in a comment. Updating an action now means changing its commit.
`actions/upload-pages-artifact` names `actions/upload-artifact@v4` by
tag inside it, so the Pages job now makes the archive itself and
uploads it with the pinned `upload-artifact`.

## Left as they are

- `save_dta()` writes a haven `labelled_spss` column's user-defined
  missing values (`na_values`, `na_range`) as numbers, as
  `haven::write_dta()` does. A .dta file has no such missing values.
  Refusing the column or recoding them is a decision for its own
  change.
- A factor or a `vctrs` combination of labelled columns drops the
  `label_set` attribute, so columns that shared a set come back from a
  save with a set each. The labels are kept.
- `writeDtaFile()` given a relative path, while a `variables` getter
  changes the working directory, leaves its staging file in the first
  directory. Only a caller that changes directory mid-call can do it.
- No Dependabot updates for the pinned actions; they are updated by
  hand.

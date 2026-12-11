# Wrong results from odd inputs: a sixth round

Sonnet and GPT Astra read the code again after
[ADR 0055](0055-fifth-robustness-round.md). Astra looked for inputs
that give a wrong result without an error: round trips, damaged files,
and the npm and R packages disagreeing. Sonnet also ran about 27
million mutated files through npm, 14 million through the Rust core
with overflow checks and 2 million through R, and found nothing there.

## Time and memory

**A file cannot make R's string dictionary slow.** The table that finds
a string column's distinct values hashed them with fixed constants that
can be inverted, so a file could hold many values whose hashes differ
but fall in one bucket. A 6 MB file of 400,000 such 16-byte strings
took 7.3 seconds to read; it now takes 0.1, as an ordinary one does.
The hashes are keyed at random for each read, as strLs' already were.

**R's bridge makes no slice from an empty vector's data.** R gives that
data as the address 1, which is not aligned, and a slice must be even
when empty. A build with Rust's debug checks aborted on
`read_dta(n_max = 0)` and on saving a data frame of no rows; release
builds did not, but nothing promised they would not.

## Writing

**A sort order the rows no longer follow is cut where they break it.**
A dibble read from a file sorted by `id` kept its `sort_order` through
`d[2:1, ]` and `dplyr::arrange()`, and `save_dta()` wrote the reordered
rows as sorted by `id`. `writeDta()`'s `sortedBy` was taken on trust
the same way. The writer now checks each pair of neighbouring rows and
writes only the leading keys the rows follow: numbers before `.`, then
`.a` to `.z`, and strings by their bytes. This costs one pass over the
key columns. The order is shortened rather than refused, as a sort key
dropped from the columns already was: what is left is still true.

**`save_dta()` and `dta_num()` refuse labels that are not numbers.** A
factor given as a column's `labels` was taken as its level positions,
so `ten` on the level `"10"` labelled 1, not 10.

**`writeDta()` refuses `valueLabels` given as a `Map` or an array.**
Its sets were read with `Object.entries()`, which finds none in a
`Map`, so the file named a set it did not hold, and names an array's
sets `0`, `1`, ....

**`writeDta()` takes typed arrays of another realm.** A `Float64Array`
from a `vm` context or another frame was refused as 64-bit integers,
and a `Uint8Array` there was not taken for binary bytes.

## Reading

**Columns sharing a value label set share it after a round trip in
dtaparser.** `read_dta()` gave each labelled column its labels but not
its set's name, and `save_dta()` names a set after its column, so two
columns sharing `yesno` came back with sets `a` and `b`. A set not named
after its column is now in the column's `label_set` attribute. dtatools
already kept it.

**A code labelled twice in one set takes its first label in npm, as in
R.** Such a file is damaged; npm gave the last label and R the first.

**Notes are `note1`, `note2`, ... with numbers of any length and no
leading zero, everywhere.** The core read a note's number as a 32-bit
integer, so `note4294967296` was neither a note nor, in R, a
characteristic, and was lost on saving. `note01` was a note in R and a
characteristic in npm, which then dropped it on writing. `note0` (the
count) and the notes are what the writers leave out of the
characteristics.

**`read_dta(col_select = c(new = old))` is an error.** Both R packages
dropped the new names, so `c(a = x, b = x)` gave two columns `x`. Rename
after reading.

**`readRows()` needs a start and a count.** `readRows(0)` read every
row, then gave none.

**A closed reader's value labels are `DTA_CLOSED`.** Labels read before
`close()` were still given after it.

**`formatValue()` shows `%-d` as a date**, as R reads it.

## CI

**`ci` and `r-packages` workflows read the repository only.** They had
the default token permissions; the publish job still asks for its own.

## Left as they are

- `readRows()` of a whole large file makes an array per row, about 90
  bytes per byte of a file of one-byte columns. It reads what it is
  asked for; `readColumns()` is the way to read a whole file.
- The npm publish workflow gives its whole job the token that publishes,
  and installs the latest npm. Splitting the build from the publish
  cannot be tested without a release, so it waits for the next one.

- A variable naming a value label set the file does not define keeps
  that name in npm, but R reads such a column without labels and so
  without the name, and writes it back without one. ADR 0055 said a
  round trip keeps the name; that holds for npm only. The name labels
  nothing.

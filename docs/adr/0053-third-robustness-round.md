# Malformed files and odd inputs: a third round

Two reviewers, Sonnet and GPT Astra, read the code after
[ADR 0052](0052-second-robustness-round.md). Sonnet also fuzzed the
reader with about 2 million mutated fixtures and found no panic. Most of
what they found is in the writers, where a value came back different
from the one passed in and nothing said so.

## Reading

**R keeps a `%tc` time's milliseconds.** The bridge divided by 1,000
before it took off the 1960 offset, so the rounding happened at the
size of the seconds since 1960. A time 0.001 s after 1970 came back as
0.00099998712539672852 s and printed as `.000`. It now subtracts in
milliseconds, which is exact, and divides last. `save_dta()` multiplies
before it adds, for the same reason. haven 2.5.5 still divides first,
so the two now differ by about 1e-8 s on such values. pandas reads the
whole milliseconds.

**A row count past 2^53 is an error in R and JavaScript.** Both count
rows in doubles, so a file of no variables claiming 2^53 + 1 rows
reported 2^53. The npm package gives `DTA_TOO_LARGE`, and R says it
cannot count them.

**A preview read stays serial.** A native read that went to worker
threads ignored `set_preview` and kept no stored lengths. Previews now
read on one thread, as reads with a budget already did.

**Factors of one label set share their levels in R.** Each column built
its own copy of the set's levels. Columns whose values all have labels
now share one, as their `labels` attribute already did (ADR 0052).

**The wasm module reuses a closed reader's slot.** The handle table
only grew, about 1 KB per file opened, and the module is replaced only
when no file is open. A program that kept one file open and opened and
closed others filled the module's memory. Closing one of two readers
built on the same read function also cut the other off from its file;
each reader now registers a function of its own.

## Writing

**strL texts are hashed with std's keyed hash.** The writer finds
repeated strLs with a hash table. Its multiply-and-rotate hash gave
texts built for it one value: flipping the top bit of one word and
bit 4 of the next leaves it unchanged. 65,536 such strLs (16 MB) took
22.7 s to write natively, since each was compared with all the others.
With `RandomState`, they take 0.03 s natively and 51 ms through
`writeDta`. Distinct strLs cost a little more to hash: on one machine,
writing 200,000 1 KB strLs went from 0.14 s to 0.18 s, and 20,000 of
16 KB from 0.21 s to 0.24 s. wasm has no source of random keys, so
there the keys are fixed. SipHash with known keys still has no
collisions built in, as the old hash did.

**`writeDtaTo` hands the sink copies.** Each piece was a view of the
module's memory, which the next piece reused. A sink that kept its
pieces, as a stream does, got other bytes. Copying costs 1% on a
400 MB `writeDtaFile`.

**The npm writer refuses what it used to change.** A string array with a
hole gave an uncoded `TypeError`. A value label that is not a string
emptied every label of its set. An invalid `Date` was written as
`NaN undefined NaN NaN:NaN`. A column read with `maxStringBytes` was
saved with its cut values. Each is now `DTA_INVALID`. A string or
dictionary column object with no rows was written as double; it is now
a string variable.

**`save_dta()` refuses a factor with `NA` as a level.** Its label came
back as `""`. Rows can be `NA` instead, or the level can be named.

**dtatools looks columns up by position.** `as_dibble()` and
`labelbook()` took a second column of one name for the first, so its
data or labels were lost.

**The Rust writer refuses a NUL in a display format or the timestamp,
and a value label for a missing code past `.z`.** Readers stop those
fields at a NUL. A code past 27 wrapped the label's value.

## Left as they are

- `DTA_TEST_BLOCK_ROWS` set to a negative number makes the JavaScript
  read loop spin. It is for tests only.
- R's `read_dta()` opens the file twice, once for its metadata and once
  for its data. A file replaced between the two can give mislabelled
  columns. Our own writers replace a file whole (ADR 0051).
- R gives each string column of 4,096 rows or more a 64 KiB cache. It is
  bounded and in proportion to the file.

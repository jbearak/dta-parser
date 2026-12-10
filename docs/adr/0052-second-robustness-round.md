# Malformed files and odd inputs: a second round

A second review, after [ADR 0051](0051-strls-by-id-and-safe-writes.md),
found more ways a small file could cost a lot of memory, and more
inputs the writers turned into different data without a word. This
records what changed and what was left as it is.

## Reading

**R refuses a binary strL before reading it.** The reader gives a binary
strL in full on every row, and dtaparser rejected binary strLs only
once a chunk had arrived. A 1 MB file whose 4,000 rows point at one
1 MB binary strL took R 4.3 GB before the error; it now takes 89 MB.
`Reader::refuse_binary_strls` makes a binary strL an error as soon as
the strL index names one, and dtaparser turns it on.

**R makes each value label set's attribute once per read.** Every
column a set labels got its own copy of the set's codes and names, and
plain mode sorted them each time. A 1.7 MB file of 2,000 variables
sharing a 20,000-label set took 640 MB more and 0.8 s to read; now the
columns share one attribute, and the read takes 5 ms. R copies it when
a column's labels are changed, as for any shared attribute.

**A long of -2,147,483,648 is a number in R.** Stata's longs stop at
-2,147,483,647, but a file can hold the number below it, which is R's
integer `NA`. dtaparser read it as `NA`; the column now becomes doubles,
as it does for `.a` to `.z`, and the value is kept. haven and the npm
package read it as the number. pandas and readstata13 read it as
missing. That is their choice, not a bug in either.

**Text past R's string limit is an error.** Characteristics, notes and
labels went to R with their length cast to an `int`. A 2.3 GB
characteristic gave "negative length vectors are not allowed", and a
length past 4 GiB would have wrapped to a short, wrong string. Such a
text is now an error that says R cannot hold it.

**Sums of strL lengths are checked on wasm32.** With an adopted strL
index, a strL of nearly 4 GiB wrapped `head + n` and the module trapped,
closing every open file. It is now `DTA_TOO_LARGE`. `Reader::read`
reserves its columns fallibly too.

**An adopted strL index is checked more closely.** Two entries may not
share a payload's bytes, and a record's type byte must be exactly text
(130) or binary (129).

**JavaScript reads of more string rows than an array holds** (about 134
million in V8) give `DTA_TOO_LARGE`, not an uncoded `RangeError`.

## Writing

**The npm writer refuses numbers that are not numbers.** A boolean, a
`Date`, an array hole, or an object without a missing value's name was
written as 0 (#112). Each is now a `DTA_INVALID` `TypeError` naming the
variable or value label set. We chose an error over writing booleans as
1 and 0: the types already say numbers, and a guess at a boolean's
storage type would be one more rule to learn. A storage type must be
one of the five names; `"constructor"` was found on every object and
written as byte.

**`save_dta()` writes the rows the data frame has.** The row count came
from the first column, so a data frame with no columns wrote no rows,
and a matrix column wrote all its cells as one column. The count is now
`nrow(data)`, and a matrix or array column is an error. So is a
`bit64::integer64` column, whose doubles hold the integers' bits: 1, 2
and 3 were written as 4.9e-324 and the like.

**Label sets shared by columns must agree on `.a` to `.z`.** `identical()`
takes every `NA` as one, so a set labelling `.a` in one column and `.b`
in another was written with the second only. A label set named in
latin1 is now converted to UTF-8 where the column names it too; the
column lost its labels before. Text that is still not UTF-8 is an
error, where the bridge used to write `""`.

**A sort order may name a variable once.** A repeat pushed the list's
terminator out and cut the order short.

## Left as they are

- Text strLs repeated across columns are given once per column. The
  output holds a copy in each column anyway, and JavaScript's read
  budget counts each column's copy.
- Duplicate characteristics are written as given. A file read with
  them must save again.
- A tagged file missing its closing `</stata_dta>` tag is read, as
  other readers do.
- Lone surrogates written from JavaScript become U+FFFD, as with
  `TextEncoder` (ADR 0051).
- A replaced file loses its other hard links (ADR 0051). Writes do not
  `fsync`, and a killed process can leave its staging file.
- `read_dta()` and `save_dta()` use the first element of a vector of
  paths.

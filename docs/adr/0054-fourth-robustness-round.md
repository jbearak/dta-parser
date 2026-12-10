# Malformed files and odd inputs: a fourth round

Sonnet and GPT Astra read the code again after
[ADR 0053](0053-third-robustness-round.md). Sonnet also ran about
200,000 mutated files through R and JavaScript and found no crash or
hang.

## Paths

**A path whose bytes are not UTF-8 names its own file.** R handed the
path to Rust as lossy text, so `a\xe9.dta` became `a�.dta`:
`save_dta()` replaced that other file, and a second save to `a\xe8.dta`
replaced it again. In the C locale, R's conversion to UTF-8 wrote
`a\xe9.dta` as `a<e9>.dta`. On Unix the path now goes to the file
system as its native bytes. A path marked UTF-8 that the locale cannot
spell, such as `aé.dta` in the C locale, is an error: its native text
would be `a<U+00E9>.dta`, another file. `writeDtaFile()` read a link's target as UTF-8 the same way
and replaced the file its decoded name pointed to; a target that is not
UTF-8 is now `DTA_IO`.

**A replaced file's permissions are set on the open staging file.** They
were set by name after it was closed, so a name put in its place in the
meantime would have had its permissions changed instead.

## Reading

**Characteristics before release 117 are read through a window.** Each
record's head was its own read. A 100 MB file of empty records took
6.3 s to open, against 3 ms for an ordinary file of 10 MB; it now takes
0.28 s.

**A read after a failed read seeks.** A short read moved the file
position without the reader knowing, so the next read at the old
position took bytes from the wrong place.

**`readRowsAt()` refuses rows that are not numbers.** `null`, `true` and
`"1"` were read as rows 0, 1 and 1.

## Writing

**`save_dta()` refuses labels it would drop or change.** A `label_set`
of `""` wrote the column without its labels, and an `NA` label text was
written as `""`.

**The TypeScript copy recipe keeps a label set named `__proto__`.**
Assigning to a plain object set its prototype instead; the recipe now
builds it with `Object.fromEntries`.

## Left as they are

- One unlabelled value in a factor column gives that column its own
  copy of the levels. The cost is in proportion to the columns and
  labels.
- A dataset of rows and no variables written from TypeScript has no
  rows: `WriteDataset` takes its row count from its columns.
- An auto-encoding preview may decode the first character of a value
  differently from a full read, since it sees fewer bytes.
- A value label whose offset is the end of its text pool reads as `""`.
- `Reader::read_into` is an internal call, and its callers pass columns
  of the right kinds.
- A variable name of NUL bytes makes `:=` on a dibble an error. Renaming
  the column avoids it.

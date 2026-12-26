# Packed columns share their strings with copies, and their text with large subsets

A string column `read_dta()` returns holds the file's bytes and makes R
strings as they are used (ADR 0010, ADR 0011). R copies and subsets
columns in many places a user does not see, and each lost the work:

- A copy shared the bytes but not the strings made. `match()` and `%in%`
  copy their arguments, so `id %in% x` made every string of `x` on every
  call and threw them away. So did `merge()`, an assignment into a used
  column (`d$s[d$s == ""] <- NA`) and setting an attribute on one.
- A subset was a plain vector, so `filter()`, `arrange()` and `x[i]` made
  a string for every row they kept, even if the next step was
  `save_dta()`, which reads bytes.

## Copies

The strings made (the cache) now live with the bytes, in the part of a
column its copies share. A string made through one is made for all.

The cache is the only shared thing that changes, and a slot only goes
from empty to the one string it can hold, so sharing it cannot show. What
a caller may write to is never shared: when a column is assigned into, or
its data pointer is asked for, it gets a vector of its own. That is the
cache itself when no other column uses it, as before, and a copy of it
otherwise. "No other column uses it" is R's reference count, which can
say shared for a copy already collected; the cost is then one needless
copy of the pointers.

A read-only pointer gets a vector of its own too. It could point into the
shared cache, but C code may take such a pointer and then assign through
`SET_STRING_ELT`, and must see the new value through the pointer.

Once every string of a column without a dictionary is made, a copy of it
is a plain character vector. R reads each element of `match()`'s
arguments several times, through the column's methods if it is packed:
with only the cache shared, `%in%` on a used column of a million rows took
33 ms, and with this 13, the time a plain vector takes. Such a copy costs
8 bytes a row at once instead of when it is used, and `save_dta()` writes
it from its strings instead of the bytes: 34 ms against 21 for a million
10-character strings, 67 against 46 for 200-character ones.

## Subsets

A subset that keeps a good part of a column is a code per row into the
bytes and strings it shares with its source, the form a dictionary column
already had. It makes no string, and `save_dta()` writes it from the
bytes. A subset of a dictionary column is still a dictionary, whose
values may include some no row has, so `tab()`, `dta_group_id()` and
`is_missing()` read its codes; a subset of any other column has codes but
not distinct values, and is not offered to them as a dictionary.

The bytes live as long as any column that shares them, so a few rows must
not keep a large column alive. A subset shares them only if

- they, with their offsets and the cache, take at most **twice** the memory
  of the strings kept as a plain vector (8 bytes a row, and for each
  distinct value kept, but the empty one, 56 bytes and its text), and
- it keeps at least one row for every **eight** values, checked first and
  without reading the text, so that many small subsets of a long column
  cost what they did, and
- no more than half of the column's strings are made, unless it has a
  dictionary: copying pointers to strings that exist is as quick as
  writing codes, and leaves a plain vector.

Otherwise the subset is a plain vector of the strings kept, and only
those are made. In practice a subset of 10-character strings shares the
text from about 18% of the rows up, one of 200-character strings from
about 41%, and one that leaves out a single value holding most of the
text does not. The rule is measured against the original column, so a
subset of a subset of a subset keeps no more alive than the first would.

Measuring the strings kept stops as soon as they are worth half the text,
so a subset of most rows reads few of the lengths.

## What it costs

Strings made by `id %in% x` alone used to be dropped after the call. They
now stay with `x`, as those made by `x == "a"` always have: for a million
rows, 77 MB more for 10-character strings and 260 MB for 200-character
ones, until `x` goes.

`R_UnwindProtect` keeps its last result in its continuation token, which
kept the last column of each read alive until the next. With its strings
kept too that would have been worse, so the token is now emptied after
each read.

A subset that shares its text is read through the column's methods, where
it was a plain vector. A second pass over one costs about 6 ms more per
million rows, and at 4 million distinct rows `filter()` keeping half and
then using every string kept took 652 ms before and 809 now in one
benchmark, 697 and 720 in another. It is about even at 1 million.

## Measured

CPU time in ms, main against this change, one thread, median of 5
alternating processes on a busy laptop. "Used" means every string was made
before the call; the other rows start from a column just read.

| distinct 10-character strings | 250,000 rows | 1 million | 4 million |
|---|---|---|---|
| `ids %in% x`, used | 66 → 3 | 243 → 13 | 2,354 → 124 |
| `match(x, ids)`, used | 86 → 3 | 247 → 12 | 2,177 → 52 |
| `merge()`, used | 164 → 10 | 508 → 35 | |
| `x[i] <- NA`, used | 67 → 1 | 134 → 5 | 1,851 → 21 |
| `filter()` keeping 2% | 3 → 3 | 10 → 9 | 37 → 37 |
| `filter()` keeping 50% | 18 → 2 | 83 → 4 | 627 → 17 |
| `filter()` keeping 98% | 78 → 1 | 223 → 5 | 2,199 → 19 |
| `arrange()` | 113 → 2 | 383 → 7 | 2,692 → 29 |
| read, filter 50%, save | 76 → 12 | 207 → 36 | 779 → 128 |
| first `nchar(x)` | 82 → 76 | 419 → 442 | 2,639 → 2,589 |

With 200-character strings the ratios are alike (`arrange()` of a million
rows 725 → 8, `%in%` 522 → 28; read, filter, save 499 → 162). Dictionary
columns had little to lose: `%in%` is unchanged, `filter()` and
`arrange()` are 2 to 3 times faster.

For a million distinct rows, R's heap after `filter()` keeping half, with
the source, is 36 MB instead of 82 (10 characters) or 218 instead of 354
(200 characters); its peak is 55 instead of 97, or 236 instead of 370.

## Considered and rejected

- **No subset method.** Simpler, and no rule is needed, but `filter()`
  and `arrange()` then make every string they keep.
- **Sharing the text at any size, or by row count only.** The first keeps
  a large column alive for ten rows; the second does so for a subset that
  leaves out one very long value.
- **Making a column plain once all its strings are made.** It would free
  the bytes, but `save_dta()` after `x == "a"` would then write from
  strings instead of bytes.

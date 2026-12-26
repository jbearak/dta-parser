# strLs are indexed as far as a read's rows need

A cell of a strL variable holds the variable and observation of its
strL, not where that is, so the reader scans the strL section and keeps
an index. The first read of a strL variable scanned the whole section,
also for 100 rows of a file of 400 MB. R paid that on every
`read_dta(n_max = )`, and the npm package once per reader; on slow
storage it was most of the wait for a first page.

**A read that ends before the last row scans only as far as its rows
need.** Writers store strLs in order of observation, then variable
(haven, pandas, readstata13 and this library all do), and a cell points
to its own row's strL or to an earlier one's. So the reader looks up the
last strL, in that order, that the rows' cells name, and scans until a
record comes after it. The next read goes on from there: reading a file
page by page scans the section once in all. The first window is 64 KiB,
and each one after it is twice as large, up to 1 MiB.

**These take the whole scan, as every read did before:**

- a read that includes the last row, before its rows are read, so a
  read of a whole file finds the damage it found before, at the same
  point. (The npm package reads more than a million rows in several
  calls. There the call that gets that far finds it, at the latest the
  last.)
- `strlIndex()`, which gives the index of the whole file, with the same
  bytes whatever was read before.
- release 119, where how a cell splits into variable and observation is
  decided from the whole index.
- a file whose records are out of order, from the first one that is.
  This library wrote strLs variable after variable until November 2026.
- a cell whose strL the scan did not find where it should be.

The scan never starts over for these: it goes on to the end.

## Damage

**A value is the right one, or an error.** The scan checks what it
checked before (each record's tag, type, id and length) for the records
it passes, and it passes one record more than the rows need. A wrong
length gives a wrong text, and what shows it is that no record follows.
(One case gets past that: a strL that holds what looks like records, as
a stored `.dta` file does, with a wrong length that ends just where one
of those begins. The first rows then give the shortened value, and a
read that goes further the error.)

An id listed twice is an error only once the scan has reached the
second record: 100 rows of such a file now read, where every read of a
strL variable failed. Of two records with one id, the first is taken
while the records are in strict order. That is the right one if one id
in the file is damaged. If the first record were the damaged one, its id
would be out of place among its neighbours, or equal to the next one's;
either ends the partial scan. A test gives each record of a small file
every id near it, and reads each row: right, or an error. A file built
with two records under one id has no right answer. Its first rows show
the first one, and a read that needs more is an error.

So damage past what a read needs is not reported by that read. A caller
who wants a file checked can read its last row, or call `strlIndex()`.

**A failed read does not lose the scan.** What was scanned is kept, and
the next call goes on from there; before, it started over, so a scan of
hundreds of reads from storage that drops one now and then might never
finish. After any other error (damage, or no memory) nothing is kept.
The bytes may have been wrong only that once, and memory that held the
index is free for the next read.

## The index

A partial index is in the file's order, and lookups search it by
observation, then variable. Once whole it is sorted by variable, then
observation, as before, which is also the order `strlIndex()` gives.
A strL's id (ADR 0051) is its place in the index, and callers keep ids
across the calls of one read. If the index was used while partial, it
therefore keeps each strL's place from then, at 4 bytes a strL. That is
only for files where sorting moves strLs: those with several strL
variables.

Lookups start from the strL found last for the same variable. One
starting point for all variables missed on nearly every row that names
strLs of two variables, or repeats an early one.

An open npm reader that has read some of a file's strL rows holds up to
1 MiB more, the scan's last window, until the scan is done or the
reader closed.

## Cost

The first 100 rows of a 406 MB file with 80,000 strLs, in npm, take
17 reads and 1.5 MB instead of 400 reads and 405 MB: 0.75 ms instead of
27 ms in the page cache, and 2.3 ms instead of 138 ms from an SSD. A
page in the middle takes about half as long as before. The last page
and a whole column take the scan they took, and a file stored variable
after variable gains nothing when both variables are read.

## Tests changed

The npm memory test read one row of 3 million strLs with 64 MiB of
module memory and expected `DTA_TOO_LARGE`, as the index did not fit.
That row now needs the first two strLs only, and reads. The test asks
for the last row, for the row before it, and for `strlIndex()`, which
still fail, and reads early rows after each.

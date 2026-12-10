# Rows repeating a strL come by id; writes replace a file only when whole

A `.dta` file stores a strL once and points every row that repeats it at
that one record. The reader copied the strL into each such row. A file
of about a megabyte, which `save_dta()` writes from a column repeating
one 1 MB text, took dtaparser 3.9 GB to read; a crafted one of the same
size took 7.7 GB, with no limit but the row count. JavaScript held one
string per value, so its memory stayed small, but the module still
copied and hashed the strL for every row: seconds for a megabyte,
hours for tens of megabytes.

**The reader can identify strLs.** With `Reader::identify_strls`, each
strL row of a read carries its strL's id, one more than its place in
the strL index. Ids are dense and not of the file's choosing, so sets
and tables of them can use a cheap hash, or a bitmap where that is no
larger than the read's strL cells. A text strL of 64 bytes or more
comes with its bytes the first time a read meets it in a column; a
later row repeating it comes without them, with `SKIPPED` set in its
id. Shorter strLs come in every row: a repeat costs at most eight times
its cell, no more than keeping track of it would. Binary strLs, and
previews, come in full.

**Callers must not need a skipped row's bytes.** dtaparser codes every
strL column by id and never gives the dictionary up. A strL met for the
first time is looked up by its text, hashed with random keys, so two
records of one text share a value and the values stay distinct, which
dtatools' `tab()` and `dta_group_id()` rely on. The wasm module codes a
strL column by text while its dictionary holds. When it would give the
dictionary up, or meets a binary strL, it keeps coding by id instead,
and says its values may now repeat a text (mode 3), so the reader gives
a string column where a dictionary was asked for, as when a dictionary
is given up. Binary values come with the call's new values, and each
binary row gets its own copy, counted against the read's limit as in a
plain read. A column never turns plain once it holds skipped rows.

**Writes replace a file only when whole.** `save_dta()` and
`writeDtaFile()` created the file, which emptied it, before the data
was checked, and removed it when the check failed: a failed write lost
the file that was there. Both now write beside the destination, under a
name no other file has, and rename over it. A link is followed, so the
file it points to is replaced and the link kept; a replaced file keeps
its permissions, but not its other hard links or its owner. A device or
pipe, such as `/dev/null`, and a file in a directory where no other file
can be made, are written in place, opened only once the data has passed
the writer's checks.

**The writer refuses what readers would misplace.** Two variables of one
name, or two value label sets of one name, would put one's data or
labels under the other wherever a reader looks a name up; names that
differ in case are different names, as in Stata. Lengths that would
wrap the format's 32-bit fields (a value label table past 2 GiB, a strL
or characteristic past 4 GiB) are errors. A file read with two sets of
one name gives the first in both R and TypeScript. A file read with two
variables of one name keeps both columns; a lookup by name finds the
first (haven renames them instead).

# Write speed after the robustness rounds

Before releasing 4.0.2, the benchmarks were run again on haumea, v4.0.1
against main, and then at each merge from #124 to #134 on three files
(DHS Senegal 2019 `wm`, NSFG 2002 Male and the synthetic `long`).
Reads were within a few percent. Writes were not:

| change | where | cost |
|---|---|---|
| #125, #131 | R `save_dta()` | DHS +140 ms (16%), +80 MB |
| #126 | npm `writeDtaFile()` | `long` +750 ms (34%) |
| #134 | npm `writeDta*()` | `long` +370 ms; memory +40% on every file |

## R

`save_dta()` kept each value label set, and its NA tags, in a list
looked up by name. R scans a list for a name, so a file with a set per
column, as DHS files have (4,556 of them), compared about ten million
names; #125 added a second such list, for the tags. (#131's sort of
each column's labels into code order stays: it is a small part of the
rest.) The sets are now kept in hashed environments, in the order
columns first name them.

`integer_storage()` compared a labelled integer column with `>`, which
dispatches through vctrs; it took about half of a DHS write in 4.0.1
too. It now scans the integers in C (`dta_int_past`): comparing
`unclass(x)` instead was as fast but copied each column, which raised
the R heap's peak during a DHS write from 327 MB (4.0.1) to 376 MB.

A DHS write went from 0.92 s (4.0.1) and 1.02 s (main) to 0.22 s, and
its R heap's peak to 237 MB.

## npm

**`writeDtaFile()` writes from views.** #126 made `writeDtaTo()` hand
its sink a copy of each piece, as a sink may keep them. `writeDtaFile()`
writes each piece before asking for the next, so it now takes the views
themselves, through a function attached to `writeDtaTo` under a
`Symbol.for` key, kept off the package's exports. `writeDtaTo()` still
copies.

**A `Float64Array` is not copied before the write.** ADR 0061 copied
each one as it was read, so a getter elsewhere in the dataset that
changed it could not change what was written. That doubled each numeric
column's memory for the length of the write, for a case only a caller
changing its own input during the call can reach. The writer now takes
a plain `Float64Array` view of the same bytes, made with the typed
arrays' own getters, so a subclass's `length` or `byteLength` still
does not set the row count (ADR 0059). Values a getter changes before
the module copies them are written as changed, with missing codes taken
from the module's copy, so codes and values agree. A column that
changes length is an error: the rows are counted as each view is
made, the array given is checked against them before the columns are
packed and again after the caller's last getter (the notes'), and the
module checks each column's bytes as it copies them, with nothing run
in between, so it never reads past what it was given, even if a
patched built-in resizes a buffer in the meantime. (A view of a resizable buffer that shrinks
below it shows no rows; counted then, the only column would have
written a file of none.) Plain arrays are
still copied as they are read (references only).

This replaces the `Float64Array` part of ADR 0061's "Writing" section.

| file | 4.0.1 | main | now |
|---|---|---|---|
| `long`, npm write | 2.2 s, 3.05 GB | 3.1 s, 4.0 GB | 2.1 s, 3.16 GB |
| DHS Senegal `wm`, npm write | 0.80 s, 0.99 GB | 0.63 s, 1.44 GB | 0.60 s, 0.96 GB |
| DHS Senegal `wm`, R write | 0.92 s, 327 MB heap | 1.02 s | 0.22 s, 237 MB heap |

Measured on a laptop, one process per run; haumea's numbers are in
`bench/RESULTS.md`.

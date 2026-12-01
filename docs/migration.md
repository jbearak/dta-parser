# Migration notes

- [dta-parser 1.2.1 to 4.0](#dta-parser-121-to-40) (TypeScript): labels
  in files before release 118 work out their own encoding.
- [dta-parser 1.2.0 to 1.2.1](#dta-parser-120-to-121) (TypeScript):
  missing values on Bun and in Safari; `missingCodes` is new.
- [dta-parser 1.1 to 1.2](#dta-parser-11-to-12) (TypeScript): `.dta`
  only; the Parquet functions are gone.
- [Moving to @jbearak/dta-parser 1.0](#moving-to-jbearakdta-parser-10)
  (TypeScript).

The Python packages (`dta_parser` and Python's datakit) and the Julia
packages (DtaParser.jl and Datakit.jl) were removed on 2026-11-09. Their
last versions are in the repository's history before that date. The npm
package `@jbearak/datakit`, which took 1.1's Parquet functions and added
fixed-width text and whole datasets, was removed on 2026-11-10 without
being published ([ADR 0044](adr/0044-npm-datakit-removed.md)); its last
version is in commit 408c350.

## dta-parser 1.2.1 to 4.0

4.0 takes the R packages' number; there is no npm 2.x or 3.x
([ADR 0050](adr/0050-npm-takes-r-version.md)). Its one change from
1.2.1 is how text is decoded ([ADR 0048](adr/0048-labels-detect-their-encoding.md)).

| 1.2.1 | 4.0 |
|---|---|
| with no `encoding`, the data label, variable labels and value labels in a file before release 118 were read as Windows-1252 | they are read with `"auto"`, which works out each word's encoding (UTF-8, Windows-1252 or DOS code page 850) from its bytes; string values are still Windows-1252 |
| from release 118, a label's invalid UTF-8 read as U+FFFD | it is read as Windows-1252 or code page 850 would read it, and UTF-8 encoded twice or more is undone |
| `encoding` applied to every text | it still does: `"windows-1252"` gives back 1.2.1's labels, and `"auto"` also applies to string values |
| `info.encoding` said how all text was decoded | it says how names and string values were; the new `info.labelEncoding` says how labels were |
| `"auto"` was not an `EncodingName` | it is |

## dta-parser 1.2.0 to 1.2.1

1.2.0 lost Stata's missing values on JavaScriptCore, the engine of Bun
and Safari. `readRows` gave a `.a` as a plain NaN, so a labelled `.a`
showed as `.`. `NA`, which `writeDta` takes for `.`, was a plain NaN
there too. JavaScriptCore gives every NaN it loads into a number the
same bits, and 1.2.0 read each value's letter through a number. 1.2.1
reads and writes the letters through a `Float64Array`'s bytes, which
every engine keeps ([ADR 0047](adr/0047-missing-codes-from-bytes.md)).
On Node the only change is the new function.

| 1.2.0 | 1.2.1 |
|---|---|
| on Bun and in Safari, `readRows`, `readRowsAt`, `dtaKeys`, and `writeDta` of a column as read lost `.a` to `.z`, and `readRows` gave `.` as NaN | they give the same answers as on Node |
| `missingCode(values[i])` was the only way to read a column's codes | the new `missingCodes(column)` gives them all, from the bytes, on every engine, as 1.1's `NumberColumn.missing` held them |
| on Bun and in Safari, `taggedNa(".a")` gave a plain NaN | it throws `DTA_INVALID`; use `MISSING[".a"]` there |
| on Bun and in Safari, `writeDta` said only "NaN does not fit storage type double" for a NaN that is not a missing value | it says the engine clears NaN payloads, and to use `null` or `MISSING` values |

`missingCode`, `naTag`, and `isTaggedNa` still read a number, so on Bun
and in Safari they cannot see a letter. There `missingCode` is 0 for
every number, `naTag` is undefined, `isTaggedNa` is false, and `NA` is
a plain NaN. `formatValue` and `dtaKey` of a value loaded from a column
treat it as `.`; pass them a `readRows` cell instead. On V8, which runs
Node, Deno, Chrome, and Electron, all of these work as in 1.2.0.

A project moving from 1.1 that read `column.missing` uses
`missingCodes(column)`.

## dta-parser 1.1 to 1.2

1.2 removes and changes what the table below lists, though its number
is a minor release's ([ADR 0046](adr/0046-dta-parser-1-2.md)). A range
such as `^1.0.0` takes 1.2; a project that needs 1.1's Parquet
functions or `NumberColumn.missing` pins `~1.1.0`.

`@jbearak/dta-parser` 1.2 reads and writes `.dta` only, so its
WebAssembly module is an eighth the size it was (344 KB against
2.8 MB). This repository has no TypeScript Parquet reader or writer
any more; table-viewer reads Parquet through pqparser
(github.com/jbearak/pqparser), a private package of its own.

| 1.1 | 1.2 |
|---|---|
| `openParquet`, `openParquetAsync`, `ParquetReader`, `AsyncParquetReader`, `writeParquet`, `writeParquetTo`, `toDate` from `@jbearak/dta-parser` | gone |
| `openParquetFile`, `writeParquetFile` from `@jbearak/dta-parser/node` | gone |
| the types `ParquetInfo`, `ParquetOptions`, `ParquetVariable`, `ParquetWriteOptions`, `RowGroup`, `ColumnChunk`, `Statistic` | gone |
| `writeParquet`'s Parquet-only `WriteVariable` fields and types (`unit`, `timeZone`, `levels`, `ordered`, `categorical`; `bool` to `categorical`; bigint values) | gone; `WriteVariable` is `.dta`'s |
| `TableReader`, `AsyncTableReader` | gain `valueLabelNames()`, `characteristics()` and `notes()`; `TableInfo` gains an optional `timestamp`, `Variable` optional `unit`, `timeZone` and `categorical`. A class of yours that implements `TableReader` adds the three methods |
| `DtaReader` | gains `valueLabelNames()` |
| `dtaKey`, `dtaKeys` | also from `@jbearak/dta-parser/format` (the same functions) |
| `NumberColumn.missing`, a code per row (0 a number, 1 `.`, 2 to 27 `.a` to `.z`), `values[i]` NaN where it was not 0 | gone: `values[i]` is the missing value itself, `NA` for `.` and a tagged NaN for `.a` to `.z`, in R's bits (ADR 0037). `missing` becomes `missingCodes(column)` (from 1.2.1; on V8 also `missingCode(values[i])`); `naTag`, `isTaggedNa`, `taggedNa` and `NA` are new, and work on V8 only (see 1.2.1 above). A NaN without a tag (a Parquet file's NaN) is a number, as `missing[i]` 0 was |
| `WriteVariable.missing` beside a Float64Array | gone: pass a column as read, or (on V8) put `NA` and `taggedNa(".a")` in the Float64Array; a plain array still takes `null` and `MISSING` values |
| `dtaKeys(column)` read `column.missing` | reads the values |
| `formatValue` showed a `%w.0g` or `%wg` number with 7 significant digits whatever its width | shows `w - 2`, at least 7 and at most 15: `%9.0g` and narrower as before, `%10.0g` 8 digits (`1234.56789` is `1234.5679`, not `1234.568`), `%17.0g` and wider 15 ([ADR 0045](adr/0045-format-g-width-digits.md)). `%w.dg` with a `d`, `%f`, `%e`, and dates are as they were |

`MISSING`'s objects are now one set per JavaScript realm (a worker or a
`vm` context has its own), shared by every copy of dta-parser 1.2 or
later there, so a `ValueLabels` map one read is found with another's
keys. A copy of 1.0 or 1.1 makes its own objects.

## Moving to @jbearak/dta-parser 1.0

1.0 is a new API, not an update of 0.x. Everything is synchronous. The
format is read by a wasm build of the Rust core, embedded in the
CommonJS bundle, so there is no `.wasm` file to ship. This note maps
what manuscript-markdown, Sight and table-viewer use today onto 1.0. It
changes nothing in those repositories.

### Opening a file

| Today | 1.0 |
|---|---|
| `parse_metadata` / `parse_legacy_metadata` on a buffer, then `read_rows_from_buffer` | `openDta(bytes)` gives a `DtaReader` |
| `DtaFile.open(path)` (async) | `openDtaFile(path)` from `@jbearak/dta-parser/node` (sync) |
| constructing `DtaFile` from your own fd, reading `_fd` / `_metadata` | `openDtaFile(fd)`; the fd stays yours to close, and the file may be unlinked after opening |
| probing growing prefixes for legacy metadata | not needed: the reader asks for the byte ranges it needs |

Release 104 to 119 files open the same way; there is no separate legacy
path. Files over 4 GiB, with or without strLs, read through
`openDtaFile`.

### Metadata

| Today | 1.0 |
|---|---|
| `.nobs`, `.nvar`, `format_version`, `byte_order` | `r.info.nobs`, `r.variables.length`, `r.info.release`, `r.info.byteOrder` |
| `.variables[i]` name, type, format, label, `value_label_name` | `r.variables[i]`: `name`, `type` (`byte` ... `double`, `str12`, `strL`), `format`, `label`, `valueLabels` |
| `.value_label_tables`, `parse_value_labels` | `r.valueLabels(name)`: a `Map` from value (or missing value) to text, parsed once |
| `text_encoding`, `resolve_text_encoding` | `openDta(bytes, { encoding })` for files before 118; `r.info.encoding` says what was used |
| `section_offsets`, `obs_length` | not exposed; the reader seeks for you |
| notes, characteristics, sort order | `r.notes()`, `r.characteristics()`, `r.info.sortedBy` (new) |

### Rows and columns

| Today | 1.0 |
|---|---|
| `read_rows(start, count, colStart, colEnd)` | `r.readRows(start, count, columns)`, where `columns` lists indices or names, e.g. a range of indices |
| `read_columns(indices, { signal })` | `r.readColumns(indices, { start, count })`: typed arrays per variable, in one pass. To stay cancellable, read row ranges in a loop and check your signal between them |
| `_decode_rows_range` into your own buffer | `readColumns` with a row range |
| `build_gso_index`, `resolve_strl`, `read_strl_pointer`, `decode_gso_entry` | strLs come back resolved: text as strings, binary as `Uint8Array` |

A `NumberColumn` has `values` (`Float64Array`) and `missing`
(`Uint8Array`: 0, or 1 to 27 for `.` to `.z`). `missingValue(code)` turns
a code into the frozen `MISSING` object.

### Missing values and display

| Today | 1.0 |
|---|---|
| `is_missing_value_object`, `MissingValue`, `MissingType` | `isMissing(cell)`, `Missing`; `MISSING[".a"]` objects compare with `===` |
| `missing_type_to_label_key` | not needed: value label maps are keyed by the same `MISSING` objects |
| `apply_display_format(value, fmt)` | `formatValue(cell, format, labels?)` |

### What users will see change

- Node 24 or later is required.
- Reading past the last row throws a `RangeError` with code
  `DTA_OUT_OF_RANGE`; 0.x returned the rows that exist. Every error now
  has a `code` (see "Errors" in docs/typescript.md).
- Files before release 118 decode as Windows-1252 unless you pass
  `{ encoding }`; 0.x always used UTF-8. This matches haven and pandas,
  but text written as UTF-8 into an old release now shows as mojibake
  until you pass `{ encoding: "utf-8" }`. An unknown encoding name is an
  error (`DTA_INVALID`).
- Binary strLs are `Uint8Array`s, not strings.
- Display formats follow R, not Stata: `%g` prints as R does (7
  significant digits, fixed unless scientific is narrower: `0.5`,
  `123456789012`), `%td` as `2024-03-01` and `%tc` as
  `2024-03-01 13:05:09`, whatever their mask. `%f`, `%e`, commas and the
  `%tw` to `%ty` masks format as before; `%td` floors fractional days,
  as haven does. `formatValue` never throws: a value its format cannot
  show (a date outside JavaScript's range) shows as the plain number.
- A value label set named twice keeps the last table (0.x kept the
  first), as pandas does.
- Some damaged files 0.x rejected now read: type-130 strLs that are empty
  or lack their final NUL, label text without a NUL or whose offset is
  the end of the text block (it reads as ""), and a map whose end-of-file
  offset is past the end. None of these can show one value's data as
  another's.
- Some damaged files 0.x read are now rejected: two strLs with the same
  variable and row (`DTA_CORRUPT`; they showed one's text in the other's
  cells). The R packages reject them too.
- A leading U+FEFF in a string or label is kept.

### Not in 1.0

- Arrow IPC (`ArrowBuffer` and friends); table-viewer has dropped it.
- Listing value label set names without reading them, limits on
  `valueLabels()`, and cancelling inside one read. Damaged or hostile
  files are errors, and running out of memory is `DTA_TOO_LARGE`, never
  a crash: every length is checked against the file before any
  allocation, and a read holds at most 64 MiB of decoded data in the
  module at a time. To stay cancellable, read row ranges in a loop. To
  show long strings without reading them, use `maxStringBytes`.

Writing is new: `writeDta(dataset)` gives the bytes of a release-118
file, and `writeDtaFile(path, dataset)` from `/node` streams one to disk.

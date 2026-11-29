## Findings

On the 36 public-use NSFG files and the 10 DHS files, ours is faster than
every other reader in its language at reading whole files, at the pass
over every value, at five columns and at a 1,000-row window, taking the
geometric mean over the files (the exceptions on single files are under
"Targets missed"). The other readers' time over ours:

| language | full read (NSFG, DHS) | read + pass (NSFG, DHS) |
|---|---|---|
| R | haven 13×, 22×; readstata13 14×, 25× | haven 6.8×, 12×; readstata13 7.5×, 13× |
| TypeScript | statfmt 14×, 13× | statfmt 8.1×, 8.9× |

The margin is narrowest in R's pass over every value, where dtatools
makes its packed strings into R strings (ADR 0010). Metadata alone is
where the others come closest: readstata13 (which here reads one row)
is as fast or faster on the smaller files, by fractions of a
millisecond.

The project once had Python and Julia packages too, measured in the
same runs. They were removed on 2026-11-09, and their rows, sections,
and reports with them; where a number below was taken through one of
them, the text says so.

### Fixed because of these runs

Each fix is its own commit, with a test where the behaviour can be
tested (1 and 2). Ours was then measured again with `--readers ours`;
the other readers' results were not re-run.

1. **TypeScript, writing** (`js/src/index.ts`). Writing what
   `readColumns` returned meant an array of numbers and `Missing` values
   per column, and a `Uint8Array` per string. A variable may now give its
   `Float64Array` and missing codes, and strings are encoded into one
   buffer. long.dta: 10.2 s and 9.3 GB → 3.5 s and 3.4 GB (statfmt
   18.8 s); 2002_FemPreg: 289 MB → 195 MB (statfmt 187 MB).
2. **Core, chunk size** (`crates/dta/src/reader.rs`). Chunks were 8 MiB
   of rows, but a byte decodes to 9 bytes, so files of byte variables
   held 72 MiB decoded per chunk. Chunks are now 8 MiB decoded. Peak
   memory of a full read of 2015_2017_Male: R 365 MB → 255 MB
   (readstata13 229 MB), TypeScript 573 MB → 418 MB with fix 4 (statfmt
   325 MB).
3. **Core, column room** (`crates/dta/src/reader.rs`). Decoded columns
   grew by doubling; they now reserve a chunk's rows. The native read,
   timed through the Python binding (since removed): 1976_Preg
   7.0 → 4.8 ms, 2015_2017_Male 42.5 → 33.8 ms.
4. **wasm, read buffers** (`crates/dta-ffi/src/wasm.rs`). Appending
   chunks regrew the columns in module memory, which never shrinks; a
   read now reserves its rows.
5. **The harness, not the package**: haven loads tibble and vctrs with
   itself, dtatools on its first read, so 0.08 s fell inside dtatools'
   timed tasks only. Both now load them before the clock.

### Targets missed, and why

- **R metadata and windows on small files** (by 0.02 to 0.2 ms).
  dtatools builds a tibble with per-column attributes; readstata13's
  "metadata" here is a one-row read without them.
- **R memory** on the pass over every value (6 files) and one full read:
  dtatools keeps the packed text while R makes its strings (ADR 0010),
  and stores every number as a double (ADR 0003) where readstata13 keeps
  R integers.
- **TypeScript memory** reading one 3,000-variable NSFG file
  (2013_2015_Male, 1.6×) and writing three files: ours holds a
  `Float64Array` and a byte of missing code per value (9 bytes), statfmt
  small integers in plain arrays. Writing copies every column into
  module memory before streaming the file, so writing costs more memory
  than reading, and **wide.dta (4.8 GB) cannot be written** from
  TypeScript: wasm32 memory stops at 4 GiB. Writing row blocks as they
  come would lift that; not done here.

### What the correctness checks found

- **Values agree everywhere**: every full read, five-column read, window
  and checksum of every reader equals ours, on every file where both
  ran (missing codes too, where haven keeps `.a`–`.z`).
- **Labels with trailing spaces**: haven and statfmt (both
  ReadStat-based) drop trailing spaces from variable and value labels;
  ours and readstata13 keep the file's text. This is every metadata
  "difference" on NSFG and most on DHS.
- **Writers**: ours writes back values and metadata that the
  open-source readers read as they read the source, in both languages.
  readstata13's writer drops the data label and display formats.
- **Readers that could not finish**: statfmt's write of wide.dta failed
  in the harness, not in statfmt: it wrote the 4.8 GB result with one
  `fs.writeFileSync`, which Node limits to 2 GiB. The harness now
  writes it in pieces; the measurement was not repeated, since the
  other readers' results are not re-run.

The earlier R-only measurements (writing from R, survey-shaped string
columns, grouping) are in [results/r-only.md](results/r-only.md).

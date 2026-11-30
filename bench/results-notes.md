## Findings

Measured on 2026-11-29 on a quiet machine (see Method), with R's
dtaparser and TypeScript's @jbearak/dta-parser from this repository's
latest commit.

On the 36 public-use NSFG files and the 10 DHS files, ours is the
fastest reader in its language at reading whole files, five columns
and a 1,000-row window, on every file, and in R also at a full read
followed by a pass over every value. Each other reader's number over
ours, as a geometric mean over the 46 files (R's CPU time counts whole
milliseconds, so files where a read took under 1 ms of CPU are left
out of those ratios):

| other reader | full read: wall | CPU | peak RSS | read + every value: wall | CPU | peak RSS | 5 columns: wall | CPU | peak RSS |
|---|---|---|---|---|---|---|---|---|---|
| haven (R) | 28× | 23× (6 under 1 ms) | 1.4× | 7.9× | 7.4× (3 under 1 ms) | 1.4× | 11× | 11× (5 under 1 ms) | 1.3× |
| readstata13 (R) | 34× | 27× (6 under 1 ms) | 1.1× | 9× | 8.5× (3 under 1 ms) | 1× | 6.5× | 6.1× (5 under 1 ms) | 1.2× |
| @irbisadm/statfmt (TypeScript) | 16× | 15× | 1.2× | – | – | – | 209× | 154× | 3.7× |

**Read the full-read column with the next one.** dtaparser returns
each string column packed (ADR 0010): it holds the file's bytes and
makes an R string only when that value is first used. haven and
readstata13 make every string inside the read. So dtaparser's full
read leaves out work the others do, and the read + every value
columns put it back: they time the read and then one pass over the
result (each string's `nchar()`, each numeric column's sum and count
of missing values). On that measure haven takes 7.9 times as long as
dtaparser, not 28. On the synthetic files, whose `long` columns hold
10 million distinct strings, the full-read gap is 72 to 73 times and
the read + every value gap 5.4 times (3.2 s for dtaparser). TypeScript's
readers make every string inside the read, so that task is not run
there.

**What changed since the last run.** dtaparser's full read got faster
on the survey files: 12 ms to 6.7 ms on NSFG, 85 ms to 34 ms on DHS
(geometric means), and the 1,000-row window from 42 ms to 8 ms on DHS.
The synthetic files, with few labelled columns, did not change. Two
costs had made dtaparser 1.5 to 2 times slower than dtatools, which
uses the same reader:

- `read_dta()` sorted each labelled column's labels and rebuilt it with
  `vctrs::new_vctr()` in R, copying the column. A DHS women's file has
  over 4,000 labelled columns; in a profile on another machine this
  took 62 ms of a 145 ms read. The Rust bridge now writes the labels
  in code order and sets the class.
- Byte, int and long columns were filled on R's thread, because a
  chunk holding `.a` to `.z` turns the column into doubles, an R
  allocation. The reader's worker threads now fill them too, and leave
  only such chunks to R's thread.

A spot check after this run (median of 11 in-process reads): Turkey
2013 women's file, dtaparser 44 ms and dtatools 51 ms; Myanmar 2016
women's file 55 ms and 64 ms; NSFG 2017-2019 female respondents 18 ms
and 29 ms. Peak memory fell too: a DHS full read from 305 MB to 281 MB,
a DHS write (an untimed read, then the write) from 522 MB to 412 MB.

Memory is close in R. readstata13's peak RSS is 1.1 times dtaparser's
on a full read of the survey files. Writing, they are about even: 0.97
to 1.1 times dtaparser's peak on the NSFG and DHS files.

Times are of the call alone, so they leave out starting R or Node and
loading the packages. dtaparser decodes on more than one thread, so its
CPU time is about twice its wall time on a full read (0.016 s against
0.0067 s on the NSFG files, 0.52 s against 0.22 s on the synthetic
ones); the others' CPU time is close to their wall time. Ours still uses
less CPU than every other reader to read whole files or five columns.

Earlier runs used dtatools as R's reader and timed a full read followed
by a pass over every value. They and the fixes they led to are in this
file's git history.

### Targets missed, and why

- **R metadata** (14 files). dtaparser's `read_meta()` takes 0.5 ms on
  the small NSFG files and 1.8 ms on the synthetic ones; haven's
  `read_dta(n_max = 0)` and readstata13's one-row read take 0.1 to
  1.4 ms. `read_meta()` returns every part of the metadata, value
  labels, notes and characteristics included.
- **TypeScript, writing wide.dta (4.8 GB)**: ours fails, because
  writing copies every column into wasm memory, which stops at 4 GiB.

### What the correctness checks found

- **Values agree everywhere.** Every full read, five-column read and
  window of every reader hashes the same as ours, column by column, on
  every file (missing codes too, where haven keeps `.a` to `.z`), and
  so do each file's totals: the sum of every number, the count of
  missing values and the total length of the strings.
- **Labels with trailing spaces**: haven and statfmt (both
  ReadStat-based) drop trailing spaces from variable and value labels;
  ours and readstata13 keep the file's text. This is most of the
  metadata differences on NSFG and DHS.
- **dtaparser's writer** writes its own default formats: R columns do
  not record the file's storage type or default format, so an R integer
  becomes a `long` with `%12.0g`, for example. That is every "format"
  difference in its write rows; the values agree.
- **Labels in Windows-1252**: a few NSFG variable labels (1982_FemResp,
  1988_FemResp) hold the byte 0x96. Ours reads it as an en dash (ADR
  0048) and writes UTF-8; haven reads the source's byte as U+0096. Both
  of our writers show this as a label difference.
- **readstata13's writer** drops the data label, display formats and
  some value labels.

The earlier R-only measurements (writing from R, survey-shaped string
columns, grouping) are in [results/r-only.md](results/r-only.md).

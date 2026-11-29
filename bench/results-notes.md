## Findings

Measured on 2026-11-29 on a quiet machine (see Method), with R's
dtaparser and TypeScript's @jbearak/dta-parser from this repository's
latest commit.

On the 36 public-use NSFG files and the 10 DHS files, ours is the
fastest reader in its language at reading whole files, five columns
and a 1,000-row window, on every file. Each other reader's number over
ours, as a geometric mean over the 46 files (R's CPU time counts whole
milliseconds, so the five files where a read took under 1 ms of CPU
are left out of those ratios):

| other reader | full read: wall | CPU | peak RSS | 5 columns: wall | CPU | peak RSS |
|---|---|---|---|---|---|---|
| haven (R) | 15× | 14× (5 under 1 ms) | 1.3× | 10× | 11× (5 under 1 ms) | 1.3× |
| readstata13 (R) | 17× | 16× (5 under 1 ms) | 1× | 6.4× | 6.1× (5 under 1 ms) | 1.2× |
| @irbisadm/statfmt (TypeScript) | 16× | 15× | 1.2× | 209× | 154× | 3.7× |

On the larger synthetic files (270 MB to 4.8 GB) the gap is wider in R:
haven and readstata13 take 73 to 74 times as long as dtaparser to read
a whole file, and about 1.6 times its peak memory.

Memory is close in R. readstata13's peak RSS matches dtaparser's on a
full read of the survey files (1.0×). Writing, haven and readstata13
use less: 0.8 to 0.9 times dtaparser's peak on the NSFG and DHS files.

Times are of the call alone, so they leave out starting R or Node and
loading the packages. dtaparser decodes on more than one thread, so its
CPU time is about twice its wall time (0.024 s against 0.012 s on the
NSFG files, 0.51 s against 0.22 s on the synthetic ones); the others'
CPU time is close to their wall time. Ours still uses less CPU than
every other reader to read whole files or five columns.

Earlier runs used dtatools as R's reader and timed a full read followed
by a pass over every value. This run replaces them; they and the fixes
they led to are in this file's git history.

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

# dta-parser

Read and write Stata `.dta` files from R and TypeScript, with one
implementation of the format underneath both.

- **Reads `.dta` files from old versions of Stata and recent ones.** A
  file's *release* is the version of the format it is in, and several
  versions of Stata share one. dta-parser reads the eleven
  [releases](docs/guide/releases.md) from 104 to 119, in either byte
  order.
- **Writes files that Stata 14 and later open.** They are release 118,
  which haven, pandas, and ReadStat read too.
- **Keeps the metadata**: variable labels, value labels (including labels
  on `.a` to `.z`), display formats, storage types, the data label and
  notes, characteristics, the sort order and the timestamp.
- **Reads only what you ask for**: a few columns, a window of rows, or
  the metadata alone, from files of any size.
- **Fast.** The format is parsed by a Rust core (`crates/dta`) that
  each language calls directly; [bench/RESULTS.md](bench/RESULTS.md)
  compares it with haven, readstata13, and @irbisadm/statfmt.

<!-- bench table: start -->
| other reader | full read: wall | CPU | peak RSS | read + every value: wall | CPU | peak RSS | 5 columns: wall | CPU | peak RSS |
|---|---|---|---|---|---|---|---|---|---|
| haven (R) | 28× | 23× (6 under 1 ms) | 1.4× | 7.9× | 7.4× (3 under 1 ms) | 1.4× | 10× | 9.9× (4 under 1 ms) | 1.3× |
| readstata13 (R) | 33× | 27× (6 under 1 ms) | 1.1× | 9.1× | 8.5× (3 under 1 ms) | 1× | 6.3× | 5.5× (4 under 1 ms) | 1.2× |
| @irbisadm/statfmt (TypeScript) | 16× | 14× | 1.2× | – | – | – | 207× | 152× | 3.6× |

*Each other reader's number over ours: the geometric mean over the 36 NSFG and 10 DHS files, so 10× means ten times as long, or ten times the memory. Ours is dtaparser in R and @jbearak/dta-parser in TypeScript. Times are of the read call alone, except for read + every value, which adds one pass over every value (R only). dtaparser makes a column's R strings when they are first used, so its full read leaves that work out and the second set of columns includes it. Peak RSS is the whole process's. R's CPU time counts whole milliseconds, so files under 1 ms are left out and counted. Every file is in [bench/results/files.md](bench/results/files.md).*
<!-- bench table: end -->

## Packages

| language | package | docs | returns |
|---|---|---|---|
| R | `dtaparser` | [docs/dtaparser.md](docs/dtaparser.md) | a tibble of standard R types (integers, doubles, `Date`; factors on request), every missing value `NA`, `.a` to `.z` as haven's tagged NAs, labelled columns as a class whose labels survive dplyr; `na_tag()`, `var_label()`, `val_labels()` and `val_label()` read them and the labels back, `tagged_na()` and `with_labels()` make them, and `save_dta()` writes them, dates included |
| R | `dtatools` | [docs/r.md](docs/r.md) | a tibble whose numeric columns compare as Stata does (e.g., `.a` is greater than every number and less than `.b`) |
| TypeScript, JavaScript | `@jbearak/dta-parser` | [docs/typescript.md](docs/typescript.md) | typed arrays per column, or rows |

- **R**: [Install](docs/r.md#install). The project's own R package
  repository has binaries for macOS, Windows and Ubuntu 24.04, which
  need no Rust. On macOS and Windows:
  `install.packages("dtatools", repos = c("https://jbearak.github.io/dta-parser", "https://cloud.r-project.org"))`;
  Ubuntu uses its own repository URL, given there.
- **TypeScript**: [Install](docs/typescript.md#install), built from a
  checkout.

Building from a checkout needs Rust ([rustup.rs](https://rustup.rs))
and a C compiler; each Install section says what else, and what to do
when the build fails.

The [guide](docs/guide/README.md) explains the parts of a `.dta` file
that matter when you use it (releases, storage types, missing values,
value labels, encodings, strLs, dates) and how each language represents
them.

[datparser](https://github.com/jbearak/datparser) is a sibling project
in a repository of its own. It is an R package that reads fixed-width
text through a SAS setup file, such as CDC's files for the National
Survey of Family Growth.

## A first example in R and TypeScript

Each example writes a small file with a labelled column and a "don't
know" answer, then reads it back.

**R**

```r
library(dtaparser)

smoker <- with_labels(c(1, 0, tagged_na("d")),
                      c(No = 0, Yes = 1, tagged_na(c("Don't know" = "d"))))
save_dta(data.frame(id = 1:3, smoker = smoker), "smokers.dta")

back <- read_dta("smokers.dta")
back$smoker             # 1 [Yes]  0 [No]  NA(d) [Don't know]
val_label(back$smoker)  # "Yes" "No" "Don't know"
```

**TypeScript**

```ts
import { MISSING, type Missing } from "@jbearak/dta-parser";
import { openDtaFile, writeDtaFile } from "@jbearak/dta-parser/node";

writeDtaFile("smokers.dta", {
  valueLabels: { yesno: new Map<number | Missing, string>([[0, "No"], [1, "Yes"], [MISSING[".d"], "Don't know"]]) },
  variables: [
    { name: "id", type: "long", values: [1, 2, 3] },
    { name: "smoker", type: "byte", valueLabels: "yesno", values: [1, 0, MISSING[".d"]] },
  ],
});

const r = openDtaFile("smokers.dta");
console.log(r.readRows(0, 3, ["smoker"]));             // [ [ 1 ], [ 0 ], [ { missing: '.d' } ] ]
console.log(r.valueLabels("yesno")?.get(MISSING[".d"])); // Don't know
r.close();
```

## What each language supports

The core rows are the same in both languages. Where a language differs,
the table says how.

| feature | R | TypeScript |
|---|---|---|
| read releases 104 to 119, both byte orders | ✓ | ✓ |
| select columns; a row range | ✓ | ✓ |
| storage types, variable labels, display formats, data label, notes | ✓ | ✓ |
| timestamp, characteristics, sort order | ✓ | ✓ |
| value labels, including labels on `.a` to `.z` | ✓ | ✓ |
| `.` and `.a` to `.z` kept per value and written back | ✓ `dta_num` | ✓ codes |
| binary strLs | an error | read and write (`Uint8Array`) |
| text encoding option for files before release 118 | ✓ | ✓ |
| `%td`, `%tc` as dates | dtatools: numbers with their format; dtaparser: `Date`, `POSIXct` | numbers; `formatValue` |
| write release 118 | ✓ | ✓ |
| a key that sorts and compares as Stata does | built into `dta_num` | `dtaKey`, `dtaKeys` |
| Stata comparisons, arithmetic and logic on columns; `tab`, group ids, sets | ✓ | |

**Round trips.** In both languages, reading a file and writing what was
read gives the same values, missing codes, numeric storage types,
labels, value labels, display formats and notes, within the table above.
In R that holds for dtatools; dtaparser's plain columns keep no storage
type, so integers come back long and doubles double.
String columns come back as narrow as their values allow (and a short
strL as a fixed-width string). Text from a file older
than release 118 comes back as UTF-8.

## Repository

| path | what |
|---|---|
| `crates/dta` | the format, in Rust: reader and release 118 writer |
| `crates/dta-ffi` | the WebAssembly interface (for TypeScript) |
| `r/dtaparser` | the R package that reads into standard R types, and the R bridge to the core |
| `r/dtatools` | the R package with Stata's rules, built on dtaparser |
| `js` | the npm package `@jbearak/dta-parser` |
| `compat` | test files from haven, pandas and ReadStat, and what those readers make of them |
| `bench` | benchmarks against the other readers |
| `docs` | this documentation, [decisions](docs/adr/) and [plans](docs/plans/) |

To build, test or change anything, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Acknowledgements

dta-parser learns from, tests against and compares itself with these
open-source projects:

- **What we know of the format** comes mainly from the code and
  documentation of [ReadStat](https://github.com/WizardMac/ReadStat)
  (Evan Miller and contributors, MIT) and of pandas' Stata reader and
  writer, [`pandas/io/stata.py`](https://github.com/pandas-dev/pandas/blob/main/pandas/io/stata.py)
  (the pandas development team, BSD-3-Clause). The Rust core in
  `crates/dta` is our own implementation and contains no code from
  either.
- **Tagged missing values in R**: dtatools and dtaparser store `.a` to
  `.z` inside `NA` with the same bits as `tagged_na()` in
  [haven](https://github.com/tidyverse/haven) (Hadley Wickham, Evan
  Miller, Danny Smith), so the values pass between the two packages
  unchanged ([missing values](docs/guide/missing-values.md)).
- **Reference readers**: the tests check what we read against haven,
  [readstata13](https://github.com/sjewo/readstata13) (Jan Marvin
  Garbuszus, Sebastian Jeworutzki), pandas, and
  [pyreadstat](https://github.com/Roche/pyreadstat) (Otto Fajardo). See [compat/README.md](compat/README.md) and
  [ADR 0005](docs/adr/0005-oracles.md).
- **Test fixtures**: ReadStat's writer makes the files for releases
  104, 105, 108, 110 and 111 (`compat/make_legacy_fixtures.sh`),
  haven and pandas write the rest, and the big-endian files for
  releases 104 to 113 come from pandas' test suite ([compat/fixtures/README.md](compat/fixtures/README.md)).
- **Benchmarks and documentation**: the
  [benchmark plan](docs/plans/0005-four-languages.md) measures our speed
  against haven, readstata13, and
  [@irbisadm/statfmt](https://github.com/irbisadm/statfmt) (Igor Sheko),
  and [docs/judging](docs/judging/rubric.md) compared our documentation
  with that of each of them, of pandas and pyreadstat, and of
  [ReadStatTables.jl](https://github.com/junyuan-chen/ReadStatTables.jl)
  (Junyuan Chen).

## License

GPL-3.0 (see [LICENSE](LICENSE)). Some test fixtures come from pandas'
test suite, under its BSD-3-Clause license
([compat/fixtures/LICENSE-pandas](compat/fixtures/LICENSE-pandas)).

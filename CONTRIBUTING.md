# Contributing

This repository holds one implementation of the `.dta` format, in Rust,
and the packages built on it. This page says how to build and test
each part, how the documentation is checked, and the rules every change
follows.

## Rules that come first

These come from [AGENTS.md](AGENTS.md) and apply to every change, by
people and by coding agents alike:

- Stata is not used: not run, not installed, and none of its files
  (ado files, help files, example datasets) are read or copied.
- Expected values in tests come only from open-source readers (haven,
  ReadStat, pandas, pyreadstat, readstata13) and never
  from output Stata produced. [ADR 0005](docs/adr/0005-oracles.md) and
  [ADR 0006](docs/adr/0006-fixture-sources.md) explain this.
- Test files are made with this library's writer, or with haven, pandas
  or ReadStat from data you create. A few old releases come from
  open-source projects' test suites, with their licences and credit
  (`compat/fixtures/`). No sample `.dta` file is added for the docs.
- Facts about the format come from general knowledge and open-source
  projects' code and documentation, written in your own words; never
  from official Stata documentation.
- Nothing is published to npm or CRAN without the maintainer's say-so.

## Layout

| path | what | language |
|---|---|---|
| `crates/dta` | the format: reader (releases 104 to 119) and release 118 writer | Rust |
| `crates/parquet` | Parquet with a dta profile (plan 0018, [ADR 0033](docs/adr/0033-parquet-with-a-dta-profile.md)): reader and writer over `crates/dta`'s `Source` | Rust |
| `crates/dta-ffi` | the WebAssembly interface for the npm package | Rust |
| `r/dtaparser` | the R package for standard R types; the bridge to the core is in its `src/rust` | R, Rust, C |
| `r/datakit` | the R package for data preparation: `:=`, and Parquet's `read_parquet` and `save_parquet`; reaches the core through dtaparser ([ADR 0032](docs/adr/0032-datakit.md)) | R, C |
| `r/dtatools` | the R package with Stata's rules; reads and writes through dtaparser, takes `:=` from datakit ([ADR 0016](docs/adr/0016-dtaparser-under-dtatools.md)) | R, C |
| `js` | the npm package `@jbearak/dta-parser`, over its WebAssembly module | TypeScript |
| `compat` | fixtures and what other readers make of them | |
| `bench` | benchmarks | |
| `docs` | user documentation, [decisions](docs/adr/) and [plans](docs/plans/) | Markdown |

Decisions that shape the code are recorded as ADRs in `docs/adr/`;
read the ones for the part you change. Larger work starts as a plan in
`docs/plans/`.

## Build and test

You need stable Rust (from [rustup.rs](https://rustup.rs)). Each part
also needs its language. The commands match what CI runs
(`.github/workflows/ci.yml`), from the repository root.

**Rust core.**

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

**Parquet compatibility** (Python with pyarrow, pandas, polars and
duckdb; R with arrow, nanoparquet, haven and jsonlite): other tools read back
what `crates/parquet` writes. `compat/parquet/README.md` says how the
fixtures are made.

```sh
cargo run -p dta-parquet --example samples -- /tmp/parquet
python3 compat/parquet/readback.py /tmp/parquet
Rscript compat/parquet/readback.R /tmp/parquet
```

`cargo deny check licenses` checks the licences of the crates the
workspace uses against `deny.toml`.

**npm package** (Node 24 or later, and the WebAssembly target:
`rustup target add wasm32-unknown-unknown`):

```sh
scripts/build-wasm.sh
cd js && npm ci && npm run build && npm test
```

**R packages** (R 4.2 or later, with testthat, haven, readstata13 and
dplyr for the tests). datakit imports dtaparser, and dtatools imports
both, so install them in this order:

```sh
R CMD INSTALL r/dtaparser
R CMD INSTALL r/datakit
R CMD INSTALL r/dtatools
Rscript -e 'testthat::test_dir("r/dtaparser/tests/testthat", package = "dtaparser", load_package = "installed")'
Rscript -e 'testthat::test_dir("r/datakit/tests/testthat", package = "datakit", load_package = "installed")'
Rscript -e 'testthat::test_dir("r/dtatools/tests/testthat", package = "dtatools", load_package = "installed")'
```

`r/dtaparser/tests/testthat/test-nsfg-cross-format.R` compares
`read_dta()` with datparser's `read_fixed_width()` on CDC's NSFG files.
It is skipped unless `NSFG_DIR`, `NSFG_SETUP_DIR`, `NSFG_STATA_DIR` and
`NSFG_DTA_DIR` are set (the file says what each holds; the `.dta` files
come from `bench/nsfg/make.py`), and it runs against the datparser
commit pinned in `nsfg-counterpart.dcf` beside it. datparser carries
the same file; keep the two identical.

`scripts/build-r-package.sh` makes the source tarballs that CI
installs. dtaparser carries a committed copy of the Rust core in
`r/dtaparser/src/rust/dta` and `r/dtaparser/src/rust/parquet`, so it installs from GitHub without the
rest of the repository. Its `configure` refreshes the copies from
`crates/dta` and `crates/parquet` whenever it runs in a
checkout; commit the result with any change to
the core, or CI fails. The tarball also carries the crates.io crates
the Parquet core uses (`src/rust/vendor.tar.xz`), so it builds with no
network; an install from GitHub fetches them.

To release the R packages, set the three DESCRIPTIONs to the new
version (datakit's and dtatools' `Imports` name the versions they need)
and push a tag
`r-v<version>` on main. The r-packages workflow builds binaries for
macOS, Windows and Ubuntu, publishes them with the source packages as
the R repository on GitHub Pages, and makes a GitHub release of the
same files.

## Documentation

User documentation lives in `README.md`, `docs/guide/` (concepts, for
both languages) and one page per package: `docs/r.md` (dtatools and
datakit), `docs/dtaparser.md` and `docs/typescript.md`. The API
reference is in the code: roxygen comments (R) and TSDoc (TypeScript).

### Every example runs

Each language's test suite runs that language's code blocks from
`README.md`, `docs/guide/*.md` and its own pages:

| language | test | blocks |
|---|---|---|
| R | `r/dtatools/tests/testthat/test-docs.R` | ` ```r ` |
| TypeScript | `js/test/docs.test.mjs` | ` ```ts ` and ` ```js ` |

The blocks of one file run in order in a fresh temporary directory, so
a later block can read a file an earlier one wrote. In R they share
one session per file; in TypeScript each block has its own scope, and the import lines of all blocks are merged at the top.
Every page starts with a block that writes the file the rest read; no
`.dta` file is committed for the docs.

Write the output a reader should expect as a comment
(`# "Monthly income"`), and check it by running the block yourself; the
tests check that blocks run, not what they print.

A block that cannot run in a test (installation) gets `norun` after its
language: ` ```r norun `. Use it only for installation, and use ` ```sh `
for shell commands, which never run.

### Every export is documented

The same tests fail when an exported function has no help page (R)
or TSDoc comment (TypeScript), or is not
mentioned on its language page. When you add an export, document it in
both places.

### R help pages

Each package's `man/` is generated from the roxygen comments in its
`R/`; do not edit it by hand. After changing a comment, install the
package and regenerate the pages (roxygen2 8 or later):

```sh
R CMD INSTALL r/dtatools
Rscript -e 'roxygen2::roxygenise("r/dtatools", roclets = "rd", load_code = roxygen2::load_installed)'
```

The same commands with `r/dtaparser` or `r/datakit` regenerate theirs.

`roclets = "rd"` leaves `NAMESPACE` alone; it is written by hand.

### Links

```sh
python3 docs/check/check_links.py
```

checks every relative link and `#anchor` in `README.md`,
`CONTRIBUTING.md` and the Markdown under `docs/`. CI runs it.

### Writing style

Plain, specific sentences. Say what a call does and what it returns, with
the exact names; prefer a short example over a paragraph. Use the terms
in [CONTEXT.md](CONTEXT.md) (release, storage type, missing code, value
label set, display format). Sentence-case headings.

### Judging

The documentation is compared with that of other Stata readers on a
rubric fixed in advance: [docs/judging/rubric.md](docs/judging/rubric.md).
Rounds and their transcripts go in `docs/judging/`; the latest
campaign, with Sonnet, Sol and Astra as judges, is
[docs/judging/three-judges](docs/judging/three-judges/protocol.md).

## Commits and pull requests

Small commits, each one logical change, with a message that says what
changed and why. A pull request says what it changes and how it was
tested; CI must pass. Do not commit build output (`target/`,
`js/dist/`) or data files.

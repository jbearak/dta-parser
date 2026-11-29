# R's datakit and the Parquet code leave this repository

Supersedes the R parts of ADR 0032 (datakit) and ADR 0033 (Parquet with
a dta profile), and step 8's "dtatools imports `:=` from the datakit
repository" in the repository-split plan of 2026-11-10.

On 2026-11-29 the user decided that datakit does not belong in this
repository: it is not ready, and dta-parser is about `.dta` files. The
datakit repository (github.com/jbearak/datakit) does not yet hold its
R code, so dtatools could not import `:=` from there. dtatools now owns
`:=` for dibbles, and nothing here depends on datakit.

**Removed**: `r/datakit` (`:=` and `colon_equals()` for data frames,
`datakit_by()`, `read_parquet()`, `read_parquet_info()`,
`save_parquet()`, the re-exports of dtaparser, and their tests);
`crates/parquet`; dtaparser's Parquet bridge (`src/rust/parquet_r.rs`,
its copy of the crate, the C callables `dtaparser_parquet_read`,
`dtaparser_parquet_write` and `dtaparser_parquet_info`, and what only
they used), so dtaparser builds from no crates.io crates and its
`inst/NOTICE` goes; `compat/parquet`, `bench/parquet`,
`bench/assign_by_case.R` and the Parquet sections of
`bench/RESULTS.md`; the `parquet-python` and `parquet-r` CI jobs;
datakit's parts of the CI and release workflows and scripts; and
`docs/parquet.md`, `docs/acknowledgements.md` (the Parquet credits) and
the Parquet and datakit sections of `docs/r.md` and
`docs/dtaparser.md`.

**Changed**: dtatools' `:=` takes the left side apart itself and works
on dibbles only; on another data frame it is an error that says to make
a dibble with `as_dibble()`. dtaparser's ABI number is 6, and dtatools
checks for it.

**Kept**: dtaparser's reading of `dtaparser_categorical` marks, which
files datakit wrote may carry; the history in `docs/adr`, `docs/plans`,
`docs/judging` and `docs/research`. The R package repository on GitHub
Pages keeps the datakit 3.1.0 binaries until the next R release
replaces its contents.

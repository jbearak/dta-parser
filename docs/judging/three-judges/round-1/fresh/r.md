# R docs check: dtaparser / dtatools 3.1.0

Source: only `/tmp/claude-501/judge/fresh-0/r/docs.md`. Scripts: `t1.R` … `t10.R`, `t8b.R`, `t8c.R`, `t10b.R` in this directory (all start with `source("pre.R")`, which puts `scratch/lib` first on `.libPaths()` and sets the working directory). Every `.dta` file was written by the library. R 4.6.2, macOS arm64.

## Summary

| # | outcome | package used | doc problem |
|---|---|---|---|
| 1 | partly | both | No macOS binary exists for R 4.6; the docs promise one. A plain `install.packages("dtatools", ...)` failed and I had to force `type = "source"` and install all three packages together. |
| 2 | succeeded | dtaparser | none |
| 3 | succeeded | dtaparser | The unknown-column error text is not given on the dtaparser side. The only description is the dtatools one, "is an error naming it". |
| 4 | succeeded | dtaparser | The window text sits in the dtatools section, but it applies unchanged. |
| 5 | succeeded | dtaparser (`read_meta`, `read_dta(n_max=0)`) | The dtatools section shows `attr(x, "storage")` and `read_dta(n_max = 0)` as the metadata route. For dtaparser, storage comes only from `read_meta()` and the display format only on non-default columns. |
| 6 | succeeded | dtaparser | none |
| 7 | succeeded | dtaparser | none |
| 8 | partly | dtaparser | Two documented behaviours did not happen. An integer column past long's range is an error, not a double. A reserved-word column name gave no warning. |
| 9 | succeeded | dtaparser | none |
| 10 | succeeded | dtaparser (cross-checked with dtatools) | No documented way to sort in Stata's order with dtaparser. I had to work out `arrange(missing_rank(x), x)`. |

## Task 1: install, check it loads: partly

The docs say the project's repository has macOS binaries and give:

```r
install.packages("dtatools", repos = c("https://jbearak.github.io/dta-parser", "https://cloud.r-project.org"))
```

I ran that with `lib = scratch/lib` (`t1.R`, first version).

- The repository has no binary for R 4.6. `…/bin/macosx/contrib/4.6/PACKAGES` returned 404, and the source index lists dtaparser, datakit and dtatools 3.1.0.
- R fell back to compiling dtatools from source. The load check then failed: `Error: .onLoad failed in loadNamespace() for 'datakit' … datakit needs dtaparser built from the same release; reinstall dtaparser`.
- `scratch/lib` was empty after that. The system site-library (`/opt/homebrew/lib/R/4.6/site-library`) already holds datakit, dtaparser and dtatools (I did not touch or inspect them), so the mismatch most likely came from those copies being found next to the freshly built dtatools.

Then I ran (`t1b.R`):

```r
install.packages(c("dtaparser","datakit","dtatools"), lib = L, type = "source", repos = <same>)
```

- This built all three from the repository's source tarballs, using cargo (available on this machine). The builds succeeded.
- `library(dtaparser); library(dtatools)` loads, and both are version 3.1.0, found in `scratch/lib` (`t1.R`).
- Attaching both prints `The following objects are masked from 'package:dtaparser': read_dta, val_label, val_labels`. The docs warn about this, so it is not a problem.

Doc problems:
- "Each release is published as an R package repository on GitHub, with binaries for macOS (arm64), Windows (x86_64) and Ubuntu 24.04 (x86_64) for the current and previous R releases." There was no binary for R 4.6. Either the binaries lag the newest R, or this statement is stale. The docs should say what to do when `bin/macosx/contrib/<ver>/PACKAGES` is missing: pass `type = "source"`, which needs Rust, as the Troubleshooting section says.
- When the install fails with the version-mismatch message, the Troubleshooting entry says the installed dtaparser came from a different checkout. It does not mention an older copy in another library on `.libPaths()`. It also doesn't say that installing the three packages together into a clean `lib` fixes it.

## Task 2: write a table with integer, float, text and date columns, read it back: succeeded (dtaparser)

```r
d <- data.frame(i = 1:4L, f = c(1.5, 2.25, NA, 4), s = c("a","bb","","dddd"),
                dt = as.Date(c("2024-01-01","2024-02-15","2024-03-31", NA)))
save_dta(d, "t2.dta"); x <- read_dta("t2.dta")
```

- `class(x)` is `"tbl_df" "tbl" "data.frame"`.
- `i` became `integer`, `f` `double`, `s` `character` (the empty string stays `""`), and `dt` `Date`.
- That matches "Byte, int and long columns are integers; float and double columns are doubles; string columns are character", and `dates = TRUE` by default.
- I chose dtaparser because the table says it gives "a tibble of standard R types".

## Task 3: two columns in reverse file order: succeeded (dtaparser)

```r
names(read_dta("t3.dta", col_select = c("s", "i")))    # "s" "i"   (file order is i, f, s)
names(read_dta("t3.dta", col_select = c(f, i)))        # "f" "i"   (bare names work)
read_dta("t3.dta", col_select = c("i", "nope"))        # error
```

- Columns come back in the order selected.
- Unknown name: error of class `vctrs_error_subscript_oob`, message `"Can't select columns that don't exist.\n✖ Column `nope` doesn't exist."`.
- Doc gap: the dtaparser `read_dta.Rd` says nothing about an unknown column. The dtatools section says "A name the file does not have is an error naming it", which is what happens.

## Task 4: rows 3 to 5, rows past the end: succeeded (dtaparser)

```r
read_dta("t4.dta", skip = 2, n_max = 3)          # ids 3 4 5 (6-row file)
nrow(read_dta("t4.dta", skip = 4, n_max = 10))   # 2
r <- read_dta("t4.dta", skip = 10)               # 0-row tibble, columns id <int>, v <dbl> kept
```

- Rows 3 to 5 are `skip = 2, n_max = 3`, as the docs' `skip = k - 1, n_max = m - k + 1` says.
- Rows past the end give fewer rows, or an empty tibble with the right columns and types. No error, as documented.
- `n_max = 0` also gives a zero-row tibble.

## Task 5: variable labels, data label, formats, storage types, without reading data: succeeded (dtaparser)

```r
m <- read_meta("t5.dta")
m$variables      # name, storage, format, label, label_set  (storage: long double str2 long)
m$label          # "My data label"
m$nobs; m$release
x <- read_dta("t5.dta", n_max = 0)   # 0-row tibble
attr(x, "label"); var_label(x)       # data label; list of variable labels, NULL where none
```

- `read_meta()` returns everything in one call, in file order, including storage types, and does not read the rows.
- `read_dta(n_max = 0)` gives labels and the data label, but formats only for columns with a non-default format (`f` had `%9.2f`; `dt` and `i` had none). There is no storage attribute.
- On a full read, `attr(col, "storage")` is `NULL` for every column. This agrees with "Storage types are not kept".

Doc problems:
- The "Metadata" section (dtatools) says `attr(df$income, "storage")` and `read_dta(n_max = 0)` "gives a zero-row dibble with every attribute above". A reader of the dtaparser parts gets no storage that way. The docs do say "Storage types are not kept", but only later, and the pointer to `read_meta()` for storage is in the dtaparser section. A single table "where to get X in dtaparser vs dtatools" would help.
- Format display: dtaparser omits `format` for default formats such as `%12.0g` (documented in `read_dta.Rd`), yet `read_meta()` shows them. Not wrong, but easy to trip over.

## Task 6: value label set, code lookup, categorical type: succeeded (dtaparser)

```r
g <- with_labels(c(1, 2, 2, 1), c(Male = 1, Female = 2), label = "Sex")
save_dta(data.frame(id = 1:4, sex = g), "t6.dta"); x <- read_dta("t6.dta")
class(x$sex)               # "dtaparser_labelled" "vctrs_vctr"
val_labels(x$sex)          # Male = 1, Female = 2
val_label(x$sex, 2)        # "Female"
val_label(x$sex, 3)        # NA
read_dta("t6.dta", factors = TRUE)$sex   # factor, levels Male Female
```

- All as documented. The labelled column prints as `1 [Male] 2 [Female] …`. `read_meta()$value_labels` gives the same set.
- `factors = TRUE` gave a factor with levels in code order. It keeps the variable label as an attribute (`attr(,"label")` shows in the print). The docs say nothing about that.

## Task 7: date as Date, then date conversion off: succeeded (dtaparser)

```r
read_dta("t7.dta")                    # dt <date>, ts <dttm> (POSIXct, UTC)
read_dta("t7.dta", dates = FALSE)     # dt <int> 23376 …, ts <dbl> 2019722400000 …
as.Date(b$dt, origin = "1960-01-01")  # works on the integer with a "format" attribute
```

- `dates = FALSE` gave `dt` as integer days since 1960 (storage long) and `ts` as double milliseconds. The `format` attribute `%td` stays on the numbers.
- The docs' dtatools line "`unclass()` comes first because `as.Date()` does not accept a `dta_num`" does not apply here, since the dtaparser columns are plain integers.

## Task 8: write, report release and storage types, trigger a documented error: partly (dtaparser)

```r
d <- data.frame(i = 1:3, f = c(0.1,2,3), l = c(TRUE,FALSE,NA), s = c("x","yy","zzz"),
                dt = as.Date("2024-01-01") + 0:2, big = c(1L,2L,3L))
save_dta(d, "t8.dta")            # returns "t8.dta" invisibly
read_meta("t8.dta")$release      # 118
```

Storage: i long, f double, l byte, s str3, dt long, big long. This matches the storage table in the docs.

Documented errors, which worked:
- `storage` attribute "byte" with a value of 300: `t8e1.dta: i row 3: 300 does not fit storage type byte`.
- `POSIXlt` column: `save_dta: cannot write p, a column of class POSIXlt`. (A `data.frame()` call turns POSIXlt into POSIXct, so I had to use `tibble()` to reach the error.)
- A list column: `cannot write z, a column of class list`. A `difftime` column: `cannot write d, a column of class difftime`.
- A non-UTF-8 string: `s row 1 is not UTF-8 text without NULs`.
- Unwritable path: `/nonexistent/dir/x.dta: No such file or directory (os error 2)`.
- Float rounding is as documented: `storage = "float"` on 0.1 reads back as 0.10000000149011612.

Where the docs and the behaviour disagree:
1. `save_dta.Rd`: "An integer column holding a value past what a long holds (-2,147,483,647 to 2,147,483,620; the 27 values above are Stata's missing values) is written as double, which holds every integer exactly." Actual:
   ```r
   save_dta(tibble::tibble(a = c(1L, 2147483647L)), "t8big.dta")
   # Error: t8big.dta: a row 2: 2147483647 does not fit storage type long
   ```
   2147483620 writes as long. 2147483621 is also an error. Either the docs or the writer is wrong.
2. `save_dta.Rd`: a column named with a reserved word (`if`, `str5`, `_n`) "is written as named, with a warning". The names were written as given but I saw no warning, with `withCallingHandlers` on and with `suppressWarnings` off (`t8b.R`, `t8c.R`).
3. The docs' storage table says the `save_dta` error list includes "anything else (`POSIXlt`, `difftime`, lists)". An `AsIs` list column gives "class AsIs", which is true but does not tell the reader it is a list.

Also: reading a file that does not exist gives `path[1]="nofile.dta": No such file or directory` from `normalizePath`, and reading a non-`.dta` file gives `unsupported .dta release 46 (at byte 0)`. The second matches the Troubleshooting entry.

## Task 9: write variable label, value label set, data label, check by reading back: succeeded (dtaparser)

```r
df <- data.frame(id = 1:3, q = with_labels(c(1,2,1), c(No = 1, Yes = 2), label = "Likes it?"))
attr(df$id, "label") <- "Respondent id"
attr(df, "label") <- "Survey wave 1"; attr(df, "notes") <- "A note."
save_dta(df, "t9.dta"); b <- read_dta("t9.dta")
```

- `var_label(b$id)` gave "Respondent id", `var_label(b$q)` "Likes it?", `val_labels(b$q)` `No = 1, Yes = 2`, `attr(b, "label")` "Survey wave 1", and `attr(b, "notes")` "A note.". `read_meta()` agrees: the label sets are `""` and `"q"`, and `m$notes` is "A note.".
- A shared set via `attr(x, "label_set") <- "yesno"` on two columns gave one set, `yesno`, shared by both.
- A plain `attr(x, "labels") <- c(lo = 1, hi = 2)` on a numeric column is written as a value label set and read back as `dtaparser_labelled`.

## Task 10: ordinary values plus ., .a and .z; tell apart, filter, sort, write back: succeeded (dtaparser, cross-checked with dtatools)

```r
d <- tibble::tibble(id = 1:7, x = c(tagged_na("z"), 4, tagged_na("a"), NA, 2, tagged_na("a"), NA))
save_dta(d, "t10.dta"); r <- read_dta("t10.dta")
na_tag(r$x)            # "z" NA "a" NA NA "a" NA     (NA for numbers and for ".")
is_tagged_na(r$x)      # TRUE only for .a/.z
is.na(r$x)             # TRUE for ., .a, .z
missing_rank(r$x)      # 27 0 2 1 0 2 1   (0 number, 1 ".", 2..27 for .a..z)
```

- To tell `.` from numbers, `.a` and `.z` per value: `missing_rank(x)` gives all four classes at once. `na_tag(x)` alone cannot separate `.` from a number, since both are `NA`.
- Filter: `filter(r, !is.na(x) | is_tagged_na(x, "a"))` keeps ids 2 3 5 6, with tags `NA "a" NA "a"`. Under R's rules `x > 3` is `NA` for missing, so `filter(x > 3)` drops them, as the docs say.
- Sort: `arrange(r, x)` (R's order) gives ids 5 2 1 3 4 6 7. The missing values are placed last but in original order, so `.z` (id 1) is before `.a`. Stata's order, `arrange(r, missing_rank(x), x)`, gave ids 5 2 4 7 3 6 1: numbers, then `.`, `.a`, `.a`, `.z`.
- Write back and read: `save_dta(s, "t10c.dta")` then `read_dta` gave the same id order and `na_tag(b$x)` identical to before the write (`identical(...)` TRUE). Letters survived filter, sort and write.
- dtatools on the same file (`dtatools::read_dta`): `x` prints `.z 4 .a . 2 .a .`, `sort(x)` gives `2 4 . . .a .a .z` and `x > 3` is `TRUE` for every missing, as documented. `arrange(t, x)` ids 5 2 4 7 3 6 1. Written back, both packages read the same letters. dtatools is the one to use if Stata's sort and comparison rules matter; it needed no extra functions.

Doc problems:
- The dtaparser section gives `missing_rank()` as the way to compare in Stata's order. It never says to sort with `arrange(missing_rank(x), x)`. The doc's "Sorting, subsetting, `ifelse()`, … keep each letter" does not say that `arrange()` puts all missing values last in their original order. A one-line recipe would help.
- Nothing in the docs says how to tell `.` from a number, or from `.a`, in one call. `missing_rank()` is the answer, but it is listed in the middle of the section about comparisons.

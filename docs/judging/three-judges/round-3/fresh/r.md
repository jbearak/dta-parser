# Fresh-agent check of the R docs (fresh-3)

Source used: only `/tmp/claude-501/judge/fresh-3/r/docs.md`. No library source,
tests or other files were read; nothing looked up online; no Stata. Every `.dta`
file read below was written by the library in this session. Scripts are in this
directory (`hdr.R` sets `.libPaths()` to the private library first; `t1.R` ...
`t10b.R` are the tasks). Package versions: dtaparser 3.1.0, dtatools 3.1.0, R 4.6.2.

Which package each task used: dtaparser (plain R types) for tasks 2 to 10, since
the docs point to it for `Date`, `integer`, `read_meta()` and `dtaparser_labelled`.
Task 1 used dtatools too (the Install section is dtatools's). Task 10 was also
done with dtatools (Stata rules) as a second route.

## 1. Install and load: succeeded

```sh
R CMD INSTALL -l scratch/lib $CLONE/r/dtaparser
R_LIBS=scratch/lib R CMD INSTALL -l scratch/lib $CLONE/r/datakit
R_LIBS=scratch/lib R CMD INSTALL -l scratch/lib $CLONE/r/dtatools
```
```r
.libPaths(c("/tmp/.../scratch/lib", .libPaths())); library(dtatools); library(dtaparser)
packageVersion("dtatools")   # 3.1.0
```
Saw: all three built (Rust was on the machine; cargo ran) and loaded, from the
private lib (`find.package("dtaparser")` is under `scratch/lib`). Linker warnings
only ("built for newer macOS"). `git status` of the clone stayed clean. Attaching
both packages printed "The following objects are masked from 'package:dtatools':
read_dta, val_label, val_labels" (the docs warn about this).

Doc notes:
- The "From a clone" block says nothing about installing into a private library.
  I set `R_LIBS` for the datakit and dtatools installs so they would find the
  just-installed dtaparser; I did not test whether that was needed. A line about
  `-l` and `R_LIBS` (or about `.libPaths()`) would help.
- "restart R before using dtatools or datakit" is clear. No doc problem otherwise.

## 2. Write a table, read it back, column types: succeeded (dtaparser)

```r
d <- data.frame(i = c(10L,20L,30L,40L,50L), f = c(1.5,2.5,3.5,4.5,5.5),
                s = c("a","bb","ccc","dddd","eeeee"), d = as.Date(...5 dates...))
save_dta(d, "t2.dta"); back <- read_dta("t2.dta"); sapply(back, function(x) class(x)[1])
```
Saw: a `tbl_df`; `i` integer, `f` numeric (double), `s` character, `d` Date.
`read_meta("t2.dta")$variables$storage`: long, double, str5, long (formats
`%12.0g %10.0g %-5s %td`). This matches the dtaparser table in the docs.

Doc notes: the Read-a-file section and the "The example file" block are
dtatools-only (the example file is made with `dibble()` and `dta_num()`, and the
output shown is dtatools's `<dta>` columns). A dtaparser user has to make their
own file; the dtaparser section reads `survey.dta` made by dtatools. Nothing in
the docs shows a plain `data.frame` -> `save_dta` -> `read_dta` start (the
`save_dta` reference example does, so it can be found).

## 3. Two columns in reverse file order; unknown column: succeeded

```r
read_dta("t2.dta", col_select = c(s, i))        # names: "s" "i"
read_dta("t2.dta", col_select = c("d","f"))     # names: "d" "f"
read_dta("t2.dta", col_select = c("i","nope"))  # error
```
Saw: columns come back in the order selected. Unknown name: an error of class
`vctrs_error_subscript_oob`, message "Can't select columns that don't exist.\n✖
Column `nope` doesn't exist." (same for bare `nope`).

Doc notes: "A name the file does not have is an error naming it" is in the
dtatools Select-columns section; the dtaparser section only says `read_dta()`
"takes the same `col_select`, ... arguments", so the error behaviour for
dtaparser is by inference (it was right). The dtaparser reference says "Columns
come back in the order selected" (correct).

## 4. Rows 3 to 5; rows past the end: succeeded

```r
read_dta("t2.dta", skip = 2, n_max = 3)     # rows 3-5 (i = 30,40,50)
read_dta("t2.dta", skip = 3, n_max = 10)    # 2 rows
read_dta("t2.dta", skip = 5, n_max = 3)     # 0 x 4 tibble, types kept
read_dta("t2.dta", skip = 50, n_max = 3)    # same, no error
```
Saw: exactly the docs' rule (`skip = k - 1, n_max = m - k + 1`). Rows partly past
the end give fewer rows; wholly past the end give an empty tibble with the right
column types (including `Date`). No error or warning.

Doc note: the sentence about rows past the end ("fewer rows or an empty tibble
with the right columns") is in the dtatools section; the dtaparser reference
(`skip`, `n_max`) only says "Rows to skip" and "The most rows to read". Correct
for dtaparser as well, but not stated there.

## 5. Labels, data label, formats, storage types, without data: succeeded

```r
attr(d$i,"label") <- "An integer"; attr(d$f,"format") <- "%9.2f"; attr(d,"label") <- "My data label"
save_dta(d, "t5.dta")
m <- read_meta("t5.dta"); m$label; m$variables; m$release; m$nobs
z <- read_dta("t5.dta", n_max = 0); attr(z,"label"); var_label(z); sapply(z, attr, "format")
```
Saw: `read_meta()` gives the data label ("My data label"), and a tibble `name,
storage, format, label, label_set` (long/double/str2/long, formats `%12.0g %9.2f
%-2s %td`, labels as set). `read_dta(n_max = 0)` gives zero rows with the data
label and variable labels, but only the non-default `%9.2f` shows as a `format`
attribute, and there is no storage type, as the dtaparser reference says.
`var_label(data.frame)` returns a list with `NULL` for columns without a label.

Doc note: the Metadata section lists `storage` and `format` as attributes (true
for dtatools only). It does point to `dtaparser::read_meta()` as the dtaparser
route, so it is findable, but a dtaparser-first reader has to read the tail of
that section to learn that `read_dta()` carries no storage type and only
non-default formats.

## 6. Value label set; look up a code; factor: succeeded (dtaparser)

```r
d$color <- with_labels(c(1,2,3,2), c(Red=1, Green=2, Blue=3)); save_dta(d, "t6.dta")
b <- read_dta("t6.dta"); val_labels(b$color); val_label(b$color); val_label(b$color, 2)
f <- read_dta("t6.dta", factors = TRUE)$color
```
Saw: `b$color` prints `1 [Red] 2 [Green] 3 [Blue] 2 [Green]`, class
`dtaparser_labelled`. `val_labels()` gives named codes; `val_label(b$color)` gives
"Red" "Green" "Blue" "Green"; `val_label(b$color, 2)` gives "Green".
`read_meta()$value_labels$color` is the same table. `factors = TRUE` gives a
factor with levels Red Green Blue. `b$color == "Green"` works. The dtatools
recipe `factor(val_label(x), levels = names(labels)[order(labels)])` also works
with dtaparser's `val_label`.

Doc notes:
- There is no dtaparser recipe for turning an already-read labelled column into
  a factor. `factors = TRUE` (at read time) is the documented route; the one
  explicit recipe is under dtatools's "Value labels". An `as_factor`-style
  function for `dtaparser_labelled` columns (or a sentence saying "re-read with
  `factors = TRUE`, or use `factor(val_label(x), levels = ...)`") is missing.
- "look up the text for one code" works through `val_label(x, values)`; the docs'
  signature `val_label(x, values = x)` is clear once you find the reference.

## 7. Date column as a date, and with conversion off: succeeded

```r
read_dta("t2.dta")$d                    # class "Date", "2024-01-01" ...
read_dta("t2.dta", dates = FALSE)$d     # integer 23376 23407 ... with attr format "%td"
```
Saw: `Date` by default; `dates = FALSE` gives integer days since 1960 (here 23376
for 2024-01-01) with `attr(,"format")` `%td`. A `POSIXct` column written as `%tc`
reads back as `POSIXct` in UTC; with `dates = FALSE` it is a double with format
`%tc` (2.030188e+12 ms). All as documented in guide/dates.md and the reference.

Doc note: none. The doc says `dates = FALSE` "keeps numbers"; it does not say
the number is an integer when the storage is long (it is), nor that the `format`
attribute stays on the number (it does). Minor.

## 8. Write; release and storage types; an error: succeeded

```r
d <- data.frame(lg=c(TRUE,FALSE,NA), i=1:3, big=c(1L,2L,2147483647L), dbl=..., s=c("a","bb","ccc"),
                fct=factor(c("u","v","u")), dt=as.Date(..), tm=as.POSIXct(.., tz="UTC"))
save_dta(d, "t8.dta"); m <- read_meta("t8.dta"); m$release; m$variables[, c("name","storage","format")]
```
Saw: release 118. Storage: lg byte, i long, big **double** (past a long's range, as
documented), dbl double, s str3, fct long (+ a `dtaparser_factor` characteristic
"unordered fct"), dt long `%td`, tm double `%tc`.
Errors tried (all as the docs say):
- `POSIXlt` column: `save_dta: cannot write x, a column of class POSIXlt`.
- list column (`I(list(1,2))`): `cannot write x, a column of class AsIs`.
- `difftime`: `cannot write x, a column of class difftime`.
- value past a `storage` attribute: `e3.dta: x row 3: 1000 does not fit storage
  type byte`. No file was left behind.
Also: `attr(x,"storage") <- "byte"` on a plain double is honoured by `save_dta()`
(reads back as integer, storage byte); `storage = "float"` on 0.1 reads back as
0.10000000149011612; 3000 characters becomes strL; a column named `if` gives the
warning `"if" is a word Stata reserves; rename it before using the file in Stata`.

Doc notes:
- `data.frame(x = as.POSIXlt(...))` quietly converts to `POSIXct`, so the
  documented "POSIXlt is an error" example only triggers when you assign the
  column (`df$x <- as.POSIXlt(...)`). That is R behaviour, but a test of the
  documented error trips on it.
- The Troubleshooting line "`save_dta` says a value does not fit" does not quote
  the message, which is "<file>: <column> row N: V does not fit storage type T".
- The dtaparser section says "Storage types are not kept"; the `save_dta`
  reference and guide/storage-types.md say a `storage` attribute is honoured. Both
  are true (read_dta never sets it; writing honours it) but the dtaparser section
  does not say you can set it yourself.

## 9. Variable label, value label set, data label; read back: succeeded

```r
d$sat <- 1:4; attr(d$sat,"label") <- "Satisfaction"
attr(d$sat,"labels") <- c(Low=1, Mid=2, High=3); attr(d$sat,"label_set") <- "satlbl"
d$q <- with_labels(c(1,0,tagged_na("r"),1), c(No=0, Yes=1, tagged_na(c(Refused="r"))), label="Answer")
attr(d,"label") <- "Nine test data"; save_dta(d, "t9.dta")
read_meta("t9.dta"); read_dta("t9.dta")
```
Saw: data label "Nine test data"; variable labels "Satisfaction" and "Answer";
label sets `satlbl` (Low/Mid/High) and `q` (No=0, Yes=1, Refused=NA, i.e. `.r`);
`val_label(b$sat)` gives "Low" "Mid" "High" NA; `val_label(b$q)` gives "Yes" "No"
"Refused" "Yes". Both columns read back as `dtaparser_labelled`, including the
one that I labelled with plain attributes (no `with_labels()`).

Doc notes: none significant. Setting `labels` as a plain attribute on an integer
column works but is documented for dtatools columns and in the `save_dta`
reference ("A column's `labels` attribute, as a `dtaparser_labelled` column has");
the dtaparser section shows only `with_labels()`.

## 10. `.`, `.a`, `.z` among numbers: tell apart, filter, sort, write back: succeeded

dtaparser:
```r
x <- c(10, 20, tagged_na("a"), NA, 5, tagged_na("z"), 15)
save_dta(df, "t10.dta"); b <- read_dta("t10.dta")
na_tag(b$x); is_tagged_na(b$x); is_tagged_na(b$x,"a"); missing_rank(b$x)
b |> filter(!is.na(x));  b |> filter(is_tagged_na(x))
arrange(b, x)$id;  arrange(b, missing_rank(x), x)
save_dta(arrange(b, missing_rank(x), x), "t10b.dta"); na_tag(read_dta("t10b.dta")$x)
```
Saw: `b$x` is plain `numeric` and prints NA for all three kinds. Per value:
`na_tag` NA NA "a" NA NA "z" NA; `missing_rank` 0 0 2 1 0 27 0. `filter()`
keeps rows and letters. `arrange(b, x)` gave ids 5 1 7 2 3 4 6, i.e. `.a`
(id 3) before `.` (id 4): the docs warn about exactly this; with
`arrange(b, missing_rank(x), x)` the order is 5 1 7 2 4 3 6 (`.` then `.a` then
`.z`). After writing the sorted table and reading it back, `na_tag` is NA NA NA
NA NA "a" "z": letters survive, and so do ids.

dtatools (Stata rules): `dibble(id=1:6, x=dta_num(c(10,.a,NA,5,.z,15)))`; `x > 12`
kept rows with `.a`, `.`, `.z`, 15 (Stata's rule); `arrange(b, x)` gives 5 10 15 .
.a .z; written and read back, `is_tagged_missing(r$x, "z")` is TRUE for the last
row and `dtaparser::na_tag(r$x)` gives NA NA NA NA "a" "z".

Doc notes: none wrong. The docs' tell-apart route for dtaparser is spread over
several paragraphs (`na_tag`, `is_tagged_na`, `missing_rank`); `is.na()` is TRUE
for all kinds and nothing in the output of printing shows the letters, so a new
reader may think the letters were lost until they call `na_tag()`.
The `read_dta` Value text states this ("`na_tag()` gives it back") but the
Troubleshooting section has no entry for "my `.a` prints as NA".

## Summary of doc problems found (all minor)

1. Install: no mention of a private library (`-l`, `R_LIBS`).
2. dtaparser is a subsection of a dtatools page; the example file and most of the
   Read/Metadata sections show dtatools types, so a plain-types reader must
   translate (storage and format attributes do not exist in dtaparser's
   `read_dta()` output).
3. The unknown-`col_select` and rows-past-the-end behaviour are stated for
   dtatools only.
4. No dtaparser recipe for factor from an already-read labelled column.
5. "Storage types are not kept" in the dtaparser section vs `storage` attribute
   honoured on write elsewhere.
6. The POSIXlt error example is hidden by `data.frame()` converting to POSIXct.

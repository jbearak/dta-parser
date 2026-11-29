# R: dtaparser

dtaparser reads Stata `.dta` files into tibbles of standard R types and
writes data frames as `.dta` files. It reads releases 104 to 119 (the
eleven in [releases](guide/releases.md)) and writes release 118. Every
missing value is `NA`, as R expects, and analysis follows R's rules.
dtaparser keeps the letters of `.a` to `.z` and the value labels, and
`save_dta()` writes them back.

To test a Stata pipeline, where Stata's rules for missing values
matter, use [dtatools](r.md), which reads and writes through dtaparser.
datakit, for data preparation, re-exports every dtaparser function
described here (see the [README](../README.md#packages)).

Contents:
[Install](#install) ·
[The example file](#the-example-file) ·
[Read a file](#read-a-file) ·
[Write a file](#write-a-file) ·
[Metadata](#metadata) ·
[Compare with labels](#compare-with-labels) ·
[Labels and letters](#labels-and-letters) ·
[Stata's missing-value order](#statas-missing-value-order) ·
[Group and join by letter](#group-and-join-by-letter) ·
[Drop labels](#drop-labels) ·
[Labelled columns](#labelled-columns) ·
[API reference](#api-reference)

The [guide](guide/README.md) explains the Stata concepts behind each
section.

## Install

dtaparser needs R 4.2 or later and is not on CRAN. It is in the same
R package repository as dtatools and datakit, and installing either of
those installs it. On macOS and Windows:

```r norun
install.packages("dtaparser", repos = c("https://jbearak.github.io/dta-parser", "https://cloud.r-project.org"))
```

Some examples on this page also use dplyr, from CRAN, and the one in
[Group and join by letter](#group-and-join-by-letter) uses datakit,
which installs the same way with `"datakit"` in place of `"dtaparser"`.

On Ubuntu 24.04, from source, and from a clone, follow dtatools'
[Install](r.md#install) with `dtaparser` in place of `dtatools`. The
same page covers [threads](r.md#threads) and
[troubleshooting](r.md#troubleshooting), which apply to dtaparser too.

## The example file

Every example on this page reads `survey.dta`. This block makes it; run
it first.

```r
library(dtaparser)

survey <- tibble::tibble(
  id = 1:6,
  region = with_labels(c(1L, 2L, 2L, 3L, 4L, 1L),
                       c(North = 1L, South = 2L, East = 3L, West = 4L), label = "Region"),
  age = structure(c(34L, 51L, 29L, 62L, 45L, 38L), label = "Age in years"),
  # .d = "don't know", .r = "refused"; NA is Stata's `.`
  income = with_labels(c(2100, tagged_na("d"), 1850, NA, tagged_na("r"), 3200),
                       tagged_na(c("Don't know" = "d", Refused = "r")),
                       label = "Monthly income"),
  interviewed = as.Date(c("2024-03-01", "2024-03-01", "2024-03-02",
                          "2024-03-04", "2024-03-04", "2024-03-05")),
  comment = c("", "moved in 2023", "", "", "asked to call back", "")
)
attr(survey, "label") <- "Household survey (example)"
attr(survey, "notes") <- "Made up for the dtaparser documentation."
save_dta(survey, "survey.dta")
```

## Read a file

```r
df <- read_dta("survey.dta")
df$region             # 1 [North] 2 [South] 2 [South] 3 [East] 4 [West] 1 [North]
df$income             # 2100 NA(d) [Don't know] 1850 NA NA(r) [Refused] 3200
df$income > 2000      # TRUE NA FALSE NA NA TRUE
class(df$interviewed) # "Date"
```

| in the file | dtaparser |
|---|---|
| byte, int, long | integer; double if the rows read hold `.a` to `.z` |
| float, double | double |
| `.` and `.a` to `.z` | `NA`; in doubles `.a` to `.z` keep their letter as haven's tagged NAs (`na_tag()`) |
| value labels | a `dtaparser_labelled`: the numbers, with a `labels` attribute that keeps through dplyr, labels on `.a` to `.z` included (see [Labelled columns](#labelled-columns)). `factors = TRUE` makes a factor of a column with a label on a nonmissing code (one labelled only on missing values stays labelled, unless its format makes it a date): levels in order of value, unlabelled values as their number; missing values are `NA`, with a warning when `.a` to `.z` lose their letter (`warn_extended_missing = FALSE` silences it) |
| `%td`, `%d...` | `Date` (`dates = FALSE` keeps numbers) |
| `%tc` | `POSIXct` in UTC; `%tC`, which counts leap seconds, stays numbers |
| strN, strL text | character, read packed (see dtatools' [Read a file](r.md#read-a-file)); `""` stays `""` |

`read_dta()` takes `col_select`, `encoding`, `skip` and `n_max` as
dtatools' does ([Select columns](r.md#select-columns),
[Read some rows](r.md#read-some-rows)): columns come in the order
selected, an unknown name is an error, and rows past the end give fewer
rows or none. Columns keep their variable label in `label`; the tibble
keeps `label` and `notes`.

```r
part <- read_dta("survey.dta", col_select = c(id, income), skip = 2, n_max = 3)
part$id   # 3 4 5
```

## Write a file

`save_dta()` writes a data frame as release 118:
`Date` as `%td`, `POSIXct` as `%tc`, labelled columns with their labels,
and `.a` to `.z` with their letters. A display format other than the
default, such as `%9.2f`, is kept in a column's `format` attribute and
written back. Storage types are not kept, so integers come back long
and doubles double:

```r
dtaparser::save_dta(df, "again.dta")
again <- dtaparser::read_dta("again.dta")
identical(again$interviewed, df$interviewed)  # TRUE
dtaparser::na_tag(again$income)               # NA "d" NA NA "r" NA
```

A factor is written as codes 1 to k labelled with its levels, and marked
with a characteristic, `dtaparser_factor`, so that `read_dta()` reads it
back as the same factor, ordered or not, with its unused levels, even
with `factors = FALSE` (plan 0020). If the file has changed since (its
label set renamed, a value without a label, or `.a` to `.z` added), the
column reads as an unmarked one would, with a warning. dtatools reads
such a column as a `dta_num`, and saving that drops the mark. A factor
from `read_dta(factors = TRUE)` comes back with codes 1 to k, not the
file's own codes, which that read did not keep; to write the file's
codes, read with `factors = FALSE`, the default.

TypeScript's datakit, removed in
[ADR 0044](adr/0044-npm-datakit-removed.md), marked a categorical it
wrote to `.dta` with another characteristic, `dtaparser_categorical`,
of the same form (plan 0023); files it wrote still carry it. Unlike a factor, a categorical may hold `.a` to `.z`.
`read_dta()` reads such a column as a factor, ordered if the marker
says so, with every level of its value labels, when the rows read hold
no `.a` to `.z`; when they do, it keeps the numbers as a
`dtaparser_labelled`, with the letters and their labels, and gives no
warning, whatever `factors` says. The type can therefore depend on
`skip` and `n_max`. The checks are a factor's, with letters and labels
on letters allowed, and a few more: the column is stored as numbers, it
is not read as a date (a `%td`, `%d` or `%tc` format fails only with
`dates = TRUE`), its value label set labels no `.`, and its codes are
whole numbers within long's range. A column that fails one, or carries
both markers, reads as an unmarked one would (with `factors = TRUE`, as
a factor from its labels), with one warning of class
`dtaparser_stale_categorical`. `save_dta()` drops both markers from the
`characteristics` attribute and writes `dtaparser_factor` afresh on
each factor.

## Metadata

`read_meta(file)` reads what the file says about itself, without its
rows: each variable's storage type and display format, and the
dataset's sort order. Comparing two files needs these: `float` and
`double` hold different precision, and the sort keys pair rows.

```r
meta <- dtaparser::read_meta("survey.dta")
meta$nobs                 # 6
meta$variables$storage    # "long" "long" "long" "double" "long" "str18"
meta$variables$label_set  # "" "region" "" "income" "" ""
meta$sort_order           # character(0): the file records no sort order
```

The list also holds `release`, `label`, `timestamp`, `value_labels`
(each set's codes, named by their text), `notes` and `characteristics`.
`variables` is a tibble with columns `name`, `storage`, `format`,
`label` and `label_set`. Text fields hold `""` when the file has none.

## Compare with labels

Code that compares with labels, as in `region == "South"`, reads more
clearly than code that compares with codes. A labelled column already
compares with its label text (`df$region == "South"` is
`df$region == 2`; see [Labelled columns](#labelled-columns)). Reading
with `factors = TRUE` makes factors instead, which compare the same
way, at the cost of `.a` to `.z` in labelled columns:

```r
labelled <- dtaparser::read_dta("survey.dta", factors = TRUE)
labelled$region       # a factor: North South South East West North
labelled$region == "South"  # FALSE TRUE TRUE FALSE FALSE FALSE
```

## Labels and letters

Five functions read back what the file says about a column:

```r
dtaparser::var_label(df$income)  # "Monthly income"
dtaparser::na_tag(df$income)     # NA "d" NA NA "r" NA
dtaparser::is_tagged_na(df$income, "r") # FALSE FALSE FALSE FALSE TRUE FALSE
dtaparser::val_labels(df$income) # Don't know = NA, Refused = NA (.d and .r)
dtaparser::val_label(df$income)  # NA "Don't know" NA NA "Refused" NA
unlist(dtaparser::var_label(df)) # region "Region", age "Age in years", ...
```

`na_tag(x)` gives each value's letter (`NA` for numbers and for `.`),
and `is_tagged_na(x, tag)` says which values are `.a` to `.z`, or the
letters in `tag`. An integer, logical or factor gives `NA`
throughout, since it cannot hold a letter. `var_label(x)` gives the
variable label, and `val_labels(x)` the value labels: the codes, named
by their text. Given a data frame, both give a list with one element
per column. `val_label(x, values = x)` gives the text of each value,
matching `.a` to `.z` by letter, so it says why each missing value is
missing. A factor's levels are its labels, so it has no `val_labels()`:

```r
dtaparser::val_labels(df$region)       # North = 1, South = 2, East = 3, West = 4
dtaparser::val_label(df$region)        # "North" "South" "South" "East" "West" "North"
dtaparser::val_labels(labelled$region) # NULL
```

The names are haven's and labelled's. haven's `na_tag()` stops on
anything but a double, and labelled's `val_labels()` and `val_label()`
read only its `haven_labelled` class, so on dtaparser's columns they
give `NULL`. dtatools has its own `val_labels()` and `val_label()` for
`dta_num` columns; with both packages attached, write
`dtaparser::val_label()` or `dtatools::val_label()`.

`tagged_na(x)` makes `.a` to `.z`, for values and labels of your own.
It takes a character vector of letters `"a"` to `"z"` and keeps its
names, so it can build a labels vector:

```r
labels <- c(No = 0, Yes = 1, dtaparser::tagged_na(c(Refused = "r", "Don't know" = "d")))
x <- structure(c(1, dtaparser::tagged_na("r"), 0, NA), labels = labels)
dtaparser::val_label(x)  # "Yes" "Refused" "No" NA
```

haven's `tagged_na()` drops names, so with haven attached too, write
`dtaparser::tagged_na()`. It also takes its letters as `...` and makes
a tag from any character, where dtaparser's takes one vector and only
`"a"` to `"z"`.

## Stata's missing-value order

R's comparisons give `NA` for a missing value. For comparisons that
follow Stata's missing-value order instead (numbers < `.` < `.a` < ...
< `.z`), `missing_rank(x)` gives each value's place in it: 0 for a
number, 1 for `NA` or `NaN`, and 2 to 27 for `.a` to `.z`. It returns a
plain integer vector, never `NA`, so Stata's `x > .a` is one line:

```r
x <- c(5, NA, dtaparser::tagged_na(c("a", "d")))
dtaparser::missing_rank(x)                                         # 0 1 2 5
dtaparser::missing_rank(x) > dtaparser::missing_rank(dtaparser::tagged_na("a"))  # FALSE FALSE FALSE TRUE
```

It also sorts in Stata's order. dplyr's `arrange(x)` puts every
missing value last in the order the rows had, so `.z` can come before
`.a`; sort by the rank first:

```r
d <- tibble::tibble(id = 1:6, x = c(dtaparser::tagged_na("z"), 4, dtaparser::tagged_na("a"), NA, 2, 7))
dplyr::arrange(d, x)$id                               # 5 2 6 1 3 4
dplyr::arrange(d, dtaparser::missing_rank(x), x)$id   # 5 2 6 4 3 1: 2, 4, 7, ., .a, .z
```

It takes doubles, integers, logicals, `Date`, `POSIXct` and labelled
columns. Integers and logicals hold no letters, so they rank only 0 or
1. Every number ranks 0, so compare numbers with each other as usual.

## Group and join by letter

R's grouping and matching treat every `NA` as one value, so they put
`.` and `.a` to `.z` together. These all do: base `unique()`,
`duplicated()`, `match()`, `%in%`, `table()`, `factor()` and
`split()`; vctrs' `vec_unique()`, `vec_group_id()` and `vec_in()`; and
dplyr's `group_by()`, `distinct()`, `count()` and joins, where an `.a`
row matches both `.a` and `.b` rows of the other table. Sorting,
subsetting, `ifelse()`, `if_else()`, arithmetic and `bind_rows()` keep
each letter. To group or join by the letter too, add it as a column of
its own. datakit's `datakit_by()` does that: it returns each column it
is given and, beside each one that can hold a letter, `<name>_letter`
(`na_tag()` of it). dplyr splices the result into columns:

```r
library(dplyr)
x <- c(1, dtaparser::tagged_na("a"), dtaparser::tagged_na("b"), NA)
unique(x)                                    # 1 NA: the letters merged
d <- tibble::tibble(x = x, w = 1:4)
count(d, x, letter = dtaparser::na_tag(x))   # 1, .a, .b and . apart
count(d, datakit::datakit_by(x))             # the same, as x and x_letter
d |> group_by(datakit::datakit_by(x)) |> summarise(w = sum(w), .groups = "drop")
lookup <- tibble::tibble(x = c(dtaparser::tagged_na("a"), NA), why = c("refused", "skipped"))
d |> mutate(datakit::datakit_by(x)) |>
  left_join(mutate(lookup, datakit::datakit_by(x)), by = c("x", "x_letter"))
```

`summarise()` keeps `x`'s letters, but by default it drops the last
grouping column, the letter column, so give `.groups = "drop"` (or a
later grouped step merges the letters again). `.by =` and `join_by()`
take names, not calls: `summarise(d, n = n(), .by = datakit_by(x))`
fails with "object 'x' not found", so `mutate()` first and name both
columns. Keep a join's default `na_matches = "na"`: with `"never"`, the
`NA` letter column of every number matches nothing. The columns that
get a letter column are doubles, labelled doubles, `Date` and `POSIXct`;
an existing column with the letter column's name is replaced, as for
any named result in dplyr.

## Drop labels

`drop_labels(x)` takes off a column's value labels and variable label
and keeps everything else, for copying a column without its labels as
Stata's `gen y = x` does. A labelled column becomes its plain codes,
`.a` to `.z` kept; a `Date` stays a `Date` and a `POSIXct` keeps its
time zone, where `as.vector(x)` would give bare numbers. A column with
no labels comes back as it is:

```r
when <- structure(as.Date("2024-01-31"), label = "Interview date")
dtaparser::drop_labels(when)         # "2024-01-31", a Date with no label
dtaparser::na_tag(dtaparser::drop_labels(df$income))  # NA "d" NA NA "r" NA
```

## Labelled columns

A column with value labels is a `dtaparser_labelled`: its codes, with
the labels as attributes. vctrs drops attributes from plain vectors
when it combines them, so dplyr's `bind_rows()`, `case_when()` and
`if_else()` would lose a plain `labels` attribute; the class keeps it.
`with_labels(x, labels, label = NULL)` makes one from your own codes:

```r
x <- dtaparser::with_labels(c(1, 0, dtaparser::tagged_na("r"), 1, NA),
                            c(No = 0, Yes = 1, dtaparser::tagged_na(c(Refused = "r"))))
x                  # 1 [Yes] 0 [No] NA(r) [Refused] 1 [Yes] NA
x == 1             # TRUE FALSE NA TRUE NA
as.character(x)    # "Yes" "No" NA "Yes" NA
table(x)           # No 1, Yes 2: no missing value is a level
pooled <- dplyr::bind_rows(df, df)  # two files stacked
dtaparser::val_labels(pooled$region)  # North = 1, South = 2, East = 3, West = 4
```

- Missing values, `.` and `.a` to `.z` alike, are `NA` to R.
  `val_label(x)` says why each is missing; `count(d, val_label(x))`
  counts them by reason, since `count(d, x)` puts them in one group.
- Comparisons and `%in%` use the codes, and a label stands for its code
  in `==`, `!=` and assignment: `x == "Yes"`, `x[i] <- "No"`,
  `d[i, x] := "Refused"`. A missing value's label is an error in `==`,
  since `NA` compares as `NA`: write `is_tagged_na(x, "r")`. `%in%`
  compares codes with text and finds nothing, so write
  `val_label(x) %in% c("Yes", "No")`. Arithmetic and summaries give
  plain numbers.
- The survey package sees a number: `svymean(~x, design)` averages the
  codes. For the share of each answer, write
  `svymean(~factor(x), design, na.rm = TRUE)`.
- Combining two columns whose labels give one code two texts is an
  error; relabel one with `with_labels()` first.
- `as.numeric(x)` gives the plain codes. Base `ifelse()` drops the class;
  `dplyr::if_else()` keeps it.

`?with_labels` has the rest: casting, `:=`, and why a new code keeps
the old code's label.

## API reference

dtaparser exports `read_dta()` and `read_meta(file, encoding = NULL)`
(see [Read a file](#read-a-file) and [Metadata](#metadata)),
`save_dta()` (which dtatools re-exports; see [Write a file](#write-a-file)), five accessors for the columns `read_dta()`
returns, `tagged_na(x)` to make
`.a` to `.z`, and `with_labels(x, labels, label = NULL)` to make a
labelled column (see [Labelled columns](#labelled-columns)):

- `na_tag(x)`, `is_tagged_na(x, tag = NULL)`: the letters of `.a` to
  `.z`. `tagged_na(x)`: `.a` to `.z` from their letters.
- `missing_rank(x)`: each value's place in Stata's missing-value order,
  0 for a number, 1 for `.`, 2 to 27 for `.a` to `.z`.
- `var_label(x)`, `val_labels(x)`, `val_label(x, values = x)`: variable
  and value labels.
- `drop_labels(x)`: `x` without its variable and value labels, its
  other attributes and class kept.

Each has a help page (`?dtaparser::read_dta`).

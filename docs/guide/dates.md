# Dates and times

A `.dta` file has no date type. A date is a number, and its display
format says how to read it. Every format but `%ty` counts from the
start of 1 January 1960:

| format | the number counts | 0 is | example: 1 means |
|---|---|---|---|
| `%td` (and the older `%d`) | days | 1 Jan 1960 | 2 Jan 1960 |
| `%tc` | milliseconds, ignoring leap seconds | 1 Jan 1960 00:00:00.000 | 00:00:00.001 |
| `%tC` | milliseconds, counting leap seconds | 1 Jan 1960 00:00:00.000 | 00:00:00.001 |
| `%tw` | weeks (52 per year; the last week of a year is 8 or 9 days) | the first week of 1960 | the second week of 1960 |
| `%tm` | months | January 1960 | February 1960 |
| `%tq` | quarters | 1960 Q1 | 1960 Q2 |
| `%th` | half-years | first half of 1960 | second half of 1960 |
| `%ty` | years | year 0 | year 1 (the number is the year itself: 2024 is 2024) |

A format may continue with a mask that changes only how the value is
shown, as in `%tdCCYY-NN-DD`; the number means the same.

For every format but `%ty`, negative numbers are before 1960. `.` and `.a` to `.z` are missing
dates.

## What each language does

**In R, dtaparser makes dates and dtatools keeps numbers.**
`dtaparser::read_dta()` turns a column whose format starts with `%td`,
`%-td` or `%d` into a `Date`, and one starting with `%tc` or `%-tc`
into a `POSIXct` in UTC. A column with a value label on a nonmissing
code stays a labelled number instead; labels on missing values alone
do not stop the conversion, and are dropped. `%tC`, which counts leap seconds, and the
other `%t` formats (`%tw`, `%tm`, `%tq`, `%th`, `%ty`) stay numbers.
`dates = FALSE` turns the conversion off. Every number converts, since
a `Date` or `POSIXct` holds any day or time a `.dta` file can. Missing
values become `NA`, and `.a` to `.z` keep their letter inside it, as in
doubles: `na_tag()` gives it back and `save_dta()` writes it.

dtatools keeps every date as a number with its `format` attribute, so
that a column read and written comes back with the same numbers and
missing codes. To get a `Date`, add the days to 1960-01-01:
`as.Date(unclass(x), origin = "1960-01-01")`. Times:
`as.POSIXct(unclass(x) / 1000, origin = "1960-01-01", tz = "UTC")`.

**TypeScript keeps the numbers** and gives `formatValue(cell, format)`,
which shows a value as R would print it: `%td` (whatever its mask)
gives `1980-01-02`, `%tc` gives `1980-01-02 13:05:09` in UTC, and
`%tm` gives `2023m2`. To get a JavaScript `Date` from a `%td` value,
`new Date(Date.UTC(1960, 0, 1) + days * 86400000)`.

## Writing dates

| language | write | becomes |
|---|---|---|
| R (dtaparser) | a `Date`; a `POSIXct` | `%td`, long when every day is whole, else double; `%tc`, double, the UTC clock time |
| R (dtatools) | a `Date` column through `dibble()` or `as_dibble()` | long `%td` |
| R | a number with `format = "%td"` (or any date format) | its storage, with that format |
| TypeScript | a number with `format: "%td"` | its storage type, with that format |

A `%tc` value needs a double: milliseconds since 1960 pass the range of
a long within a month.

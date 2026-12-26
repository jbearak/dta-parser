# The column bindings of `:=` are made in C, afresh for each line

`d[i, y] := value` evaluates `i` and `value` among the columns, each an
active binding that slices its column when it is first read (plan 0010).
R code made the bindings, one call per column, and fetched each column
with `x[[name]]`, for which tibble looks the name up among them all. A
line makes the bindings twice, once for `i` and once for the value, so
on 5,000 columns, as DHS files have, a line took about 170 ms of CPU time
and a 100-line recode script 15 seconds. They now take under 2 ms and
0.17 seconds.

The bindings are now made by one C loop over the unclassed list, by
position. They are the same functions, sharing one compiled body, so
reading a column costs what it did.

## Considered options

- **Bind only the names the expression uses.** `get(v)`,
  `.data[[v]]` and any function that looks in its caller's frame find
  columns by names that are not in the expression, and R gives an
  environment no way to look a name up when it is missing.
- **Keep the bindings between lines.** Only the changed columns would be
  bound again. But a function or formula kept from one line would then
  see a later line's columns, a `:=` inside a `:=` needs a second set,
  and the kept set has to let the data go. Making them all takes under a
  millisecond on 5,000 columns, so there is little left to save.
- **Fetch by position, but bind in R.** About 6 to 10 ms for 5,000
  columns, against 0.6 ms in C.

## Consequences

- A line's time still grows with the number of columns, but in
  proportion to it: 1 to 2 ms at 5,000 and 2.5 to 5.5 ms at 10,000.
- Nothing is kept once the line is done, except by a function or
  formula the expression itself keeps, as before.
- R 4.5 replaced the C functions that take a closure apart and make
  one, so `src/columns.c` defines the new names for older versions.
- A column whose name is `NA` was an error from vctrs, and is one with
  dtatools' own message.

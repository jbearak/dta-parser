# C computes the commonest grouped values for all the groups at once

`d[, y, by = g] := value` evaluates `value` once for every group, and the
groups of survey data are households, sampling units and persons:
10,000 to 200,000 of them. Setting up a group, slicing the columns its
value uses, making the value a dibble column and putting the groups
together cost 18 to 37 microseconds per group, so
`mean(w, na.rm = TRUE)` took 7.5 seconds of CPU time for 200,000 groups.

Two things changed. C now slices the columns and puts the values
together, which leaves 4 to 6 microseconds per group before the value's
own work. And a short list of values, `FOLDS` in `R/assign.R`, is
computed in C for all the groups in one pass, in 0.05 to 0.1 seconds for
200,000 groups:

- `.N`, `seq_len(.N)`, `x[1]` and `sum(!is_missing(x))`;
- `mean(x)`, `sum(x)`, `max(x)` and `min(x)`, with or without
  `na.rm = TRUE`, the last two also in `suppressWarnings()` as
  `docs/r.md` writes them;
- a column minus or divided by one of these, such as `w - mean(w)`.

`x` is a numeric column. The results are those of evaluating the value
group by group, bit for bit. C reproduces R's own arithmetic: sums in
long double, and a mean's second pass. It leaves to R the first group,
whose value has the column's attributes, and every group whose answer
is not an ordinary number: one with no numbers, with a missing value
that is not skipped, or with a sum past the largest double. So R's
warnings, errors and choice between `.` and a letter stay R's.

The value must be written exactly as in the list, and every function in
it must be base R's or dtatools' own as seen from the caller. If the
caller has a `mean` of their own, or an S3 method for `dta_num` that R
would have called, each group is evaluated as before. So is a line with
fewer than 10 groups: finding a value in the list takes about 50
microseconds, as long as evaluating it for that many groups.

## Considered options

- **Only the faster path for any value.** `mean(w, na.rm = TRUE)` calls
  R's `mean.default()` and dtatools' `[` for every group, which alone
  take 5 microseconds.
- **More values: `median()`, `sd()`, `x[.N]`, `sum(x > 1)`.** Each is
  one more R function to reproduce to the bit. They take the faster
  path, and an entry is easy to add if one proves common.
- **Compile any expression into one over all the rows.** What a value
  means would then depend on which of its functions are known, and the
  matching would grow without end. A list of whole values can be read in
  one glance and tested entry by entry.
- **Hand the groups to data.table.** dtatools would depend on it, and
  its sums and missing values would need the same checks against R's.

## Consequences

- `mean(x)` is fast and `mean(x, 0, TRUE)`, `(mean(x))` or a function of
  one's own around it is only faster than it was. `docs/r.md` says which
  values are computed at once.
- If R changed how it sums, C would have to follow. The tests compare
  every entry of the list with the same value in parentheses, which R
  evaluates group by group.
- On an R built without long double, `sum()` and `mean()` are left to R.

# Control characters in errors, combined columns, times: a ninth round

Sonnet and GPT Astra read the code again after
[ADR 0058](0058-eighth-robustness-round.md). Sonnet read the unsafe
code, the bridges and the workflows, and fuzzed the Rust reader with
about 13,000 mutations of each fixture. It found no crash, hang or
runaway allocation. It did find text from a file reaching R's error
messages with its control characters intact. Astra looked for wrong
results.

## Errors and warnings

**Control characters in messages are escaped.** R printed labels with
their control characters escaped since ADR 0057, but errors and
warnings did not. A label holding `ESC [2J` cleared the terminal when
`x == "typo"` failed on its column, or when `c(x, y)` failed on two
label sets that disagreed. A variable name did the same through the
Rust reader's binary-strL error, the extended-missing warning of
`read_dta(factors = TRUE)` and `save_dta()`'s errors. Now:

- The Rust core's `Error` displays its message through a new
  `dta::printable()`, which writes C0, DEL and C1 characters as
  `\u001b` and the like. npm's messages come from that display.
- dtaparser's bridge passes every message from Rust through the same
  function. It also cuts a message too long for its buffer between
  characters, not inside one.
- dtaparser's R code puts label text and column names in its messages
  through `printable()`, as `format()` already did.

## Reading

**`col_select` refuses predicates.** `where(is.numeric)` saw column
positions, not values, so it picked every column, and
`where(is.character)` picked none. The docs already said `where()`
does not work, and now it is an error in both packages. That needs
tidyselect 1.2.0, so both DESCRIPTIONs ask for it.

## Writing

- `save_dta()` writes a `POSIXct` back to the whole millisecond it was
  read from. `read_dta()` divides milliseconds by 1000, and multiplying
  back could miss by a fraction: 1961-06-30 02:35:43.997 came back as
  47183743996.999969 ms, which pandas shows as .996. A time that is not
  a whole millisecond is written as before.
- npm's `writeDta()` takes a `Float64Array`'s missing codes from the
  values as copied into the module. It took the codes first, so a
  getter that ran later and changed the array wrote a row that had
  never been in it: `.a` from before and `3` from after.
- npm's `writeDta()` copies typed arrays by the typed arrays' own
  `length`, `byteLength`, `byteOffset` and `buffer` getters. A
  `Float64Array` subclass whose `byteLength` said 8 had one value
  copied while the module read all 64 rows, and wrote other bytes of
  module memory as the other 63.

- `save_dta()` gives a column without a `label_set` a set name of its
  own, such as `x_2`, when another column names a set after it with
  other labels. Saving was an error saying the two had different
  labels, and binding rows could make such data.

## dtatools

- Combining `dta_num` columns, with `c()`, `vec_c()` or `bind_rows()`,
  keeps storage that holds every part's values and the union of their
  value labels. It took the first column's attributes, so a `float` bound
  to a `double` holding 16777217 saved as 16777216, and the second
  file's labels were lost. A code with two different texts is an
  error, as in dtaparser ([ADR 0028](0028-dtaparser-labelled-class.md)).
  Plain numbers widen the storage too: in `c()` by their values, as
  `:=` widens but never keeping `float`, which could round them; in
  vctrs, which does not see the values, to `double`. A column whose
  labels grew drops its `label_set`, since other columns may still
  share the set with the old labels.
- `c()` with a `dta_num` first refuses a factor, a `Date`, a list or
  text. A factor gave its level positions and a `Date` its days from
  1970. With another vector first, R's own `c()` runs.
- `dta_group_id()` and `dta_group_tag()` refuse columns of different
  lengths when the first is empty. They returned `integer(0)`.

## npm

- `formatValue()` writes numbers from 1e21 up in full for `%f`, and
  for `%g` where R's `format()` would. `toFixed()` switches to `1e+21`
  there. A format with more than 100 places falls back as it does for
  smaller numbers, so a file's `%9.100000000f` does not build a string
  of 100 million zeros.
- `isMissing()` is true only of objects whose `missing` is one of the
  27 names. A column, with its `missing` array, counted as missing.

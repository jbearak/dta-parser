# dta-parser

Reads and writes Stata `.dta` files for TypeScript tools (npm) and for R
(dtaparser, with dtatools on top of it).

## Language

**Release**:
The `.dta` format version number stored in a file, such as 114 or 118.
_Avoid_: Stata version (Stata 14 writes release 118), format number

**Storage type**:
How a variable's values are stored: byte, int, long, float, double, strN
(fixed width, up to 2045 bytes) or strL.
_Avoid_: data type, column type

**Missing code**:
One of the 27 numeric missing values: system missing `.` and the
extended missing values `.a` through `.z`. Missing codes sort after every
number, and `.` sorts before `.a`.
_Avoid_: NA, tagged NA (R's names for its representation of them)

**Value label set**:
A named table mapping integer codes, including missing codes, to text.
Several variables may share one set.
_Avoid_: label book, value label (for the whole table)

**Variable label**:
The free-text description of one variable.

**Display format**:
The `%`-format that says how Stata shows a variable's values, such as
`%9.2f` or `%td`.
_Avoid_: format (unqualified)

**Characteristic**:
A named text attribute attached to the dataset (`_dta`) or to a
variable. Notes are characteristics.

**strL**:
A long string stored outside the row data in the strL section. It is
either text or binary.
_Avoid_: GSO (the on-disk record's name)

**Packed column**:
A string column dtaparser has read but whose values are still the bytes
from the file; R strings are made from them when the values are used.
Its copies, and subsets that keep a good part of its rows, share the
bytes and the strings made. A column assigned into, or read whole
through a C pointer, has all its strings made and gives up the bytes: it
is then *made*.
_Avoid_: lazy column, deferred strings (R's name for its own)

**Dictionary column**:
A packed column stored as its distinct values plus a code per row,
because few of its values are distinct.
_Avoid_: factor (a different R type), categorical

**dtaparser**:
The R package that reads files into standard R types (integers,
doubles, `Date`, factors on request; every missing value `NA`, with
`.a` to `.z` keeping their letter in doubles), writes data frames back
with `save_dta`, and holds the Rust bridge that dtatools reaches the
core through.

**datparser**:
The R package that reads fixed-width text through a SAS setup file,
`read_fixed_width`, and nothing else: it does not need dtaparser,
and builds its columns in memory (ADR 0039). Labelled columns
are plain vectors with a `labels` attribute. It lives in its own
repository, github.com/jbearak/datparser, since 2026-11-10.

**datakit**:
A separate project for data preparation, `:=` on any data frame and
Parquet files, in its own repository, github.com/jbearak/datakit. Its R
package lived here under `r/datakit` until 2026-11-29 (ADR 0049);
dtatools now owns its `:=`, for dibbles only. The npm package
`@jbearak/datakit` was removed unpublished on 2026-11-10 (ADR 0044).

**Tagged NaN**:
How `.a` to `.z` are held in a double: R's `NA_real_` (a NaN whose low
word is 1954) with the letter's ASCII code in bits 32 to 39, as haven,
R's dtaparser and the npm package's
`NumberColumn` hold them. In TypeScript `.` is `NA_real_` itself (ADR 0037), and
`missingCodes` reads either from a column's bytes; `missingCode` reads a
number, on V8 only (ADR 0047).
_Avoid_: companion column (the representation ADR 0036 replaced)

**dtatools**:
The R package that reads files into dibbles, whose `dta_num` columns
follow Stata's rules for missing values. It exists for a testthat suite.
_Avoid_: using dtatools to analyse data (use dtaparser)

**Plain mode**:
How dtaparser's bridge fills columns for its own `read_dta`: integers
for byte, int and long (doubles once they hold `.a` to `.z`), `NA` for
every missing value with the letter kept in doubles, dates converted.
Its other mode fills dtatools' `dta_num` columns.

**Setup file**:
A SAS program published with a fixed-width text data file, saying
where each variable's columns are, its variable label and value labels,
and which codes are missing values. CDC publishes one for each NSFG
file from 1973 to 2017-2019 (in 2002, split into three files).
datparser's `read_fixed_width` reads the data through it.
_Avoid_: dictionary (Stata's own `.dct` format), codebook

**Missing-value recode**:
A setup file statement that turns a code into a missing value, such as
`IF (KIDS = 98 OR KIDS = 99) THEN KIDS = .;`. `read_fixed_width`
applies them as written, gives each code its own letter (`.a`, `.b`,
...) or ignores them.

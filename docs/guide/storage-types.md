# Storage types

Each Stata variable has a *storage type* that fixes how its values sit
in the file. There are five numeric types and two kinds of string.

| type | holds | values that are numbers | reserved for missing values |
|---|---|---|---|
| byte | 1-byte integer | −127 to 100 | 101 to 127 |
| int | 2-byte integer | −32,767 to 32,740 | 32,741 to 32,767 |
| long | 4-byte integer | −2,147,483,647 to 2,147,483,620 | 2,147,483,621 to 2,147,483,647 |
| float | 4-byte IEEE float | about ±1.7 × 10^38, 7 significant digits | a range of large positive values; 27 of them, spaced apart, are `.` to `.z` |
| double | 8-byte IEEE float | about ±8.98 × 10^307 | a range of large positive values; 27 of them, spaced apart, are `.` to `.z` |
| str1 to str2045 | fixed-width text, that many bytes | | |
| strL | text or binary of any length, stored once per distinct value | | |

The integer ranges stop short of the type's limits because Stata keeps
the largest 27 values of each type for the missing values `.` and `.a`
to `.z` (see [Missing values](missing-values.md)). Before release 113
only the largest value is reserved, for `.`.

String widths count bytes, not characters. In release 118 text is
UTF-8, so `str10` holds ten ASCII letters but only five letters such as
`é` that take two bytes. Releases before 117 stop at `str244` and have no
strL. See [strLs](strls.md).

## What each language reads them as

| storage | R: dtatools | R: dtaparser | TypeScript |
|---|---|---|---|
| byte | `dta_num` (double) | integer | `Float64Array` |
| int | `dta_num` | integer | `Float64Array` |
| long | `dta_num` | integer | `Float64Array` |
| float | `dta_num` | double | `Float64Array` |
| double | `dta_num` | double | `Float64Array` |
| strN, strL | character | character | `string[]` |
| strL holding binary | an error | an error | `Uint8Array` elements |

Every number converts exactly, with one exception: dtaparser's default
conversion of dates to `Date` and `POSIXct` can move a value by a tiny
fraction when written back. Whole `%td` days within a long's range come back exact, but a
`%tc` value of 1 ms comes back as 0.999987, and a fractional `%td` day
can move too. Read with `dates = FALSE`, or with dtatools, when the stored
numbers must stay exact. In dtatools every numeric column is a
double vector (R integers have only one `NA`, so they could not hold
`.a` to `.z`), and the column's `storage` attribute keeps the type from
the file, so writing it back uses the same type. dtaparser reads byte,
int and long as integers, or as doubles when the rows read hold `.a`
to `.z`, and keeps no storage type; `read_meta()` gives it.

## Which storage type a write uses

A column written with a type keeps it: a dtatools column through its
`storage` attribute (which `:=` widens when new values need a larger
type), a TypeScript column through the `type` you pass, such as the one
`r.variables` gave. A value that does not fit that type is an error.
A column written without one gets a type from its values:

| values | storage |
|---|---|
| an R logical column | byte |
| an R integer column | long |
| an R double column; a TypeScript numeric column | double |
| text | strN, with N the longest value in bytes, up to 2045; longer text makes the column a strL |
| binary (a `Uint8Array` in TypeScript) | strL |

TypeScript takes numbers, not booleans, for a numeric column: write
`1` and `0`.

Neither language shrinks integers. In R an integer column is long and
a double column is double unless its `storage` attribute says
otherwise; in TypeScript a numeric column is double unless you set
`type`. A value outside the type you chose (a `storage` attribute in
R, `type` in TypeScript) is an error in both languages, and integer
types never truncate. With no type chosen, an R integer column holding
a value past a long's range is written as double, which holds every
integer exactly. Float storage is the
exception: a double written as float
(`storage = "float"` in R, `type: "float"` in TypeScript) is rounded to
the nearest float, as any 4-byte float would hold it, so `0.1` reads
back as `0.10000000149011612`. Choose float only for values that are
floats already (or where 7 significant digits are enough).

Fixed-width string columns are written as wide as their longest value
needs, not as wide as they were read: a `str100` column whose values
are all short comes back narrower. A text strL short
enough for a fixed-width string is written as one, unless you ask for
strL (`type: "strL"` in TypeScript; see [strLs](strls.md)).

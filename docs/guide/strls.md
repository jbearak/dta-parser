# strLs: long strings and binary values

Release 117 added the *strL* storage type for text longer than the 2045
bytes a `str2045` holds. A strL value lives outside the rows, in a strL
section near the end of the file; the row holds only a reference to it
(8 bytes). Several rows may refer to the same stored value, so a long
text repeated in a million rows is stored once.

Each stored value is marked as text or as binary. Text is a string in
the file's encoding (UTF-8 from release 118). Binary is any sequence of
bytes, such as an image or a compressed document, and may contain zero
bytes. One strL column can mix the two.

## Reading

dta-parser resolves every reference while reading, so a strL column
comes back as an ordinary string column. Nothing about strLs needs
handling in your code unless a column holds binary values:

| language | text strL | binary strL |
|---|---|---|
| R | character | an error naming the column ("holds binary strLs, which dtatools does not read"); skip the column with `col_select` |
| TypeScript | `string` | `Uint8Array` elements |

To find each value, a read of a strL column scans the strL section. A
read of some rows scans only as far as those rows' values: the first
rows of a large file need only the start of the section, and rows near
its end need nearly all of it. In TypeScript a reader keeps what it has
found, so its later reads go on from there. A read scans the whole
section if it includes the last row, if the file is release 119, or if
it meets a value stored out of order of rows (dta-parser, haven, pandas
and readstata13 all store them in order). If you select no strL column,
the section is not read at all.

A damaged value in a part of the section that a read did not need gives
no error until a read needs it.

## Writing

dta-parser writes text longer than 2045 bytes as a strL, and stores each
distinct text once. Shorter text is a fixed-width `strN`, where N is the
longest value in bytes.

Binary values are written as binary strLs in TypeScript (`Uint8Array`
values). The R writer takes text only.

A text strL does not keep its strL storage on a round trip when every
value is short: short text is written as `strN`. In TypeScript,
`type: "strL"` on the variable writes strL whatever the length; the R
writer has no such option.

# TypeScript and JavaScript: @jbearak/dta-parser

`@jbearak/dta-parser` reads Stata `.dta` files and writes them, in
Node and browsers, synchronously. It reads releases 104 to 119
(the eleven in [releases](guide/releases.md)) and writes
release 118. The format code is the Rust core compiled to WebAssembly
and embedded in the package, so there is no `.wasm` file to ship and no
native build. It reads only what you ask for: opening a file reads the
header and variable descriptors, and each read decodes just the
requested variables and rows, so files larger than memory work.

It reads and writes `.dta` files only. The npm package
`@jbearak/datakit`, which read and wrote Parquet and fixed-width text,
was removed before it was published
([ADR 0044](adr/0044-npm-datakit-removed.md)).

Contents:
[Install](#install) ·
[The example file](#the-example-file) ·
[Open and read a file](#open-and-read-a-file) ·
[Select columns](#select-columns) ·
[Read some rows](#read-some-rows) ·
[Metadata](#metadata) ·
[Missing values](#missing-values) ·
[Value labels](#value-labels) ·
[Dates and display formats](#dates-and-display-formats) ·
[Write a file](#write-a-file) ·
[Write labels](#write-variable-labels-value-labels-and-a-data-label) ·
[Recipes](#recipes) ·
[Coming from @irbisadm/statfmt](#coming-from-irbisadmstatfmt) ·
[Coming from @jbearak/dta-parser 0.x](#coming-from-jbearakdta-parser-0x) ·
[Coming from @jbearak/dta-parser 1.0 or 1.1](#coming-from-jbearakdta-parser-10-or-11) ·
[Troubleshooting](#troubleshooting) ·
[API reference](#api-reference)

The [guide](guide/README.md) explains the Stata concepts behind each
section.

## Install

The package this page describes (dta-parser 1.2) is not on npm: you
build it from a checkout of this repository. (npm has dta-parser's 0.x,
1.0, and 1.1 releases; 1.1 read Parquet itself, which 1.2 does not.) It
runs on Node 24 or later; its types are checked with TypeScript 5.9
and 7. In a browser, through your bundler, the
`@jbearak/dta-parser` entry point needs WebAssembly and `BigInt64Array`.

Building needs Rust from [rustup.rs](https://rustup.rs), with the
WebAssembly target (`rustup target add wasm32-unknown-unknown`).

```sh
git clone https://github.com/jbearak/dta-parser
cd dta-parser
rustup target add wasm32-unknown-unknown
scripts/build-wasm.sh
cd js && npm ci && npm run build
cd /path/to/your/project && npm install /path/to/dta-parser/js
```

If the build fails, see [Troubleshooting](#troubleshooting): most often
the `cargo` first on your `PATH` is not rustup's.

The package has three entry points:

- `@jbearak/dta-parser`: reading from bytes in memory (`openDta`),
  writing to bytes (`writeDta`, `writeDtaTo`), missing values, keys and
  `formatValue`. It uses no Node API.
- `@jbearak/dta-parser/node`: reading and writing files on disk
  (`openDtaFile`, `writeDtaFile`).
- `@jbearak/dta-parser/format`: `formatValue`, the missing values and
  `dtaKey`, with no WebAssembly and no Node built-ins, for webviews.

It is a CommonJS package with TypeScript types; `import` and `require`
both work. Its type declarations name WebAssembly types, which
TypeScript keeps in its `dom` library: in a Node project whose
`tsconfig.json` sets `lib` without `"dom"`, the check fails with
"Cannot find namespace 'WebAssembly'" until you add `"dom"` to `lib`
or set `"skipLibCheck": true`.

## The example file

Every example on this page reads `survey.dta`. This block makes it; run
it first. It also shows most of what writing can do, which
[Write a file](#write-a-file) explains.

```ts
import { MISSING, type Missing } from "@jbearak/dta-parser";
import { writeDtaFile } from "@jbearak/dta-parser/node";

// Stata dates count days from 1 January 1960.
const day = (iso: string) => (Date.parse(iso) - Date.UTC(1960, 0, 1)) / 86_400_000;

writeDtaFile("survey.dta", {
  label: "Household survey (example)",
  notes: ["Made up for the dta-parser documentation."],
  valueLabels: {
    region: new Map<number | Missing, string>([[1, "North"], [2, "South"], [3, "East"], [4, "West"]]),
    nonresponse: new Map<number | Missing, string>([[MISSING[".d"], "Don't know"], [MISSING[".r"], "Refused"]]),
  },
  variables: [
    { name: "id", type: "long", values: [1, 2, 3, 4, 5, 6] },
    { name: "region", type: "byte", label: "Region", valueLabels: "region", values: [1, 2, 2, 3, 4, 1] },
    { name: "age", type: "byte", label: "Age in years", values: [34, 51, 29, 62, 45, 38] },
    // .d = "don't know", .r = "refused"; null is Stata's `.`
    { name: "income", label: "Monthly income", valueLabels: "nonresponse",
      values: [2100, MISSING[".d"], 1850, null, MISSING[".r"], 3200] },
    { name: "interviewed", type: "long", format: "%td",
      values: ["2024-03-01", "2024-03-01", "2024-03-02", "2024-03-04", "2024-03-04", "2024-03-05"].map(day) },
    { name: "comment", values: ["", "moved in 2023", "", "", "asked to call back", ""] },
  ],
});
```

## Open and read a file

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
console.log(r.info.nobs, r.variables.map((v) => v.name));
// 6 [ 'id', 'region', 'age', 'income', 'interviewed', 'comment' ]
const rows = r.readRows(0, 3);
console.log(rows[1]);
// [ 2, 2, 51, { missing: '.d' }, 23436, 'moved in 2023' ]
r.close();
```

`openDtaFile(path)` opens a file and returns a `DtaReader`. It reads
the file through `fs.readSync` only as far as each call needs, so a
file of any size opens instantly. `openDtaFile(fd)` takes a file
descriptor you opened; you close it, and the file may be deleted after
opening. `openDta(bytes)` reads a `Uint8Array` already in memory (in a
browser, for example).

Call `close()` when done: it frees the reader's memory inside the
WebAssembly module and closes a file opened by path (never a file
descriptor you passed in). Reads after `close()` throw "the file is
closed". Close readers you are done with: the WebAssembly module's
memory only grows, so when the last open reader closes after a large
read, the package starts a fresh module and gives that memory back (a
reader you drop without closing is closed when it is garbage collected,
which may be much later). Or declare the reader with `using`, and it
closes at the end of the block:

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

{
  using r = openDtaFile("survey.dta");
  console.log(r.info.nobs);   // 6
}
```

TypeScript has no standard table type, so the package has none either:
you get columns of typed arrays, or rows of cells, and can hand either
to the table library you use.

There are three ways to get data:

- **`readColumns(columns, { start, count })`** returns one column object
  per variable: fast, and the shape you want for analysis.
- **`readRows(start, count, columns?)`** returns an array per row, with
  each cell a `number`, `string`, `Uint8Array` (binary strL) or a
  missing value. Convenient for display, a page at a time: each row is
  its own array, so a whole large file read this way can take many
  times the file's size in memory. Read whole files with `readColumns`.
- **`readRowsAt(rows, columns?)`** returns the rows listed, in their
  order, as `readRows` does: a sorted or filtered page in one read
  rather than one per row: `r.readRowsAt([4, 1, 1, 5])` gives rows 4, 1,
  1 and 5 (0-based), in that order.

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const [age, comment] = r.readColumns(["age", "comment"]);
if (age.kind === "number") console.log(age.values);   // Float64Array(6) [ 34, 51, 29, 62, 45, 38 ]
if (comment.kind === "string") console.log(comment.values[1]);   // moved in 2023
r.close();
```

| in the file | `readColumns` | `readRows` cell |
|---|---|---|
| byte, int, long, float, double | `NumberColumn`: `values` (`Float64Array`) | `number` |
| `.`, `.a` to `.z` | `values[i]` is `NA` or a tagged NaN (`missingCodes(column)[i]` is 1 to 27) | `MISSING["."]` ... `MISSING[".z"]` |
| strN, strL text | `StringColumn`: `values` of `string` | `string` |
| strL with binary values | `Uint8Array` elements | `Uint8Array` |
| dates | numbers; see [Dates](#dates-and-display-formats) | `number` |

Every Stata number fits a JavaScript number exactly, including every
long and every double.

## Select columns

Both `readColumns` and `readRows` take variables by name or 0-based
index, in the order you want:

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const cols = r.readColumns(["income", 0]);      // income, then id
console.log(r.readRows(0, 2, ["id", "age"]));   // [ [ 1, 34 ], [ 2, 51 ] ]
r.close();
```

A name or index that is not in the file throws a `RangeError` naming
it. All selected variables are read in one pass over the rows.

## Read some rows

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const [id] = r.readColumns(["id"], { start: 2, count: 3 });
console.log(id.kind === "number" && Array.from(id.values));   // [ 3, 4, 5 ]
for (let start = 0; start < r.info.nobs; start += 4) {
  const count = Math.min(4, r.info.nobs - start);
  console.log(start, r.readRows(start, count).length);
}
r.close();
```

`start` is 0-based, so rows 3 to 5 are `{ start: 2, count: 3 }`, as
in `readRows(2, 3)`. In `readColumns`, `start` defaults to 0 and
`count` to the rest of the file; `readRows` needs both. Unlike the
R packages, a range that runs past the last row throws a
`RangeError`; compute `count` from `r.info.nobs`. The reader seeks to
`start`, so reading the last rows of a large file costs the same as the
first.

## Strings as a dictionary

A string variable whose values repeat (a country, a category) can come
back as a dictionary: each distinct value once in `values`, and a code
per row in `codes`, so `values[codes[i]]` is row `i`. That takes far
less memory than one string per row, and codes compare and group as
numbers:

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const [comment] = r.readColumns(["comment"], { strings: "dictionary" });
if (comment.kind === "dictionary") {
  console.log(comment.values);                // [ '', 'moved in 2023', 'asked to call back' ]
  console.log(Array.from(comment.codes));     // [ 0, 1, 0, 0, 2, 0 ]
}
r.close();
```

Values appear in the order they first appear in the rows read, and
codes mean nothing outside the one `readColumns` call that returned
them. A variable with too many distinct values (more than half of at
least 65,536 rows) or a binary strL comes back as an ordinary string
column instead, so check `kind`. Without the option, string variables
are always ordinary string columns (`string[]`, with a `Uint8Array`
for each binary strL value); reading them that way is fast too, since the
package makes each repeated value once.

## Previews of long strings

To show long strings or strLs without keeping them whole (a table cell,
say), pass `maxStringBytes`. Each string keeps at most that many of the
bytes stored in the file, cut back to a whole character. Each string
column also gets `storedBytes`, the full stored length of every value:

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const [comment] = r.readColumns(["comment"], { maxStringBytes: 5 });
if (comment.kind === "string") console.log(comment.values[1], comment.storedBytes[1]);   // moved 13
r.close();
```

A value was cut exactly when `storedBytes[i] > maxStringBytes`.
`maxStringBytes: 0` gives lengths alone. Stored bytes are counted
before decoding, so in files before release 118 a cut value's text may
be longer than `maxStringBytes` bytes as UTF-8. It cannot be combined
with `strings: "dictionary"`.

A strL cut by more than 16 KB (16,384 bytes) is read no further than
`maxStringBytes`, but for its last byte, which its stored length depends
on: a value of many megabytes costs no more to preview than one of
20 KB. A strL cut by less may be read whole, because strLs near one
another in the file share a read: it takes in up to 16 KB that the
preview does not need between two parts that it does. Once the strLs are
found (see below), previewing 100 neighbouring rows of strLs of a few KB,
stored one after another, takes two reads of the file: one for the rows
and one for the strLs. It takes more where other variables' long strLs
lie between them. If a file stores its strLs in another order than its
rows, a long preview may read parts of it more than once.

Rows that repeat a strL share one copy in the file, so a small file can
hold strings far larger than itself: 4,096 rows of one 20 MB strL come
to 80 GB. A read throws `DTA_TOO_LARGE` once the new strings it makes
pass four times the file's size plus 256 MiB; read fewer rows, or set
`maxStringBytes`. Values the package shares through its dictionary,
as above, don't count; previews do.

## Sharing the strL index between readers

A read of a strL variable scans the file's strLs, as far as the rows it
asks for, to find each one; the next read goes on from there. Readers of
the same file in several worker threads can share that work: one
reader's `strlIndex()` scans whatever is left and returns the index of
the whole file as bytes (copy them into a `SharedArrayBuffer` to share
them), and the others take it as `strlIndex` when opening:

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const first = openDtaFile("survey.dta");
const index = first.strlIndex();
const second = openDtaFile("survey.dta", { strlIndex: index });
console.log(second.readRows(1, 1, ["comment"]));   // [ [ 'moved in 2023' ] ]
first.close();
second.close();
```

The index must come from the same file, unchanged since. It is checked
when it is adopted (the file's size and layout, and the index's own
consistency) and as each strL is read (its record must be the one the
index names), and either failure is `DTA_CORRUPT`; but a file rewritten
in place with the same layout is not detected.

The bytes are little-endian: the magic `DTASTRLX`; a version (u32, now
1) and a reserved u32; the file's length (u64), release (u32), byte
order (u32, 1 for big-endian), rows and variables (u64 each); the strL
section's start and end (u64 each); the entry count (u64); then the
entries' keys (u64, variable · 2^40 + row), payload offsets (u64),
lengths (u32), and binary flags (one bit each, in u64 words).

## Metadata

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
console.log(r.info);
// { format: 'dta', release: 118, byteOrder: 'little', nobs: 6, label: 'Household survey (example)',
//   timestamp: '...', encoding: 'utf-8', labelEncoding: 'auto', sortedBy: [] }
console.log(r.variables[3]);
// { name: 'income', type: 'double', format: '%10.0g', label: 'Monthly income', valueLabels: 'nonresponse' }
console.log(r.notes());              // [ 'Made up for the dta-parser documentation.' ]
console.log(r.characteristics());    // [ { variable: '_dta', name: 'note0', value: '1' }, ... ]
console.log(r.valueLabelNames());    // [ 'region', 'nonresponse' ]
r.close();
```

| where | holds |
|---|---|
| `info.release` | the file's release, such as 114 or 118 |
| `info.byteOrder` | `"little"` or `"big"` |
| `info.nobs` | the number of rows |
| `info.label` | the data label (`""` if none) |
| `info.timestamp` | the time stamp text, such as `"01 Mar 2024 14:05"` |
| `info.encoding` | how names and string values were decoded: `"utf-8"` from release 118 unless `"auto"` was asked for |
| `info.labelEncoding` | how labels were decoded: `"auto"` unless an encoding was asked for |
| `info.sortedBy` | names of the variables the data is sorted by |
| `variables[i].name`, `.type` | name; storage type: `byte`, `int`, `long`, `float`, `double`, `str1` to `str2045`, `strL` |
| `variables[i].format`, `.label`, `.valueLabels` | display format; variable label; name of its value label set (`""` if none) |
| `notes()` | the dataset's notes, in order |
| `characteristics()` | every characteristic, notes included: `{ variable, name, value }` |
| `valueLabelNames()` | the names of every value label set in the file, used or not |

All of it is available right after opening; no rows are read.

## Missing values

Stata has 27 numeric missing values: `.` and `.a` to `.z` (see the
[guide](guide/missing-values.md)).

- **In a `NumberColumn`, a missing value is a number in `values`**, as R
  holds it: `.` is `NA` (R's `NA_real_`) and `.a` to
  `.z` are NaNs tagged with their letter, in the bits haven's
  `tagged_na()` uses. A value and its missing value are one number, so
  they cannot come apart. `missingCodes(column)` numbers them, read
  from the column's bytes: 0 for a number, 1 for `.`, 2 for `.a`, ...,
  27 for `.z`, as 1.1's `NumberColumn.missing` did. Any other NaN is a
  number.
- **A single value as a number works on V8 only**, which runs Node,
  Deno, Chrome, and Electron. `missingCode(x)` gives one value's code,
  `naTag(x)` its letter (`".d"`), and `isTaggedNa(x, letter?)` tests for
  one. `taggedNa(".d")` and `NA` make them. JavaScriptCore, which runs
  Bun and Safari, gives every NaN it loads from an array into a number
  the same bits, so the letter is gone before any function sees it
  ([ADR 0047](adr/0047-missing-codes-from-bytes.md)). There
  `missingCode` gives 0 for every number, `naTag` gives undefined, and
  `isTaggedNa` gives false. `NA` is a plain NaN, and `taggedNa` throws
  `DTA_INVALID` rather than return a number without its letter.
  `formatValue(values[i])` and `dtaKey(values[i])` treat the NaN as `.`,
  so a labelled `.a` shows as `.`. On Bun or in Safari, read letters
  with `missingCodes(column)`, `readRows`, or `dtaKeys`, and pass
  `formatValue` a `readRows` cell or `missingValue(codes[i])`. Write
  letters as `null` and `MISSING` values, or as a column you read.
- **In a row, a missing cell is one of the 27 frozen objects in
  `MISSING`**, so `cell === MISSING[".d"]` works. `missingValue(code)`
  gives the object for a code, and `isMissing(cell)` tells a missing
  value from a number or string.

```ts
import { MISSING, isMissing, missingCodes, missingValue } from "@jbearak/dta-parser";
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const [income] = r.readColumns(["income"]);
if (income.kind === "number") {
  const codes = missingCodes(income);
  console.log(Array.from(codes));        // [ 0, 5, 0, 1, 19, 0 ]
  console.log(missingValue(codes[4]));   // { missing: '.r' }
}
const cells = r.readRows(0, 6, ["income"]).map((row) => row[0]);
console.log(cells.filter((c) => c === MISSING[".r"]).length);   // 1
console.log(cells.filter((c) => !isMissing(c)));                // [ 2100, 1850, 3200 ]
r.close();
```

**Order.** Stata sorts missing values after every number, in the order
`.` < `.a` < ... < `.z`. `dtaKey(cell)` turns a number or missing
value into a number that sorts that way, and `dtaKeys(column)` does
the same for a whole `NumberColumn`:

```ts
import { dtaKey, dtaKeys } from "@jbearak/dta-parser";
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const cells = r.readRows(0, 6, ["income"]).map((row) => row[0]);
cells.sort((a, b) => dtaKey(a as number) - dtaKey(b as number));
console.log(cells);   // [ 1850, 2100, 3200, { missing: '.' }, { missing: '.d' }, { missing: '.r' } ]
const [income] = r.readColumns(["income"]);
if (income.kind === "number") {
  const keys = dtaKeys(income);
  const order = [...keys.keys()].sort((i, j) => keys[i] - keys[j]);
  console.log(order);   // [ 2, 0, 5, 3, 1, 4 ]
}
r.close();
```

The keys are the doubles Stata stores for missing values: finite and
larger than any number Stata stores. The same keys come out of the R
packages.

**Keep the letters in a `Float64Array`.** Its bytes keep a NaN's bits
on every engine. `slice()`, `set()` from another Float64Array, and
`new Float64Array(column.values)` copy the bytes, and `subarray()`
gives a view of the same bytes.
Copying value by value, with `map`, a loop, or `Array.from`, loads each
value into a number. V8 keeps the letter, quieted. JavaScriptCore loses
it, and `writeDta` then refuses the NaN rather than write it as `.`.
`Float64Array.prototype.sort()` puts every NaN last in the order they
came (Stata puts `.` before `.a`), and an engine may make them all the
same NaN; `JSON.stringify` writes `null`. Sort by `dtaKeys`, as above, and convert to cells (`readRows`) or codes (`missingCodes`)
before serializing.

## Value labels

`variables[i].valueLabels` names a column's value label set;
`valueLabels(name)` returns the set as a `Map` from value to text, or
`undefined` if the file has no set by that name (of two sets of one
name, the first, as dtaparser takes it). Missing values are keyed by
the `MISSING` objects.

```ts
import { MISSING } from "@jbearak/dta-parser";
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const set = r.variables[1].valueLabels;   // "region"
const labels = r.valueLabels(set)!;
console.log(labels.get(2));               // South
console.log(r.valueLabels("nonresponse")?.get(MISSING[".d"]));   // Don't know
const regions = r.readRows(0, 6, ["region"]).map(([v]) => labels.get(v as number) ?? v);
console.log(regions);   // [ 'North', 'South', 'South', 'East', 'West', 'North' ]
r.close();
```

`formatValue(cell, format, labels)` does the lookup too and falls back
to the formatted number; see the next section.

JavaScript has no categorical type, so the package returns codes and
the set, never a factor. A table library that wants levels and 0-based
codes (Arrow's dictionary columns, for example) can get them from both:

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const labels = r.valueLabels(r.variables[1].valueLabels)!;   // the "region" set
const [region] = r.readColumns(["region"]);
const codes = [...labels.keys()].filter((k): k is number => typeof k === "number").sort((a, b) => a - b);
const levels = codes.map((k) => labels.get(k)!);   // [ 'North', 'South', 'East', 'West' ]
if (region.kind !== "number") throw new Error("region is not numeric");
const index = Array.from(region.values, (v) => codes.indexOf(v));   // [ 0, 1, 1, 2, 3, 0 ]
r.close();
```

A value with no label, or a missing value, gets index -1 here; decide
what your table should do with those.

A `Map` literal of numbers and `MISSING` values needs its type written,
`new Map<number | Missing, string>([...])`; without it the literal
does not type-check.

## Dates and display formats

Dates are numbers in the file: `%td` counts days since 1 January 1960,
`%tc` milliseconds since then (see the [guide](guide/dates.md)). The
package always returns the numbers (there is no option to convert
them), so nothing is lost, and gives
`formatValue(cell, format, labels?)` to show a value for display, the
way R prints it:

```ts
import { formatValue } from "@jbearak/dta-parser";
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const [row] = r.readRows(0, 1);
const fmt = (i: number) => formatValue(row[i], r.variables[i].format, r.valueLabels(r.variables[i].valueLabels));
console.log(fmt(1), fmt(4));                          // North 2024-03-01
console.log(formatValue(1 / 3, "%9.0g"));             // 0.3333333
console.log(formatValue(1 / 3, "%10.0g"));            // 0.33333333
console.log(formatValue(12345678.12345, "%21.0g"));   // 12345678.12345
console.log(formatValue(1234.5678, "%9.2f"));         // 1234.57
console.log(formatValue(1234567, "%12.0gc"));         // 1,234,567
r.close();
```

`formatValue` shows `%g` numbers (and any format it does not know) as R
prints them, in fixed notation unless scientific is narrower (`0.5`,
`123456789012`, `1e-05`), with trailing zeros dropped. The number of
significant digits comes from the format:

| Format | Significant digits |
|---|---|
| `%w.dg`, `d` above 0 | `d` |
| `%w.0g`, `%wg` | `w - 2`, but at least 7 and at most 15 |
| a format `formatValue` does not know | 7 |

The two taken from the width are for a sign and a decimal point.
`%9.0g`, a float's usual format, and anything narrower show 7 digits,
R's own default; `%10.0g`, a double's usual format, shows 8; `%12.0g`
shows 10; `%17.0g` and anything wider show 15, the most a double holds
(at 16 digits `0.1 + 0.7` would show as `0.7999999999999999`, and at 17
`0.1 + 0.2` as `0.30000000000000004`).
So a double column widened to `%21.0g` tells `12345678.12345` from
`12345678.22345`, which 7 digits both show as `12345678`. `formatValue`
sees the value and not its storage type: a float variable given a wide
format shows the digits of the double it was read into, so 0.1 stored
as a float shows as `0.100000001490116` at `%21.0g`
([ADR 0045](adr/0045-format-g-width-digits.md)).

`%f` and `%e` keep their decimals, and a `c` adds thousands
separators. `%td` and the older `%d` show as R shows a `Date`
(`2024-03-01`), and `%tc` and `%tC` as a `POSIXct` in UTC
(`2024-03-01 13:05:09`), whatever their mask; `%tC`'s leap seconds are
not counted. `%tw`, `%tm`, `%tq`, `%th` and `%ty`, which have no R
class, show as `1960w1`, `2023m2`, `1959q4`, `1961h2` and `2024`, or by
masks such as `Mon_CCYY`. A width sets the digits of a `%w.0g` and
nothing else: the text is not padded or aligned, and may be longer than
the width. A labelled
value shows its label; a missing value shows `.`, `.a` and so on, or
its label.

`formatValue` is also at `@jbearak/dta-parser/format`, with `MISSING`,
`missingValue`, `isMissing` and their types, without the WebAssembly
module or any Node built-in, so a webview or browser bundle can format
cells it was sent without being allowed to run WebAssembly.

To get a JavaScript `Date`:

```ts
const EPOCH = Date.UTC(1960, 0, 1);
const fromTd = (days: number) => new Date(EPOCH + days * 86_400_000);
const fromTc = (ms: number) => new Date(EPOCH + ms);
console.log(fromTd(23436).toISOString());   // 2024-03-01T00:00:00.000Z
```

A JavaScript `Date` holds times up to 8.64 × 10^15 ms either side of
1970 (about 273,000 years); a value beyond that gives an Invalid Date,
whose `getTime()` is `NaN`. A missing value would give one too, so check
`missingCodes(column)` (or `isMissing(cell)` on a row) before converting.

## Write a file

### Write variable labels, value labels and a data label

This writes all three and reads them back:

```ts
import { MISSING, type Missing } from "@jbearak/dta-parser";
import { writeDtaFile } from "@jbearak/dta-parser/node";
import { openDtaFile } from "@jbearak/dta-parser/node";

writeDtaFile("smokers.dta", {
  label: "Smoking",
  valueLabels: { yesno: new Map<number | Missing, string>([[0, "No"], [1, "Yes"], [MISSING[".d"], "Don't know"]]) },
  variables: [
    { name: "id", type: "long", label: "Person", values: [1, 2, 3] },
    { name: "smoker", type: "byte", label: "Smokes daily", valueLabels: "yesno", values: [1, 0, MISSING[".d"]] },
  ],
});

const back = openDtaFile("smokers.dta");
console.log(back.info.label, back.variables[1].label);   // Smoking Smokes daily
console.log(back.valueLabels("yesno"));                  // Map(3) { 0 => 'No', 1 => 'Yes', { missing: '.d' } => "Don't know" }
back.close();
```

### Write to your own sink

`writeDtaTo(dataset, sink)` calls `sink` with each piece of the file, in
order. The sink must take the whole piece: what it returns is ignored,
since a sink such as `(bytes) => chunks.push(bytes)` returns a number
that is no byte count. `fs.writeSync` may write only part of a piece
(on a disk about to fill, or to a pipe) and return how much, so call it
until the piece is done, or the file loses the rest with no error:

```ts
import { closeSync, openSync, writeSync } from "node:fs";
import { writeDtaTo } from "@jbearak/dta-parser";

const fd = openSync("ids.dta", "w");
try {
  writeDtaTo({ variables: [{ name: "id", values: [1, 2, 3] }] }, (bytes) => {
    let done = 0;
    while (done < bytes.length) done += writeSync(fd, bytes, done);
  });
} finally {
  closeSync(fd);
}
```

`writeDtaFile` does this for you.

### The dataset and its variables

`writeDtaFile(path, dataset)` streams a release 118 file to disk;
`writeDta(dataset)` returns its bytes as a `Uint8Array`, and
`writeDtaTo(dataset, sink)` hands them to `sink` in pieces (for a
stream or an upload), each a copy the sink may keep. `writeDtaFile` writes beside `path` and renames
the file over it once whole, so a failed write leaves the file that was
there. A link at `path` is followed, and a file replaced keeps its
permissions. A device or pipe (such as `/dev/null`), or a file in a
directory where no other file can be made, is written in place once
the data has been checked. Two variables of one name are an error
(names differing in case are different names). The dataset:

| field | meaning |
|---|---|
| `variables` | the columns, in order; each has the same number of values |
| `label` | data label |
| `valueLabels` | value label sets by name: `Map` from number or `MISSING` value to text |
| `notes` | the dataset's notes |
| `timestamp` | a `Date`, or text written as given (such as `info.timestamp` of a file read); default now |
| `characteristics` | as `characteristics()` returns them; those of variables not written, and `_dta` notes (`notes` gives those), are left out |
| `sortedBy` | names of the variables the data is sorted by; only the leading names among the variables written, and that the rows follow, are kept |

Each variable:

| field | meaning |
|---|---|
| `name` | 1 to 32 letters, digits or `_`, not starting with a digit |
| `values` | numbers, with `null`, a `MISSING` value, `NA` or a `taggedNa` for missing (`NA` and `taggedNa` on V8 only); or strings, among which a `Uint8Array` is a binary strL; or a `Float64Array`, as a `NumberColumn` holds them, `NA` and tagged NaNs in its bytes its missing values |
| `type` | `"byte"`, `"int"`, `"long"`, `"float"` or `"double"` (the default) for numbers; for strings, leave it out or give `"strL"` to write strL whatever the length |
| `format` | display format such as `"%9.2f"` or `"%td"`; default the type's |
| `label` | variable label |
| `valueLabels` | name of a set in `valueLabels` |

Strings are written as `strN` (N the longest value in bytes) up to
2045 bytes and as strLs beyond, each distinct strL stored once.
Stata has no missing string; write `""`. A number that does not fit
its type (300 in a byte, 1.5 in an int, a value in the range Stata
reserves for missing codes) throws an error naming the variable. A
variable named with a word Stata reserves (`_all`, `_b`, `byte`,
`_coef`, `_cons`, `double`, `float`, `if`, `in`, `int`, `long`, `_n`,
`_N`, `_pi`, `_pred`, `_rc`, `_skip`, `strL`, `using`, `with`, or `str`
followed by digits) is written, with one warning (a process warning
with code `DTA_RESERVED_NAME`), since Stata cannot use it until it is
renamed.

To write back what you read, pass each variable's `type`, `format`,
`label` and `valueLabels` from `r.variables`, and the sets from
`r.valueLabels(...)`; the [recipe](#copy-a-file-keeping-its-labels)
below does this.

## Recipes

### Copy a file, keeping its labels

```ts
import { type ValueLabels, type WriteVariable } from "@jbearak/dta-parser";
import { openDtaFile, writeDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const columns = r.readColumns(r.variables.map((_, i) => i));
const variables: WriteVariable[] = r.variables.map((v, i) => {
  const c = columns[i];
  const meta = { name: v.name, format: v.format, label: v.label, valueLabels: v.valueLabels };
  return c.kind === "number"
    ? { ...meta, type: v.type as WriteVariable["type"], values: c.values }
    : { ...meta, values: c.values };
});
// fromEntries, not assignment: a set may be named __proto__.
const valueLabels: Record<string, ValueLabels> = Object.fromEntries(
  r.valueLabelNames().map((name) => [name, r.valueLabels(name)!]),
);
writeDtaFile("copy.dta", { label: r.info.label, notes: r.notes(), valueLabels, variables });
r.close();
```

`.a` to `.z` are written back as they were read.

### Rows as objects

Read a page of rows this way, and a whole file with `readColumns`
(see [Open and read a file](#open-and-read-a-file)).

```ts
import { isMissing } from "@jbearak/dta-parser";
import { openDtaFile } from "@jbearak/dta-parser/node";

const r = openDtaFile("survey.dta");
const names = r.variables.map((v) => v.name);
const records = r.readRows(0, Math.min(r.info.nobs, 100)).map((row) =>
  Object.fromEntries(row.map((cell, i) => [names[i], isMissing(cell) ? null : cell])),
);
console.log(records[0]);   // { id: 1, region: 1, age: 34, income: 2100, interviewed: 23436, comment: '' }
r.close();
```

### Read from bytes you already have

```ts
import { readFileSync } from "node:fs";
import { openDta, writeDta } from "@jbearak/dta-parser";

const bytes = writeDta({ variables: [{ name: "x", values: [1, 2, 3] }] });
const r = openDta(bytes);
console.log(r.info.release, r.readRows(0, 3));   // 118 [ [ 1 ], [ 2 ], [ 3 ] ]
r.close();
const again = openDta(readFileSync("survey.dta"));
console.log(again.info.nobs);                    // 6
again.close();
```

### A file older than Stata 14 with accented text

Files before release 118 do not record their encoding. Labels work out
their own; string values are read as Windows-1252. Pass
`{ encoding: "auto" }` to `openDtaFile` or `openDta` if values look
wrong, or `"latin1"` or `"utf-8"` (see the [guide](guide/encodings.md)).

## Coming from @irbisadm/statfmt

| statfmt | @jbearak/dta-parser |
|---|---|
| `readDta(bytes)` (reads everything) | `openDta(bytes)` or `openDtaFile(path)`, then read what you need |
| `readDta(bytes, { rowOffset, rowLimit })` | `readColumns(cols, { start, count })` or `readRows(start, count)` |
| no column selection | `readColumns(["a", "b"])` |
| `{ inputEncoding: "WINDOWS-1252" }` | `{ encoding: "windows-1252" }` (also `"latin1"`, `"utf-8"`) |
| `ds.metadata.rowCount` | `r.info.nobs` |
| `ds.variables[i].name`, `.label`, `.format` | `r.variables[i].name`, `.label`, `.format` |
| `ds.variables[i].valueLabels` (array of `{ value, label }`) | `r.valueLabels(r.variables[i].valueLabels)` (a `Map`) |
| `ds.rows`, `ds.toObjects()` | `readColumns(cols)` for a whole file, `readRows(start, count)` for a page; see [Rows as objects](#rows-as-objects) |
| missing values as `null` | `MISSING["."]` ... `MISSING[".z"]` in rows; `NA` and tagged NaNs in columns |
| `writeDta({ variables, rows, valueLabelSets, fileLabel })` | `writeDta({ variables: [{ name, values }], valueLabels, label })`: values by column, not by row |
| `ReadStatType.INT8` ... `DOUBLE`, `STRING` | `type: "byte"` ... `"double"`; strings need no type |
| `writeDta({ version: 117 })` | always release 118 |
| ESM only | CommonJS, works with `import` and `require` |

statfmt also reads and writes SPSS and SAS files; this package does
only Stata.

## Coming from @jbearak/dta-parser 0.x

1.0 is a new, synchronous API. [docs/migration.md](migration.md) maps
each 0.x call to its 1.0 replacement.

## Coming from @jbearak/dta-parser 1.0 or 1.1

1.2 takes things away, though its number is a minor release's
([ADR 0046](adr/0046-dta-parser-1-2.md)): a project that needs what
follows pins `~1.1.0`. 1.2 reads and writes `.dta` files only. 1.1's Parquet functions moved
to `@jbearak/datakit`, which was removed before it was published
([ADR 0044](adr/0044-npm-datakit-removed.md)); table-viewer now reads
Parquet through pqparser (github.com/jbearak/pqparser), a private
package. `TableReader` gained `valueLabelNames()`, `characteristics()`
and `notes()`, so a class of yours that implements it needs them too. `NumberColumn` has no `missing` array: its missing
values are numbers in `values` (`NA` and tagged NaNs, ADR 0037), so
`missing` becomes `missingCodes(column)` (1.2.1), and a `WriteVariable` has
no `missing` either. [docs/migration.md](migration.md#dta-parser-11-to-12)
lists every change.

## Threads

WebAssembly runs on one thread, so the npm package reads and writes on one thread. The R packages use up to three on large files.

## Errors

Every error the package throws has a `code`, so you can act on what
went wrong without matching its message:

| `code` | means | class |
|---|---|---|
| `DTA_CORRUPT` | the file is damaged, or is not a .dta file | `Error` |
| `DTA_TOO_LARGE` | the file is fine, but a value or read does not fit in memory | `Error` |
| `DTA_IO` | reading the file, or writing the output, failed; `cause` holds what your `ReadAt` or sink threw, or says what count your `ReadAt` returned | `Error` |
| `DTA_INVALID` | an argument is wrong: an unknown encoding, or data that cannot be written | `TypeError` or `RangeError` |
| `DTA_OUT_OF_RANGE` | a variable or rows the file does not have | `RangeError` |
| `DTA_CLOSED` | the reader was closed | `Error` |
| `DTA_INTERNAL` | a bug in dta-parser; please report it | `Error` |

```ts
import { openDtaFile } from "@jbearak/dta-parser/node";
import type { DtaError } from "@jbearak/dta-parser";

try {
  openDtaFile("survey.dta").readColumns(["no_such_variable"]);
} catch (e) {
  console.log((e as DtaError).code);   // DTA_OUT_OF_RANGE
}
```

## Troubleshooting

**"unsupported .dta release".** The file is not a `.dta` file, or its
release is older than 104 or newer than 119. See
[Releases](guide/releases.md).

**`RangeError: rows 0 to 10 are outside 0 to 6`.** `start + count` runs
past the last row; compute `count` from `r.info.nobs`.

**`RangeError: no variable "incme"`.** A name in `columns` is not in
the file; check `r.variables`.

**`scripts/build-wasm.sh` fails, or `js/build/dta.wasm` is missing.** The
WebAssembly target must be installed for the toolchain that builds it:
run `rustup target add wasm32-unknown-unknown` with the same `rustup`
default (or `RUSTUP_TOOLCHAIN`) the script uses, then rerun it.

**"can't find crate for `core`" or "for `std`" during the build.** The
`cargo` first on your `PATH` is not rustup's (Homebrew's Rust, for
example) and has no WebAssembly target. Put rustup's toolchain first
on `PATH`, so that its `rustc` is used too:
`PATH="$(dirname "$(rustup which cargo)"):$PATH" scripts/build-wasm.sh`.
`CARGO=~/.cargo/bin/cargo scripts/build-wasm.sh` also works when
rustup lives in `~/.cargo`.

`npm run build` embeds the existing `js/build/dta.wasm` and does not
rebuild it, so run the script again after changing Rust code.

**"the file is closed".** You called a method after `close()`.

**"dta-parser was called from inside a ReadAt callback or write
sink".** A `ReadAt` function passed to `new DtaReader`, or a sink
passed to `writeDtaTo`, may not call the package while it runs; do that
work after the outer call returns.

**Accented letters are wrong.** In string values: pass
`{ encoding: "auto" }`. In labels, `"auto"` is already the default; see
the [guide](guide/encodings.md) for what it cannot tell apart.

**"... mixes strings and numbers" or "holds strings" when writing.** A
variable's `values` must be all numbers (with `null` or `MISSING`
values) or all strings.

**A number "does not fit" when writing.** The value is outside the
`type`'s range or not a whole number for byte, int or long; widen
`type`, or leave it out to write a double.

## API reference

TSDoc comments in the package's `.d.ts` files describe each export.

From `@jbearak/dta-parser`:

- `openDta(bytes, options?)`: open a file held in a `Uint8Array`.
- `class DtaReader`: an open file. `new DtaReader(read, length, options?)`
  opens any source given a `ReadAt` function `(into, offset) => number | void`
  that fills `into` from byte `offset`. If it returns a number, as
  `fs.readSync` does, that is how many bytes it read, and it is called
  again for the rest; 0 before the end is a `DTA_IO` error. Members: `info`, `variables`,
  `readColumns(columns, range?)` (`range` is a `ReadRange`: `start`,
  `count`, `strings: "dictionary"` for `DictionaryColumn`s, and
  `maxStringBytes` for `PreviewColumn`s), `readRows(start, count, columns?)`,
  `readRowsAt(rows, columns?)`,
  `valueLabels(name)`, `valueLabelNames()`, `notes()`,
  `characteristics()`, `strlIndex()`, `close()`, and
  `[Symbol.dispose]()` (so `using` closes it).
- `writeDta(dataset)`, `writeDtaTo(dataset, sink)`: write release 118.
  The sink must take each piece whole
  ([Write to your own sink](#write-to-your-own-sink)).
- `MISSING`, `missingValue(code)`, `isMissing(cell)`: missing values.
  `MISSING`'s objects are shared by every copy of the package in a
  JavaScript realm (dta-parser 1.2 or later; a worker or a `vm` context
  has its own), so labels read by one are found with another's keys.
- `missingCodes(column)`: a `NumberColumn`'s missing codes, from its
  bytes, on every engine; `NA`, `taggedNa`, `missingCode`, `naTag`,
  `isTaggedNa`: missing values as numbers, on V8 only (see
  [Missing values](#missing-values)).
- `dtaKey(cell)`, `dtaKeys(column)`: Stata's sort order as numbers.
  `stataKey` and `stataKeys`, their names in 1.0, still work and are
  deprecated.
- `formatValue(cell, format, labels?)`: show a value for display, as
  R prints it.
- Types for any reader: `TableReader` and `AsyncTableReader` (what
  `DtaReader` implements, and what a reader of another format may
  implement so that one viewer reads both), `TableInfo`, `TableColumn`,
  `TableCell`, `BigIntColumn`.
- Types: `DtaError` (an error with a `code`), `ErrorCode` (the codes
  under [Errors](#errors)), `Missing`, `MissingName` (`"."` and `".a"` to `".z"`), `Cell`, `Variable`, `Info`, `NumberColumn`,
  `StringColumn`, `Column`, `DictionaryColumn`, `PreviewColumn`, `ReadRange`, `ValueLabels`, `Characteristic`, `Options`
  (`encoding`, `strlIndex`), `EncodingName` (`"windows-1252"`, `"latin1"`,
  `"utf-8"`, `"auto"`), `ReadAt`, `WriteVariable`, `WriteDataset`.

From `@jbearak/dta-parser/format` (no WebAssembly, no Node built-ins):

- `formatValue`, `MISSING`, `missingValue`, `isMissing`, `dtaKey`,
  `dtaKeys`, `missingCodes`, `NA`, `taggedNa`, `missingCode`, `naTag`,
  `isTaggedNa`, and the types `Cell`, `Missing`, `MissingName`,
  `ValueLabels`, as above: the same objects and functions as the main
  entry's.

From `@jbearak/dta-parser/node`:

- `openDtaFile(pathOrFd, options?)`: open a file on disk.
- `writeDtaFile(path, dataset)`: write a file to disk; on an error the
  file already at `path`, if any, is left as it was.

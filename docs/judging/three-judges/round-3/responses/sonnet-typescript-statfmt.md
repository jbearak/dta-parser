```json
{"A": {"1": [3,3,3,3], "2": [3,3,3,3], "3": [3,3,3,3], "4": [3,3,3,3], "5": [3,3,3,3], "6": [3,3,3,3], "7": [3,3,2,3], "8": [3,3,3,3], "9": [3,3,3,3], "10": [3,2,2,3]},
 "B": {"1": [3,3,2,3], "2": [3,3,2,2], "3": [1,1,0,1], "4": [2,3,1,2], "5": [2,3,1,2], "6": [2,3,1,2], "7": [0,0,0,0], "8": [3,3,2,2], "9": [3,3,2,2], "10": [1,1,1,1]}}
```

Scores are in the order [findability, correctness, completeness, clarity]. Only scores below 3 get a reason.

## Library A

1. Install: 3, 3, 3, 3. The docs give the build commands, Node 24+, the TypeScript versions, the browser requirements, and troubleshooting for build failures.
2. Read a whole file: 3, 3, 3, 3. The page says plainly that TypeScript has no standard table type. It gives typed-array columns and row arrays, and a table of what each storage type becomes. I checked the example outputs against the example file (rows[1], the 23436 day count, the missing codes) and they are right.
3. Read some columns: 3, 3, 3, 3. The docs cover naming by name or index, the order being kept, and a `RangeError` naming a missing variable.
4. Read a range of rows: 3, 3, 3, 3. The docs cover 0-based `start` and `count`, the defaults, and a `RangeError` when the range runs past the end. Both the Troubleshooting entry and the example are consistent.
5. Metadata: 3, 3, 3, 3. A table lists every `info` and `variables` field, and the page says "All of it is available right after opening; no rows are read." That covers reading metadata without the data.
6. Value labels: 3, 3, 3, 3. The docs show how to find a column's set, look up a code (`labels.get(2)`), and turn codes into levels and 0-based indices. A caveat covers codes with no label. The example outputs check out.
7. Dates: 3, 3, 2, 3.
   - Completeness 2: the JavaScript `Date` recipe (`fromTd`, `fromTc`) does not say what happens to a missing date. The guide says `.` and `.a` to `.z` are missing dates, yet the recipe would give an Invalid Date or NaN for them. The "values that cannot convert" behaviour appears only in the API reference, as `formatValue` falling back to the plain number.
8. Write a table: 3, 3, 3, 3. The docs cover `writeDtaFile`, `writeDta` and `writeDtaTo`, the release (118 only), tables of dataset and variable fields, and the default type (double). They also cover the strN/strL rules and the errors: a value that does not fit, mixed strings and numbers, and a reserved-name warning. The storage-types guide covers the other mappings.
9. Variable labels and value labels: 3, 3, 3, 3. One example writes all three kinds of label and reads them back.
10. Keep `.a` to `.z`: 3, 2, 2, 3.
    - Correctness 2: two small slips. One is the README and guide claim that Library B "keeps only one missing value" or "reads them as null". Library B's own docs show tagged missing values in its low-level API (`tag`, `isTaggedMissing`, `insertTaggedMissingValue`). The other is that the page describes version 1.2 but marks `missingCodes` as "(1.2.1)".
    - Completeness 2: sorting is shown (`dtaKey`, `dtaKeys`) and so are the typed-array copy rules. Filtering a column while keeping the letters has no worked recipe, and the one on writing back is the copy recipe.

## Library B

1. Install: 3, 3, 2, 3.
   - Completeness 2: the docs give the command, Node 18+, ESM-only, and the browser caveat. They say nothing about what to do if installation fails.
2. Read a whole file: 3, 3, 2, 2.
   - Completeness 2: `readDta(bytes)` returns a `Dataset` with `rows` and `toObjects()`, and `CellValue` is `number | string | null`. Nothing says what each Stata storage type becomes. The `ReadStatType` enum is only in the declarations.
   - Clarity 2: the README example reads a `.sav` file, not a `.dta` file. The reader must assume `readDta` behaves the same.
3. Read some columns: 1, 1, 0, 1. There is no column-selection option. A handler can return `HandlerStatus.SKIP_VARIABLE`, but that appears only in the declarations with no explanation. The tasks asks about naming columns, order, and unknown names, and none of it is documented. This task is not common.
4. Read a range of rows: 2, 3, 1, 2.
   - Findability 2: `rowLimit` and `rowOffset` appear in one sentence and one example under "Reading".
   - Completeness 1: it does not say whether `rowOffset` is 0-based, or what a range outside the file does. There are no chunks.
   - Clarity 2: the example is a one-liner with no result described.
5. Metadata: 2, 3, 1, 2.
   - Findability 2: the README shows only `rowCount` and variable `name`. Labels, formats, types and `fileLabel` appear only in the `.d.ts` files.
   - Completeness 1: nothing describes reading metadata without the rows. The README never says the data label is `metadata.fileLabel`.
   - Clarity 2: Stata terms are not explained, and the metadata fields are not described in prose.
6. Value labels: 2, 3, 1, 2.
   - Findability 2: one commented line (`ds.variables[2].valueLabels`) and the `.d.ts` files.
   - Completeness 1: a `{ value, label }` array is the main path. Looking up one code and building a categorical column are not shown. There is also nothing on labels for tagged missing values.
   - Clarity 2: the example is a `.sav` one.
7. Dates: 0, 0, 0, 0. Not covered. `format` is only a string field, and nothing about date formats, the epoch or conversion is documented. This task is not common.
8. Write a table: 3, 3, 2, 2.
   - Completeness 2: the docs give `writeDta`, the default release (118), and a `version` option. The README example writes `.sav`, and the mapping from `ReadStatType` to Stata storage types is implicit. Errors appear only as an enum list in `errors.d.ts`.
   - Clarity 2: the example uses `writeSav`, and it never says what each type becomes in a `.dta`.
9. Variable labels and value labels: 3, 3, 2, 2.
   - Completeness 2: `label`, `valueLabelSets`, `valueLabels` and `fileLabel` are all shown in the example. There is no read-back check in the docs. The reader has to combine the Reading example with the Writing one.
   - Clarity 2: the example is a `.sav` one.
10. Keep `.a` to `.z`: 1, 1, 1, 1. The README never mentions extended missing values. Only the low-level declarations hint at it: `ReadStatValue.tag` and `isTaggedMissing`, `WriteValueLabel.tag`, `insertTaggedMissingValue`. The high-level `CellValue` is `number | string | null`. That gives no way to tell `.` from `.a` per value, or to keep them through filtering and sorting, short of reverse-engineering the API. This task is not common.

## Task scores

| task | A | B |
|---|---|---|
| 1 | 3.00 | 2.75 |
| 2 | 3.00 | 2.50 |
| 3 | 3.00 | 0.75 |
| 4 | 3.00 | 2.00 |
| 5 | 3.00 | 2.00 |
| 6 | 3.00 | 2.00 |
| 7 | 2.75 | 0.00 |
| 8 | 3.00 | 2.50 |
| 9 | 3.00 | 2.50 |
| 10 | 2.50 | 1.00 |
| **Common total (1, 2, 4, 5, 6, 8, 9)** | **21.00** | **16.25** |

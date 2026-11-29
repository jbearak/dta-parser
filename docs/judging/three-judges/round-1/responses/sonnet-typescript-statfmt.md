```json
{"A": {"1": [3,3,2,3], "2": [3,3,1,2], "3": [0,0,0,0], "4": [2,3,2,2], "5": [1,3,1,1], "6": [1,3,1,2], "7": [0,0,0,0], "8": [3,3,2,2], "9": [2,3,2,2], "10": [1,2,1,1]},
 "B": {"1": [3,2,3,3], "2": [3,2,3,3], "3": [3,3,3,3], "4": [3,3,3,3], "5": [3,3,3,3], "6": [3,3,3,3], "7": [3,2,3,3], "8": [3,3,3,3], "9": [3,3,3,3], "10": [3,3,3,2]}}
```

## Reasons for scores below 3

### Library A

**Task 1 (Install)**
- Completeness 2: It gives the command, ESM-only and Node 18+, and a browser note. It says nothing about what to do if installation fails. The package is pure TypeScript, so failure is unlikely, but the "what the judge looks for" list asks for it.

**Task 2 (Read a whole file)**
- Completeness 1: The main path (`readDta(bytes)` returning a `Dataset` with `rows` and `toObjects()`) is there. Nothing says what each Stata storage type becomes. The only hint is `CellValue = number | string | null`.
- Clarity 2: The worked example reads a `.sav` file with `readSav`, not a `.dta` with `readDta`, so the reader must assume the two behave the same. The README never explains Stata terms.

**Task 3 (Read only some columns)**
- All four scores are 0. There is no column-selection option in `ReadOptions`, and the README does not mention one. The task is not covered. The `SKIP_VARIABLE` handler status in the low-level types is a hint, but it is neither explained nor tied to the task.

**Task 4 (Read a range of rows)**
- Findability 2: The README has one sentence and one line of code under "Reading" (`rowLimit`, `rowOffset`). No heading names row windows.
- Completeness 2: `rowLimit` and `rowOffset` are shown. Nothing says what an out-of-range request does, and no chunked reading is described.
- Clarity 2: The example gives no result, and the README does not say whether the offset is 0-based.

**Task 5 (Get the metadata)**
- Findability 1: The README example shows `ds.metadata.rowCount` and `ds.variables[0].name` as comments. The fields for variable label, format, storage type and data label appear only in the `.d.ts` reference (`DatasetVariable`, `ReadStatMetadata.fileLabel`).
- Completeness 1: Fields exist in the types, but the README never names them as the way to get labels, formats or the data label. It does not say that `fileLabel` is Stata's data label. It does not say how to read metadata without the data. The low-level metadata handler is shown, but `parseSav` still reads the rows.
- Clarity 1: The reader meets bare type definitions with almost no explanation. Stata terms such as display format and data label are not explained.

**Task 6 (Use value labels)**
- Findability 1: Value labels appear only as a comment (`ds.variables[2].valueLabels; // [{ value: 1, label: "Male" }, ...]`) and in the `.d.ts`.
- Completeness 1: The shape of the label array is shown. Looking up a code's text means searching the array by hand. Nothing covers converting a column to text or a categorical type, labels on `.a`–`.z`, or how a set is shared among columns.
- Clarity 2: The one comment is enough to see the shape. There is no explanation of what a label set is.

**Task 7 (Read dates)**
- All four scores are 0. Nothing in the documentation says that `%td` or `%tc` values are dates, what the epoch is, or how to convert them.

**Task 8 (Write a table to `.dta`)**
- Completeness 2: It names the write call, says the default is version 118, and shows `version: 117` for older releases. The enum-based column types are shown. It does not say how the types map to Stata's byte, int and long, and it does not say what counts as an error (out-of-range values, bad names).
- Clarity 2: The worked example calls `writeSav`, not `writeDta`. Version numbers like 117 are not explained for someone who does not know Stata.

**Task 9 (Write variable and value labels)**
- Findability 2: Everything sits inside one `writeSav` example. No heading names labels.
- Completeness 2: The example shows `fileLabel`, `valueLabelSets` and per-variable `label` and `valueLabels`. It never shows reading the labels back from the written file. It gives no limits on label length.
- Clarity 2: The example is uncommented on this point, and it uses `writeSav`, not `writeDta`.

**Task 10 (Keep `.a` to `.z`)**
- Findability 1: Tagged missing values appear only in reference material: `ReadStatValue.tag` and `isTaggedMissing`, `insertTaggedMissingValue`, and the `HandlerStatus` types. Nothing in the README mentions them.
- Correctness 2: Nothing stated is wrong, but the high-level `CellValue` has only `null` for missing, so `.a`–`.z` are silently lost on the high-level read and write paths. The README never says so, and `null => missing` could lead a user to expect all missing values to survive.
- Completeness 1: A user could in principle tell `.` from `.a`–`.z` through the low-level handler API. Nothing covers filtering, sorting, or writing back through the high-level API.
- Clarity 1: A reader has to infer all of it from type signatures.

### Library B

**Task 1 (Install)**
- Correctness 2: The Install section says "The package has two entry points" and then lists three (`@jbearak/dta-parser`, `/node`, `/format`). That is a small error. The rest (build from a checkout, Node 24, TypeScript 5.9 and 7, Rust and the wasm target) reads as consistent.

**Task 2 (Read a whole file)**
- Correctness 2: The `using` example prints `r.info.nobs` with the comment `// 3`, but `survey.dta` has 6 rows. The text says "There are two ways to get data" and then lists three bullets. Both are small slips. Reading every column needs an explicit column list, which is only shown in the recipe.

**Task 7 (Read dates)**
- Correctness 2: The guide page `dates.md` says `formatValue` gives `02jan1980` for `%td`. The TypeScript page and the API reference say `%td` shows as an ISO date (`2024-03-01`). Following the guide would give a result that does not match what the package does.

**Task 10 (Keep `.a` to `.z`)**
- Clarity 2: The missing-value section carries many engine-specific rules (V8 against JavaScriptCore, which functions work where). A reader has to go back over them to learn which calls are safe. The examples and their stated outputs help. I checked the missing codes (`.d` is 5, `.r` is 19) and the sort order, and they are right.

## Task scores

| Task | A | B |
|---|---|---|
| 1 Install | 2.75 | 2.75 |
| 2 Read a whole file | 2.25 | 2.75 |
| 3 Read only some columns | 0.00 | 3.00 |
| 4 Read a range of rows | 2.25 | 3.00 |
| 5 Get the metadata | 1.50 | 3.00 |
| 6 Use value labels | 1.75 | 3.00 |
| 7 Read dates | 0.00 | 2.75 |
| 8 Write a table to `.dta` | 2.50 | 3.00 |
| 9 Write variable and value labels | 2.25 | 3.00 |
| 10 Keep `.a` to `.z` | 1.25 | 2.75 |

**Common total** (tasks 1, 2, 4, 5, 6, 8, 9):

- Library A: 2.75 + 2.25 + 2.25 + 1.50 + 1.75 + 2.50 + 2.25 = **15.25** out of 21
- Library B: 2.75 + 2.75 + 3.00 + 3.00 + 3.00 + 3.00 + 3.00 = **20.50** out of 21

Totals across all ten tasks: Library A 16.50, Library B 29.00.

```json
{"A": {"1": [3,3,3,3], "2": [3,3,2,3], "3": [3,3,3,3], "4": [3,3,3,3], "5": [3,3,3,3], "6": [3,3,3,3], "7": [3,3,3,3], "8": [3,3,3,3], "9": [3,3,3,3], "10": [3,3,3,2]},
 "B": {"1": [3,3,2,3], "2": [3,3,1,2], "3": [1,0,0,0], "4": [2,3,1,2], "5": [1,3,1,1], "6": [1,3,1,2], "7": [0,0,0,0], "8": [3,3,1,2], "9": [3,3,2,2], "10": [1,1,1,1]}}
```

## Reasons for scores below 3

### Library A

- **Task 2, Completeness 2.** The read call, the return type (typed-array columns, no table type) and the storage-type mapping are all there. `readColumns` needs a column list, and the "read every column" idiom (`r.variables.map((_, i) => i)`) appears only in the copy recipe, not in the read section.
- **Task 10, Clarity 2.** The content is complete and the examples' outputs check out (for example codes `[0,5,0,1,19,0]` and sort order `[2,0,5,3,1,4]`). The tagged-NaN and V8 versus JavaScriptCore caveats are dense, and a reader who doesn't know Stata or JS engine internals has to reread them.

### Library B

- **Task 1, Completeness 2.** The install command, ESM-only status, Node 18+ and the partial browser support are all given. Nothing says what to do if installation fails.
- **Task 2, Completeness 1.** The `readDta(bytes)` call and `Dataset` (rows, `toObjects`) are shown. The example reads a `.sav`, not a `.dta`. There is no statement of what byte, int, long, float, double, str or strL become, or how missing values appear (only `null => missing` in the writing example). **Clarity 2:** the README example never shows what a `.dta` read gives.
- **Task 3, all scores low.** There is no documented way to select columns. The README never mentions it, and the only hint is the unexplained `HandlerStatus.SKIP_VARIABLE` in the `.d.ts` files. **Findability 1** for that implied hint. **Correctness, Completeness and Clarity 0** because the task is not covered. Order and unknown-name behaviour are not stated.
- **Task 4, Findability 2.** `rowLimit` and `rowOffset` appear in one README `ReadOptions` example, with no heading for the task. **Completeness 1:** nothing on out-of-range requests, whether the offset is 0-based, or interaction with `rowCount`. **Clarity 2:** the example shows the options but not what comes back.
- **Task 5, Findability 1.** The README shows only `metadata.rowCount` and variable `name`. Variable labels, formats, types and the data label (`fileLabel`) are visible only in the `.d.ts` interfaces. **Completeness 1:** nothing on reading metadata without the data. The streaming metadata handler hints at it, but nothing says rows are skipped. **Clarity 1:** the `.d.ts` fields are uncommented and use ReadStat's vocabulary (`ReadStatType.INT8`, `measure`, `alignment`) with no Stata mapping.
- **Task 6, Findability 1.** The only pointer is a one-line README comment showing `valueLabels` as an array of `{ value, label }`. **Completeness 1:** there is no look-up recipe and no categorical or factor conversion; the user would write a `find` over the array. **Clarity 2:** the shape is clear, but there is no worked use.
- **Task 7, all scores 0.** Nothing covers dates, Stata date formats, the epoch, or conversion. The `format` string field is the only trace.
- **Task 8, Completeness 1.** The write call, the default release 118 and `version` for older releases are covered. The README's write example uses `writeSav`, not `writeDta`. There is no column-type to Stata storage-type mapping (INT8, INT16, INT32 to byte, int, long is implied at best). Errors are not described; the `ReadStatError` enum lists codes such as `NUMERIC_VALUE_IS_OUT_OF_RANGE` and `NAME_IS_RESERVED_WORD` but says when they fire nowhere. **Clarity 2:** the example doesn't say what it produces.
- **Task 9, Completeness 2.** The write example attaches a data label (`fileLabel`), variable labels (`label`) and a value label set (`valueLabelSets` plus `valueLabels: "sex"`). Reading back is not shown as a check, although the read section shows `valueLabels`. **Clarity 2:** the example is short and mixes SPSS options (`measure`) in. It doesn't say what the result is, and it is a `.sav` example, not `.dta`.
- **Task 10, all scores 1.** The README doesn't discuss `.a` to `.z`, and it says only that `null` is missing. The `.d.ts` files show machinery that might support it: `tag`, `isTaggedMissing`, `insertTaggedMissingValue`, `WriteValueLabel.tag`. Nothing says whether the high-level `readDta` keeps the letters, or how to keep them through filtering or sorting. A reader can only guess from the types.

## Task scores

| Task | Library A | Library B |
|---|---|---|
| 1 Install | 3.00 | 2.75 |
| 2 Read whole file | 2.75 | 2.25 |
| 3 Read some columns | 3.00 | 0.25 |
| 4 Read a range of rows | 3.00 | 2.00 |
| 5 Metadata | 3.00 | 1.50 |
| 6 Value labels | 3.00 | 1.75 |
| 7 Dates | 3.00 | 0.00 |
| 8 Write a table | 3.00 | 2.25 |
| 9 Write labels | 3.00 | 2.50 |
| 10 Keep `.a` to `.z` | 2.75 | 1.00 |

**Common total (tasks 1, 2, 4, 5, 6, 8, 9):** Library A = **19.75**, Library B = **15.00**.

For all ten tasks, Library A = 28.50 and Library B = 15.50.

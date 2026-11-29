# TypeScript docs check (docs.md only) — report

Environment: Node v26.13.1, macOS arm64. Library built from a clone of the checkout at
`scratch/dta-parser`, installed into `scratch/proj` with `npm install ../dta-parser/js`.
Scripts: `scratch/proj/t1.cjs t1.mjs t2.mjs t3.mjs t5.mjs t6.mjs t7.mjs t8.mjs t8b.mjs t9.mjs t10.mjs`
(JavaScript ESM; `t9.ts` + `tsconfig.json` is a tsc type check of the task 9 code). All `.dta` files were written by the library.

## 1. Install and load — SUCCEEDED (after one detour)
Ran (Install section): `rustup target add wasm32-unknown-unknown; scripts/build-wasm.sh; cd js && npm ci && npm run build; npm install ../dta-parser/js`.
- `scripts/build-wasm.sh` failed first: `error[E0463]: can't find crate for 'std' ... wasm32-unknown-unknown target may not be installed`
  (Homebrew `cargo` first on PATH, rustup target already installed). Troubleshooting is right about the cause.
- Troubleshooting's first fix, `CARGO=~/.cargo/bin/cargo scripts/build-wasm.sh`, failed here: `~/.cargo/bin/cargo` does not exist on this machine
  (rustup toolchain lives in `~/.rustup/toolchains/stable-*/bin`). The second fix
  `PATH="$(dirname "$(rustup which cargo)"):$PATH" scripts/build-wasm.sh` worked.
- Load check: `require("@jbearak/dta-parser")` and `.../node` both load; ESM `import` works too. `MISSING[".a"]` -> `{ missing: '.a' }`.
Doc problems:
- Install block says `rustup target add ...` is enough, but the build fails with Homebrew's cargo ahead of rustup's on PATH; the doc only mentions this
  *after* the failure ("If the build fails, see Troubleshooting"). Suggest putting the `PATH=...rustup which cargo...` form in the Install block, or
  say `CARGO=~/.cargo/bin/cargo` assumes a default rustup install.
- The "two entry points" list lists three bullets (`.`, `/node`, `/format`).
- `npm ci` prints an npm warning about esbuild's install script (`allowScripts`); harmless, build still works. Not mentioned.

## 2. Write a table, read it back, column types — SUCCEEDED
Code (t2.mjs): `writeDtaFile("t2.dta", {variables:[{name:"n",type:"int",...},{name:"x",type:"float",...},{name:"txt",values:[...]},{name:"d",type:"long",format:"%td",values:days}]})`,
then `r.readColumns(r.variables.map((_, i) => i))`.
Saw: n (int) -> `NumberColumn`, `Float64Array`; x (float) -> `NumberColumn`, `Float64Array`; txt (str5) -> `StringColumn`, plain `Array<string>`;
d (long, `%td`) -> `NumberColumn`, `Float64Array` of 23436.. (days since 1960), not a date.
Docs: "TypeScript has no standard table type, so the package has none either" — clear and accurate; the "usual table type" in the task does not exist for TS and the docs say so.
Minor: docs never show a one-liner to read *all* columns; I had to infer `r.readColumns(r.variables.map((_, i) => i))` from the copy recipe.
(`readColumns([])` is not explained; passing no argument is a type error — `columns` is required.)

## 3. Two columns in reverse order; unknown column — SUCCEEDED
Code (t3.mjs): `r.readColumns(["txt","n"])` -> `[StringColumn, NumberColumn]` in the order asked (file order is n,x,txt,d). Also indexes `["income", 0]` style works as documented.
Unknown name: `RangeError`, `code === "DTA_OUT_OF_RANGE"`, message `no variable "nope"`; unknown index 99 -> `no variable 99`; wrong case `"N"` -> error (names are case-sensitive). `readRows(0,2,["nope"])` throws the same.
Docs matched exactly (Select columns, Troubleshooting, Errors).

## 4. Rows 3 to 5; rows past the end — SUCCEEDED
Code: `r.readColumns(["n"], { start: 2, count: 3 })` -> `[3,4,5]`; `r.readRows(2, 3)` -> three rows. (start is 0-based; the docs' example shows this.)
Past the end: `readColumns(["n"],{start:2,count:10})` -> `RangeError DTA_OUT_OF_RANGE: rows 2 to 12 are outside 0 to 6`; `readRows(4,10)` and `readRows(-1,1)` same.
Edge cases (not documented): `start: 6` with no `count` returns an empty column; `start:6,count:0` OK; but `start:7,count:0` throws; `readRows(6,0)` returns `[]`.
Docs OK; they say clearly "a range that runs past the last row throws a RangeError; compute count from r.info.nobs". Unclear: whether start === nobs with count 0 is legal (it is).
Also unclear: the docs' "rows 3 to 5" convention — they never say "start is 0-based" in the rows section (only in Select columns "0-based index" for variables). The example `{start:2,count:3}` -> `[3,4,5]` makes it inferable.

## 5. Variable labels, data label, formats, storage types, without reading data — SUCCEEDED
Code (t5.mjs): `const r = openDtaFile("t5.dta"); r.info.label; r.variables` (no read call).
Saw: `r.info.label` "My data label"; `r.variables[i]` = `{name, type:'byte', format:'%8.0g', label:'Var A', valueLabels:''}`; default formats `%10.0g` (double), `%-2s` (str2); `r.info` also gives release 118, nobs, timestamp, encoding, sortedBy.
Docs exact ("All of it is available right after opening; no rows are read"). Doc nit: the Metadata example shows `info` without the `format: 'dta'` field that real output has (`format: 'dta'` is the first property).

## 6. Value label set; lookup; categorical type — PARTLY
Code (t6.mjs): wrote `valueLabels: { agrp: new Map([[1,"young"],[2,"mid"],[3,"old"]]) }`, variable `valueLabels: "agrp"`. Read: `r.variables[0].valueLabels` -> "agrp"; `r.valueLabels("agrp")` -> `Map {1=>'young',2=>'mid',3=>'old'}`; `.get(2)` -> "mid"; `r.valueLabels("nope")` -> `undefined`; `formatValue(2, fmt, labels)` -> "mid".
Succeeded for the label set and lookup.
"Categorical/labelled type": TypeScript has none, and the docs never say so explicitly for categoricals. guide/value-labels.md says "Each language page has a recipe: ... TypeScript `formatValue(cell, format, labels)`", but typescript.md has only `labels.get(v) ?? v` on rows (Value labels section) — no recipe producing a categorical (levels + codes). I built `{levels, codes}` by hand with `Int32Array.from(col.values, v => keys.indexOf(v))`.
`readColumns(["grp"], {strings:"dictionary"})` on the numeric column silently returns the plain `NumberColumn` (dictionary is for strings only; it doesn't make a categorical).
Doc problems:
- Missing: a statement that the package has no categorical/labelled type, and a recipe for turning a labelled column into text or levels/codes from `readColumns` (docs only do it per row via `readRows`).
- TypeScript users writing the doc's own `new Map([[0,"No"],[MISSING[".d"],"x"]])` without `<number | Missing, string>` get TS2769 ("Type 'Missing' is not assignable to type 'number'") — tested with tsc in t9.ts. The docs always annotate, but never say why it's needed.

## 7. Read the date column as a date; conversion off — PARTLY (docs correct: no conversion option exists)
Code (t7.mjs): `r.readColumns(["d"])` -> `Float64Array [23436 ... 23441]` (this *is* the "conversion off" form: the package never converts).
As dates: `new Date(Date.UTC(1960,0,1) + days*86400000)` -> `2024-03-01T00:00:00.000Z` ...; or `formatValue(v, "%td")` -> `'2024-03-01'` (string, not Date).
Docs: "The package always returns the numbers (there is no option to convert them)" — accurate, so "date conversion turned off" is the default and only mode. I tried `openDtaFile(path, {convertDates:false})` and `{dates:false}`: both silently accepted and ignored (unknown options are not rejected; the Errors table says `DTA_INVALID` is for "an unknown encoding", not unknown option names). Could mislead a user who guesses an option name.
Doc nit: the guide says the `%td` -> `Date` recipe is `new Date(Date.UTC(1960,0,1) + days * 86400000)`; missing-value handling (a `.` date gives NaN -> Invalid Date) is not mentioned.

## 8. Write; release and storage types; an error — SUCCEEDED, with one doc/behaviour mismatch
Code (t8.mjs, t8b.mjs): wrote columns plain numbers, `type:"byte"|"int"|"long"|"float"`, text ["a","bcd","é"], binary `Uint8Array` among strings.
Saw: `r.info.release` = 118. Storage: plain numbers -> `double` (`%10.0g`); byte `%8.0g`; int `%8.0g`; long `%12.0g`; float `%9.0g` (0.1 reads back `0.10000000149011612`, as documented); text -> `str3` (é = 2 bytes, so width in bytes, as documented); a Uint8Array makes the column `strL`; 3000-char text -> `strL`.
Errors the docs promise, all reproduced: `byte` value 300 -> `RangeError`, code `DTA_INVALID`, `v row 2: 300 does not fit storage type byte`; int 1.5 -> `v row 1: 1.5 does not fit storage type int`; byte 101 (reserved range) -> same; mixed strings/numbers -> `TypeError DTA_INVALID v mixes strings and numbers`; invalid name `"1v"` -> `"1v" is not a valid Stata name`; ragged columns -> `b has 1 values, not 2`; unknown `type:"int8"` -> `a: unknown type int8`. `writeDtaFile` removes the partial file on error (checked). Reserved word `if` writes with a `DTA_RESERVED_NAME` process warning, as documented.
Doc problems:
- **Booleans**: guide/storage-types.md "Which storage type a write uses" says "logicals / booleans | byte" (table headed for both languages; only footnoted by R/TS cells later). In TypeScript, `values: [true,false,true]` is NOT rejected and NOT written as byte: it is written as `double` and read back as `[0, 0, 0]` (true became 0!), with or without `type:"byte"`. typescript.md says values "must be all numbers ... or all strings" but this input is silently corrupted instead of throwing. Docs should say booleans are unsupported in TypeScript (convert with `Number(b)`), or the code should throw.
- `undefined` in `values` crashes with an uncaught `TypeError: Cannot read properties of undefined (reading 'missing')` with no `code` (the docs say "Every error the package throws has a `code`"). Only `null` is the documented missing marker.
- Duplicate variable names (`a`, `a`) are written without error; not mentioned in docs (the name rule lists only characters and length).
- Docs never say the numeric default for `type` when written values are all small integers is double (they do: "a numeric column is double unless you set `type`" in guide/storage-types.md) — OK.

## 9. Variable label, value label set, data label; read back — SUCCEEDED
Code (t9.mjs): `writeDtaFile("t9.dta", { label:"Nine data label", valueLabels:{ yn: new Map([[0,"No"],[1,"Yes"],[MISSING[".d"],"Don't know"]]) }, variables:[{ name:"q", type:"byte", label:"Question one", valueLabels:"yn", values:[1,0,MISSING[".d"]] }] })`.
Read back: `r.info.label` "Nine data label"; `r.variables[0].label` "Question one"; `.valueLabels` "yn"; `r.valueLabels("yn")` -> `Map(3) {0=>'No',1=>'Yes',{missing:'.d'}=>"Don't know"}`; `.get(MISSING[".d"])` -> "Don't know"; `valueLabelNames()` -> ['yn']. The doc's Write section example works verbatim.
Doc problem: the dataset table says `valueLabels` maps "`Map` from number or `MISSING` value to text" but plain JS needs no annotation; in TS you need `new Map<number | Missing, string>` (see task 6).

## 10. `.`, `.a`, `.z` per value; filter; sort; write back — SUCCEEDED
Code (t10.mjs): wrote `x = [5, null, 2, .a, 9, .z, 1, ., .a]` using `null`, `MISSING[".a"]`, `MISSING[".z"]`, `MISSING["."]`.
Per value after reading: `missingCodes(column)` -> `[0,1,0,2,0,27,0,1,2]`; on Node/V8 `naTag(values[i])` -> `[undef,undef,undef,'.a',undef,'.z',undef,undef,'.a']` and `missingCode(values[i])` gives the same codes as `missingCodes`; `Number.isNaN` is true for all missing (both `.` and letters), so a plain NaN test does not tell them apart (documented). Via `readRows`: `MISSING` objects, `cell === MISSING[".a"]`.
Filter: keep rows where `codes[i] === 0 || codes[i] === 2` -> indices [0,2,3,4,6,8]; copy values with `kept.set(x.values.subarray(i, i+1), k)` -> codes `[0,0,2,0,0,2]`.
Sort: `dtaKeys(x)`, `[...keys.keys()].sort((i,j)=>keys[i]-keys[j])` -> codes in sorted order `[0,0,0,0,1,1,2,2,27]`.
Write back: `writeDtaFile("t10b.dta", {variables:[{name:"x", values: sortedFloat64Array}]})` and reading it gives codes `[0,0,0,0,1,1,2,2,27]` and rows `[1,2,5,9,'.','.','.a','.a','.z']` — letters survive. The rows route (sort cells with `dtaKey`, write cells) also works. `formatValue(v,"%9.0g")` on a tagged NaN shows `.a` on V8 as documented.
Doc problems / checks:
- "`Float64Array.prototype.sort()` makes every NaN the same and loses the letters": on Node v26 I did not reproduce this: `x.values.slice().sort()` gave codes `[0,0,0,0,1,2,27,1,2]` (NaNs grouped at the end but the letters kept, unsorted among themselves). Result is still wrong for a Stata-order sort, but the stated mechanism ("loses the letters") was not what I saw. (Could be engine-dependent; the docs do not say which engines.)
- The docs show filter/sort of *cells* and of *keys*, but no example of filtering/sorting a column's `Float64Array` and writing it back with the letters (I had to put together `subarray`+`set`; the "Keep the letters" paragraph names the allowed copies but gives no gather-by-index recipe). A short recipe would help.
- Docs say `Array.from` loses letters on JavaScriptCore; on V8 it keeps them (I confirmed on Node, as documented: "V8 keeps the letter, quieted").

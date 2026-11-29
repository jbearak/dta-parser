# TypeScript docs check (fresh-3)

Source used: `/tmp/claude-501/judge/fresh-3/typescript/docs.md` only. Everything lives in
`/tmp/claude-501/judge/fresh-3/typescript/scratch/` (clone in `dta-parser/`, npm project in `proj/`, scripts
`proj/t1.ts` ... `t11.ts`, data in `proj/data/`). Each script type-checks with `tsc --strict -p .` (tsc 7.0.2)
and runs on Node 26.13.1 (`node out/tN.js`). Every `.dta` was written by the library. No Stata, no other `.dta`.

Setup deviations: cloned from the local path as instructed; `npm install /path/to/dta-parser/js` (creates a
symlink in `node_modules/@jbearak`); `@types/node` installed with a scratch `--cache` because `~/.npm` is
root-owned on this machine (environment, not a docs matter).

## Summary table

| # | outcome | doc problem |
|---|---|---|
| 1 | succeeded | no tsconfig guidance: package `.d.ts` mentions `WebAssembly.Memory`, so `tsc --strict` needs `"dom"` in `lib` (or `skipLibCheck`) |
| 2 | succeeded | "the usual table type": TS has none (docs say so); you get typed-array columns |
| 3 | succeeded | none |
| 4 | succeeded | none |
| 5 | succeeded | none |
| 6 | succeeded | none (a bit of glue code for "categorical") |
| 7 | succeeded | none; "conversion off" has no meaning in TS (docs say so) |
| 8 | succeeded | docs say booleans are not accepted, but a JS caller silently gets all zeros |
| 9 | succeeded | none |
| 10 | succeeded | none |

## Task 1. Install and check that it loads: succeeded

Followed the Install section:

```sh
git clone <checkout> scratch/dta-parser
cd scratch/dta-parser && rustup target add wasm32-unknown-unknown   # already installed
PATH="$(dirname "$(rustup which cargo)"):$PATH" scripts/build-wasm.sh
cd js && npm ci && npm run build
cd ../../proj && npm install /tmp/.../scratch/dta-parser/js
```

I used the Troubleshooting PATH form from the start. Afterwards I ran the plain `scripts/build-wasm.sh` to see: it fails with `error[E0463]: can't find crate for core`
(`/opt/homebrew/bin/cargo` is first on PATH here). The docs' Troubleshooting entry ("can't find crate for `core`
... Homebrew's Rust") is exactly right. `npm ci` ended with an npm warning about esbuild's install script not
approved ("allowScripts"); the build still worked.

Load test (`t1.ts`):

```ts
import { MISSING, openDta, writeDta } from "@jbearak/dta-parser";
import { openDtaFile, writeDtaFile } from "@jbearak/dta-parser/node";
import { formatValue } from "@jbearak/dta-parser/format";
console.log(typeof openDta, typeof writeDta, typeof openDtaFile, typeof writeDtaFile, typeof formatValue, MISSING[".a"]);
const r = openDta(writeDta({ variables: [{ name: "x", values: [1, 2, 3] }] }));
console.log(r.info.release, r.readRows(0, 3)); r.close();
```

Saw: `function function function function function { missing: '.a' }` and `118 [ [ 1 ], [ 2 ], [ 3 ] ]`.

Doc problem: with `tsc --strict` and `module: nodenext`, my first tsconfig (`lib: ["es2023"]`, `types: ["node"]`,
no `skipLibCheck`) failed:
`dist/wasm-core.d.ts(3,13): error TS2503: Cannot find namespace 'WebAssembly'.` The Install section says only "its
types are checked with TypeScript 5.9 and 7" and "the entry point needs WebAssembly and `BigInt64Array`"; it does
not say which `lib`/tsconfig options the consumer needs. Adding `"dom"` to `lib` fixed it. Suggest: state the
needed tsconfig (`lib` with `dom`, or `skipLibCheck: true`; `module`/`moduleResolution` `nodenext`/`node16`/`bundler`
because of the `exports` map; the `/node` subpath).
Also "It runs on Node 24 or later": ran on 26; fine.

## Task 2. Write a small table, read it back whole, report column types: succeeded

(`t2.ts`) Wrote `n` (long), `x` (double), `txt` (strings), `when` (long, `format: "%td"`), then
`r.readColumns(r.variables.map((_, i) => i))`.

Saw:

```
n    storage: long   format: %12.0g -> kind: number  Float64Array [1..6]
x    storage: double format: %10.0g -> kind: number  Float64Array [1.5, 2.25, -3.125, 4, 5.5, 6.75]
txt  storage: str4   format: %-4s   -> kind: string  Array ['a','bb','','dddd','eee','f']
when storage: long   format: %td    -> kind: number  Float64Array [23436 ... 23441]
```

So integer, float and date all become `NumberColumn` (`Float64Array`); text becomes `StringColumn` (`string[]`).
Matches the docs' "TypeScript has no standard table type" and the storage-types table. `kind` narrowing in TS works
as shown in the docs. No problem.

## Task 3. Two columns in reverse file order; unknown column: succeeded

(`t3.ts`) `r.readColumns(["when", "n"])` returned the columns in the order asked (when, then n).
`r.readRows(0, 2, ["txt", "n"])` gave `[ [ 'a', 1 ], [ 'bb', 2 ] ]`; indices work (`[3, 0]` gives `[ [ 23436, 1 ] ]`).
Unknown name: `RangeError`, `code` `DTA_OUT_OF_RANGE`, message `no variable "nope"`. Bad index 9:
`no variable 9`. Same for `readRows`. All as in "Select columns" and the Errors section. No problem.

## Task 4. Rows 3 to 5; rows past the end: succeeded

(`t3.ts`) `r.readColumns(["n"], { start: 2, count: 3 })` gave `[3, 4, 5]`; `readRows(2, 3)` gave rows 3 to 5
with all four columns. Past the end (6 rows):

```
start 4 count 5 -> RangeError DTA_OUT_OF_RANGE  rows 4 to 9 are outside 0 to 6
start 6 count 1 -> RangeError ...               rows 6 to 7 are outside 0 to 6
start 7 count 1 -> RangeError
start 0 count 7 -> RangeError
readRows(6,0)   -> 0 rows, no error
readColumns(["n"], { start: 4 }) -> [5, 6]  (count defaults to the rest)
```

Docs say exactly this ("a range that runs past the last row throws a `RangeError`") and the Troubleshooting
message has the same shape. Small unstated corner: `start == nobs` with `count 0` is allowed. No real problem.

## Task 5. Variable labels, data label, formats, storage types without reading data: succeeded

(`t5.ts`) After `openDtaFile` and no read call: `r.info.label` is `"Five test"`; `r.variables[i].label/.format/.type`:

```
id    int    %8.0g "Identifier"        ""
sex   byte   %8.0g "Sex of respondent" "sexl"
score float  %9.2f "Score"             ""
dob   long   %td   "Birth date"        ""
name  str7   %-7s  "Name"              ""
```

Also `r.info` (release 118, nobs 3, timestamp, encodings, sortedBy []) and `r.valueLabelNames()` -> `['sexl']`.
The Metadata section ("All of it is available right after opening; no rows are read") is right. No problem.

## Task 6. Value label set, look up a code, make a categorical: succeeded

(`t6.ts`) Wrote `colour` byte column with set `colour` (1 red, 2 green, 3 blue) and values `[1,3,2,2,1,3,9]`.

- `r.variables[0].valueLabels` -> `"colour"`; `r.valueLabels("colour")` -> `Map(3) { 1 => 'red', 2 => 'green', 3 => 'blue' }`.
- `labels.get(2)` -> `green`. `r.valueLabels("nope")` -> `undefined`.
- Categorical: JS has none (docs say so). Using the docs' recipe I got `levels = ['red','green','blue']` and
  `index = [0,2,1,1,0,2,-1]` (code 9 has no label, so -1, as the docs warn).
- `formatValue(v, "%8.0g", labels)` gave the text, and `'9'` for the unlabelled code.

Docs are adequate. One gap: the recipe is not a ready function; the user has to write the glue (levels, index,
what to do with -1). Fine for a library that returns no table type, and the docs state it.

## Task 7. Date column as a date; then with conversion off: succeeded

(`t7.ts`) `format` is `%td`; `readColumns(["when"])` -> numbers `[23436 ... 23441]` (this is the only way: "there
is no option to convert them"). As dates: `new Date(Date.UTC(1960,0,1) + d * 86_400_000)` -> 2024-03-01 ...
2024-03-06. Display: `formatValue(v, "%td")` -> `2024-03-01`.
`%tc`: `formatValue(2024917509000, "%tc")` -> `2024-03-01 13:05:09`; `%tm` value 757 -> `2023m2`; a missing cell with
`%tc` -> `.`.

"Conversion turned off" has no equivalent: the package never converts. Passing `{ dates: false }` to `openDtaFile`
is a compile error under `--strict` (`@ts-expect-error` held) and ignored at run time. The docs say this plainly
("The package always returns the numbers (there is no option to convert them)"), so nothing is missing.
The guide's `dates.md` section "What each language does" says it too.

## Task 8. Write; report release and storage types; trigger a documented error: succeeded

(`t8.ts`) Wrote 7 columns and read the variables back:

```
release: 118 little
a double %10.0g     (no type)          b byte  c int   d float %9.0g
e str3 %-3s (text)  f strL %9s ("strL")  g double (2**40 value)
```

Float check: `0.1` read back as `0.10000000149011612`, as the docs say.

Errors (all `DTA_INVALID`; `RangeError` or `TypeError`):

```
300 in byte             RangeError  x row 2: 300 does not fit storage type byte
1.5 in int              RangeError  x row 1: 1.5 does not fit storage type int
101 in byte (reserved)  RangeError  x row 1: 101 does not fit storage type byte
[1,"a"]                 TypeError   x mixes strings and numbers
unequal lengths         RangeError  y has 1 values, not 2
name "1x"               RangeError  "1x" is not a valid Stata name
NaN                     RangeError  x row 1: NaN does not fit storage type double
```

`writeDtaFile` with a bad value threw and left no partial file (`existsSync` false), as documented. A variable
named `long` was written with a process warning `[DTA_RESERVED_NAME]`; a column naming a missing set (`"nope"`)
wrote without error; both as documented.

Doc/behaviour problem: storage-types.md says "TypeScript takes numbers, not booleans, for a numeric column: write
`1` and `0`." The type system rejects booleans, but a plain-JS caller (or a cast) passing `[true, false]` gets no
error and the file holds `0` and `0` (both `true` and `false` came back as 0 in a double column; `t8b.ts`).
The docs do not say this fails silently; "not accepted" suggests an error. Either the docs should say what happens
or the writer should throw.
Also: the reserved-name list in the docs is a long inline list; nothing wrong, but "`DTA_RESERVED_NAME`" is in the
Write section while the Errors table does not list it (it is a warning, not an error, so OK).

## Task 9. Write variable label, value label set and data label; check by reading back: succeeded

(`t9.ts`, the docs' "Write variable labels, value labels and a data label" example, with extra lookups.)
Read back: `info.label` `Smoking`; variable labels `['Person', 'Smokes daily']`; set names `['', 'yesno']`;
`valueLabels("yesno")` -> `Map(3) { 0 => 'No', 1 => 'Yes', { missing: '.d' } => "Don't know" }`;
`.get(MISSING[".d"])` -> `Don't know`; `.get(MISSING[".a"])` -> `undefined`. Matches the docs. No problem.
(Section nesting oddity: "Write variable labels..." is an H3 under "Write a file" and comes before "The dataset
and its variables", which defines the fields it uses. Readers see the example before the field tables; minor.)

## Task 10. `.`, `.a`, `.z` per value; filter, sort, write back: succeeded

(`t10.ts`) Wrote `v = [30, null, .a, 10, .z, 20, .a, .d]` (`null` is `.`, `MISSING[".a"]` etc.).
Read with `readColumns`:

- `values`: `[30, NaN, NaN, 10, NaN, 20, NaN, NaN]` (NaNs print identically, as expected).
- `missingCodes(v)` -> `[0, 1, 2, 0, 27, 0, 2, 5]`; letters via `missingValue(code).missing` ->
  `number . .a number .z number .a .d`.
- On Node, `naTag(x)` and `isTaggedNa(x, ".a")` also work per value.
- `readRows` cells: `30, {missing:'.'}, {missing:'.a'}, 10, {missing:'.z'}, 20, {missing:'.a'}, {missing:'.d'}`.
- Filter (Stata's `v > 15`, true for every missing value) with `dtaKeys`: ids `[1,2,3,5,6,7,8]`. Only `.a`:
  ids `[3, 7]`.
- Sort by `dtaKeys`: ids `[4,6,1,2,3,7,8,5]`; codes after the sort `[0,0,0,1,2,2,5,27]`.
- Write back the sorted `Float64Array` (copied element by element with an assignment loop): read back codes
  `[0,0,0,1,2,2,5,27]` and cells `10, 20, 30, ., .a, .a, .d, .z`: letters survive. The filtered copy, the
  `NumberColumn` passed straight in as `values: v`, and even `Array.from(v.values)` (V8) all kept the codes.
- `new Float64Array(v.values).sort()` kept the NaNs last with codes `[0,0,0,1,2,27,2,5]`, i.e. no Stata order, as warned.

All as the docs say. Problem found: none. The docs' "Keep the letters in a Float64Array" warnings on JavaScriptCore
could not be tested (Node only). A small wish: a worked "filter and sort a column, then write it" example (I had to
build the sorted `Float64Array` myself); the Recipes section has only the copy recipe.

## Other checks of doc examples

`t11.ts` ran the docs' `survey.dta` maker, the `using r = openDtaFile(...)` example, `r.readRows(0,3)[1]`
(`[ 2, 2, 51, { missing: '.d' }, 23436, 'moved in 2023' ]`), `r.variables[3]` (`format: '%10.0g'`),
`missingCodes` (`[0, 5, 0, 1, 19, 0]`), and the `characteristics()` printout: all match the text. `using` needs
`lib: esnext.disposable` under `tsc`; the docs do not say so (same tsconfig family as Task 1).

## Docs problems to fix, by priority

1. Consumer tsconfig is unstated (`lib` with `dom` for `WebAssembly`, or `skipLibCheck`; `moduleResolution` for the
   subpath exports; `esnext.disposable` for `using`).
2. Booleans: "takes numbers, not booleans" hides that plain JS gets silent zeros (a library behaviour to check).
3. Install section does not mention that `npm install /path` makes a symlink, nor that `npm ci` prints an esbuild
   install-script warning; harmless.
4. No worked filter/sort/write example for missing values (the pieces are all documented).

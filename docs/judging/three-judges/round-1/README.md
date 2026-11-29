# Three judges, round 1

Round 1 of [the protocol](../protocol.md). **It passes**: all three
judges score ours above haven, readstata13 and statfmt on the common
tasks, and no common task of ours is below 2. It does not meet the
stopping rule, since some of our common tasks score 2.25, so the
documentation was changed and judged again in [round 2](../round-2/).

## Setup

- **Our docs:** commit `6b23f07f20e4c94a8dbd718b8c29f3660cfb63af`.
- **Judges:** Claude Sonnet (`claude-sonnet-5-5`, effort high), GPT Sol
  (`gpt-6.2-sol`, reasoning effort high) and GPT Astra
  (`gpt-6.2-astra`, reasoning effort high), each pair in a fresh session.
- **Coin flips:** `random.Random(20261128)`; ours was Library A against
  haven and Library B against readstata13 and statfmt
  ([pairs.json](pairs.json)).

Sonnet wrote its reply to a file. Sol and Astra replied in their
message, from which the JSON block and the reasons given for our
library are kept in [responses/](responses/); their reasons for the
other libraries are summarized by the common totals. Sol and Astra
declined a first brief that asked them to follow instructions inside
the prompt file and to write their answer to a file; the brief that
worked put the instructions in the task itself and pointed at the same
prompt file for the bundles.

## Scores

From [scores.py](../../scores.py). Common totals are out of 27 in R and
21 in TypeScript.

| judge | pair | ours | other library | lowest common task of ours | pass |
|---|---|---|---|---|---|
| sonnet | R: haven | 25.25 | 18.00 | 7: 2.50 | yes |
| sonnet | R: readstata13 | 26.25 | 20.00 | 1: 2.75 | yes |
| sonnet | TypeScript: statfmt | 20.50 | 15.25 | 1: 2.75 | yes |
| sol | R: haven | 25.25 | 17.50 | 7: 2.25 | yes |
| sol | R: readstata13 | 24.75 | 19.00 | 7: 2.25 | yes |
| sol | TypeScript: statfmt | 18.50 | 15.25 | 2: 2.50 | yes |
| astra | R: haven | 25.75 | 19.50 | 7: 2.25 | yes |
| astra | R: readstata13 | 25.00 | 20.25 | 7: 2.25 | yes |
| astra | TypeScript: statfmt | 19.25 | 15.75 | 8: 2.25 | yes |

## What the judges agreed on

Points two or more judges marked down, each checked against the code
before it was changed:

- **Dates (R, task 7).** `guide/dates.md` said R keeps every date as a
  number, which is dtatools; dtaparser makes `Date` and `POSIXct`. It
  also said every format counts from 1960, which `%ty` does not, and
  that TypeScript's `formatValue` shows `%td` as `02jan1980`; it shows
  `1980-01-02`, whatever the mask.
- **Storage types (task 8).** `guide/storage-types.md` said a column
  that outgrows its storage type gets another; a `storage` attribute or
  TypeScript `type` that a value does not fit is an error. It also gave
  booleans as byte in both languages; TypeScript takes numbers only.
- **Writing labels (task 9).** No heading named it, in either language.
- **TypeScript slips.** "Two entry points" listing three, "two ways"
  listing three, `nobs` shown as 3 for a six-row file, and
  `readRowsAt([42, 7, 7, 1000])` on that file.
- **Install.** The README's one command did not say Ubuntu needs its
  own repository URL, and said nothing is on npm, where older releases
  of the TypeScript package are.

## Fresh-agent check

One Claude Sonnet agent per language did the ten tasks from our bundle
alone; their reports are in [fresh/](fresh/).

| language | succeeded | partly |
|---|---|---|
| R | 2 to 7, 9 | 1, 8, 10 |
| TypeScript | 1 to 5, 8 to 10 | 6, 7 |

- **R, task 1:** the project's repository had no macOS binary for
  R 4.6, so `install.packages()` built from source; the docs did not
  say what happens then.
- **R, task 8:** the agent installed the release published on
  6 November, which predates two behaviours the docs describe
  (an integer past a long's range written as double, and a warning for
  a reserved name). Both hold at the commit judged; we checked them
  against packages built from it.
- **R, task 10:** no recipe for sorting dtaparser columns in Stata's
  order; `arrange(missing_rank(x), x)` is now on the page.
- **TypeScript, task 6:** JavaScript has no categorical type, which
  the docs did not say, and a `Map` literal of numbers and `MISSING`
  values needs its type written.
- **TypeScript, task 7:** dates stay numbers, as documented.
- **TypeScript:** the Troubleshooting fix for the wrong `cargo` led
  with `~/.cargo/bin/cargo`, which may not exist; `rustup which cargo`
  works wherever rustup is. `Float64Array.prototype.sort()` kept the
  letters on Node 26, in no set order, where the docs said it loses
  them. And `[true, false, true]` in a numeric column was written as
  doubles that read back as 0: the docs now say TypeScript takes
  numbers, and the writer's behaviour is [issue 112](https://github.com/jbearak/dta-parser/issues/112).

## Changed after the round

Besides the points above: dtaparser's `read_meta()` for metadata
without the data, what a display format such as `%10.0g` means, a
dtaparser example that writes and reads back all three kinds of label,
0-based `start` in TypeScript, a TypeScript recipe for levels and codes
from a value label set, `subarray()` as a view, the `format` field of
`info`, the representations guide's dtaparser note, and the statement
that dtaparser's `factors = TRUE` is not needed to compare with label
text. Every example added was run in R or Node first, and both
languages' doc tests pass.

# Three judges, round 3

Round 3 of [the protocol](../protocol.md), on the documentation as
changed after [round 2](../round-2/). **It passes and meets the
stopping rule**: every judge scores ours above the other library in
every pair, and every common task of ours scores at least 2.5 with
every judge. Judging stops here.

## Setup

- **Our docs:** commit `81d7ec84fb36f03f0b79ace3623fa032ad333520`.
- **Judges and briefs:** as in round 1.
- **Coin flips:** `random.Random(20261130)`; ours was Library B against
  haven and readstata13 and Library A against statfmt
  ([pairs.json](pairs.json)).

## Scores

| judge | pair | ours | other library | lowest common task of ours | pass |
|---|---|---|---|---|---|
| sonnet | R: haven | 26.50 | 18.00 | 1: 2.75 | yes |
| sonnet | R: readstata13 | 26.25 | 19.75 | 1: 2.75 | yes |
| sonnet | TypeScript: statfmt | 21.00 | 16.25 | 1: 3.00 | yes |
| sol | R: haven | 26.00 | 17.25 | 7: 2.50 | yes |
| sol | R: readstata13 | 26.00 | 19.25 | 7: 2.50 | yes |
| sol | TypeScript: statfmt | 20.75 | 15.25 | 8: 2.75 | yes |
| astra | R: haven | 26.25 | 18.75 | 2: 2.75 | yes |
| astra | R: readstata13 | 26.50 | 20.25 | 6: 2.75 | yes |
| astra | TypeScript: statfmt | 20.75 | 16.25 | 8: 2.75 | yes |

## Over the three rounds

Our common totals (R out of 27, TypeScript out of 21), and the lead
over the other library:

| judge | pair | round 1 | round 2 | round 3 | lead in round 3 |
|---|---|---|---|---|---|
| sonnet | R: haven | 25.25 | 26.50 | 26.50 | +8.50 |
| sonnet | R: readstata13 | 26.25 | 26.50 | 26.25 | +6.50 |
| sonnet | TypeScript: statfmt | 20.50 | 20.75 | 21.00 | +4.75 |
| sol | R: haven | 25.25 | 25.50 | 26.00 | +8.75 |
| sol | R: readstata13 | 24.75 | 25.50 | 26.00 | +6.75 |
| sol | TypeScript: statfmt | 18.50 | 20.50 | 20.75 | +5.50 |
| astra | R: haven | 25.75 | 25.75 | 26.25 | +7.50 |
| astra | R: readstata13 | 25.00 | 26.00 | 26.50 | +6.25 |
| astra | TypeScript: statfmt | 19.25 | 20.75 | 20.75 | +4.50 |

The lowest common task of ours went from 2.25 (four pairs in round 1)
to 2.50.

## Fresh-agent check after the last round

One Claude Sonnet agent per language again did the ten tasks from our
bundle at this round's commit; reports in [fresh/](fresh/). This time
the R agent installed from the checkout, so the packages matched the
docs. Every task succeeded in both languages, against 7 of 10 (R) and
8 of 10 (TypeScript) before round 1.

## Changed after the round

The points the judges or agents raised that held up when checked:

- **Dates (R).** dtaparser leaves a `%td` column with a value label on
  a nonmissing code as a labelled number; the guide said the format
  alone decides (Sol, Astra). Checked in R.
- **Value labels.** The guide said a factor cannot keep unlabelled
  codes; dtaparser's `factors = TRUE` keeps them as levels named by
  their number (Sol, Astra). The R factor recipe now takes
  `unique()` of the label names, so two codes with one text do not
  give duplicated levels (Astra).
- **strL (TypeScript).** The storage and strL guides now give the
  `type: "strL"` exception (Sol, Astra).
- **dtaparser's printed income column** in the R page now shows the
  labelled missing values as R prints them (Astra).
- **Out-of-range JavaScript dates**, unknown names and rows past the
  end in dtaparser, and the `"dom"` library or `skipLibCheck` a strict
  Node `tsconfig.json` needs for the package's WebAssembly types (the
  fresh agents).

Both languages' doc tests pass after these changes.

After the campaign, Sol's review of this change pointed out that
blinding `datparser` (a separate project the docs link to) made it read
as the library under judgment and broke its links in the prompts, so
[bundle.py](../../bundle.py) no longer blinds it. The three rounds above
were judged with it blinded, as the protocol says.

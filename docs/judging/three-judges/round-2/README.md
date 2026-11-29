# Three judges, round 2

Round 2 of [the protocol](../protocol.md), on the documentation as
changed after [round 1](../round-1/). **It passes**, and our totals rose
or held in eight of the nine pairs, but it does not meet the stopping
rule: Sol and Astra scored our R dates task 2.25. Round 3 follows.

## Setup

- **Our docs:** commit `a8bbf19ae2defb35db670e68ed36fcee4dde7b85`.
- **Judges and briefs:** as in round 1.
- **Coin flips:** `random.Random(20261129)`; ours was Library A against
  haven and statfmt and Library B against readstata13
  ([pairs.json](pairs.json)).

## Scores

| judge | pair | ours | other library | lowest common task of ours | pass |
|---|---|---|---|---|---|
| sonnet | R: haven | 26.50 | 18.50 | 1: 2.75 | yes |
| sonnet | R: readstata13 | 26.50 | 19.25 | 1: 2.75 | yes |
| sonnet | TypeScript: statfmt | 20.75 | 15.00 | 2: 2.75 | yes |
| sol | R: haven | 25.50 | 17.50 | 7: 2.25 | yes |
| sol | R: readstata13 | 25.50 | 18.75 | 7: 2.25 | yes |
| sol | TypeScript: statfmt | 20.50 | 16.00 | 9: 2.50 | yes |
| astra | R: haven | 25.75 | 18.75 | 7: 2.25 | yes |
| astra | R: readstata13 | 26.00 | 20.25 | 7: 2.25 | yes |
| astra | TypeScript: statfmt | 20.75 | 15.50 | 9: 2.75 | yes |

Against round 1, our common totals moved by: Sonnet +1.25, +0.25,
+0.25; Sol +0.25, +0.75, +2.00; Astra 0.00, +1.00, +1.50 (R against
haven, R against readstata13, TypeScript).

## What the judges agreed on

- **Dates (R, task 7).** Round 1's fix said a dtaparser `Date` cannot
  carry `.a` to `.z`. It can: `na_tag()` gives the letter back and
  `save_dta()` writes it, as the reference pages say. Sol and
  Astra caught the conflict in all four of their R pairs; the guide now says so, checked
  in R.
- **Integer columns (R, task 8).** The write table gave integer as long
  without the case past a long's range, which is written as double.
- **Writing labels (task 9).** The new headings were not in the pages'
  contents lists. The TypeScript copy recipe collected only the label
  sets some variable uses; it now copies every set through
  `valueLabelNames()`.
- **README qualifiers (Astra).** Storage types survive a round trip in
  dtatools, not dtaparser; and joining on `.a` to `.z` in R needs the
  letter in the key.

The remaining mark on our install task, from all three, is that the
blinded prose calls several packages by one name ("Library A"), which
is how blinding works, not something the docs can change.

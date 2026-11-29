# Documentation judging with three judges (November 2026)

Round 1 of [rubric.md](../rubric.md) passed in October 2026. Since then
the Python and Julia packages are gone (ADR 0042), R has gained
dtaparser and datakit, and the TypeScript package is at 1.2. This
campaign judges the current R and TypeScript documentation again and
uses the judges' reasons to improve it. This file was committed before
the first of its rounds and does not change once judging starts.

## What stays from rubric.md

The ten tasks, the four scores and their levels, the task score (the
mean of the four), the common total, the common/ours-only table for R
and TypeScript, blinding, coin flips per pair, a fresh session per pair
and judge, and the prompt. The other libraries' documentation is
exactly what rubric.md pins: haven 2.5.5, readstata13 0.11.0 and
@irbisadm/statfmt 0.1.1.

## What changes

- **Judges.** Three instead of two:
  - Claude Sonnet (`claude-sonnet-5-5`, effort high);
  - GPT Sol (`gpt-6.2-sol`, reasoning effort high);
  - GPT Astra (`gpt-6.2-astra`, reasoning effort high).
- **Pairs.** R against haven, R against readstata13, TypeScript against
  statfmt. Python and Julia are no longer judged.
- **Our R bundle.** `README.md`, `docs/guide/`, `docs/r.md`, and the
  reference pages of all three R packages (`r/dtaparser/man/`,
  `r/dtatools/man/`, `r/datakit/man/`), since `docs/r.md` covers all
  three. The TypeScript bundle is as in round 1.
- **Blinding.** `dtaparser`, `datakit` and `datparser` are added to the
  names replaced in prose. As in round 1, names inside code and inside
  the indented text of converted reference pages stay.

The prompts are built by [bundle.py](../bundle.py), which now skips
pairs whose language page is gone, and scored by
[scores.py](../scores.py):

    python docs/judging/bundle.py OTHERS OUT SEED
    python docs/judging/scores.py docs/judging/three-judges/round-N sonnet sol astra

## Pass rule and stopping

A round passes on rubric.md's rule, applied to each of the three
judges: our common total above the other library's in every pair, and
every common task of ours at 2 or more. Ties fail.

Passing is the floor, not the goal. After each round we change our
documentation where:

- a fresh agent (below) could not do a task, or the docs told it
  something wrong;
- a judge gives correctness below 3, once we have checked the claim
  against the code;
- two or more judges mark down the same point.

A difference of a quarter point from one judge alone is not acted on.
Every behaviour the docs gain is run in R or Node first.

We stop after a round in which every judge passes and every common task
of ours scores at least 2.5 with every judge, or after three rounds,
whichever is first. Each round gets a new seed.

## Fresh-agent check

As in rubric.md, before the first round and after the last: one fresh
agent per language (Claude Sonnet) gets only our bundle for that
language and a scratch directory, and does the ten tasks with files it
writes itself. Its report is published with the round.

## Published per round

`round-N/pairs.json` (seed, commit, coin flips), `round-N/responses/`
(the judges' raw replies), and `round-N/README.md` (score tables,
disagreements, what changed after the round). The prompts are not
committed, since most of their text is the other libraries'
documentation.

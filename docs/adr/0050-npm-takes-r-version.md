# The npm package takes the R packages' version: 4.0.0

On 2026-12-01 the user decided that the release of
`@jbearak/dta-parser` after 1.2.1 is 4.0.0, the number the R packages
dtaparser and dtatools took on 2026-11-30 (tag `r-v4.0.0`). Both hold
the same Rust core, and the change that release brings to both is the
same: labels in files before release 118 work out their own encoding
([ADR 0048](0048-labels-detect-their-encoding.md)).

**`js/package.json` says 4.0.0.** npm has no 2.x or 3.x; ADR 0046 kept
2.0.0 unused, and 3.0.0 is not used either.

## Consequences

- A project whose range is `^1.0.0` stays on 1.2.1 until its
  `package.json` names `^4.0.0`; 4.0 changes labels' text, which a
  major number lets each project take when it chooses.
- [docs/migration.md](../migration.md#dta-parser-121-to-40) lists what
  4.0 changes from 1.2.1.
- table-viewer moves to 4.0.0 for its labels.

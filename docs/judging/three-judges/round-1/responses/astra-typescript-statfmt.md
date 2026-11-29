```json
{"A": {"1": [3, 3, 2, 3], "2": [3, 2, 2, 3], "3": [1, 3, 1, 1], "4": [2, 2, 2, 2], "5": [2, 3, 2, 2], "6": [1, 3, 1, 2], "7": [0, 0, 0, 0], "8": [3, 3, 2, 2], "9": [1, 3, 2, 2], "10": [1, 3, 1, 1]}, "B": {"1": [3, 2, 3, 3], "2": [3, 2, 3, 3], "3": [3, 3, 3, 3], "4": [3, 2, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 2, 3], "7": [3, 2, 3, 2], "8": [3, 1, 3, 2], "9": [3, 3, 3, 3], "10": [3, 2, 3, 3]}}
```

### Library B (ours) reasons below 3

1. Correctness 2: the README says none of the packages is on npm, while the version-specific install section says older releases are there.
2. Correctness 2: the `using` example says `r.info.nobs` gives `3`; the fixture has six rows.
4. Correctness 2: the range section describes `start` and `count` as defaulted without limiting that to `readColumns`; the `readRows` signature requires both.
6. Completeness 2: no labelled-column representation, nor what TypeScript users should use for it.
7. Correctness 2, clarity 2: the dates guide says `%td` gives `02jan1980` and a mask changes it; the TypeScript page says ISO regardless of mask.
8. Correctness 1, clarity 2: the storage guide says booleans become bytes and suggests a stored type widens; the TypeScript writer takes numbers and strings, and an out-of-range value throws.
10. Correctness 2: the performance guide describes a `NumberColumn` as a `Float64Array` plus a separate code array; the missing-values section says the tags live in the bytes and `missingCodes(column)` derives the array.

(Library A reasons: see the judge's thread. Common totals A 15.75, B 19.25.)

```json
{"A": {"1": [3, 3, 3, 2], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 3, 3], "7": [3, 1, 3, 2], "8": [3, 2, 3, 3], "9": [3, 3, 3, 3], "10": [3, 2, 3, 3]}, "B": {"1": [3, 3, 1, 3], "2": [3, 2, 2, 3], "3": [1, 3, 1, 1], "4": [1, 3, 2, 1], "5": [1, 3, 1, 2], "6": [3, 1, 2, 3], "7": [2, 3, 1, 1], "8": [3, 2, 2, 3], "9": [2, 3, 2, 2], "10": [3, 2, 1, 2]}}
```

### Reasons below 3 for our library

1 Clarity 2: "Library A" names several dependencies (blinding artifact).
7 Correctness 1, clarity 2: the dates guide says a `Date` cannot carry the letter; `na_tag()` and `missing_rank()` say it keeps it.
8 Correctness 2: the write table says integer becomes long; the guide and reference qualify it (double past long's range).
10 Correctness 2: the date conflict.
Common totals A 25.75, B 18.75.

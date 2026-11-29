```json
{"A": {"1": [3, 3, 2, 2], "2": [2, 2, 2, 2], "3": [2, 3, 2, 3], "4": [2, 3, 2, 3], "5": [2, 3, 2, 2], "6": [2, 2, 2, 3], "7": [1, 3, 1, 1], "8": [2, 2, 2, 2], "9": [1, 1, 2, 1], "10": [1, 3, 1, 1]}, "B": {"1": [3, 3, 3, 2], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 3, 3], "7": [3, 1, 3, 2], "8": [3, 2, 3, 3], "9": [2, 3, 3, 3], "10": [3, 3, 3, 3]}}
```

### Reasons below 3 for our library

1 Clarity 2: "Library B" names several packages (blinding artifact).
7 Correctness 1: the dates guide says a `Date` cannot carry the letter; the `na_tag()` and `missing_rank()` references say it keeps it. Clarity 2.
8 Correctness 2: the R write table says integer is long; the reference gives the fallback to double past long's range.
9 Findability 2: the label heading is not in the contents list.
Common totals A 18.75, B 25.50.

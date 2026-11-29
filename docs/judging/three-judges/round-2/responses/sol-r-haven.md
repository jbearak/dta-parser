```json
{"A": {"1": [3, 3, 3, 2], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 3, 3], "7": [3, 1, 3, 2], "8": [3, 2, 3, 3], "9": [2, 3, 3, 3], "10": [3, 2, 3, 3]}, "B": {"1": [3, 3, 1, 3], "2": [3, 3, 1, 3], "3": [1, 2, 1, 1], "4": [1, 3, 2, 1], "5": [1, 3, 1, 1], "6": [3, 2, 2, 2], "7": [1, 3, 1, 1], "8": [3, 2, 1, 3], "9": [1, 3, 2, 2], "10": [3, 2, 1, 2]}}
```

### Reasons below 3 for our library

1 Clarity 2: "Library A" names several packages (blinding artifact).
7 Correctness 1: the dates guide says a `Date` cannot carry the letter; the `na_tag()` and `missing_rank()` references say converted `Date` and `POSIXct` columns keep it. Clarity 2: the accounts disagree.
8 Correctness 2: the main write table maps integers to `long` without the qualifier that an integer past long's range is written as double.
9 Findability 2: the label recipe is a nested heading under "Write a file", with no contents entry.
10 Correctness 2: the date conflict makes tag preservation uncertain for date columns.
Common totals A 25.50, B 17.50.

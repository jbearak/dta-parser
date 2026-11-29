```json
{"A": {"1": [3, 3, 2, 3], "2": [3, 2, 2, 3], "3": [2, 3, 1, 3], "4": [2, 3, 2, 3], "5": [2, 3, 2, 2], "6": [2, 2, 3, 3], "7": [1, 2, 1, 1], "8": [3, 2, 2, 2], "9": [2, 2, 2, 2], "10": [1, 1, 1, 1]}, "B": {"1": [3, 3, 3, 3], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 3, 3], "7": [3, 1, 3, 2], "8": [3, 2, 3, 3], "9": [3, 3, 3, 3], "10": [3, 2, 3, 3]}}
```

### Reasons below 3 for our library

7 Correctness 1, clarity 2: the dates guide says a `Date` cannot carry the letter, while `na_tag()` and `missing_rank()` say `Date` and `POSIXct` columns keep it.
8 Correctness 2: the README promises numeric storage types survive a round trip; dtaparser discards them.
10 Correctness 2: the README promises letters survive merging without the qualifier that a plain join matches `.a` to `.b` unless the letter is a key.
Common totals A 20.25, B 26.00.

```json
{"A": {"1": [3, 3, 3, 3], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 3, 3], "7": [3, 3, 2, 3], "8": [3, 2, 3, 3], "9": [3, 3, 3, 3], "10": [3, 3, 3, 3]}, "B": {"1": [3, 3, 2, 3], "2": [3, 2, 2, 2], "3": [1, 3, 1, 1], "4": [2, 2, 1, 2], "5": [1, 3, 2, 2], "6": [1, 3, 2, 2], "7": [0, 0, 0, 0], "8": [3, 3, 2, 2], "9": [1, 3, 2, 2], "10": [1, 3, 1, 1]}}
```

### Reasons below 3 for our library

7 Completeness 2: the manual `Date` recipe leaves an out-of-range conversion unexplained.
8 Correctness 2: the writer docs say `type: "strL"` keeps strL for short values; the storage guide says a short text strL is written as a fixed-width string, unconditionally.
Common totals A 20.75, B 15.25.

```json
{"A": {"1": [3, 3, 1, 3], "2": [3, 2, 2, 3], "3": [1, 3, 1, 1], "4": [1, 3, 2, 2], "5": [1, 3, 1, 2], "6": [3, 1, 1, 3], "7": [2, 3, 1, 1], "8": [3, 2, 2, 3], "9": [2, 3, 2, 2], "10": [3, 2, 1, 3]}, "B": {"1": [3, 3, 3, 3], "2": [3, 2, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 2, 3, 3], "7": [3, 2, 3, 3], "8": [3, 3, 3, 3], "9": [3, 3, 3, 3], "10": [3, 3, 3, 3]}}
```

### Reasons below 3 for our library

2 Correctness 2: the dtaparser example shows `df$income` printing bare `NA`s, while labelled columns print `NA(d) [Don't know]`.
6 Correctness 2: the value-label guide says a factor cannot keep unlabelled codes; `factors = TRUE` keeps them as levels.
7 Correctness 2: the dates guide says a format prefix triggers conversion; the reference qualifies that for columns with value labels on nonmissing codes.
Common totals A 18.75, B 26.25.

```json
{"A": {"1": [3, 3, 2, 3], "2": [3, 2, 2, 3], "3": [2, 3, 1, 3], "4": [2, 3, 2, 3], "5": [2, 2, 2, 2], "6": [2, 2, 3, 3], "7": [1, 2, 1, 1], "8": [3, 2, 2, 3], "9": [2, 2, 2, 2], "10": [1, 1, 1, 1]}, "B": {"1": [3, 3, 3, 3], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 2, 3, 3], "7": [3, 2, 3, 3], "8": [3, 3, 3, 3], "9": [3, 3, 3, 3], "10": [3, 3, 3, 3]}}
```

### Reasons below 3 for our library

6 Correctness 2: the factor recipe passes `names(labels)[order(labels)]` as `levels`; two codes sharing a text would give duplicated levels, which R rejects.
7 Correctness 2: the dates guide says conversion follows the format prefix alone; the reference qualifies it for labelled columns.
Common totals A 20.25, B 26.50.

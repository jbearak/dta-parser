```json
{"A": {"1": [3, 3, 3, 3], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 3, 3, 3], "7": [3, 3, 3, 3], "8": [3, 3, 3, 3], "9": [3, 2, 3, 3], "10": [3, 3, 3, 3]}, "B": {"1": [3, 3, 2, 3], "2": [3, 2, 2, 2], "3": [1, 3, 1, 1], "4": [2, 2, 2, 2], "5": [2, 3, 2, 2], "6": [1, 3, 1, 2], "7": [0, 0, 0, 0], "8": [3, 3, 2, 2], "9": [1, 3, 2, 2], "10": [1, 3, 1, 1]}}
```

### Reasons below 3 for our library

9 Correctness 2: the copy recipe collects sets by walking the variables, so it drops a set no variable references; `valueLabelNames()` would include it.
Common totals A 20.75, B 15.50.

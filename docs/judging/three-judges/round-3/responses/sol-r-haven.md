```json
{"A": {"1": [3, 3, 1, 3], "2": [3, 3, 1, 3], "3": [1, 3, 1, 1], "4": [1, 3, 2, 1], "5": [1, 3, 1, 1], "6": [3, 1, 1, 2], "7": [2, 3, 1, 1], "8": [3, 2, 2, 2], "9": [1, 3, 1, 2], "10": [3, 2, 1, 3]}, "B": {"1": [3, 3, 3, 2], "2": [3, 3, 3, 3], "3": [3, 3, 3, 3], "4": [3, 3, 3, 3], "5": [3, 3, 3, 3], "6": [3, 2, 3, 3], "7": [3, 2, 3, 2], "8": [3, 3, 3, 3], "9": [3, 3, 3, 3], "10": [3, 3, 3, 3]}}
```

### Reasons below 3 for our library

1 Clarity: the dependency and version-mismatch prose says "Library B" for different packages (blinding artifact).
6 Correctness: the guide says a factor cannot keep codes without labels; dtaparser's `factors = TRUE` keeps them as text.
7 Correctness: the dates guide presents conversion as depending on the display format alone; the reference qualifies it for columns with value labels. Clarity: "Library B" names both R behaviours, and the datetime example leaves its result unstated.
Common totals A 17.25, B 26.00.

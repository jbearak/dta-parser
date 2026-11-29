```json
{"A": {"1": [3,3,3,2], "2": [3,3,3,3], "3": [3,3,3,3], "4": [3,3,3,3], "5": [3,3,3,3], "6": [3,3,3,3], "7": [3,2,2,2], "8": [3,2,3,2], "9": [2,3,3,3], "10": [3,3,3,3]},
 "B": {"1": [3,3,1,2], "2": [3,2,1,2], "3": [1,3,1,1], "4": [1,3,2,1], "5": [1,3,1,1], "6": [3,2,2,2], "7": [2,3,1,1], "8": [3,2,2,2], "9": [2,3,2,2], "10": [3,2,1,2]}}
```

### Library A (ours) reasons below 3

1. Clarity 2: the prose uses "Library A" for several R packages (a blinding artifact), so readers must infer which package to reinstall.
7. Correctness 2: the date guide says every format counts from 1960, while its own table gives `%ty` as the year itself. Completeness 2: no behaviour for unconvertible dates or times besides missing values. Clarity 2: manual and automatic conversion sit in different sections.
8. Correctness 2: the storage guide promises a fallback when a column no longer fits its type, while the writer reference says that case errors. Clarity 2: the reader must reconcile those and find the rule that widens an oversized plain R integer to double.
9. Findability 2: the round trip is inside "Write a file", with no heading for writing labels.

(Library B reasons: see the judge's thread. Common totals A 25.25, B 17.50.)

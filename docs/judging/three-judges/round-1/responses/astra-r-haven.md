```json
{"A": {"1": [3,3,3,3], "2": [3,3,3,3], "3": [3,3,3,3], "4": [3,3,3,3], "5": [3,3,3,3], "6": [3,3,3,3], "7": [3,2,2,2], "8": [3,2,3,3], "9": [2,3,3,3], "10": [3,3,3,3]},
 "B": {"1": [3,3,1,3], "2": [3,2,2,3], "3": [1,3,1,2], "4": [1,3,2,2], "5": [1,3,1,2], "6": [3,2,2,3], "7": [2,3,1,1], "8": [3,2,2,3], "9": [2,3,2,2], "10": [3,2,1,2]}}
```

### Library A (ours) reasons below 3

7. Correctness 2, clarity 2: the dates guide says R keeps every date as a number, while the plain-R reader converts `%td` to `Date` and `%tc` to `POSIXct` by default. Completeness 2: no outcome for a nonmissing value that cannot convert.
8. Correctness 2: the storage guide says the writer chooses another type when a value outgrows its storage type; the writer reference and troubleshooting say that a value exceeding an explicit `storage` attribute is an error.
9. Findability 2: the example that sets and checks variable and dataset labels sits under the broader "Write a file" heading.

(Library B reasons: see the judge's thread. Common totals A 25.75, B 19.50.)

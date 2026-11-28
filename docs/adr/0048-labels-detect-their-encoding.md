# Labels work out their own encoding; string values do so when asked

Amends ADR 0004. String values in files before release 118 are still
read as Windows-1252 by default, as haven reads them. Labels are not.

Survey files hold labels in more than one encoding, often in the same
file. In the 638 DHS `.dta` files we benchmark with (releases 111 to
114), about a third of the files with accented labels hold them in DOS
code page 850, which reads as `cant¢n`, `ni¤ez` and `s‚gou` in
Windows-1252. Others hold UTF-8 (`bodyâ€™s`), UTF-8 encoded twice or
three times, or a mix: one Peru 2012 label has Windows-1252 `físicas`
and code page 850 `ingenier¡a`. No single encoding reads them all, and a
user cannot know which to pass.

**`auto` decodes each word on its own.** A word is a run of bytes
between ASCII spaces and punctuation; no UTF-8 character contains
such a byte, so a split never cuts one. A word whose bytes are valid
UTF-8 is read as UTF-8: Windows-1252 text with accents is almost never
valid UTF-8. Then UTF-8 read as Windows-1252 or Latin-1 and encoded
again (`Ã©`) is undone, as many times as it was done. Any other word is
decoded as Windows-1252 and as code page 850, and each reading is
scored: letters next to letters count for it, symbols between letters
(`¢`, `¤`, `‚`), control and box-drawing characters against it, with
rules for quotation marks, no-break spaces and letter case that the
DHS labels showed were needed. Windows-1252 wins a tie.

On the DHS labels this changes about 2,000 labels and cuts the labels
that hold a misread character from 1,318 to 28; the 28 were garbled
before they were saved (UTF-8 lowercased byte by byte, or text whose
ASCII alone was lowercased). Words too short to tell apart can still
be misread: code page 850 `nø` for `n°` stays `nø`, a word starting
with code page 850 `á` reads as a no-break space, and a word whose own
bytes double-encode part of it beside correct UTF-8 (`“cafÃ©”`) is
left as it is, since repairing part of a word would also break correct
text such as `«ÉTÉ»`. A preview of a value read with `auto` keeps only
the ASCII start of the word it cuts, so it never reads that word
another way; a `!` or `?` past the cut can still decide a word before
it differently.

**Labels use `auto` by default; string values do not.** Labels are
few, cheap to score, and where the misreading shows. Data values are
many, and a guess made per value could read one code two ways in one
column, so they stay Windows-1252 unless the caller passes `auto`.
Labels are the data label, variable labels and value labels. Names,
display formats, the timestamp, notes and characteristics are read as
string values are.

**One option.** With no encoding given, labels are `auto` and values
Windows-1252. An encoding given applies to both, so `"windows-1252"`
gives back the old reading and `"auto"` extends detection to values.
From release 118 text is UTF-8, so a named encoding has no effect
there; `auto` (the default for labels) still reads invalid UTF-8 as
the single-byte encodings would rather than as U+FFFD, and undoes
double encoding.

This differs from haven, readstata13 and pandas, which read labels in
one encoding the caller chooses.

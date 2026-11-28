# Text encodings

From release 118 (Stata 14), every string in a `.dta` file is meant to
be UTF-8: names, labels, value labels, notes and data. dta-parser reads
it as UTF-8. Bytes that are not valid UTF-8 become U+FFFD (�) instead
of stopping the read, except in labels (below).

Before 118, a file stores one byte per character and does not say which
character set it used. Stata used the computer's code page, which for
English and Western European text was usually Windows-1252 or Latin-1,
its near twin. Files whose data passed through DOS programs often hold
DOS code page 850 instead, and files written by other tools may hold
UTF-8.

## Labels: worked out word by word

The data label, variable labels and value labels are read with
**`auto`** by default, in every release. It decodes each word on its
own, so one label can mix encodings:

- a word whose bytes are valid UTF-8 is read as UTF-8, and text that
  was encoded as UTF-8 twice or more (`cafÃ©`, `bodyâ€™s`) is undone;
- any other word is read as Windows-1252 or as DOS code page 850,
  whichever gives letters where letters belong: `cant¢n`, `ni¤ez` and
  `s‚gou` become `cantón`, `niñez` and `ségou`, while `atlántico` stays
  as it is.

A short word can still be misread when both readings look like text,
and Windows-1252 wins such a tie. Text that was already garbled before
it was saved stays garbled.

## String values: Windows-1252 unless you ask

String values in files before 118 are decoded as **Windows-1252 by
default**, as haven does. Names, display formats, notes and
characteristics are read the same way. Passing an encoding sets it for
labels and values alike:

| encoding | name to pass | use it when |
|---|---|---|
| auto | `"auto"` | string values hold accented text in more than one encoding, or in code page 850 |
| Windows-1252 | `"windows-1252"` | you want haven's reading of labels too |
| Latin-1 | `"latin1"` | you want byte-for-byte agreement with pandas, which assumes Latin-1 |
| UTF-8 | `"utf-8"` | the file was written by a tool that put UTF-8 into an old release |

Windows-1252 and Latin-1 differ only for bytes 0x80 to 0x9F: Windows-1252
maps them to curly quotes, dashes, `€` and a few letters; Latin-1 maps
them to control characters that almost never appear in real text.
From release 118, `"windows-1252"`, `"latin1"` and `"utf-8"` have no
effect (text is read as UTF-8, labels included), while `"auto"` also
applies to string values. Other code pages (Cyrillic, Greek, East
Asian) are not supported; read such a file with ReadStat-based tools,
which use iconv.

The option goes to the read call:

| language | option |
|---|---|
| R | `read_dta(path, encoding = "auto")` |
| TypeScript | `openDtaFile(path, { encoding: "auto" })` |

After reading, text is the language's ordinary string type (UTF-8 in R,
UTF-16 in JavaScript). Writing always produces
release 118, so every string goes back as UTF-8: an old file read and
written once is converted. In R, strings you write must be valid UTF-8;
`enc2utf8()` converts a string in the native encoding.

Which encodings were used for a file is in the metadata in TypeScript:
`reader.info.encoding` for names and values, `reader.info.labelEncoding`
for labels.

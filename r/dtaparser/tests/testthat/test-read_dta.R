# read_dta returns standard R types with R's rules. haven is the oracle
# for values (AGENTS.md); where dtaparser differs from haven on purpose,
# the test says so and checks dtaparser's rule on its own.

# x without attributes or class.
plain <- function(x) {
  x <- unclass(x)
  attributes(x) <- NULL
  x
}

test_that("read_dta matches haven on every fixture", {
  skip_if_not_installed("haven")
  for (path in fixtures()) {
    name <- basename(path)
    # haven 2.5.5 cannot read release 105 value labels at all.
    if (name == "readstat_105.dta") next
    ours <- read_dta(path, factors = TRUE, warn_extended_missing = FALSE)
    numbers <- read_dta(path)
    theirs <- haven::read_dta(path)
    expect_s3_class(ours, "tbl_df")
    expect_false(inherits(ours, "dibble"))
    expect_identical(names(ours), names(theirs), label = name)
    expect_identical(attr(ours, "label"), attr(theirs, "label", exact = TRUE), label = name)
    for (col in names(theirs)) {
      what <- paste(name, col)
      x <- ours[[col]]
      y <- theirs[[col]]
      format <- haven_format(y)
      expect_identical(attr(x, "label", exact = TRUE), attr(y, "label", exact = TRUE), label = what)
      # A kept display format is the file's, as haven reads it; factors
      # and strings keep none.
      kept <- attr(numbers[[col]], "format", exact = TRUE)
      if (!is.null(kept)) expect_identical(kept, format, label = what)
      if (is.factor(x) || is.character(x)) expect_null(attr(x, "format"), label = what)
      if (is.character(y)) {
        # haven 2.5.5 reads strLs in 119 files from other writers wrongly
        # (2.6.0 those of its own 119 files, as empty) and drops trailing
        # blanks from strN values.
        if (grepl("^(pandas|haven)_119", name) && col %in% c("strl", "big")) next
        expect_identical(sub(" +$", "", plain(x)), sub(" +$", "", plain(y)), label = what)
        next
      }
      # On purpose: haven leaves %-td and %-tc as numbers and reads %tC
      # as POSIXct (tested below).
      if (grepl("^%-|^%tC", format)) next
      # haven 2.5.5 reads these value labels as empty, so it gives
      # numbers where read_dta gives a factor.
      if (name %in% c("readstat_104.dta", "readstat_108.dta") && col == "b") next
      # On purpose: labels on missing values alone make no factor.
      if (inherits(y, "haven_labelled") && !any(!is.na(attr(y, "labels")))) {
        expect_identical(as.double(plain(x)), plain(y), label = what)
        expect_identical(attr(x, "labels", exact = TRUE), attr(y, "labels", exact = TRUE), label = what)
        next
      }
      if (inherits(y, "haven_labelled")) {
        # By default the column keeps haven's numbers and labels.
        n <- numbers[[col]]
        expect_equal(as.double(plain(n)), plain(y), label = what)
        expect_identical(haven::na_tag(as.double(plain(n))), haven::na_tag(plain(y)), label = what)
        expect_equal(attr(n, "labels", exact = TRUE), attr(y, "labels", exact = TRUE), label = what)
        # haven's levels for integers R prints differently as doubles
        # ("1e+05") differ on purpose (tested below).
        v <- plain(x)
        if (is.integer(v) && any(as.character(v) != as.character(as.double(v)), na.rm = TRUE)) next
        expect_s3_class(x, "factor")
        want <- haven::as_factor(haven::zap_missing(y), levels = "default")
        expect_identical(levels(x), levels(want), label = what)
        expect_identical(as.character(x), as.character(want), label = what)
        next
      }
      if (inherits(y, "Date") || inherits(y, "POSIXct")) {
        expect_identical(class(x), class(y), label = what)
        expect_equal(plain(x), plain(y), label = what)
        expect_identical(haven::na_tag(plain(x)), haven::na_tag(plain(y)), label = what)
        next
      }
      # .a to .z keep their letters, as in haven; integer columns
      # without them stay integers.
      expect_equal(as.double(plain(x)), plain(y), label = what)
      expect_identical(haven::na_tag(as.double(plain(x))), haven::na_tag(plain(y)), label = what)
    }
  }
})

test_that("byte, int and long are integers; float and double doubles", {
  path <- write_fixture(
    b = col(c(-127, 100, NA), "byte"),
    i = col(c(-32767, 32740, NA), "int"),
    l = col(c(-2147483647, 2147483620, NA), "long"),
    f = col(c(1.5, -2.25, NA), "float"),
    d = col(c(1e300, -0.1, NA), "double"),
    none = col(c(NA, NA, NA), "long")
  )
  x <- read_dta(path)
  expect_identical(x$b, c(-127L, 100L, NA))
  expect_identical(x$i, c(-32767L, 32740L, NA))
  expect_identical(x$l, c(-2147483647L, 2147483620L, NA))
  expect_identical(x$f, c(1.5, -2.25, NA))
  expect_identical(x$d, c(1e300, -0.1, NA))
  expect_identical(x$none, rep(NA_integer_, 3))
})

test_that("every missing value is NA, with R's rules, and .a to .z keep their letter", {
  skip_if_not_installed("haven")
  tagged <- c(1, 9, NA, haven::tagged_na("a"), haven::tagged_na("z"))
  path <- write_fixture(d = col(tagged, "double"), l = col(tagged, "long"), f = col(tagged, "float"),
                        td = col(tagged, "long", "%td"))
  x <- read_dta(path)
  for (name in c("d", "l", "f")) {
    expect_identical(is.na(x[[name]]), c(FALSE, FALSE, TRUE, TRUE, TRUE), label = name)
    expect_identical(x[[name]] > 5, c(FALSE, TRUE, NA, NA, NA), label = name)
    expect_identical(haven::na_tag(x[[name]]), c(NA, NA, NA, "a", "z"), label = name)
  }
  # A long column with .a to .z is read as doubles, to hold the letters.
  expect_type(x$l, "double")
  expect_identical(x$l, tagged)
  expect_s3_class(x$td, "Date")
  expect_identical(haven::na_tag(unclass(x$td)), c(NA, NA, NA, "a", "z"))
})

test_that("integer columns become doubles only where .a to .z are read", {
  skip_if_not_installed("haven")
  # Chunks are about 8 MiB of decoded values (9 bytes a row a column), so
  # the letter comes chunks after the first and the switch to doubles
  # copies the rows read before it.
  n <- 1e6
  late <- c(NA, seq_len(n - 2), haven::tagged_na("b"))
  path <- write_fixture(late = col(late, "long"), dot = col(rep(c(1, NA), n / 2), "byte"),
                        sys = col(c(seq_len(n - 1), NA) + 0, "long"))
  x <- read_dta(path)
  expect_type(x$late, "double")
  expect_identical(x$late, late)
  expect_identical(haven::na_tag(x$late[n]), "b")
  expect_type(x$dot, "integer")
  expect_type(x$sys, "integer")
  # The rows read decide: without the last row the column stays integer.
  expect_type(read_dta(path, n_max = n - 1)$late, "integer")
})

test_that("strings are character, packed, with \"\" as stored", {
  skip_if_not_installed("haven")
  path <- tempfile(fileext = ".dta")
  haven::write_dta(data.frame(s = c("a", "", "café")), path)
  x <- read_dta(path)$s
  expect_gte(state(x), 0)
  expect_identical(as.vector(x), c("a", "", "café"))
})

test_that("a tibble saved with saveRDS reads back without dtaparser", {
  skip_if_not_installed("haven")
  path <- tempfile(fileext = ".dta")
  haven::write_dta(data.frame(s = c("a", "b"), n = c(1, 2)), path)
  rds <- tempfile(fileext = ".rds")
  saveRDS(read_dta(path), rds)
  out <- fresh_r(sprintf(
    'x <- readRDS(%s); cat(x$s, "dtaparser" %%in%% loadedNamespaces(), sep = ",")', deparse(rds)
  ))
  expect_identical(out, "a,b,FALSE")
})

test_that("col_select, skip and n_max choose columns and rows", {
  path <- write_fixture(a = col(1:5, "long"), b = col(c(1.5, 2.5, 3.5, 4.5, 5.5), "double"))
  expect_named(read_dta(path, col_select = c("b", "a")), c("b", "a"))
  expect_named(read_dta(path, col_select = tidyselect::starts_with("b")), "b")
  wanted <- "b"
  expect_named(read_dta(path, col_select = wanted), "b")
  expect_identical(read_dta(path, skip = 1, n_max = 2)$a, 2:3)
  expect_identical(nrow(read_dta(path, skip = 9)), 0L)
  expect_error(read_dta(path, skip = -1), "skip")
  expect_error(read_dta(path, n_max = NA), "n_max")
  expect_error(read_dta(path, factors = NA), "factors")
  expect_error(read_dta(path, dates = "yes"), "dates")
})

test_that("a legacy file's text is read in the encoding given", {
  path <- file.path(fixture_dir, "haven_114.dta")
  skip_if_not(file.exists(path))
  text <- read_dta(path, col_select = "text")$text
  expect_type(text, "character")
  expect_identical(read_dta(path, col_select = "text", encoding = "windows-1252")$text, text)
  expect_error(read_dta(path, encoding = "nope"), "unknown encoding")
})

test_that("labels work out their encoding; string values do when asked", {
  path <- file.path(fixture_dir, "haven_114.dta")
  skip_if_not(file.exists(path))
  # The label of `count` as DOS code page 850 bytes for "niñez años".
  bytes <- readBin(path, "raw", file.size(path))
  old <- charToRaw("An integer")
  at <- which(vapply(seq_len(length(bytes) - length(old)), function(i) all(bytes[i:(i + length(old) - 1)] == old), TRUE))[1]
  bytes[at:(at + 9)] <- as.raw(c(0x6e, 0x69, 0xa4, 0x65, 0x7a, 0x20, 0x61, 0xa4, 0x6f, 0x73))
  patched <- tempfile(fileext = ".dta")
  writeBin(bytes, patched)
  expect_identical(read_meta(patched)$variables$label[4], "ni\u00f1ez a\u00f1os")
  expect_identical(read_meta(patched, encoding = "windows-1252")$variables$label[4], "ni\u00a4ez a\u00a4os")
  # haven puts UTF-8 into old releases.
  expect_identical(read_dta(path, col_select = "text")$text[2], "caf\u00c3\u00a9")
  expect_identical(read_dta(path, col_select = "text", encoding = "auto")$text[2], "caf\u00e9")
})

test_that("rows repeating strLs are coded by strL, not given a copy each", {
  # Each row got its own copy of its strL from the reader: rows
  # repeating one 1 MB value (a 1 MB file, from save_dta) took gigabytes,
  # and a column of many distinct values then gave its dictionary up and
  # kept every row's copy. Rows now take a strL met before by its id.
  # A column with a value past 2045 bytes is written as strL.
  saved_strl <- function(s) {
    path <- tempfile(fileext = ".dta")
    save_dta(data.frame(s = s), path)
    path
  }
  long <- strrep("z", 3000)
  s <- c(sprintf("v%06d", 1:70000), rep(c(long, "v000001"), 15000))
  x <- read_dta(saved_strl(s))$s
  expect_identical(x[seq_along(x)], s)
  expect_identical(.Call(dtaparser:::C_dta_packed_state, x)[[2]], 1)
  big <- strrep("b", 1e6)
  expect_identical(read_dta(saved_strl(rep(big, 50)))$s, rep(big, 50))
  # Two strL records of one text (as a writer storing one per row has
  # them) share a dictionary value: dtatools' tab() counts by it.
  long_a <- strrep("a", 3000)
  path <- saved_strl(c(long_a, strrep("b", 3000), "c", "d", long_a, "c"))
  raw <- readBin(path, "raw", file.size(path))
  patch <- function(raw, from, to) {
    at <- which(vapply(seq_len(length(raw) - length(from) + 1), function(i) all(raw[i - 1 + seq_along(from)] == from), NA))
    raw[at - 1 + seq_along(to)] <- to
    raw
  }
  raw <- patch(raw, charToRaw(strrep("b", 3000)), charToRaw(long_a))
  raw <- patch(raw, as.raw(c(0x82, 2, 0, 0, 0, 0x64, 0)), as.raw(c(0x82, 2, 0, 0, 0, 0x63, 0)))
  writeBin(raw, path)
  x <- read_dta(path)$s
  expect_identical(x[seq_along(x)], c(long_a, long_a, "c", "c", long_a, "c"))
  dict <- .Call(dtaparser:::C_dta_dictionary, x)
  expect_identical(dict[[1]], c(long_a, "c"))
  expect_identical(dict[[2]], c(0L, 0L, 1L, 1L, 0L, 1L))
})

test_that("a window of rows of strLs is that window of the whole", {
  # A window indexes the file's strLs only as far as its rows need
  # (ADR 0064); rows repeating a strL point back to an earlier one.
  n <- 3000
  data <- data.frame(
    a = ifelse(seq_len(n) %% 7 == 0, "", paste(seq_len(n), strrep("x", seq_len(n) %% 200))),
    n = seq_len(n) + 0,
    b = rep(c(strrep("p", 2100), "short", strrep("q", 90), "", strrep("r", 70)), length.out = n)
  )
  data$a[1] <- strrep("w", 2100)
  path <- tempfile(fileext = ".dta")
  save_dta(data, path)
  expect_identical(read_meta(path)$variables$storage[c(1, 3)], c("strL", "strL"))
  whole <- read_dta(path)
  for (w in list(c(0, 1), c(0, 100), c(1500, 700), c(10, n - 11), c(n - 1, 1), c(n - 50, 50))) {
    rows <- w[[1]] + seq_len(w[[2]])
    part <- read_dta(path, skip = w[[1]], n_max = w[[2]])
    expect_identical(part$a[seq_along(rows)], data$a[rows])
    expect_identical(part$b[seq_along(rows)], data$b[rows])
    expect_identical(part$n, whole$n[rows], ignore_attr = TRUE)
  }
})

test_that("a strL listed twice is an error once a read needs the file that far", {
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(s = c(strrep("a", 2100), "bb", "cc", "dd")), path)
  raw <- readBin(path, "raw", file.size(path))
  # The third record's observation becomes the first's.
  at <- grepRaw(as.raw(c(0x47, 0x53, 0x4f, 1, 0, 0, 0, 3)), raw, fixed = TRUE)
  raw[at + 7] <- as.raw(1)
  writeBin(raw, path)
  expect_identical(read_dta(path, n_max = 1)$s[1], strrep("a", 2100))
  expect_error(read_dta(path, skip = 1, n_max = 1), "two strLs")
  expect_error(read_dta(path), "two strLs")
})

test_that("a long of -2,147,483,648 is read as that number, not NA", {
  # Stata's longs stop at -2,147,483,647, but a file can hold the number
  # below, which is R's integer NA; haven reads it as the number, as
  # @jbearak/dta-parser does. The column becomes doubles.
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(x = c(-5L, 5L, NA)), path)
  raw <- readBin(path, "raw", file.size(path))
  at <- grepRaw("<data>", raw, fixed = TRUE) + 6
  expect_identical(raw[at + 0:3], as.raw(c(0xfb, 0xff, 0xff, 0xff)))
  raw[at + 0:3] <- as.raw(c(0, 0, 0, 0x80))
  writeBin(raw, path)
  x <- read_dta(path)$x
  expect_identical(x, c(-2147483648, 5, NA))
  if (requireNamespace("haven", quietly = TRUE)) {
    expect_identical(as.double(haven::read_dta(path)$x), x)
  }
  # As a factor's level too, not an NA level with a warning.
  save_dta(data.frame(x = with_labels(c(-5L, 5L), c(five = 5))), path)
  raw <- readBin(path, "raw", file.size(path))
  at <- grepRaw("<data>", raw, fixed = TRUE) + 6
  raw[at + 0:3] <- as.raw(c(0, 0, 0, 0x80))
  writeBin(raw, path)
  expect_no_warning(f <- read_dta(path, factors = TRUE)$x)
  expect_identical(as.character(f), c("-2147483648", "five"))
})

test_that("a binary strL is refused before rows repeating it are copied", {
  # Binary strLs come in full on every row: a 1 MB file whose 4,000 rows
  # point at one 1 MB binary strL took 4.3 GB before the error.
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(s = c(strrep("z", 3000), "a")), path)
  raw <- readBin(path, "raw", file.size(path))
  gso <- grepRaw("GSO", raw, fixed = TRUE)
  expect_identical(raw[gso + 15], as.raw(130))
  raw[gso + 15] <- as.raw(129)
  writeBin(raw, path)
  expect_error(read_dta(path), "s holds binary strLs")
})

test_that("2^31 rows or more are refused before they are read", {
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(), path)
  bytes <- readBin(path, "raw", file.size(path))
  at <- grepRaw("<N>", bytes) + 3
  bytes[at:(at + 7)] <- as.raw(c(0, 0, 0, 0x80, 0, 0, 0, 0))
  writeBin(bytes, path)
  expect_error(read_dta(path), "more than a data frame holds")
  expect_identical(nrow(read_dta(path, n_max = 5)), 5L)
})

test_that("col_select cannot rename columns", {
  path <- write_fixture(a = col(1:2, "long"), b = col(3:4, "long"))
  expect_error(read_dta(path, col_select = c(x = a, y = a)), "rename")
  expect_error(read_dta(path, col_select = c(x = a)), "rename")
  expect_named(read_dta(path, col_select = tidyselect::all_of(c(a = "a"))), "a")
})

test_that("encoding is one string", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  save_dta(data.frame(x = 1), p)
  expect_error(read_dta(p, encoding = c("utf-8", "garbage")), "encoding must be one string")
  expect_error(read_meta(p, encoding = c("utf-8", "utf-8")), "encoding must be one string")
  expect_identical(read_dta(p, encoding = "utf-8")$x, 1)
})

test_that("haven's release 119 strLs read as haven reads them, past row 65,536 too", {
  skip_if_not_installed("haven")
  # haven 2.5.5 splits a 119 cell 2 and 6, as in 118. With the first 255
  # rows empty, row 65,536's cell read 3 and 5 named row 256's strL.
  txt <- character(65536)
  txt[256] <- strrep("a", 2046)
  txt[65536] <- "b"
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  haven::write_dta(data.frame(txt = txt), p, version = 15)
  expected <- as.character(haven::read_dta(p)$txt)
  expect_identical(expected, txt)
  expect_identical(read_dta(p)$txt, expected)
  expect_identical(read_dta(p, skip = 65535)$txt, "b")
})

test_that("a file's variable name in an error shows control characters as escapes", {
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(s = c(strrep("z", 3000), "a")), path)
  raw <- readBin(path, "raw", file.size(path))
  gso <- grepRaw("GSO", raw, fixed = TRUE)
  raw[gso + 15] <- as.raw(129)
  raw[grepRaw("<varnames>", raw, fixed = TRUE) + 10] <- as.raw(0x1b)
  writeBin(raw, path)
  msg <- tryCatch(read_dta(path), error = conditionMessage)
  expect_match(msg, "\\u001b holds binary strLs", fixed = TRUE)
  expect_false(grepl("[\001-\037]", msg, useBytes = TRUE))
})

test_that("warnings and save_dta errors naming a file's column show control characters as escapes", {
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(x = with_labels(c(1, tagged_na("a")), c(one = 1))), path)
  raw <- readBin(path, "raw", file.size(path))
  raw[grepRaw("<varnames>", raw, fixed = TRUE) + 10] <- as.raw(0x1b)
  writeBin(raw, path)
  msg <- tryCatch(read_dta(path, factors = TRUE), warning = conditionMessage)
  expect_match(msg, "`\\u001b`", fixed = TRUE)
  expect_false(grepl("[\001-\037]", msg, useBytes = TRUE))
  d <- read_dta(path)
  d[[1]] <- structure(as.Date("2020-01-01") + 0:1, labels = c(a = 1))
  msg <- tryCatch(save_dta(d, tempfile(fileext = ".dta")), error = conditionMessage)
  expect_match(msg, "\\u001b has value labels", fixed = TRUE)
  expect_false(grepl("[\001-\037]", msg, useBytes = TRUE))
})

test_that("col_select refuses where(), which would see column positions", {
  p <- tempfile(fileext = ".dta")
  save_dta(data.frame(a = 1, b = "text"), p)
  expect_error(read_dta(p, col_select = tidyselect::where(is.numeric)), "[Pp]redicate")
  expect_error(read_dta(p, col_select = c(a, tidyselect::where(is.character))), "[Pp]redicate")
})

test_that("skip and n_max take whole numbers, as npm's start and count do", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  save_dta(data.frame(x = c(1, 2, 3)), p)
  expect_error(read_dta(p, skip = 0.9), "skip must be a whole number")
  expect_error(read_dta(p, n_max = 1.9), "n_max must be a whole number")
  expect_identical(read_dta(p, skip = 1, n_max = Inf)$x, c(2, 3))
  if (requireNamespace("dtatools", quietly = TRUE)) {
    expect_error(dtatools::read_dta(p, skip = 0.9), "skip must be a whole number")
  }
})

test_that("a data frame dropped after a read is collected, its last column too", {
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(s = sprintf("a string of row %06d", 1:50000)), path)
  invisible(nchar(read_dta(path)$s))
  vcells <- function() gc()[2, 1]
  before <- vcells()
  x <- read_dta(path)
  invisible(nchar(x$s))
  held <- vcells() - before
  expect_gt(held, 2e5)  # its text, the offsets and pointers to 50,000 strings
  x <- NULL
  expect_lt(vcells() - before, held / 10)
})

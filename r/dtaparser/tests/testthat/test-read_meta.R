# read_meta gives what the file says about itself. Files from dtaparser's
# writer are checked against what the test wrote; readstata13 is the
# oracle for storage types, formats and labels (AGENTS.md).

# readstata13's storage type codes as names (as in compat/expected.R).
rs13_type <- function(t, release) {
  if (release >= 117) {
    switch(as.character(t), `65530` = "byte", `65529` = "int", `65528` = "long",
           `65527` = "float", `65526` = "double", `32768` = "strL", paste0("str", t))
  } else {
    switch(as.character(t), `251` = "byte", `252` = "int", `253` = "long",
           `254` = "float", `255` = "double", paste0("str", t))
  }
}

test_that("read_meta gives each storage type, format and label", {
  long <- strrep("x", 3000)
  path <- write_fixture(
    b = col(1:2, "byte"), i = col(1:2, "int", "%8.0g"), l = col(1:2, "long", "%12.0g"),
    f = col(c(1.5, 2), "float"), d = col(c(1, 2), "double", "%10.0g"),
    s = col(c("abc", "a"), "", "%-9s"), sl = col(c(long, "a"), "", "%-9s"),
    yn = col(c(1, 0), "byte", "%8.0g", labels = c(No = 0, Yes = 1)),
    data_label = "Storage types"
  )
  on.exit(unlink(path))
  meta <- read_meta(path)
  expect_named(meta, c("release", "nobs", "label", "timestamp", "variables", "sort_order", "value_labels",
                       "notes", "characteristics"))
  expect_identical(meta$release, 118L)
  expect_identical(meta$nobs, 2)
  expect_identical(meta$label, "Storage types")
  expect_identical(meta$timestamp, "01 Jan 2026 00:00")
  v <- meta$variables
  expect_s3_class(v, "tbl_df")
  expect_identical(v$name, c("b", "i", "l", "f", "d", "s", "sl", "yn"))
  expect_identical(v$storage, c("byte", "int", "long", "float", "double", "str3", "strL", "byte"))
  expect_identical(v$format, c("%9.0g", "%8.0g", "%12.0g", "%9.0g", "%10.0g", "%-9s", "%-9s", "%8.0g"))
  expect_identical(v$label, rep("", 8))
  expect_identical(v$label_set, c(rep("", 7), "yn"))
  expect_identical(meta$value_labels, list(yn = c(No = 0, Yes = 1)))
  expect_identical(meta$sort_order, character())
  expect_identical(meta$notes, character())
  expect_identical(nrow(meta$characteristics), 0L)

  skip_if_not_installed("readstata13")
  r <- attributes(suppressWarnings(readstata13::read.dta13(path, convert.factors = FALSE)))
  expect_identical(v$storage, vapply(r$types, rs13_type, "", r$version))
})

test_that("read_meta gives the sort order by name, empty when unsorted", {
  cols <- list(id = col(1:3, "long"), wave = col(c(1L, 1L, 2L), "byte"), x = col(c(0.5, 1, 2), "double"))
  unsorted <- do.call(write_fixture, cols)
  one <- do.call(write_fixture, c(cols, list(sort_order = "id")))
  # Keys in an order other than the file's.
  two <- do.call(write_fixture, c(cols, list(sort_order = c("wave", "id"))))
  on.exit(unlink(c(unsorted, one, two)))
  expect_identical(read_meta(unsorted)$sort_order, character())
  expect_identical(read_meta(one)$sort_order, "id")
  expect_identical(read_meta(two)$sort_order, c("wave", "id"))
})

test_that("read_meta keeps value labels on .a to .z, notes and characteristics", {
  path <- write_fixture(x = col(c(1, tagged_na("d")), "double", labels = c(Yes = 1, tagged_na(c(DK = "d")))))
  on.exit(unlink(path))
  labels <- read_meta(path)$value_labels$x
  expect_identical(names(labels), c("Yes", "DK"))
  expect_identical(na_tag(labels), c(Yes = NA, DK = "d"))
  expect_identical(labels, val_labels(read_dta(path)$x))

  df <- data.frame(x = structure(1:2, label = "An x"))
  attr(df, "notes") <- c("first", "second")
  attr(df, "characteristics") <- data.frame(variable = c("_dta", "x"), name = c("source", "unit"),
                                            value = c("made up", "cm"))
  attr(df, "timestamp") <- ""
  path2 <- tempfile(fileext = ".dta")
  on.exit(unlink(path2), add = TRUE)
  save_dta(df, path2)
  meta <- read_meta(path2)
  expect_identical(meta$timestamp, "")
  expect_identical(meta$variables$label, "An x")
  expect_identical(meta$notes, c("first", "second"))
  expect_identical(meta$characteristics,
                   tibble::tibble(variable = c("_dta", "x"), name = c("source", "unit"), value = c("made up", "cm")))
})

test_that("read_meta matches readstata13 on every fixture", {
  skip_if_not_installed("readstata13")
  for (path in fixtures()) {
    name <- basename(path)
    meta <- read_meta(path)
    d <- suppressWarnings(readstata13::read.dta13(path, convert.factors = FALSE, missing.type = TRUE))
    r <- attributes(d)
    v <- meta$variables
    expect_identical(v$name, names(d), label = name)
    expect_identical(v$storage, vapply(r$types, rs13_type, "", r$version, USE.NAMES = FALSE), label = name)
    expect_identical(v$format, r$formats, label = name)
    expect_identical(v$label, r$var.labels, label = name)
    expect_identical(v$label_set, unname(r$val.labels), label = name)
    expect_identical(meta$release, r$version, label = name)
    expect_identical(meta$nobs, as.double(nrow(d)), label = name)
    expect_identical(meta$label, r$datalabel, label = name)
    expect_identical(read_meta(path)$sort_order, character(), label = name)
  }
})

test_that("read_meta's tibbles are what tibble::tibble() makes", {
  # read_meta() builds them with new_tibble(), which checks nothing:
  # tibble() stops on columns of unequal length, and gives the attributes
  # and their order to compare with.
  expect_made <- function(path) {
    meta <- read_meta(path)
    for (part in c("variables", "characteristics")) {
      made <- do.call(tibble::tibble, as.list(meta[[part]]))
      expect_true(identical(meta[[part]], made, attrib.as.set = FALSE), label = paste(basename(path), part))
    }
    invisible(meta)
  }
  saved <- function(df) {
    path <- tempfile(fileext = ".dta")
    save_dta(df, path)
    path
  }
  with_chars <- function(df, variable, name, value) {
    attr(df, "characteristics") <- data.frame(variable = variable, name = name, value = value)
    df
  }
  noted <- data.frame(x = 1)
  attr(noted, "notes") <- c("first", "second")
  labels <- stats::setNames(tagged_na(letters), paste("Reason", letters))
  paths <- c(
    none = saved(data.frame()),
    one = saved(data.frame(x = 1)),
    no_rows = saved(data.frame(x = numeric(), y = character())),
    notes_only = saved(noted),
    one_char = saved(with_chars(noted, "x", "unit", "cm")),
    chars = saved(with_chars(noted, c("_dta", "x", "x"), c("source", "unit", "note1"), c("made up", "", "kept"))),
    letters = write_fixture(x = col(tagged_na(letters), "double", labels = labels)),
    utf8 = saved(stats::setNames(data.frame(1, 2), c("\u00e9t\u00e9", "\u540d\u524d")))
  )
  on.exit(unlink(paths))
  metas <- lapply(paths, expect_made)
  shape <- function(part) vapply(metas, function(m) nrow(m[[part]]), 0L)
  expect_identical(shape("variables"), c(none = 0L, one = 1L, no_rows = 2L, notes_only = 1L, one_char = 1L,
                                         chars = 1L, letters = 1L, utf8 = 2L))
  expect_identical(shape("characteristics"), c(none = 0L, one = 0L, no_rows = 0L, notes_only = 0L, one_char = 1L,
                                               chars = 3L, letters = 0L, utf8 = 0L))
  expect_identical(na_tag(metas$letters$value_labels$x), stats::setNames(letters, names(labels)))
  expect_identical(metas$utf8$variables$name, c("\u00e9t\u00e9", "\u540d\u524d"))
  for (path in fixtures()) expect_made(path)
})

test_that("read_meta calls neither tibble() nor setNames()", {
  # They took 0.47 of the 0.50 ms a small file took, and a third of the
  # time on a file of 5,000 label sets.
  path <- write_fixture(x = col(c(0, 1), "byte", labels = c(No = 0, Yes = 1)))
  on.exit(unlink(path))
  calls <- 0
  count <- function(name, package) {
    suppressMessages(trace(name, function() calls <<- calls + 1, where = asNamespace(package), print = FALSE))
  }
  stop_counting <- function(name, package) suppressMessages(untrace(name, where = asNamespace(package)))
  count("tibble", "tibble")
  on.exit(stop_counting("tibble", "tibble"), add = TRUE)
  count("setNames", "stats")
  on.exit(stop_counting("setNames", "stats"), add = TRUE)
  tibble::tibble(x = stats::setNames(1, "a"))
  expect_identical(calls, 2)
  read_meta(path)
  expect_identical(calls, 2)
})

test_that("read_meta reads no rows and checks its file", {
  path <- write_fixture(x = col(seq_len(1e5), "long"))
  on.exit(unlink(path))
  expect_identical(read_meta(path)$nobs, 1e5)
  expect_error(read_meta(tempfile(fileext = ".dta")))
})

test_that("a row count past 2^53 is an error, not rounded", {
  # R counts rows in doubles: 2^53 + 1 read as 2^53.
  path <- tempfile(fileext = ".dta")
  save_dta(data.frame(), path)
  bytes <- readBin(path, "raw", file.size(path))
  at <- grepRaw("<N>", bytes, fixed = TRUE) + 3
  # Release 118 from save_dta is little-endian: 2^53 + 1 is 01 00 .. 00 20 00.
  bytes[at:(at + 7)] <- as.raw(c(1, 0, 0, 0, 0, 0, 0x20, 0))
  writeBin(bytes, path)
  expect_error(read_meta(path), "more than R can count")
  expect_error(read_dta(path), "more than R can count")
})

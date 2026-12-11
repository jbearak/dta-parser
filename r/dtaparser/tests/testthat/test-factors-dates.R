# Value labels become factors with factors = TRUE; date and datetime formats become Date and
# POSIXct. See read_dta's documentation for the rules.

test_that("labelled columns become factors in order of value", {
  skip_if_not_installed("haven")
  labels <- c(a = 1, b = 2, a = 3, "Don't know" = haven::tagged_na("d"))
  x <- c(3, 1, 2, 5, 100000, -100000, haven::tagged_na("d"), NA)
  path <- write_fixture(l = col(x, "long", labels = labels), d = col(c(1.5, 1, NA, 1, 1, 1, 1, 1), "double",
                                                                   labels = c(one = 1)))
  got <- read_dta(path, factors = TRUE, warn_extended_missing = FALSE)
  # Repeated texts share a level; labelled missing values are NA; an
  # unlabelled integer's level is as.character() of the integer, where
  # haven's as_factor() gives "1e+05" and "-1e+05".
  expect_identical(levels(got$l), c("-100000", "a", "b", "5", "100000"))
  expect_identical(as.character(got$l), c("a", "a", "b", "5", "100000", "-100000", NA, NA))
  expect_identical(levels(got$d), c("one", "1.5"))
})

test_that("labels on missing values alone make no factor", {
  skip_if_not_installed("haven")
  path <- write_fixture(x = col(c(2100, haven::tagged_na("d"), NA), "double",
                                labels = c("Don't know" = haven::tagged_na("d"))))
  x <- read_dta(path)$x
  expect_identical(as.vector(x), c(2100, haven::tagged_na("d"), NA))
  expect_identical(attr(x, "labels"), c("Don't know" = haven::tagged_na("d")))
  # A date column stays a date and drops them.
  path <- write_fixture(td = col(c(0, haven::tagged_na("d")), "long", "%td",
                                 labels = c("Don't know" = haven::tagged_na("d"))))
  td <- read_dta(path)$td
  expect_identical(class(td), "Date")
  expect_null(attr(td, "labels"))
  expect_identical(haven::na_tag(unclass(td)), c(NA, "d"))
})

test_that("factors warn once when they lose .a to .z", {
  skip_if_not_installed("haven")
  path <- write_fixture(
    l = col(c(1, haven::tagged_na("d")), "long", labels = c(a = 1, dk = haven::tagged_na("d"))),
    u = col(c(1, haven::tagged_na("a")), "byte", labels = c(a = 1)),
    dot = col(c(1, NA), "byte", labels = c(a = 1)),
    plain = col(c(1, haven::tagged_na("a")), "double")
  )
  expect_warning(x <- read_dta(path, factors = TRUE), "`l` and `u`.*factors = FALSE", class = "dtaparser_extended_missing")
  expect_identical(as.character(x$l), c("a", NA))
  expect_identical(haven::na_tag(x$plain), c(NA, "a"))
  expect_no_warning(read_dta(path, factors = TRUE, warn_extended_missing = FALSE))
  expect_no_warning(read_dta(path))
  expect_no_warning(read_dta(path, factors = TRUE, col_select = c("dot", "plain")))
  expect_error(read_dta(path, warn_extended_missing = NA), "warn_extended_missing")
})

test_that("factor levels come from the rows read", {
  path <- write_fixture(l = col(c(1, 7, 9), "byte", labels = c(one = 1)))
  expect_identical(levels(read_dta(path, factors = TRUE)$l), c("one", "7", "9"))
  expect_identical(levels(read_dta(path, factors = TRUE, n_max = 2)$l), c("one", "7"))
})

test_that("by default, labelled columns keep numbers, letters and every label", {
  skip_if_not_installed("haven")
  labels <- c(a = 1, b = 2, dk = haven::tagged_na("d"))
  path <- write_fixture(l = col(c(1, 2, haven::tagged_na("d")), "int", labels = labels),
                        i = col(c(1, 2, NA), "int", labels = labels))
  x <- read_dta(path)
  expect_identical(read_dta(path, factors = FALSE), x)
  expect_identical(as.vector(x$l), c(1, 2, haven::tagged_na("d")))
  expect_identical(attr(x$l, "labels"), labels)
  expect_identical(as.vector(x$i), c(1L, 2L, NA))
  expect_identical(attr(x$i, "labels"), labels)
})

test_that("date formats give Date and datetime formats POSIXct in UTC", {
  days <- c(0, 21915, NA)
  ms <- c(0, 1500, NA)
  path <- write_fixture(
    td = col(days, "long", "%td"),
    d = col(days, "long", "%d"),
    dlong = col(days, "int", "%dDlY"),
    left = col(days, "double", "%-td"),
    custom = col(days, "long", "%tdDD/NN/CCYY"),
    tc = col(ms, "double", "%tc"),
    lefttc = col(ms, "double", "%-tc"),
    tC = col(ms, "double", "%tC"),
    tw = col(c(1, 2, NA), "int", "%tw"),
    labelled = col(c(0, 1, NA), "long", "%td", labels = c(start = 0))
  )
  x <- read_dta(path)
  want <- as.Date(c("1960-01-01", "2020-01-01", NA))
  for (name in c("td", "d", "dlong", "left", "custom")) {
    expect_identical(structure(x[[name]], format = NULL), want, label = name)
    expect_type(unclass(x[[name]]), "double")
  }
  # A date format other than plain %td is kept for save_dta.
  expect_null(attr(x$td, "format"))
  expect_identical(vapply(x[c("d", "dlong", "left", "custom")], attr, "", "format"),
                   c(d = "%d", dlong = "%dDlY", left = "%-td", custom = "%tdDD/NN/CCYY"))
  want <- as.POSIXct(c("1960-01-01 00:00:00", "1960-01-01 00:00:01.5", NA), tz = "UTC")
  for (name in c("tc", "lefttc")) {
    expect_s3_class(x[[name]], "POSIXct")
    expect_identical(attr(x[[name]], "tzone"), "UTC")
    expect_equal(as.double(x[[name]]), as.double(want), label = name)
  }
  # %tC counts leap seconds; it and the other %t formats stay numbers.
  expect_identical(x$tC, structure(ms, format = "%tC"))
  expect_identical(x$tw, structure(c(1L, 2L, NA), format = "%tw"))
  # Value labels on a non-missing value outrank the date format.
  expect_identical(as.vector(x$labelled), c(0L, 1L, NA))
  expect_identical(attr(x$labelled, "labels"), c(start = 0))
  expect_s3_class(read_dta(path, factors = TRUE)$labelled, "factor")
  expect_identical(read_dta(path, dates = FALSE)$td, structure(c(0L, 21915L, NA), format = "%td"))
})

test_that("haven agrees on Date and POSIXct values", {
  skip_if_not_installed("haven")
  df <- data.frame(d = as.Date(c("2020-01-02", NA)),
                   t = as.POSIXct(c("2020-01-02 03:04:05.25", NA), tz = "UTC"))
  path <- tempfile(fileext = ".dta")
  haven::write_dta(df, path)
  ours <- read_dta(path)
  theirs <- haven::read_dta(path)
  expect_identical(class(ours$d), class(theirs$d))
  expect_identical(unclass(ours$d), as.vector(unclass(theirs$d)))
  expect_identical(class(ours$t), class(theirs$t))
  expect_identical(attr(ours$t, "tzone"), attr(theirs$t, "tzone"))
  expect_equal(as.double(ours$t), as.double(theirs$t))
})

test_that("a code labelled twice takes its first label as a factor too", {
  # The writer refuses such a set, so the code 77 is made 1 in the file.
  path <- write_fixture(x = col(c(1, 2), "long", labels = c(Yes = 1, No = 77, Two = 2)))
  bytes <- readBin(path, "raw", file.size(path))
  lbl <- grepRaw("<lbl>", bytes, fixed = TRUE)
  at <- lbl - 1 + grepRaw(as.raw(c(77, 0, 0, 0)), bytes[lbl:length(bytes)], fixed = TRUE)
  bytes[at] <- as.raw(1)
  writeBin(bytes, path)
  expect_identical(as.character(read_dta(path, factors = TRUE)$x), c("Yes", "Two"))
  expect_identical(val_label(read_dta(path)$x), c("Yes", "Two"))
})

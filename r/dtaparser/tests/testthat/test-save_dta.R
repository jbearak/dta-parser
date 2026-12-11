# save_dta writes what read_dta returns, so read_dta(save_dta(read_dta(f)))
# gives the same tibble: dates, labelled columns and .a to .z included
# (ADR 0031). haven, independent of us, reads the dates back too.

saved <- function(data) {
  path <- tempfile(fileext = ".dta")
  save_dta(data, path)
  path
}

storage_of <- function(path) {
  meta <- .Call(dtaparser:::C_dta_meta, path, NULL)
  stats::setNames(meta$storage, meta$names)
}

formats_of <- function(path) {
  meta <- .Call(dtaparser:::C_dta_meta, path, NULL)
  stats::setNames(meta$formats, meta$names)
}

# A file with a date, a datetime, labelled integer and double columns
# holding .a to .z, plain numbers, a logical-like byte and a string.
source_file <- function() {
  ms <- function(s) (s + 3653 * 86400) * 1000
  write_fixture(
    id = col(c(1, 2, 3, 4), "long"),
    born = col(c(0, -3653, NA, 23000), "long", "%td"),
    seen = col(c(ms(0), ms(1.7e9), NA, ms(-86400)), "double", "%tc"),
    smoker = col(c(1, 0, tagged_na("d"), NA), "byte",
                 labels = c(No = 0, Yes = 1, tagged_na(c("Don't know" = "d")))),
    income = col(c(2100.5, tagged_na("r"), 0, NA), "double",
                 labels = c(None = 0, tagged_na(c(Refused = "r")))),
    weight = col(c(1.25, tagged_na("a"), NA, 3), "double"),
    name = col(c("Ana", "", "Zoë", "Bo"), "str", "%9s")
  )
}

test_that("save_dta writes read_dta's tibble so that it reads back the same", {
  original <- read_dta(source_file())
  attr(original, "label") <- "People"
  attr(original, "notes") <- c("first", "second")
  expect_s3_class(original$born, "Date")
  expect_s3_class(original$seen, "POSIXct")
  expect_s3_class(original$smoker, "dtaparser_labelled")
  path <- saved(original)
  again <- read_dta(path)
  expect_identical(again, original)
  expect_identical(na_tag(again$income), c(NA, "r", NA, NA))
  expect_identical(val_label(again$smoker), c("Yes", "No", "Don't know", NA))
  expect_identical(attr(again, "label"), "People")
  expect_identical(attr(again, "notes"), c("first", "second"))
  # read_dta does not keep storage types: the byte column is a double
  # now, as it holds .d, and is written as one. Dates are long,
  # datetimes double.
  expect_identical(unname(storage_of(path)[c("id", "smoker", "born", "seen")]), c("long", "double", "long", "double"))
  expect_identical(unname(formats_of(path)[c("born", "seen")]), c("%td", "%tc"))
})

test_that("haven reads the dates and labels save_dta wrote", {
  skip_if_not_installed("haven")
  d <- tibble::tibble(
    born = as.Date(c("1960-01-01", "1950-01-01", NA, "2023-12-31")),
    seen = as.POSIXct(c("2024-05-06 07:08:09", NA), tz = "UTC")[c(1, 2, 2, 1)],
    smoker = with_labels(c(1L, 0L, NA, 1L), c(No = 0, Yes = 1))
  )
  h <- haven::read_dta(saved(d))
  expect_s3_class(h$born, "Date")
  expect_identical(as.numeric(h$born), as.numeric(d$born))
  expect_equal(as.numeric(h$seen), as.numeric(d$seen))
  expect_identical(attr(h$smoker, "labels"), c(No = 0, Yes = 1))
  expect_identical(as.vector(unclass(h$smoker)), c(1, 0, NA, 1))
})

test_that("a Date is long when every day is whole, double otherwise, and keeps a format", {
  whole <- as.Date(c("2024-01-01", NA))
  part <- structure(c(19723.5, 1), class = "Date")
  formatted <- structure(as.Date(c("2024-01-01", "2024-01-02")), format = "%tdCCYY-NN-DD")
  path <- saved(tibble::tibble(whole = whole, part = part, f = formatted))
  expect_identical(unname(storage_of(path)), c("long", "double", "long"))
  expect_identical(unname(formats_of(path)), c("%td", "%td", "%tdCCYY-NN-DD"))
  back <- read_dta(path)
  expect_identical(back$whole, whole)
  expect_identical(as.numeric(back$part), as.numeric(part))
})

test_that("a POSIXct in another time zone is written as its UTC clock time", {
  t <- as.POSIXct("2024-05-06 07:08:09", tz = "America/New_York")
  back <- read_dta(saved(tibble::tibble(t = t)))$t
  expect_identical(attr(back, "tzone"), "UTC")
  expect_equal(as.numeric(back), as.numeric(t))
})

test_that("a factor is written as codes 1 to k labelled with its levels", {
  path <- write_fixture(region = col(c(3, 7, 3, NA), "byte", labels = c(North = 3, South = 7, East = 9)))
  f <- read_dta(path, factors = TRUE)
  expect_identical(levels(f$region), c("North", "South", "East"))
  path2 <- saved(f)
  expect_identical(unname(storage_of(path2)), "long")
  # The file's codes were 3 and 7; a factor no longer has them.
  codes <- .Call(dtaparser:::C_dta_read, path2, 0L, 0, Inf, NULL, 0L)[[1]]
  expect_identical(as.integer(codes), c(1L, 2L, 1L, NA))
  expect_identical(attr(codes, "labels"), c(North = 1, South = 2, East = 3))
  # Marked as a factor (plan 0020), it reads back as one either way.
  expect_identical(read_dta(path2), f)
  expect_identical(read_dta(path2, factors = TRUE), f)
})

test_that("a factor keeps its variable label and a given label set", {
  x <- structure(factor(c("b", "a")), label = "Letters", label_set = "abc")
  y <- structure(factor(c("a", "b")), label_set = "abc")
  path <- saved(tibble::tibble(x = x, y = y))
  meta <- .Call(dtaparser:::C_dta_meta, path, NULL)
  expect_identical(meta$label_sets, c("abc", "abc"))
  expect_identical(var_label(read_dta(path)$x), "Letters")
})

test_that("columns sharing a label set must agree, and other classes are errors", {
  a <- with_labels(1, c(Yes = 1))
  b <- with_labels(1, c(No = 1))
  attr(a, "label_set") <- attr(b, "label_set") <- "yn"
  expect_error(saved(tibble::tibble(a = a, b = b)), "label set \"yn\" have different labels")
  expect_error(saved(data.frame(t = I(as.POSIXlt("2024-01-01", tz = "UTC")))), "cannot write t, a column of class")
  expect_error(saved(data.frame(d = as.difftime(1, units = "days"))), "cannot write d, a column of class difftime")
  expect_error(saved(list(x = 1)), "is.data.frame")
})

test_that("an integer column past what a long holds is written as double, exactly", {
  big <- c(1L, 2147483647L, NA, -2147483647L)
  path <- saved(data.frame(big = big, ok = c(1L, 2147483620L, NA, -2147483647L)))
  expect_equal(unname(storage_of(path)), c("double", "long"))
  back <- read_dta(path)
  expect_identical(back$big, c(1, 2147483647, NA, -2147483647))
  expect_identical(back$ok, c(1L, 2147483620L, NA, -2147483647L))
  # A storage attribute is still honoured, so the value is an error.
  attr(big, "storage") <- "long"
  expect_error(saved(data.frame(big = I(big))), "2147483647 does not fit storage type long")
})

test_that("a column named with a word Stata reserves is written, with one warning", {
  expect_warning(path <- saved(data.frame(long = 1, `if` = 2, str10 = 3, ok = 4, check.names = FALSE)),
                 "save_dta: \"long\", \"if\", \"str10\" are words Stata reserves; rename them")
  expect_identical(names(read_dta(path)), c("long", "if", "str10", "ok"))
  expect_warning(saved(data.frame(`_N` = 1, check.names = FALSE)), "\"_N\" is a word Stata reserves; rename it")
  expect_no_warning(saved(data.frame(longer = 1, string = "a", str = 2, Long = 3)))
})

test_that("metadata attributes are written as given", {
  d <- tibble::tibble(a = 1, b = "x")
  attr(d, "timestamp") <- "01 Feb 2026 03:04"
  attr(d, "sort_order") <- c("a", "gone", "b")
  attr(d, "characteristics") <- data.frame(variable = c("a", "gone", "_dta"), name = c("k", "k", "k"),
                                           value = c("1", "2", "3"))
  path <- saved(d)
  meta <- .Call(dtaparser:::C_dta_meta, path, NULL)
  expect_identical(meta$timestamp, "01 Feb 2026 03:04")
  expect_identical(meta$names[meta$sort_order], "a")
  expect_setequal(paste(meta$characteristics$variable, meta$characteristics$value), c("a 1", "_dta 3"))
})

test_that("a display format other than the default is kept and written back", {
  path <- write_fixture(
    plain = col(c(1, 2), "byte"),
    n = col(c(1, 2), "long", "%12.0g"),
    left = col(c(1.5, 2), "double", "%-10.0g"),
    money = col(c(2100.5, NA), "double", "%9.2f"),
    count = col(c(3, 4), "int", "%5.0fc"),
    born = col(c(0, 23000), "long", "%tdCCYY-NN-DD"),
    day = col(c(0, 1), "long", "%td"),
    smoker = col(c(1, tagged_na("d")), "byte", "%3.0f", labels = c(Yes = 1, tagged_na(c(DK = "d")))),
    name = col(c("a", "b"), "str", "%-9s")
  )
  d <- read_dta(path)
  # Defaults leave plain vectors; strings and %td dates have no attribute.
  expect_identical(d$plain, c(1L, 2L))
  expect_identical(d$n, c(1L, 2L))
  expect_identical(d$left, c(1.5, 2))
  expect_null(attr(d$day, "format"))
  expect_null(attr(d$name, "format"))
  expect_identical(attr(d$money, "format"), "%9.2f")
  expect_identical(attr(d$count, "format"), "%5.0fc")
  expect_identical(attr(d$born, "format"), "%tdCCYY-NN-DD")
  expect_s3_class(d$born, "Date")
  expect_identical(attr(d$smoker, "format"), "%3.0f")
  expect_null(attr(read_dta(path, factors = TRUE, warn_extended_missing = FALSE)$smoker, "format"))
  back <- saved(d)
  expect_identical(unname(formats_of(back)[c("money", "count", "born", "day", "smoker")]),
                   c("%9.2f", "%5.0fc", "%tdCCYY-NN-DD", "%td", "%3.0f"))
  expect_identical(read_dta(back), d)
  # dates = FALSE: a %td column is a number whose format is kept.
  expect_identical(attr(read_dta(path, dates = FALSE)$day, "format"), "%td")
})

test_that("a labelled column keeps its format through vctrs and dplyr; a plain one loses it there", {
  skip_if_not_installed("dplyr")
  x <- with_labels(structure(c(1, 0), format = "%3.0f"), c(No = 0, Yes = 1))
  expect_identical(attr(x, "format"), "%3.0f")
  expect_identical(attr(vctrs::vec_c(x, x), "format"), "%3.0f")
  expect_identical(attr(dplyr::if_else(x == 1, x, 9), "format"), "%3.0f")
  expect_identical(attr(dplyr::bind_rows(tibble::tibble(x = x), tibble::tibble(x = 1))$x, "format"), "%3.0f")
  expect_identical(attr(with_labels(x, c(No = 0)), "format"), "%3.0f")
  expect_identical(attr(x[2], "format"), "%3.0f")
  d <- tibble::tibble(y = structure(c(1.5, 2), format = "%9.2f"))
  expect_identical(attr(dplyr::filter(d, y > 1.6)$y, "format"), "%9.2f")
  expect_identical(attr(dplyr::arrange(d, y)$y, "format"), "%9.2f")
  expect_identical(attr(d$y * 2, "format"), "%9.2f")
  expect_null(attr(dplyr::if_else(d$y > 1, d$y, 0), "format"))
  expect_null(attr(d$y[2], "format"))
})

test_that("a failed save_dta leaves the file that was there, and nothing beside it", {
  # The file was created (so emptied) before the writer checked the data,
  # and removed when the check failed.
  dir <- tempfile("dta-")
  dir.create(dir)
  path <- file.path(dir, "x.dta")
  writeLines("precious", path)
  x <- structure(1, labels = stats::setNames(1, strrep("a", 33000)))
  expect_error(save_dta(data.frame(x = x), path), "longer than 32000")
  expect_identical(readLines(path), "precious")
  expect_identical(list.files(dir, all.files = TRUE, no.. = TRUE), "x.dta")
  save_dta(data.frame(x = 7), path)
  expect_identical(read_dta(path)$x, 7)
  expect_identical(list.files(dir, all.files = TRUE, no.. = TRUE), "x.dta")
})

test_that("save_dta follows a link, keeps permissions, writes devices and locked directories in place", {
  skip_on_os("windows")
  dir <- tempfile("dta-")
  dir.create(dir)
  target <- file.path(dir, "target.dta")
  writeLines("old", target)
  Sys.chmod(target, "640", use_umask = FALSE)
  link <- file.path(dir, "link.dta")
  file.symlink("target.dta", link)
  save_dta(data.frame(x = 3), link)
  expect_identical(Sys.readlink(link), "target.dta")
  expect_identical(read_dta(target)$x, 3)
  expect_identical(format(file.mode(target)), "640")
  sub <- file.path(dir, "sub.dta")
  dir.create(sub)
  expect_error(save_dta(data.frame(x = 1), sub), "is a directory")
  # A device is written to, not replaced.
  save_dta(data.frame(x = 1), "/dev/null")
  # A file in a directory that takes no new files is written in place,
  # once its data passes the checks.
  locked <- tempfile("dta-")
  dir.create(locked)
  path <- file.path(locked, "x.dta")
  writeLines("precious", path)
  Sys.chmod(locked, "555", use_umask = FALSE)
  on.exit(Sys.chmod(locked, "755", use_umask = FALSE))
  x <- structure(1, labels = stats::setNames(1, strrep("a", 33000)))
  expect_error(save_dta(data.frame(x = x), path), "longer than 32000")
  expect_identical(readLines(path), "precious")
  save_dta(data.frame(x = 5), path)
  expect_identical(read_dta(path)$x, 5)
  expect_identical(list.files(locked, all.files = TRUE, no.. = TRUE), "x.dta")
})

test_that("two columns of one name are an error; names differing in case are not", {
  # read_dta and other readers find a variable by name, so the second
  # would be read as the first.
  df <- data.frame(a = 1, a = 2, check.names = FALSE)
  expect_error(save_dta(df, tempfile(fileext = ".dta")), "two variables are named a")
  back <- read_dta(saved(data.frame(a = 1, A = 2)))
  expect_identical(c(back$a, back$A), c(1, 2))
})

test_that("strings marked latin1 are written as the text they hold", {
  # "Ã©" in latin1 is the bytes c3 a9, which are UTF-8 for
  # "é": taken as UTF-8, it was written as "é".
  x <- rawToChar(as.raw(c(0xc3, 0xa9)))
  Encoding(x) <- "latin1"
  y <- rawToChar(as.raw(c(0x63, 0x61, 0x66, 0xe9)))
  Encoding(y) <- "latin1"
  back <- read_dta(saved(data.frame(x = x, y = y)))
  expect_identical(back$x, "Ã©")
  expect_identical(back$y, "café")
  # A column read_dta packed stays packed when written.
  s <- read_dta(saved(data.frame(s = c("a", "b", "a"))))$s
  save_dta(data.frame(s = s), tempfile(fileext = ".dta"))
  expect_gte(state(s), 0)
})

test_that("columns save_dta cannot write as they are are errors, not wrong numbers", {
  path <- tempfile(fileext = ".dta")
  # bit64's integer64 holds the integers' bits in a double vector: 1:3
  # were written as 4.9e-324 and the like.
  i64 <- structure(c(1, 2, 3) * 0, class = "integer64")
  expect_error(save_dta(data.frame(id = i64), path), "integer64")
  # A matrix column was written as one column of all its cells.
  df <- data.frame(id = 1:2)
  df$m <- matrix(1:4, nrow = 2)
  expect_error(save_dta(df, path), "m, a column of 2 dimensions")
  # A name that is not UTF-8 (marked "bytes") is an error, not "".
  df <- data.frame(a = 1)
  name <- rawToChar(as.raw(0xff))
  Encoding(name) <- "bytes"
  names(df) <- name
  expect_error(save_dta(df, path), "is not UTF-8")
})

test_that("a data frame of no columns keeps its rows", {
  # The row count came from the first column, so 0 here.
  back <- read_dta(saved(data.frame(row.names = 1:3)))
  expect_identical(dim(back), c(3L, 0L))
  # A data frame class whose dim() says nothing is an error, not a crash.
  registerS3method("dim", "dtaparser_test_nodim", function(x) NULL)
  odd <- structure(data.frame(a = 1), class = c("dtaparser_test_nodim", "data.frame"))
  expect_error(save_dta(odd, tempfile(fileext = ".dta")), "row count")
})

test_that("columns sharing a label set must agree on .a to .z too", {
  # identical() takes every NA as one, so .b silently replaced .a.
  a <- with_labels(c(1, NA), c(no = tagged_na("a")))
  b <- with_labels(c(1, NA), c(no = tagged_na("b")))
  attr(a, "label_set") <- "s"
  attr(b, "label_set") <- "s"
  expect_error(save_dta(data.frame(a = a, b = b), tempfile(fileext = ".dta")), "have different labels")
  attr(b, "labels") <- attr(a, "labels")
  back <- read_dta(saved(data.frame(a = a, b = b)))
  expect_identical(na_tag(val_labels(back$b)), c(no = "a"))
})

test_that("a label set named in latin1 stays attached to its column", {
  # The set was written under its UTF-8 name and the column named it
  # in latin1, which the writer took as "": the column lost its labels.
  x <- with_labels(c(1, 2), c(one = 1))
  name <- rawToChar(as.raw(0xe9))
  Encoding(name) <- "latin1"
  attr(x, "label_set") <- name
  back <- read_dta(saved(data.frame(x = x)))
  expect_identical(val_labels(back$x), c(one = 1))
})

test_that("a POSIXct keeps its milliseconds", {
  # Dividing before taking 1960 off lost them to the size of the number:
  # 0.001 s after 1970 came back as 0.00099998712539672852.
  t <- as.POSIXct(c(0.001, 1.5, -0.25, 1700000000.123), origin = "1970-01-01", tz = "UTC")
  expect_identical(unclass(read_dta(saved(data.frame(t = t)))$t), unclass(t))
})

test_that("a factor with NA as a level is refused", {
  # The level was written with a label of NA and came back as "".
  f <- factor(c("A", NA), exclude = NULL)
  expect_error(save_dta(data.frame(f = f), tempfile(fileext = ".dta")), "NA as a level")
})

test_that("labels under an empty set name, or with an NA text, are refused", {
  # The column was written without its labels, or the label as "".
  x <- structure(c(1, 2), labels = c(Yes = 1, No = 2), label_set = "")
  d <- data.frame(x = 1:2)
  d$x <- x
  expect_error(save_dta(d, tempfile(fileext = ".dta")), "not a set name")
  y <- structure(c(1, 2), labels = stats::setNames(c(1, 2), c("Yes", NA)))
  d$x <- y
  expect_error(save_dta(d, tempfile(fileext = ".dta")), "is NA")
})

test_that("a path that is not UTF-8 names its own file, not the one its lossy text would", {
  skip_on_os("windows")
  dir <- tempfile()
  dir.create(dir)
  other <- file.path(dir, "a\ufffd.dta")
  save_dta(data.frame(x = 1), other)
  before <- readBin(other, "raw", file.size(other))
  bad <- file.path(dir, rawToChar(as.raw(c(0x61, 0xe9, 0x2e, 0x64, 0x74, 0x61))))
  # The file system may refuse the name; it must not write "a\ufffd.dta".
  try(save_dta(data.frame(x = 2), bad), silent = TRUE)
  expect_identical(readBin(other, "raw", file.size(other)), before)
})

test_that("in the C locale, a path's bytes are not converted to UTF-8 text", {
  skip_on_os("windows")
  dir <- tempfile()
  dir.create(dir)
  # R's UTF-8 text for the byte e9 in the C locale is "<e9>".
  out <- fresh_r(c(
    'invisible(Sys.setlocale("LC_ALL", "C"))',
    sprintf('setwd("%s")', dir),
    'bad <- rawToChar(as.raw(c(0x61, 0xe9, 0x2e, 0x64, 0x74, 0x61)))',
    'try(dtaparser::save_dta(data.frame(x = 2), bad), silent = TRUE)',
    'try(dtaparser::read_meta(bad), silent = TRUE)',
    # A path marked UTF-8 that the locale cannot spell is refused, not
    # written as "a<U+00E9>.dta".
    'dtaparser::save_dta(data.frame(x = 1), "a<U+00E9>.dta")',
    'before <- readBin("a<U+00E9>.dta", "raw", 1e4)',
    'marked <- rawToChar(as.raw(c(0x61, 0xc3, 0xa9, 0x2e, 0x64, 0x74, 0x61)))',
    'Encoding(marked) <- "UTF-8"',
    'r <- try(dtaparser::save_dta(data.frame(x = 2), marked), silent = TRUE)',
    'cat(if (inherits(r, "try-error")) "refused" else "written", "\\n")',
    'cat(if (identical(readBin("a<U+00E9>.dta", "raw", 1e4), before)) "kept" else "replaced", "\\n")',
    'cat("done\\n")'
  ))
  expect_true("done" %in% out)
  expect_false(file.exists(file.path(dir, "a<e9>.dta")))
  expect_true(any(grepl("refused", out)))
  expect_true(any(grepl("kept", out)))
})

test_that("factors of one label set share their levels", {
  # Each column got its own copy, costing columns times labels.
  f <- factor(c("a", "b", "a"), levels = c("a", "b", "c"))
  attr(f, "label_set") <- "s"
  back <- read_dta(saved(data.frame(f1 = f, f2 = rev(f), f3 = f)))
  attr(f, "label_set") <- NULL
  expect_identical(back$f2, rev(f))
  expect_identical(.Internal(address(levels(back$f1))), .Internal(address(levels(back$f3))))
})

test_that("NA or several texts in the metadata are refused, not written as \"\" or cut to one", {
  path <- tempfile(fileext = ".dta")
  refused <- function(df) expect_error(save_dta(df, path), "save_dta")
  df <- data.frame(x = 1)
  attr(df, "label") <- NA_character_; refused(df)
  attr(df, "label") <- c("one", "two"); refused(df)
  df <- data.frame(x = 1)
  attr(df, "timestamp") <- c("01 Jan 2020 00:00", "02 Jan 2020 00:00"); refused(df)
  df <- data.frame(x = 1)
  attr(df, "notes") <- c("n1", NA); refused(df)
  df <- data.frame(x = 1)
  attr(df$x, "label") <- NA_character_; refused(df)
  df <- data.frame(x = 1)
  attr(df, "characteristics") <- data.frame(variable = "x", name = "c", value = NA_character_)
  refused(df)
  attr(df, "characteristics") <- data.frame(variable = NA_character_, name = "c", value = "v")
  refused(df)
  attr(df, "characteristics") <- data.frame(variable = "x", name = "c", value = addNA(factor(NA_character_)))
  refused(df)
  expect_false(file.exists(path))
})

test_that("value labels on strings, dates and date-times are refused, not dropped", {
  path <- tempfile(fileext = ".dta")
  df <- data.frame(s = c("Y", "N"))
  attr(df$s, "labels") <- c(Yes = "Y", No = "N")
  expect_error(save_dta(df, path), "value labels")
  df <- data.frame(d = as.Date("2020-01-01"))
  attr(df$d, "labels") <- c(start = 0)
  expect_error(save_dta(df, path), "value labels")
  expect_false(file.exists(path))
})

test_that("a sort order the rows no longer follow is written only as far as they do", {
  path <- tempfile(fileext = ".dta")
  sorted_by <- function(df) {
    attr(df, "sort_order") <- c("id", "s")
    save_dta(df, path)
    read_meta(path)$sort_order
  }
  df <- data.frame(id = c(1, 1, 2, NA), s = c("a", "b", "a", "a"))
  expect_identical(sorted_by(df), c("id", "s"))
  expect_identical(sorted_by(df[c(2, 1, 3, 4), ]), "id")
  expect_identical(sorted_by(df[4:1, ]), character())
  # .a sorts after .
  df$id <- c(1, 2, NA, tagged_na("a"))
  expect_identical(sorted_by(df[c(1, 2, 4, 3), ]), character())
})

test_that("columns sharing a label set share it again when read and written back", {
  df <- data.frame(a = c(0, 1), b = c(1, 0), c = c(1, 1))
  for (n in c("a", "b")) {
    df[[n]] <- with_labels(df[[n]], c(No = 0, Yes = 1))
    attr(df[[n]], "label_set") <- "yesno"
  }
  df$c <- with_labels(df$c, c(One = 1))
  first <- tempfile(fileext = ".dta")
  second <- tempfile(fileext = ".dta")
  save_dta(df, first)
  back <- read_dta(first)
  expect_identical(attr(back$a, "label_set"), "yesno")
  # A set named after its column needs no attribute.
  expect_null(attr(back$c, "label_set"))
  save_dta(back, second)
  expect_identical(read_meta(second)$variables$label_set, c("yesno", "yesno", "c"))
})

test_that("labels that are not numbers are refused", {
  path <- tempfile(fileext = ".dta")
  df <- data.frame(v = c(1, 2))
  attr(df$v, "labels") <- stats::setNames(factor(c("10", "20")), c("ten", "twenty"))
  expect_error(save_dta(df, path), "numbers")
  attr(df$v, "labels") <- c(ten = "10")
  expect_error(save_dta(df, path), "numbers")
  expect_false(file.exists(path))
})

test_that("notes are note1, note2, ... of any length; note01 stays a characteristic", {
  path <- tempfile(fileext = ".dta")
  df <- data.frame(x = 1)
  attr(df, "notes") <- "first"
  attr(df, "characteristics") <- data.frame(variable = "_dta", name = c("zote4294967296", "zote01"), value = c("long", "zero-one"))
  save_dta(df, path)
  # save_dta makes notes of its own, so rename the characteristics in the file.
  bytes <- readBin(path, "raw", file.size(path))
  for (name in c("note4294967296", "note01")) {
    from <- charToRaw(paste0("z", substring(name, 2)))
    at <- which(vapply(seq_len(length(bytes) - length(from) + 1), function(i) identical(bytes[i:(i + length(from) - 1)], from), NA))
    bytes[at:(at + length(from) - 1)] <- charToRaw(name)
  }
  writeBin(bytes, path)
  meta <- read_meta(path)
  expect_identical(meta$notes, c("first", "long"))
  expect_identical(meta$characteristics$name, "note01")
  back <- read_dta(path)
  expect_identical(attr(back, "notes"), c("first", "long"))
})

test_that("a format that is not one string is refused, not written as none", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  d <- data.frame(x = structure(as.Date("1970-01-01"), format = NA_character_))
  expect_error(save_dta(d, p), "format must be one string")
  d <- data.frame(x = structure(1, format = c("%9.0g", "%9.1f")))
  expect_error(save_dta(d, p), "format must be one string")
})

test_that("two paths are refused, not one written and both returned", {
  d <- tempfile()
  dir.create(d)
  on.exit(unlink(d, recursive = TRUE))
  paths <- file.path(d, c("a.dta", "b.dta"))
  expect_error(save_dta(data.frame(x = 1), paths), "file must be one string")
  expect_identical(list.files(d), character())
  save_dta(data.frame(x = 1), paths[[1]])
  expect_error(read_dta(paths[c(1, 1)]), "file must be one string")
})

test_that("an empty label set saves", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  save_dta(data.frame(x = with_labels(1:2, numeric())), p)
  expect_identical(as.numeric(read_dta(p)$x), c(1, 2))
  # It printed "replacement has length zero".
  expect_identical(val_label(read_dta(p)$x), c(NA_character_, NA_character_))
  expect_output(print(read_dta(p)$x))
})

test_that("a value label set with no name labels no column", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  save_dta(data.frame(x = c(1, 2), y = with_labels(c(1, 2), c(One = 1))), p)
  bytes <- readBin(p, "raw", file.size(p))
  # Release 118: <lbl>, the table's length (4), then its name, y.
  at <- grepRaw("<lbl>", bytes, fixed = TRUE) + 5 + 4
  expect_identical(bytes[at], charToRaw("y"))
  bytes[at] <- as.raw(0)
  writeBin(bytes, p)
  expect_null(attr(read_dta(p)$x, "labels"))
  expect_length(read_meta(p)$value_labels, 0)
})

test_that("labels without names are an error, not an empty set", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  expect_error(save_dta(data.frame(x = structure(1:2, labels = 1:2)), p), "named by their text")
})

test_that("a date with an empty format is still a date", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  d <- as.Date("1970-01-02")
  t <- as.POSIXct("1970-01-01 00:00:01", tz = "UTC")
  save_dta(data.frame(d = structure(d, format = c(f = "")), t = structure(t, format = "")), p)
  back <- read_dta(p)
  expect_identical(as.Date(back$d), d)
  expect_equal(as.numeric(back$t), as.numeric(t))
  expect_s3_class(back$t, "POSIXct")
})

test_that("columns sharing a set given in another order save", {
  p <- tempfile(fileext = ".dta")
  on.exit(unlink(p))
  a <- structure(c(1, 2), labels = c(A = 1, B = 2), label_set = "L")
  b <- structure(c(2, 1), labels = c(B = 2, A = 1), label_set = "L")
  save_dta(data.frame(a = a, b = b), p)
  expect_identical(read_meta(p)$value_labels$L, c(A = 1, B = 2))
  b <- structure(c(2, 1), labels = c(B = 2, C = 1), label_set = "L")
  expect_error(save_dta(data.frame(a = a, b = b), p), "different labels")
})

test_that("a %tc time read and saved again keeps its millisecond", {
  set.seed(9)
  ms <- c(47183743997, -47183743997, 0, 1, -1, round(runif(2000, -4e12, 4e12)))
  p <- tempfile(fileext = ".dta")
  q <- tempfile(fileext = ".dta")
  save_dta(data.frame(t = structure(ms, format = "%tc")), p)
  save_dta(read_dta(p), q)
  expect_identical(read_dta(q, dates = FALSE)$t, read_dta(p, dates = FALSE)$t)
  expect_identical(as.double(read_dta(q, dates = FALSE)$t), ms)
  # A time between milliseconds is written as it is.
  save_dta(data.frame(t = as.POSIXct(c(0.0005, 1.0004), origin = "1970-01-01", tz = "UTC")), p)
  expect_false(any(as.double(read_dta(p, dates = FALSE)$t) %% 1 == 0))
})

test_that("a column named after a set another column names with other labels gets a set of its own", {
  p <- tempfile(fileext = ".dta")
  x <- with_labels(c(1, 2), c(Yes = 1, No = 2))
  y <- structure(with_labels(c(1, 1), c(Yes = 1)), label_set = "x")
  save_dta(data.frame(x = x, y = y), p)
  back <- read_dta(p)
  expect_identical(attr(back$x, "labels"), c(Yes = 1, No = 2))
  expect_identical(attr(back$y, "labels"), c(Yes = 1))
  expect_identical(read_meta(p)$variables$label_set, c("x_2", "x"))
  # The same labels share the set.
  save_dta(data.frame(x = with_labels(c(1, 1), c(Yes = 1)), y = y), p)
  expect_identical(read_meta(p)$variables$label_set, c("x", "x"))
})

test_that("a Date or POSIXct with another unit's format is refused, not written in the wrong unit", {
  # Days under %tc read back as milliseconds: 1970-01-02 as 3.654 s past 1960.
  p <- tempfile(fileext = ".dta")
  d <- data.frame(x = as.Date("1970-01-02"))
  for (bad in c("%tc", "%tm", "%9.0g")) {
    attr(d$x, "format") <- bad
    expect_error(save_dta(d, p), "is not a %td format", label = bad)
  }
  for (good in c("%td", "%tdCCYY-NN-DD", "%-td", "%dD_m_Y")) {
    attr(d$x, "format") <- good
    save_dta(d, p)
    got <- read_dta(p)$x
    expect_s3_class(got, "Date")
    expect_identical(as.double(got), 1, label = good)
  }
  t <- data.frame(x = as.POSIXct("1970-01-02", tz = "UTC"))
  attr(t$x, "format") <- "%td"
  expect_error(save_dta(t, p), "is not a %tc format")
  attr(t$x, "format") <- "%tcCCYY"
  save_dta(t, p)
  expect_equal(as.double(read_dta(p)$x), 86400)
})

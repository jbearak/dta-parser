# Stata's semantics for dta_num vectors, and where they hold.

x <- dta_num(c(1, NA, .d, .a, 5), labels = c(One = 1, `Don't know` = .d), label = "X")

test_that("comparisons follow Stata and never return NA", {
  expect_identical(x == NA, c(FALSE, TRUE, FALSE, FALSE, FALSE))
  expect_identical(x == .d, c(FALSE, FALSE, TRUE, FALSE, FALSE))
  expect_identical(x != 1, c(FALSE, TRUE, TRUE, TRUE, TRUE))
  # Missing values are above every number; . < .a < .d.
  expect_identical(x > 4, c(FALSE, TRUE, TRUE, TRUE, TRUE))
  expect_identical(x < .a, c(TRUE, TRUE, FALSE, FALSE, TRUE))
  expect_identical(.a < .b & NA < .a, TRUE)
  expect_identical(x == c(1, NA, .d, .a, 5), rep(TRUE, 5))
  expect_identical(x == TRUE, c(TRUE, FALSE, FALSE, FALSE, FALSE))
})

test_that("arithmetic gives new dta_num values, every code as . (test-stata-math.R)", {
  expect_identical(numbers(x + 1), c(2, NA, NA, NA, 6))
  expect_s3_class(x * 2, "dta_num")
})

test_that("subsetting, c, rep, unique and %in% keep codes and attributes", {
  y <- x[c(3, 4, 3)]
  expect_s3_class(y, "dta_num")
  expect_identical(attr(y, "label"), "X")
  expect_identical(is_tagged_missing(y, "d"), c(TRUE, FALSE, TRUE))
  expect_identical(as.character(unique(c(x, x))), c("1", ".", ".d", ".a", "5"))
  expect_identical(as.character(rep(x[3], 2)), c(".d", ".d"))
  expect_identical(x %in% c(.d, 5), c(FALSE, FALSE, TRUE, FALSE, TRUE))
  expect_identical(x %in% NA, c(FALSE, TRUE, FALSE, FALSE, FALSE))
  expect_identical(as.character(sort(x)), c("1", "5", ".", ".a", ".d"))
  expect_identical(x[[3]] == .d, TRUE)
})

test_that("plain doubles with codes (c(NA, .i)) work with dtatools functions", {
  plain <- c(NA, .i)
  expect_false(inherits(plain, "dta_num"))
  expect_identical(is_missing(plain), c(TRUE, TRUE))
  expect_identical(is_tagged_missing(plain, "i"), c(FALSE, TRUE))
  expect_true(dta_setequal(c(.i, NA), plain))
  expect_identical(names(tab(plain, missing = TRUE)), c(".", ".i"))
})

test_that("c() takes recursive and use.names as arguments, not values", {
  y <- c(dta_num(c(a = 1)), b = 2, use.names = FALSE)
  expect_identical(as.vector(unclass(y)), c(1, 2))
  expect_null(names(y))
  expect_identical(length(c(dta_num(1), 2, recursive = TRUE)), 2L)
})

test_that("matching keeps codes apart when both sides are dta_num", {
  x <- dta_num(c(NA, .a, 1))
  expect_identical(x %in% c(.a, 1), c(FALSE, TRUE, TRUE))
  expect_identical(c(.a, 1) %in% x, c(TRUE, TRUE))
})

test_that("an empty dta_num formats and prints", {
  expect_identical(format(dta_num()), character())
  expect_silent(capture.output(print(dta_num())))
})

test_that("printing shows the codes", {
  expect_identical(format(x)[3], ".d")
  expect_output(print(x), "\\.d")
  expect_identical(as.character(dta_num(c(100000, 1.5, -2))), c("100000", "1.5", "-2"))
})

test_that("a print cut off at max.print shows what printing format(x) shows", {
  # The last value alone decides the width, the decimals, or 1e+05 against 100000.
  columns <- list(
    codes = c(rep(c(0, 1, .a, NA), 5), 98),
    decimals = c(rep(c(1, 2, .r), 7), 1 / 3),
    negative = c(1:20, -1000),
    fixed = c(rep(c(1e5, 2e5, .z), 7), 123456),
    scientific = c(rep(1e10, 20), 1e-10),
    zeros = c(rep(c(0, -0), 10), 0.5),
    missing = c(rep(c(NA, .b), 10), .c)
  )
  for (v in columns) for (named in c(FALSE, TRUE)) for (digits in c(7, 3)) for (scipen in c(0, -9, 999)) {
    x <- dta_num(v)
    if (named) names(x) <- rep(c("a", "a longer name", NA), length.out = length(x))
    for (most in c(1, 2, 7, length(x) + (-2:1))) {
      old <- options(max.print = most, digits = digits, scipen = scipen)
      expect_identical(capture.output(print(x)), capture.output(print(format(x), quote = FALSE)))
      options(old)
    }
  }
})

test_that("a print cut off at max.print keeps the decimal mark, and R's line on what it omitted", {
  old <- options(max.print = 3, OutDec = ",", width = 80)
  on.exit(options(old))
  x <- dta_num(c(1, .d, 3, 4, 2.25), labels = c(One = 1), label = "Score")
  out <- capture.output(print(x))
  expect_identical(out[1:2], c("<Score>", "[1] 1,00 .d   3,00"))
  expect_identical(out[3], utils::tail(capture.output(print(1:5)), 1))
  expect_identical(out[4:5], c("", "Labels:"))
})

test_that("a print cut off at max.print uses a subclass's own format()", {
  old <- options(max.print = 2)
  on.exit(options(old))
  registerS3method("format", "dta_starred", function(x, ...) paste0("*", as.character(x)))
  x <- structure(dta_num(c(1, 2, .a, 4)), class = c("dta_starred", "dta_num"))
  expect_identical(capture.output(print(x))[1], "[1] *1 *2")
})

test_that("more decimals than formatC() takes print without a warning", {
  old <- options(max.print = 3, scipen = 999)
  on.exit(options(old))
  x <- dta_num(c(1, .d, 3, 4, 1e-60))
  expect_no_warning(out <- capture.output(print(x)))
  expect_identical(out, capture.output(print(format(x), quote = FALSE)))
})

test_that("print() makes text only for the values it shows", {
  old <- options(max.print = 10)
  on.exit(options(old))
  sizes <- integer()
  codes <- dta_codes
  local_mocked_bindings(dta_codes = function(x) {
    sizes <<- c(sizes, length(x))
    codes(x)
  })
  capture.output(print(dta_num(rep(c(1, 2.5, .a), 1000), labels = c(One = 1))))
  expect_lte(max(sizes), 11)
})

test_that("is_missing treats an empty string as missing, as Stata does", {
  expect_identical(is_missing(c("a", "", NA)), c(FALSE, TRUE, FALSE))
  expect_identical(is_missing(c(1L, NA)), c(FALSE, TRUE))
})

test_that("a tibble shows each labelled value with its label, as haven's labelled columns do", {
  old <- options(width = 80, cli.num_colors = 1)
  on.exit(options(old), add = TRUE)
  d <- dibble(x = dta_num(c(1, 0, .r, NA, 1.5), labels = c(No = 0, Yes = 1, Refused = .r)),
              y = dta_num(c(1, 2, 3, .a, NA)))
  out <- capture.output(print(d))
  expect_match(out[3], "<dta\\+lbl> +<dta>")
  expect_match(out[4], "^1 1.0 \\[Yes\\] ")
  expect_match(out[5], "^2 0.0 \\[No\\] ")
  expect_match(out[6], "^3  .r \\[Refused\\] ")
  expect_match(out[7], "^4   \\. +\\.a")
  expect_match(out[8], "^5 1.5 +\\.")
  # A column without labels shows only its values.
  expect_identical(vctrs::vec_ptype_abbr(d$y), "dta")
  expect_false(any(grepl("[", substring(out[4:8], 18), fixed = TRUE)))
})

test_that("print() lists a dta_num's labels after its values", {
  x <- dta_num(c(1, .r), labels = c(Refused = .r, Yes = 1), label = "Wants")
  out <- capture.output(print(x))
  expect_identical(out[1], "<Wants>")
  labels <- out[(which(out == "Labels:") + 1):length(out)]
  expect_length(labels, 3)
  expect_match(labels[1], "value +label")
  expect_match(labels[2], "1 +Yes")
  expect_match(labels[3], "\\.r +Refused")
  expect_false(any(grepl("Labels:", capture.output(print(dta_num(1))))))
})

test_that("labels that are not numbers are refused", {
  expect_error(dta_num(c(10, 20), labels = stats::setNames(factor(c("10", "20")), c("ten", "twenty"))), "numbers")
  expect_error(dta_num(1, labels = c(one = "1")), "numbers")
  expect_error(dta_num(1, labels = c(day = as.Date("1970-01-02"))), "numbers")
  expect_identical(attr(dta_num(1, labels = c(.d, 1) |> stats::setNames(c("dk", "one"))), "labels")[["one"]], 1)
  expect_identical(attr(dta_num(1, labels = c(one = 1L)), "labels"), c(one = 1))
})

test_that("printing shows control characters in labels as escapes", {
  y <- dta_num(c(1, 2), labels = c(`Yes\033[2J` = 1, `café \\ ok` = 2), label = "Age\033]0;t\007")
  out <- paste(capture.output(print(y), print(tibble::tibble(y = y))), collapse = " ")
  expect_false(grepl("[\001-\037]", out, useBytes = TRUE))
  expect_match(out, "<Age\\u001b]0;t\\u0007>", fixed = TRUE)
  expect_match(out, "Yes\\u001b[2J", fixed = TRUE)
  expect_match(out, "café \\ ok", fixed = TRUE)
})

test_that("duplicated() and unique() take fromLast and incomparables", {
  x <- dta_num(c(1, 2, 1))
  expect_identical(duplicated(x, fromLast = TRUE), c(TRUE, FALSE, FALSE))
  expect_identical(as.numeric(unique(x, fromLast = TRUE)), c(2, 1))
  expect_identical(duplicated(x, incomparables = 1), c(FALSE, FALSE, FALSE))
})

test_that("combining dta_nums keeps storage that holds both and merges their labels", {
  x <- dta_num(1, storage = "float", labels = c(Yes = 1))
  y <- dta_num(c(2, 16777217), storage = "double", labels = c(No = 2))
  for (b in list(c(x, y), vctrs::vec_c(x, y), dplyr::bind_rows(dibble(x = x), dibble(x = y))$x)) {
    expect_identical(attr(b, "storage"), "double")
    expect_identical(val_label(b), c("Yes", "No", NA))
  }
  expect_identical(attr(c(dta_num(1, storage = "float"), dta_num(2, storage = "long")), "storage"), "double")
  expect_identical(attr(c(dta_num(1, storage = "byte"), dta_num(2, storage = "int")), "storage"), "int")
  p <- tempfile(fileext = ".dta")
  save_dta(dplyr::bind_rows(dibble(x = x), dibble(x = y)), p)
  expect_identical(as.double(unclass(read_dta(p)$x)), c(1, 2, 16777217))
  no <- dta_num(2, labels = c(No = 1))
  expect_error(c(x, no), "cannot combine labels: 1 is \"Yes\" in one and \"No\" in the other")
  expect_error(dplyr::bind_rows(dibble(x = x), dibble(x = no)), "cannot combine labels")
  expect_identical(val_label(c(x, dta_num(1, labels = c(Yes = 1)))), c("Yes", "Yes"))
})

test_that("c() refuses a factor, a Date, a list or text beside a dta_num", {
  expect_error(c(dta_num(7), factor("42")), "cannot combine a dta_num with factor")
  expect_error(c(dta_num(7), Sys.Date()), "cannot combine a dta_num with Date")
  expect_error(c(dta_num(7), list(2, 3)), "cannot combine a dta_num with list")
  expect_error(c(dta_num(7), list(2, 3), recursive = TRUE), "cannot combine a dta_num with list")
  expect_error(c(dta_num(7), "a"), "cannot combine a dta_num with character")
  expect_identical(as.double(unclass(c(dta_num(7), 1L, TRUE, NULL, NA))), c(7, 1, 1, NA))
})

test_that("plain numbers combined with a dta_num widen its storage so the result saves", {
  b <- dta_num(1, storage = "byte")
  expect_identical(attr(c(b, 1e6), "storage"), "long")
  expect_identical(attr(c(b, 2), "storage"), "byte")
  expect_identical(attr(c(b, 0.5), "storage"), "double")
  expect_identical(attr(c(b, NA), "storage"), "byte")
  expect_identical(attr(vctrs::vec_c(b, 1e6), "storage"), "double")
  expect_identical(attr(vctrs::vec_c(b, 2147483621L), "storage"), "double")
  f <- dta_num(1, storage = "float")
  expect_identical(attr(c(f, 16777217), "storage"), "double")
  expect_identical(attr(c(f, NA), "storage"), "float")
  q <- tempfile(fileext = ".dta")
  save_dta(dibble(x = c(f, 16777217), y = vctrs::vec_c(b, 2147483621L)), q)
  expect_identical(as.double(unclass(read_dta(q)$x)), c(1, 16777217))
  expect_identical(attr(vctrs::vec_c(b, NA), "storage"), "byte")
  p <- tempfile(fileext = ".dta")
  expect_no_error(save_dta(dibble(x = c(b, 1e6), y = vctrs::vec_c(b, 1e6)), p))
})

test_that("a combined column whose labels grew leaves the shared set name behind", {
  yes <- dta_num(1, labels = c(Yes = 1))
  attr(yes, "label_set") <- "yn"
  no <- dta_num(2, labels = c(No = 2))
  attr(no, "label_set") <- "yn"
  d1 <- dibble(x = yes, y = yes)
  d2 <- dibble(x = no, y = yes)
  both <- dplyr::bind_rows(d1, d2)
  expect_null(attr(both$x, "label_set"))
  expect_identical(attr(both$y, "label_set"), "yn")
  expect_no_error(save_dta(both, tempfile(fileext = ".dta")))
  expect_identical(attr(c(yes, yes), "label_set"), "yn")
})

test_that("rows_update() refuses a code the two columns label differently", {
  a <- dibble(id = 1L, x = dta_num(1, labels = c(Yes = 1)))
  b <- dibble(id = 1L, x = dta_num(1, labels = c(No = 1)))
  expect_error(dplyr::rows_update(a, b, by = "id"), "cannot combine labels")
  b$x <- dta_num(1, labels = c(Yes = 1))
  expect_identical(val_label(dplyr::rows_update(a, b, by = "id")$x), "Yes")
  # .a and .b swapped: identical() alone takes every NA as the same.
  a <- dibble(id = 1L, x = dta_num(.a, labels = c(Yes = .a, No = .b)))
  b <- dibble(id = 1L, x = dta_num(.a, labels = c(Yes = .b, No = .a)))
  expect_error(dplyr::rows_update(a, b, by = "id"), "cannot combine labels")
})

test_that("assigning a factor, a Date or text into a dta_num is refused, not stored as its codes", {
  y <- dta_num(c(12, 13))
  expect_error(y[1] <- factor("99"), "convert it to numbers first")
  expect_error(y[[1]] <- as.Date("2020-01-01"), "convert it to numbers first")
  expect_error(y[1] <- "a", "convert it to numbers first")
  expect_error(y[1] <- dta_num(1, labels = c(No = 1)), NA)
  expect_error(y[1] <- structure(2, labels = "a"), NA)
  z <- dta_num(c(1, 2), labels = c(Yes = 1))
  expect_error(z[2] <- dta_num(1, labels = c(No = 1)), "cannot combine labels")
  y[2] <- 7L
  expect_identical(as.numeric(y), c(2, 7))
})

test_that("vctrs takes `.` as missing but `.a` to `.z` as values", {
  expect_identical(as.character(dplyr::coalesce(dta_num(c(NA, .a, 2)), 7)), c("7", ".a", "2"))
  expect_identical(vctrs::vec_detect_missing(dta_num(c(1, NA, .a))), c(FALSE, TRUE, FALSE))
})

test_that("a text NA compares as `.`, as NA does", {
  y <- dta_num(c(1, NA, .a))
  expect_identical(y == NA_character_, y == NA)
})

test_that("rows_update() refuses a value its column cannot hold or label", {
  # 16777217 in a float column was saved as 16777216.
  a <- dibble(id = 1L, x = dta_num(1, storage = "float"))
  b <- dibble(id = 1L, x = dta_num(16777217))
  expect_error(dplyr::rows_update(a, b, by = "id"), "float column cannot hold 16777217")
  expect_error(dplyr::rows_update(a, dibble(id = 1L, x = 16777217), by = "id"), "float column")
  expect_error(dplyr::rows_update(a, dibble(id = 1L, x = 2^127), by = "id"), "float column")
  expect_error(dplyr::rows_update(a, dibble(id = 1L, x = -Inf), by = "id"), "float column")
  expect_identical(as.double(dplyr::rows_update(a, dibble(id = 1L, x = 0.5), by = "id")$x), 0.5)
  # No on 2 was dropped: the row read 2 with no label.
  a <- dibble(id = 1L, x = dta_num(1, labels = c(Yes = 1)))
  b <- dibble(id = 1L, x = dta_num(2, labels = c(No = 2)))
  expect_error(dplyr::rows_update(a, b, by = "id"), "is labelled \"No\" here but not")
  # A label on a code no row holds is no loss.
  b <- dibble(id = 1L, x = dta_num(1, labels = c(Yes = 1, No = 2)))
  expect_identical(val_label(dplyr::rows_update(a, b, by = "id")$x), "Yes")
})

# Combining columns: the C shortcuts in front of the vctrs methods, and
# what they leave to the R code.

test_that("combining columns of one type makes no copy of them", {
  x <- dta_num(rep(c(1, 0), 500), labels = c(No = 0, Yes = 1, dk = .d), label = "Wants", storage = "byte")
  y <- dta_num(rep(c(0, 1), 500), labels = c(No = 0, Yes = 1, dk = .d), label = "Wants", storage = "byte")
  type <- vctrs::vec_ptype2(x, y)
  expect_identical(attributes(type), attributes(x))
  expect_true(rlang::is_reference(vctrs::vec_cast(y, type), y))
  expect_true(rlang::is_reference(attr(type, "labels"), attr(x, "labels")))
})

test_that("a cast that changes only attributes shares the data of a long column", {
  skip_if_not(capabilities("profmem"))
  x <- dta_num(rep(c(1, 0), 50000), labels = c(No = 0, Yes = 1), storage = "byte")
  to <- vctrs::vec_ptype2(x, dta_num(2, labels = c(Maybe = 2), storage = "int"))
  log <- tempfile()
  Rprofmem(log, threshold = 1e5)
  y <- vctrs::vec_cast(x, to)
  z <- vctrs::vec_restore(vctrs::vec_proxy(x), to)
  Rprofmem(NULL)
  expect_length(grep("^[0-9]+ ?:", readLines(log)), 0)
  expect_identical(attributes(y), attributes(to))
  expect_identical(attributes(z), attributes(to))
  y[1] <- 5
  z[1] <- 6
  expect_identical(numbers(x)[1:2], c(1, 0))
})

test_that("labels merge with the first column's first, letters apart", {
  x <- dta_num(c(3, .d), labels = c(Three = 3, "Don't know" = .d, One = 1), label = "First")
  y <- dta_num(c(2, .a), labels = c("Don't know" = .a, Two = 2, Three = 3), label = "Second", format = "%8.0g")
  both <- vctrs::vec_c(x, y)
  expect_identical(names(val_labels(both)), c("Three", "Don't know", "One", "Don't know", "Two"))
  expect_identical(code_text(attr(both, "labels")), c("3", ".d", "1", ".a", "2"))
  expect_identical(attr(both, "label"), "First")
  expect_identical(attr(both, "format"), "%8.0g")
  expect_identical(attributes(c(x, y)), attributes(both))
  expect_error(vctrs::vec_c(x, dta_num(1, labels = c(Refused = .d))), "cannot combine labels: .d is \"Don't know\" in one and \"Refused\"")
})

test_that("vctrs combines every pair of storages and label sets as c() does", {
  storages <- c("byte", "int", "long", "float", "double")
  sets <- list(NULL, c(a = 1, b = 2), c(b = 2, a = 1), c(a = 1, a = 1), c(a = 1, c = 3), c(a = 1, d = .d), structure(c(a = 1, b = 2), note = "by hand"))
  column <- function(storage, labels, name) structure(dta_num(1, storage = storage), labels = labels, label_set = name)
  for (s in storages) for (t in storages) {
    expect_identical(attributes(vctrs::vec_c(column(s, NULL, NULL), column(t, NULL, NULL))), attributes(c(column(s, NULL, NULL), column(t, NULL, NULL))))
  }
  for (a in sets) for (b in sets) for (m in list(NULL, "m")) for (n in list(NULL, "n")) {
    x <- column("byte", a, m)
    y <- column("int", b, n)
    expect_identical(attributes(vctrs::vec_ptype2(x, y)), attributes(c(x, y)))
  }
  twice <- column("byte", c(a = 1, z = 1), NULL)
  expect_error(vctrs::vec_c(twice, twice), "cannot combine labels: 1 is \"a\" in one and \"z\"")
})

test_that("a float column still refuses a number it would round, at any length", {
  to <- dta_num(double(), storage = "float")
  for (n in c(1, 63, 64, 1000)) {
    fits <- dta_num(rep_len(c(0.5, NA, .a, -3), n), storage = "float", label = "L")
    expect_true(identical(numbers(vctrs::vec_cast(fits, to)), numbers(fits), single.NA = FALSE))
    for (bad in c(0.1, 16777217, 2^127, -Inf)) {
      x <- fits
      x[n] <- bad
      expect_error(vctrs::vec_cast(x, to), "a float column cannot hold")
    }
  }
})

test_that("setting the attributes of a dta_num changes no other column", {
  x <- dta_num(c(1, 2), labels = c(a = 1), label = "x", storage = "byte")
  plain <- c(5, 6)
  held <- list(plain)
  y <- restore(plain, x)
  z <- restore(held[[1]], x)
  expect_identical(plain, c(5, 6))
  expect_identical(held, list(c(5, 6)))
  expect_identical(attributes(y), attributes(x))
  expect_identical(attributes(restore(y, dta_num(1))), attributes(dta_num(1)))
  expect_identical(attr(y, "label"), "x")
  expect_identical(attributes(z), attributes(x))
  expect_identical(names(restore(c(p = 1, q = 2), x)), c("p", "q"))
})

test_that("combining survives a collection at every allocation", {
  x <- dta_num(c(1, NA), labels = c(One = 1, Three = 3), label = "L", storage = "byte")
  y <- dta_num(c(2, .d), labels = c(Two = 2, D = .d, Three = 3), storage = "int")
  run <- function() {
    type <- vec_ptype2.dta_num.dta_num(vec_ptype.dta_num(x), vec_ptype.dta_num(y))
    list(type, vec_cast.dta_num.dta_num(x, type), vec_cast.dta_num.dta_num(y, type))
  }
  expected <- run()
  gctorture(TRUE)
  on.exit(gctorture(FALSE))
  got <- run()
  gctorture(FALSE)
  expect_true(identical(got, expected, single.NA = FALSE))  # .a apart from .b
  expect_identical(names(val_labels(got[[1]])), c("One", "Three", "Two", "D"))
})

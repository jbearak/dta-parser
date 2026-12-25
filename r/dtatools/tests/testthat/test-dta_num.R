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

# Base R's method, which assigns each group through `[<-.dta_num`.
split_by_group <- function(x, f, ..., value) base::`split<-.default`(x, f, ..., value = value)

test_that("split<- gives what assigning each group gives", {
  x <- dta_num(c(3, .a, NA, -0, 1e300, .z, 7), labels = c(Three = 3, Refused = .a), label = "L",
               storage = "byte", format = "%9.0g")
  attr(x, "label_set") <- "set"
  attr(x, "note") <- "kept"
  named <- x
  names(named) <- letters[1:7]
  g <- c(2, 1, 2, 3, 1, 3, 2)
  f <- factor(c("b", "a", "b", NA, "a", "c", "b"), levels = c("c", "unused", "a", "b"))
  same <- function(x, f, value, ...) {
    suppressWarnings({  # some values recycle; the next test compares warnings
      default <- split_by_group(x, f, ..., value = value)
      split(x, f, ...) <- value
    })
    expect_true(identical(x, default, num.eq = FALSE, single.NA = FALSE))
  }
  for (v in list(x, named, x[0])) {
    f7 <- function(f) f[seq_along(v)]
    for (value in list(list(1.5, .b, NA), list(1L, TRUE, c(.c, 2, 3)), c(9, 8), dta_num(c(.d, 4, 5)), lapply(split(x, g), rev))) {
      same(v, f7(g), value)
      same(v, f7(f), rep(value, length.out = 4))
      same(v, f7(f), value, drop = TRUE)
      same(v, list(f7(g), f7(f)), value)
      same(v, list(f7(g), f7(f)), value, drop = TRUE, sep = "/", lex.order = TRUE)
    }
  }
  same(x, g, data.frame(a = 1, b = 2, c = 3))
  same(x, rep(NA, 7), list())
  same(x, f, list(NULL, NULL, 1, 2)[c(3, 1, 3, 4)])  # nothing for a level without rows
})

test_that("split<- gives the errors and warnings of assigning each group", {
  x <- dta_num(1:6, labels = c(One = 1))
  g <- c(1, 1, 1, 2, 2, 2)
  said <- function(expr) {
    out <- character()
    withCallingHandlers(tryCatch(expr, error = function(e) out <<- c(out, "error", conditionMessage(e))),
                        warning = function(w) { out <<- c(out, conditionMessage(w)); invokeRestart("muffleWarning") })
    out
  }
  # The first group at fault decides: later ones are not looked at.
  clash <- dta_num(1, labels = c(Uno = 1))
  for (value in list(list(1, clash), list(clash, "a"), list("a", clash), list(1:2, factor("a")), list(1, Sys.Date()),
                     list(1, list(2)), list(1, 1i), list(numeric(), clash), list(1, NULL), list(), list(1:4, 5),
                     factor("a"), list(dta_num(1, labels = c(One = 1)), clash),
                     # .a and .b swapped: identical() alone takes every NA as the same.
                     list(dta_num(1, labels = c(A = .a)), dta_num(1, labels = c(A = .b))))) {
    y <- x
    now <- said(split(y, g) <- value)
    expect_identical(now, said(split_by_group(x, g, value = value)))
    if ("error" %in% now) expect_identical(y, x)
  }
  y <- dta_num(1:6, labels = c(A = .a, B = .b))
  swapped <- list(dta_num(1, labels = c(A = .a, B = .b)), dta_num(1, labels = c(A = .b, B = .a)))
  expect_error(split(y, g) <- swapped, "cannot combine labels: .b is \"B\" in one and \"A\" in the other", fixed = TRUE)
  # Values past the last group are not used, so not checked.
  split(x, g) <- list(7, 8, "a")
  expect_identical(as.numeric(x), c(7, 7, 7, 8, 8, 8))
  expect_identical(said(split(x, 1:4) <- 1), said(split_by_group(x, 1:4, value = 1)))
})

test_that("ave() and unsplit() keep a dta_num's attributes and letters", {
  x <- dta_num(c(1, .d, 3, 5, NA), labels = c(One = 1, DK = .d), storage = "int")
  g <- c("a", "b", "a", "b", "b")
  before <- x
  expect_identical(ave(x, g, FUN = function(v) mean(v, na.rm = TRUE)),
                   dta_num(c(2, 5, 2, 5, 5), labels = c(One = 1, DK = .d), storage = "int"))
  expect_identical(as.character(ave(x, g, FUN = rev)), c("3", ".", "1", "5", ".d"))
  expect_identical(x, before)
  expect_true(identical(unsplit(split(x, g), g), x, single.NA = FALSE))
})

test_that("split<- copies the column a fixed number of times, not once per group", {
  skip_if_not(isTRUE(unname(capabilities("profmem"))), "R was built without memory profiling")
  bytes <- function(groups) {
    x <- dta_num(as.double(1:20000))
    g <- rep_len(seq_len(groups), 20000)
    log <- tempfile()
    on.exit({ Rprofmem(NULL); unlink(log) })
    Rprofmem(log)
    split(x, g) <- as.list(seq_len(groups))
    Rprofmem(NULL)
    sizes <- sub(" :.*", "", grep("^[0-9]+ :", readLines(log), value = TRUE))
    sum(as.numeric(sizes))
  }
  # Ten times the groups took ten times the memory, 160 MB for 1,000.
  expect_lt(bytes(1000), 30 * 8 * 20000)
})

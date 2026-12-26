# split<- on a dta_num, and what base R builds on it: ave() and unsplit().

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

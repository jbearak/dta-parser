# Ops.dta_num has two ways to a result: C (src/ops.c) for plain operands,
# and R code for the rest. Names on an operand send it to the R code, so
# each check here compares the two, to the bit.

c_ops <- c("+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">=", "&", "|")

from_bits <- function(hi, lo) readBin(writeBin(c(lo, hi), raw(), endian = "little"), "double", endian = "little")

# Numbers at the edges, every missing code, and NaNs that only other
# software writes: quiet, negative, or with a letter's place but no letter.
edges <- c(0, -0, 1, -1, 0.1, 3, 2^53, 1e300, -1e300, 2^1023, -2^1023, 2^1023 * (1 - 2^-53),
           .Machine$double.xmax, -.Machine$double.xmax, 5e-324, -5e-324, Inf, -Inf, NaN, -NaN, NA,
           vapply(letters, function(l) numbers(get(paste0(".", l))), 0, USE.NAMES = FALSE),
           from_bits(-524288L, 0L), from_bits(0x7ff80061L, 1954L), from_bits(-524191L, 1954L),
           from_bits(0x7ff00060L, 1954L), from_bits(0x7ff0007bL, 1954L), from_bits(0x7ff00061L, 1955L))

bytes <- function(x) if (is.double(x)) writeBin(numbers(x), raw()) else x

named <- function(x) stats::setNames(x, rep("n", length(x)))

same_as_r <- function(op, a, b) {
  f <- get(op)
  fast <- f(a, b)
  slow <- if (inherits(a, "dta_num")) f(named(a), b) else f(a, named(b))
  names(slow) <- NULL
  identical(bytes(fast), bytes(slow)) && identical(attributes(fast), attributes(slow))
}

test_that("C and R agree on every pair of edge values and missing codes", {
  pairs <- expand.grid(a = edges, b = edges)
  a <- dta_num(pairs$a, labels = c(One = 1), label = "a", storage = "byte")
  for (op in c_ops) {
    expect_true(same_as_r(op, a, pairs$b), info = op)
    expect_true(same_as_r(op, a, dta_num(pairs$b)), info = op)
    expect_true(same_as_r(op, pairs$a, dta_num(pairs$b)), info = op)
    with_one <- vapply(edges, function(one) same_as_r(op, dta_num(edges), one) && same_as_r(op, one, dta_num(edges)), NA)
    expect_true(all(with_one), info = op)
  }
})

test_that("C and R agree on integers, logicals and lengths around a block", {
  set.seed(1)
  for (n in c(1, 2, 511, 512, 513, 1100)) {
    a <- dta_num(sample(c(0:5, NA, .d, Inf), n, TRUE))
    others <- list(sample(c(-2:5, NA, .Machine$integer.max), n, TRUE), sample(c(TRUE, FALSE, NA), n, TRUE),
                   seq_len(n), as.double(seq_len(n)), sort(runif(n)), 2L, NA_integer_, TRUE, NA, 2, .d)
    # One missing code among numbers, in each block in turn.
    for (at in unique(c(1, n %/% 2 + 1, n))) others <- c(others, list(replace(as.double(seq_len(n)), at, NA)))
    for (op in c_ops) {
      same <- vapply(others, function(b) same_as_r(op, a, b) && same_as_r(op, b, a), NA)
      expect_true(all(same), info = paste(op, n))
    }
  }
})

test_that("unary minus, plus and ! agree with R's code", {
  a <- dta_num(edges, labels = c(One = 1), storage = "byte")
  for (f in list(`-`, `+`, `!`)) {
    slow <- f(named(a))
    names(slow) <- NULL
    expect_identical(bytes(f(a)), bytes(slow))
    expect_identical(attributes(f(a)), attributes(slow))
  }
  expect_identical(1 / numbers(-dta_num(c(0, -0))), c(-Inf, Inf))
})

test_that("every missing result is R's NA_real_ itself", {
  a <- dta_num(edges[!is.finite(edges)])
  dot <- writeBin(rep(NA_real_, length(a)), raw())
  for (r in list(a + 1, 1 - a, a * a, a / 2L, -a)) expect_identical(bytes(r), dot)
})

test_that("an operator makes one vector, the result", {
  skip_if_not(capabilities("profmem"))
  n <- 1e5
  a <- dta_num(rep(c(1, NA, .d, 4), n / 4))
  b <- dta_num(as.double(seq_len(n)))
  log <- tempfile()
  on.exit(unlink(log))
  made <- function(f) {
    Rprofmem(log, threshold = n)
    f()
    Rprofmem(NULL)
    sum(grepl("^[0-9]", readLines(log)))  # not R's "new page" lines
  }
  for (f in list(function() a + 1, function() a * b, function() -a, function() a > 2, function() b == a,
                 function() a == .d, function() a & b, function() !a, function() is_missing(a))) {
    expect_identical(made(f), 1L, info = deparse(body(f)))
  }
})

test_that("operands are left as they were", {
  a <- dta_num(c(1, NA, .d), labels = c(One = 1), label = "a", storage = "byte")
  b <- c(2L, NA, 4L)
  copies <- list(numbers(a) + 0, attributes(a), b + 0L)
  before <- bytes(a)
  for (op in c_ops) for (r in list(get(op)(a, b), get(op)(b, a), get(op)(a, a), get(op)(.d, a))) force(r)
  expect_identical(bytes(a), before)
  expect_identical(list(numbers(a) + 0, attributes(a), b + 0L), copies)
})

test_that("recycling, zero lengths, matrices and bad operands stay with R's rules", {
  a <- dta_num(c(1, 2, NA))
  expect_match(capture_warnings(r <- a + c(1, 2)), "longer object length is not a multiple")
  expect_identical(numbers(r), c(2, 4, NA))
  expect_warning(r <- a > c(1, 2), "longer object length is not a multiple")
  expect_identical(r, c(FALSE, FALSE, TRUE))
  expect_identical(dta_num(1:4) * c(1, 10), dta_num(c(1, 20, 3, 40)))
  expect_identical(a[0] + 1, dta_num())
  expect_identical(a > double(), logical())
  expect_identical(a + NULL, dta_num())
  expect_identical(numbers(dta_num(1:2) + matrix(3:4, 1)), c(4, 6))
  expect_error(a + "a", "non-numeric argument to binary operator")
  expect_error(a & "a", "needs numbers or logicals, not character")
  expect_error(a > list(1, 2, 3), "expected a numeric vector, not list")
  expect_error(is_missing(list(1)), "expected a numeric vector, not list")
})

test_that("the C code holds what it makes when R collects garbage", {
  a <- dta_num(c(1, NA, .d))
  gctorture(TRUE)
  on.exit(gctorture(FALSE))
  sum <- a + 1L
  above <- a > c(TRUE, NA, FALSE)
  missing <- is_missing(a)
  gctorture(FALSE)
  expect_identical(sum, dta_num(c(2, NA, NA)))
  expect_identical(above, c(FALSE, FALSE, TRUE))
  expect_identical(missing, c(FALSE, TRUE, TRUE))
})

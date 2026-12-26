# read_dta returns string columns packed: their text stays as the bytes
# read, and R strings are made only when used (src/strings.c). These
# tests read columns plain, one value per row; test-dictionary.R covers
# dictionary columns. The helpers are in helper-packed.R.

packed_file <- function(s = c("alpha", "", "café", "id4", "alpha", "z"), n = seq_along(s)) {
  path <- tempfile(fileext = ".dta")
  save_dta(dibble(n = n, s = s), path)
  path
}

expected <- c("alpha", "", "café", "id4", "alpha", "z")

test_that("a packed column holds the same strings", {
  d <- read_plain(packed_file())
  expect_identical(state(d$s), 0)
  expect_identical(length(d$s), 6L)
  expect_identical(values(d$s), expected)
  expect_identical(Encoding(d$s[[3]]), "UTF-8")
  expect_identical(attr(d$s, "format"), "%-5s")
  # as.vector() worked on a packed copy. The strings it made are kept for
  # the column too (ADR 0065), which is still packed.
  expect_identical(state(d$s), 6)
})

test_that("slicing makes only the strings it keeps and leaves the source packed", {
  d <- read_plain(packed_file())
  expect_identical(values(head(d, 2)$s), c("alpha", ""))
  expect_identical(state(d$s), 2)
  expect_identical(values(d[d$n > 4, ]$s), c("alpha", "z"))
  expect_identical(values(vctrs::vec_slice(d$s, 6L)), "z")
  expect_identical(state(d$s), 4)
  skip_if_not_installed("dplyr")
  expect_identical(values(dplyr::filter(d, n == 3)$s), "café")
  expect_identical(state(d$s), 5)
})

test_that("a made column answers like a plain one", {
  d <- read_plain(packed_file())
  x <- d$s
  x[1] <- NA
  expect_identical(state(x), -1)
  expect_false(anyNA(d$s))
  expect_identical(length(x), 6L)
  expect_identical(values(x[1:2]), c(NA, ""))
  expect_true(anyNA(x))
  expect_identical(is.na(x), c(TRUE, rep(FALSE, 5)))
  expect_identical(values(d$s), expected)
})

test_that("copies are independent", {
  d <- read_plain(packed_file())
  x <- d$s
  y <- x
  y[1] <- "a"
  expect_identical(values(y[1:2]), c("a", ""))
  expect_identical(state(y), -1)
  expect_identical(state(x), 6)  # still packed, with the strings y made
  expect_identical(values(x), expected)

  x <- read_plain(packed_file())$s
  x[1] <- "alpha"  # an assignment makes x
  expect_identical(state(x), -1)
  z <- x
  attr(z, "label") <- "shared"
  z[2] <- "b"
  expect_identical(values(x), expected)
  expect_null(attr(x, "label"))

  p <- read_plain(packed_file())$s
  q <- p
  attr(q, "label") <- "copy"
  expect_identical(state(p), 0)
  expect_identical(state(q), 0)
  expect_identical(attr(q, "label"), "copy")
  expect_identical(values(q), expected)
})

test_that("copies share the strings made, whichever makes them", {
  x <- read_plain(packed_file())$s
  y <- x
  attr(y, "label") <- "copy"
  z <- y
  attr(z, "label") <- "copy of a copy"
  invisible(x[[1]])
  invisible(y[[2]])
  invisible(z[[3]])
  expect_identical(c(state(x), state(y), state(z)), c(3, 3, 3))
  invisible(nchar(z))
  expect_identical(c(state(x), state(y), state(z)), c(6, 6, 6))
  # match() copies its table: each string is made once, not once per call.
  x <- read_plain(packed_file())$s
  expect_true("z" %in% x)
  expect_identical(state(x), 6)
})

test_that("a copy of a column whose strings are all made is a plain vector", {
  copy <- function(x) { attr(x, "label") <- "copy"; x }
  x <- read_plain(packed_file())$s
  invisible(nchar(x[1:5]))
  expect_identical(state(copy(x)), 5)
  invisible(x[[6]])
  y <- copy(x)
  expect_identical(c(state(x), state(y)), c(6, -2))
  expect_identical(values(y), expected)
  expect_identical(attributes(y), c(attributes(x), label = "copy"))
  # A dictionary column stays one, for tab() and dta_group_id().
  x <- read_dta(packed_file())$s
  invisible(nchar(x))
  expect_true(has_dictionary(copy(x)))
})

test_that("an assignment into one copy never shows in another", {
  put <- function(x, i, v) { x[i] <- v; x }
  for (s in list(expected, rep(expected, 20))) {
    path <- packed_file(s)
    for (read in list(read_plain, read_dta)) for (use in c("none", "one", "all")) {
      x <- read(path)$s
      if (use == "one") x[[3]]
      if (use == "all") nchar(x)
      copies <- list(x, x, x, x)
      attr(copies[[1]], "label") <- "one"
      copies[[2]][2:3] <- c("two", NA)
      copies[[3]] <- put(copies[[1]], 1, "three")
      copies[[4]] <- put(copies[[2]], 2, "four")
      copies[[4]][5] <- "later"
      expect_identical(values(x), s)
      expect_identical(values(copies[[1]]), s)
      expect_identical(values(copies[[2]]), put(s, 2:3, c("two", NA)))
      expect_identical(values(copies[[3]]), put(s, 1, "three"))
      expect_identical(values(copies[[4]]), put(s, c(2, 3, 5), c("four", NA, "later")))
      # And into the source, once its copies are made or not.
      x[4] <- "source"
      expect_identical(values(x), put(s, 4, "source"))
      expect_identical(values(copies[[1]]), s)
      expect_identical(values(copies[[3]]), put(s, 1, "three"))
    }
  }
})

# Values that are all distinct, with the lengths and characters a file has.
long_expected <- c("", "café", sprintf("id%03d", 1:198))

# Every kind of index, for a column of n rows.
indices <- function(n) {
  list(
    none = integer(), zero = 0, all = seq_len(n), reversed = n:1, double = as.double(n:3),
    negative = -(1:7), logical = rep(c(TRUE, FALSE, TRUE), length.out = n), "logical NA" = rep(c(TRUE, NA), length.out = n),
    repeated = rep(c(5L, 2L, 5L), n), "NA and past the end" = c(NA, seq_len(n), n + 1, 2^31 + 5, NA),
    "all NA" = rep(NA_integer_, n), few = c(3L, 1L), "few, some missing" = c(2, NA, n + 1), fractions = c(1.9, seq_len(n) + 0.5)
  )
}

test_that("subsets hold what a plain vector's do, whatever the index", {
  for (s in list(long_expected, rep(expected, 20))) {
    path <- packed_file(s)
    for (read in list(read_plain, read_dta)) for (use in c("none", "one", "all")) {
      x <- read(path)$s
      if (use == "one") x[[3]]
      if (use == "all") nchar(x)
      for (name in names(indices(length(s)))) {
        i <- indices(length(s))[[name]]
        y <- x[i]
        expect_identical(anyNA(y), anyNA(s[i]), label = name)
        expect_identical(values(y), s[i], label = name)
        # A subset of a subset, before and after its strings are made.
        for (j in indices(length(s[i]))[c("reversed", "logical", "NA and past the end", "few")]) {
          expect_identical(values(x[i][j]), s[i][j], label = name)
          expect_identical(values(y[j]), s[i][j], label = name)
        }
      }
      expect_identical(values(vctrs::vec_slice(x, c(NA, 9:1, 5L))), s[c(NA, 9:1, 5L)])
      expect_identical(values(x), s)
    }
  }
})

test_that("a subset that keeps a good part shares the text and makes no string", {
  path <- packed_file(long_expected)
  x <- read_plain(path)$s
  y <- x[x_rows <- c(150:51, NA)]
  expect_identical(c(state(x), state(y)), c(0, 0))
  expect_false(has_dictionary(y))
  # A string made through one is made for the other; NA is not made.
  expect_identical(y[[1]], long_expected[150])
  expect_identical(y[[101]], NA_character_)
  expect_identical(c(state(x), state(y)), c(1, 1))
  # Making the whole subset makes only the strings it has.
  expect_identical(sort(y), sort(long_expected[x_rows]))
  expect_identical(state(x), 100)
  z <- y[2:101]
  expect_identical(state(z), 100)
  expect_identical(values(z), long_expected[x_rows][2:101])
  skip_if_not_installed("dplyr")
  d <- read_plain(path)
  expect_identical(state(dplyr::filter(d, n > 100)$s), 0)
  expect_identical(state(dplyr::arrange(d, -n)$s), 0)
  expect_identical(state(d$s), 0)
  expect_identical(values(dplyr::arrange(d, -n)$s), rev(long_expected))
})

test_that("a subset does not keep much more text than its strings are worth", {
  # Few rows: a plain vector.
  x <- read_plain(packed_file(long_expected))$s
  expect_identical(state(x[1:10]), -2)
  expect_identical(state(x[seq(1, 200, 9)]), -2)
  # Most rows, but not the one with nearly all the text.
  s <- c(strrep("long ", 40000), long_expected)
  x <- read_plain(packed_file(s))$s
  expect_identical(state(x[-1]), -2)
  expect_identical(values(x[-1]), s[-1])
  # Many rows of few values.
  expect_identical(state(x[rep(2:9, 100)]), -2)
  # Many empty values, which are one string in R.
  x <- read_plain(packed_file(c(long_expected, rep("", 200))))$s
  expect_identical(state(x[1:200]), 0)
  expect_identical(state(x[201:400]), -2)
  x <- read_plain(packed_file(s))$s
  # The long value repeated counts once: it is one string.
  expect_identical(state(x[c(1, 1, 2)]), -2)
  expect_identical(state(read_plain(packed_file(s))$s[1:100]), 0)
  # Most strings made: pointers to them are as cheap as codes.
  x <- read_plain(packed_file(long_expected))$s
  nchar(x)
  expect_identical(state(x[1:150]), -2)
})

test_that("an assignment into a subset or its source never shows in the other", {
  for (s in list(long_expected, rep(expected, 20))) {
    path <- packed_file(s)
    n <- length(s)
    for (read in list(read_plain, read_dta)) for (use in c("none", "all")) {
      x <- read(path)$s
      y <- x[n:1]
      z <- y[n:1]
      w <- z
      if (use == "all") nchar(z)
      y[1:2] <- c("y", NA)
      expect_identical(values(y), c("y", NA, rev(s)[-(1:2)]))
      expect_identical(values(z), s)
      x[3] <- "x"
      expect_identical(values(x), c(s[1:2], "x", s[-(1:3)]))
      expect_identical(values(z), s)
      z[1] <- "z"
      expect_identical(values(z), c("z", s[-1]))
      expect_identical(values(w), s)
      expect_identical(values(y), c("y", NA, rev(s)[-(1:2)]))
    }
  }
})

test_that("saveRDS writes a plain character vector", {
  x <- read_plain(packed_file())$s
  path <- tempfile(fileext = ".rds")
  saveRDS(x, path)
  y <- readRDS(path)
  expect_identical(state(y), -2)
  expect_identical(y, x)
  # A subset too, NA and all, without the rest of the text.
  x <- read_plain(packed_file(long_expected))$s[c(100:1, NA)]
  expect_identical(state(x), 0)
  saveRDS(x, path)
  y <- readRDS(path)
  expect_identical(state(y), -2)
  expect_identical(y, long_expected[c(100:1, NA)])
})

test_that("dplyr gives the same results on packed and plain columns", {
  skip_if_not_installed("dplyr")
  d <- read_plain(packed_file())
  plain <- d
  plain$s <- paste0(d$s, "")
  attributes(plain$s) <- attributes(d$s)
  expect_identical(state(plain$s), -2)
  run <- function(x) {
    x |>
      dplyr::mutate(t = paste0(s, "!")) |>
      dplyr::group_by(s) |>
      dplyr::summarise(k = sum(n), t = dplyr::first(t), .groups = "drop")
  }
  expect_identical(run(read_plain(packed_file())), run(plain))
})

test_that("zero rows and garbage collection", {
  empty <- read_plain(packed_file(character(), integer()))
  expect_identical(state(empty$s), 0)
  expect_identical(values(empty$s), character())

  x <- read_plain(packed_file(rep(expected, 20)))$s
  gctorture(TRUE)
  first <- x[[3]]
  again <- x[[3]]
  all <- as.character(sort(x))
  gctorture(FALSE)
  expect_identical(first, "café")
  expect_identical(again, "café")
  expect_identical(all, sort(rep(expected, 20)))
})

test_that("copies made and changed under garbage collection", {
  s <- rep(expected, 3)
  path <- packed_file(s)
  for (read in list(read_plain, read_dta)) {
    x <- read(path)$s
    gctorture(TRUE)
    y <- x
    attr(y, "label") <- "copy"
    invisible(y[[3]])
    y[1] <- "new"
    z <- x
    attr(z, "label") <- "copy"
    rm(x)
    z[2] <- "newer"
    gctorture(FALSE)
    expect_identical(values(y), c("new", s[-1]))
    expect_identical(values(z), c(s[1], "newer", s[-(1:2)]))
  }
})

test_that("subsets under garbage collection", {
  path <- packed_file(rep(expected, 5))
  s <- rep(expected, 5)
  for (read in list(read_plain, read_dta)) {
    x <- read(path)$s
    gctorture(TRUE)
    y <- x[c(30:1, NA)]
    few <- x[c(2L, NA)]
    rm(x)
    z <- y[-1]
    invisible(z[[2]])
    w <- sort(z)
    z[1] <- "new"
    gctorture(FALSE)
    expect_identical(values(few), c("", NA))
    expect_identical(values(y), c(rev(s), NA))
    expect_identical(values(z), c("new", rev(s)[-(1:2)], NA))
    expect_identical(values(w), sort(rev(s)[-1]))
  }
})

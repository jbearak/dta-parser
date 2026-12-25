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
  expect_false(anyNA(x))
  x[1] <- NA
  expect_identical(state(x), -1)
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

test_that("saveRDS writes a plain character vector", {
  x <- read_plain(packed_file())$s
  path <- tempfile(fileext = ".rds")
  saveRDS(x, path)
  y <- readRDS(path)
  expect_identical(state(y), -2)
  expect_identical(y, x)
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

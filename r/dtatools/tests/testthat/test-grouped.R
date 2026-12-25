# `d[, y, by = g] := value`: what the value gives must not depend on
# whether C computed it for all the groups (FOLDS) or R group by group.

same_bits <- function(a, b) identical(a, b, num.eq = FALSE, single.NA = FALSE)

# A dibble with every kind of number a column can hold, in groups of 1 to
# many rows, some with only missing values.
odd_dibble <- function(n = 400) {
  codes <- unclass(c(.a, .d, .z))
  x <- c(1e16, 1, -1e16, 1 / 3, 0.1, -0, 0, 5)[sample.int(8, n, TRUE)]
  x[sample.int(n, n / 5)] <- c(NA, NaN, Inf, -Inf, codes)[sample.int(7, n / 5, TRUE)]
  y <- c(1.7e308, -1.7e308, 1e308, 2, 3)[sample.int(5, n, TRUE)]
  g <- sample.int(n / 8, n, TRUE)
  y[g %in% 1:5] <- codes[[1]]
  dibble(g = g, h = sample.int(2, n, TRUE), w = runif(n),
         x = dta_num(x, storage = "byte", label = "X", labels = c(One = 1, DK = .d), format = "%8.0g"), y = y)
}

test_that("a value C computes for all the groups is the one R gives group by group", {
  set.seed(66)
  d <- odd_dibble()
  values <- list()
  for (v in c("w", "x", "y")) {
    one <- list(quote(.N), quote(seq_len(.N)), bquote(.(as.name(v))[1]), bquote(sum(!is_missing(.(as.name(v))))))
    for (f in c("mean", "sum", "max", "min")) {
      call <- bquote(.(as.name(f))(.(as.name(v))))
      skipping <- bquote(.(as.name(f))(.(as.name(v)), na.rm = TRUE))
      one <- c(one, call, skipping, if (f %in% c("max", "min")) bquote(suppressWarnings(.(skipping))))
    }
    values <- c(values, one, lapply(one, function(e) bquote(x - .(e))), lapply(one, function(e) bquote(w / .(e))))
  }
  for (value in values) {
    columns <- column_env(d)
    expect_false(is.null(known_fold(value, columns$cols, environment())), label = deparse1(value))
    for (lines in list(expression(d[, z, by = g] := V, d[, z, by = g] := (V)),
                       expression(d[w > 0.3, z, by = .(g, h)] := V, d[w > 0.3, z, by = .(g, h)] := (V)),
                       expression(d[w > 0.3, x, by = g] := V, d[w > 0.3, x, by = g] := (V)))) {
      # The parentheses keep a value from C, and change nothing else.
      out <- lapply(lines, function(line) {
        warned <- character()
        got <- withCallingHandlers(eval(call("recoded", do.call(substitute, list(line, list(V = value))))),
                                   warning = function(w) {
                                     warned <<- c(warned, conditionMessage(w))
                                     invokeRestart("muffleWarning")
                                   })
        list(got, warned)
      })
      expect_true(same_bits(out[[1]], out[[2]]), label = deparse1(value))
    }
  }
})

test_that("grouped values are right, letters and labels included", {
  # Two groups are enough for C to compute a value for all of them.
  local_mocked_bindings(FOLD_GROUPS = 2)
  d <- dibble(g = c(1, 2, 1, 2, 3), x = dta_num(c(1, .d, 3, 5, NA), storage = "int", label = "X", labels = c(DK = .d)), w = c(2, 4, 6, 8, 10))
  text <- function(line) as.character(eval(line)$y)
  expect_identical(text(quote(recoded(d[, y, by = g] := mean(x, na.rm = TRUE)))), c("2", "5", "2", "5", "."))
  expect_identical(text(quote(recoded(d[, y, by = g] := sum(x, na.rm = TRUE)))), c("4", "5", "4", "5", "0"))
  expect_identical(text(quote(recoded(d[, y, by = g] := sum(!is_missing(x))))), c("2", "1", "2", "1", "0"))
  expect_identical(text(quote(recoded(d[, y, by = g] := w - mean(w)))), c("-2", "-2", "2", "2", "0"))
  expect_identical(text(quote(recoded(d[, y, by = g] := w / sum(w)))), c("0.25", "0.333333333333333", "0.75", "0.666666666666667", "1"))
  expect_identical(text(quote(recoded(d[w > 2, y, by = g] := min(w)))), c(".", "4", "6", "4", "10"))
  expect_warning(out <- recoded(d[, y, by = g] := max(x, na.rm = TRUE)), "no non-missing arguments to max")
  expect_identical(as.character(out$y), c("3", "5", "3", "5", "."))
  out <- recoded(d[, y, by = g] := x[1])
  expect_identical(as.character(out$y), c("1", ".d", "1", ".d", "."))
  expect_identical(attributes(out$y), attributes(d$x))
  storage <- function(line) attr(eval(line)$y, "storage")
  expect_identical(storage(quote(recoded(d[, y, by = g] := .N))), "long")
  expect_identical(storage(quote(recoded(d[, y, by = g] := mean(w)))), "double")
  expect_identical(storage(quote(recoded(d[, y, by = g] := .N > 1))), "byte")
})

test_that("a line evaluates a common value once, and others without dta_num's methods per group", {
  counts <- function(groups, value) {
    d <- dibble(g = rep(seq_len(groups), 2), w = as.double(seq_len(2 * groups)), s = "a")
    evaluated <- restored <- 0
    evaluate <- eval_columns
    copy <- restore
    local_mocked_bindings(
      eval_columns = function(...) { evaluated <<- evaluated + 1; evaluate(...) },
      restore = function(...) { restored <<- restored + 1; copy(...) }
    )
    eval(bquote(d[, y, by = g] := .(value)))
    c(evaluated, restored)
  }
  for (value in list(quote(.N), quote(mean(w, na.rm = TRUE)), quote(w - mean(w)), quote(w / sum(w)), quote(w[1]))) {
    expect_identical(counts(300, value)[[1]], 1, label = deparse1(value))
  }
  for (value in list(quote(w), quote(.N * 2), quote(median(as.double(w))), quote(s))) {
    few <- counts(10, value)
    many <- counts(300, value)
    expect_identical(many[[1]], 300)
    expect_identical(many[[2]], few[[2]], label = deparse1(value))
  }
})

test_that("the caller's own functions and methods are called, for every group", {
  local_mocked_bindings(FOLD_GROUPS = 2)
  d <- dibble(g = c(1, 1, 2, 3), w = c(1, 3, 5, 7))
  calls <- 0
  mine <- function(...) {
    calls <<- calls + 1
    42
  }
  value <- function(line) as.character(eval(line, parent.frame())$y)
  local({
    mean <- mine
    expect_identical(value(quote(recoded(d[, y, by = g] := mean(w)))), rep("42", 4))
    expect_identical(value(quote(recoded(d[, y, by = g] := w - mean(w)))), c("-41", "-39", "-37", "-35"))
    is_missing <- function(x) TRUE
    expect_identical(value(quote(recoded(d[, y, by = g] := sum(!is_missing(w))))), rep("0", 4))
  })
  expect_identical(calls, 6)
  calls <- 0
  local({
    mean.dta_num <- Summary.dta_num <- mine
    `[.dta_num` <- function(x, i) mine()
    for (line in expression(recoded(d[, y, by = g] := mean(w)), recoded(d[, y, by = g] := sum(w)),
                            recoded(d[, y, by = g] := max(w)), recoded(d[, y, by = g] := w[1]))) {
      expect_identical(value(line), rep("42", 4))
    }
  })
  expect_identical(calls, 12)
  # In the global environment, where base R's mean.default() looks.
  assign("is.na.dta_num", function(x) unclass(x) > 2, globalenv())
  got <- tryCatch(value(quote(recoded(d[, y, by = g] := mean(w, na.rm = TRUE)))), finally = rm("is.na.dta_num", envir = globalenv()))
  expect_identical(got, c("1", "1", ".", "."))
  # Registered, as a package would.
  registerS3method("sum", "dta_num", mine)
  got <- tryCatch(value(quote(recoded(d[, y, by = g] := sum(w)))),
                  finally = rm("sum.dta_num", envir = get(".__S3MethodsTable__.", baseenv())))
  expect_identical(got, rep("42", 4))
  expect_identical(value(quote(recoded(d[, y, by = g] := sum(w)))), c("4", "4", "5", "7"))
})

test_that("columns named as functions or pronouns do not mislead a grouped value", {
  local_mocked_bindings(FOLD_GROUPS = 2)
  d <- dibble(g = c(1, 1, 2), mean = c(1, 3, 5), .N = c(7, 8, 9), .data = c(4, 4, 4))
  expect_identical(as.character(recoded(d[, y, by = g] := mean(mean))$y), c("2", "2", "5"))
  expect_identical(as.character(recoded(d[, y, by = g] := mean - mean(mean))$y), c("-1", "1", "0"))
  expect_identical(as.character(recoded(d[, y, by = g] := .N)$y), c("2", "2", "1"))
  expect_identical(as.character(recoded(d[, y, by = g] := sum(.N))$y), c("2", "2", "1"))
  expect_error(recoded(d[, y, by = g] := .data[1]))
  z <- c(10, 20)  # not a column
  expect_identical(as.character(recoded(d[, y, by = g] := mean(z))$y), rep("15", 3))
  expect_identical(as.character(recoded(d[, y, by = g] := mean - mean(z))$y), c("-14", "-12", "-10"))
  expect_error(recoded(d[, y, by = g] := sum(nowhere)), "nowhere")
})

test_that("each group's value is converted as a dibble column", {
  d <- dibble(g = c(1, 1, 2), x = c(1, 2, 3))
  y <- function(line) eval(line, parent.frame())$y
  expect_identical(y(quote(recoded(d[, y, by = g] := factor(if (g[1] == 1) "a" else NA)))), c("a", "a", ""))
  expect_identical(attr(y(quote(recoded(d[, y, by = g] := as.Date("1960-01-01") + .N))), "format"), "%td")
  out <- y(quote(recoded(d[, y, by = g] := if (g[1] == 1) haven::labelled(1, c(One = 1), "L") else -Inf)))
  expect_identical(as.character(out), c("1", "1", "."))
  expect_identical(attr(out, "labels"), c(One = 1))
  out <- y(quote(recoded(d[, y, by = g] := structure(x, label = "plain", names = letters[x]))))
  expect_identical(attr(out, "label"), "plain")
  expect_null(names(out))
  expect_identical(as.character(y(quote(recoded(d[, y, by = g] := if (g[1] == 1) c(NaN, .b) else 2L)))), c(".", ".b", "2"))
  expect_identical(y(quote(recoded(d[, y, by = g] := if (g[1] == 1) structure("s", label = "S") else NA_character_))),
                   structure(c("s", "s", ""), label = "S"))
  # A variable a value makes is its own group's, as is .N in a function kept from it.
  kept <- list()
  out <- y(quote(recoded(d[, y, by = g] := {
    seen <- exists("mark", inherits = FALSE)
    mark <- 1
    kept[[g[1]]] <<- function() .N
    seen
  })))
  expect_identical(as.character(out), c("0", "0", "0"))
  expect_identical(c(kept[[1]](), kept[[2]]()), c(2L, 1L))
})

test_that("a grouped value that fails does so at its own group", {
  d <- dibble(g = c(1, 1, 2, 3), x = c(1, 2, 3, 4))
  seen <- NULL
  see <- function(g, value) {
    seen <<- c(seen, as.double(g[1]))
    value
  }
  fails <- function(line, message) {
    seen <<- NULL
    before <- d
    expect_error(eval(line, parent.frame()), message)
    expect_identical(d, before)
    seen
  }
  expect_identical(fails(quote(d[, y, by = g] := see(g, if (g[1] == 2) 1:2 else 1)), "`y`.*size 2.*size 1"), c(1, 2))
  expect_identical(fails(quote(d[, y, by = g] := see(g, if (g[1] == 2) list(1) else 1)), "cannot make column y"), c(1, 2))
  expect_identical(fails(quote(d[, y, by = g] := see(g, if (g[1] == 2) matrix(1) else 1)), "2 dimensions"), c(1, 2))
  # A type or NULL that does not go with the other groups' is known once all are.
  expect_identical(fails(quote(d[, y, by = g] := see(g, if (g[1] == 2) "a" else 1)), "Can't combine"), c(1, 2, 3))
  expect_identical(fails(quote(d[, y, by = g] := see(g, if (g[1] == 2) NULL else "a")), "NULL in a group"), c(1, 2, 3))
  expect_error(d[, y, by = g] := mean(x) + stop("no"), "no")
  d[, y, by = g] := mean(x)
  expect_identical(as.character(d$y), c("1.5", "1.5", "3", "4"))
})

test_that("a column's rows are what vctrs gives", {
  x <- dta_num(c(1, .a, NA, 4), storage = "byte", label = "X", labels = c(One = 1, A = .a), format = "%8.0g")
  attr(x, "label_set") <- "set"
  attr(x, "other") <- "dropped"
  for (rows in list(c(4L, 2L, 2L), integer(), 1:4)) {
    expect_true(same_bits(.Call(C_dta_slice, x, rows), vctrs::vec_slice(x, rows)))
    for (other in list(c(1, 2, 3, 4), letters[1:4], structure(x, class = c("mine", "dta_num")), 1:4)) {
      expect_null(.Call(C_dta_slice, other, rows))
      expect_identical(at_rows(other, rows), vctrs::vec_slice(other, rows))
    }
  }
  expect_error(.Call(C_dta_slice, x, 5L), "a row the column does not")
  expect_error(.Call(C_dta_slice, x, 0L), "a row the column does not")
  expect_error(.Call(C_dta_slice, x, NA_integer_), "a row the column does not")
})

test_that("the C code for groups is safe under garbage collection, and checks its arguments", {
  d <- dibble(g = c(1, 1, 2, 3), x = dta_num(c(1, .a, 3, 4), label = "X", labels = c(One = 1)), s = c("a", "b", "", "d"))
  groups <- list(1:2, 3L, 4L)
  strings <- list("a", NA_character_, "b")
  numbers <- list(c(1, NaN), 2L, NA)
  run <- function() {
    list(.Call(C_dta_slice, d$x, c(4L, 2L)), .Call(C_dta_combine, strings, groups, 4L), .Call(C_dta_combine, numbers, groups, 4L),
         .Call(C_dta_fold, "mean", TRUE, d$x, "-", d$x, groups, NULL, 4L), .Call(C_dta_fold, "index", FALSE, NULL, NULL, NULL, groups, NULL, 4L),
         .Call(C_dta_fold, "sum", FALSE, d$x, NULL, NULL, list(1L, 2L), c(4L, 2L), 2L))
  }
  want <- run()
  expect_identical(want[[2]][[1]], c("a", "a", "", "b"))
  expect_identical(want[[3]], list(c(1, NA, 2, NA), 1L, c(FALSE, FALSE, TRUE, FALSE, TRUE)))
  # The first group's rows are R's to fill.
  expect_identical(want[[4]], list(c(NA, NA, 0, 0), 1L))
  expect_identical(want[[6]][[2]], 1:2)
  gctorture(TRUE)
  on.exit(gctorture(FALSE))
  got <- run()
  gctorture(FALSE)
  expect_true(same_bits(got, want))
  expect_null(.Call(C_dta_combine, list("a", 1, NA), groups, 4L))
  expect_null(.Call(C_dta_combine, list(1, NULL, NA), groups, 4L))
  expect_identical(.Call(C_dta_combine, list(NA, NA, NA), groups, 4L)[[1]], rep(NA, 4))
  expect_error(.Call(C_dta_combine, list(1, 1, 1), groups, 3L), "a row the column does not")
  expect_error(.Call(C_dta_combine, list(1), groups, 4L), "a value for each group")
  expect_error(.Call(C_dta_combine, list(1:3, 1, 1), groups, 4L), "does not fit its rows")
  expect_error(.Call(C_dta_fold, "mean", TRUE, d$x, NULL, NULL, list(1L, 5L), NULL, 4L), "a row the column does not")
  expect_error(.Call(C_dta_fold, "mean", TRUE, d$x, NULL, NULL, list(1L, 2L), c(1L, 9L), 2L), "a row the column does not")
  expect_error(.Call(C_dta_fold, "mean", TRUE, d$x, "-", 1, groups, NULL, 4L), "a row the column does not")
  expect_error(.Call(C_dta_fold, "mean", TRUE, d$x, "-", "a", groups, NULL, 4L), "not a value for groups")
  expect_error(.Call(C_dta_fold, "median", TRUE, d$x, NULL, NULL, groups, NULL, 4L), "not a value for groups")
  expect_error(.Call(C_dta_fold, "mean", TRUE, d$s, NULL, NULL, groups, NULL, 4L), "not a value for groups")
})

# The dta_num class: a double vector whose `.` is NA_real_ and whose `.a`
# to `.z` are NAs carrying the letter in their payload (ADR 0003), with
# the attributes `label`, `format`, `storage`, `labels` and `label_set`.

DTA_ATTRIBUTES <- c("label", "format", "storage", "labels", "label_set")
MISSING_NAMES <- c(".", paste0(".", letters))

#' A Stata numeric column
#'
#' @param x Numbers; `NA` is `.`, and `.a` to `.z` (such as
#'   `dtatools::.d`) keep their codes.
#' @param labels Value labels: a named vector of codes, names the text.
#' @param label Variable label.
#' @param storage `"byte"`, `"int"`, `"long"`, `"float"` or `"double"`;
#'   by default `long` for integers, `byte` for logicals, else `double`.
#' @param format Display format, such as `"%9.0g"`.
#' @return A `dta_num` vector.
#' @details When either operand is a `dta_num`, missing values behave as
#'   in Stata, and R's `NA` on the other side counts as `.`. Comparisons
#'   never give NA and put missing values above every number (`.` < `.a`
#'   < ... < `.z`). Arithmetic and math functions are R's on the numbers
#'   (so `round(x, 1)` rounds to one digit, `%%` is R's), but give `.` for
#'   any missing operand and for results Stata cannot hold (`NaN`, `Inf`),
#'   as a new `dta_num` without labels. In `&`, `|` and `!` a value is true
#'   when it is nonzero or missing. `sum()`, `mean()`, `max()` and the
#'   like keep R's rules. For `pmax()` and `pmin()`, use [dta_pmax()]
#'   and [dta_pmin()].
#'
#'   In a tibble, a column with value labels (`<dta+lbl>`) shows each
#'   value with its label, `1 [Low]` or `.d [Don't know]`, as haven's
#'   labelled columns do. `print(x)` lists the labels after the values.
#' @examples
#' x <- dta_num(c(1, 5, NA, .d), labels = c(Low = 1, High = 5), label = "Score")
#' x > 3          # missing values are above every number, as in Stata
#' sort(x)        # 1 5 . .d
#' x + 1          # any missing operand gives .
#' @export
dta_num <- function(x = double(), labels = NULL, label = NULL, storage = NULL, format = NULL) {
  if (!is.numeric(x) && !is.logical(x)) stop("dta_num: x must be numeric or logical")
  storage <- storage %||% attr(x, "storage", exact = TRUE) %||%
    if (is.logical(x)) "byte" else if (is.integer(x)) "long" else "double"
  out <- as.double(x)
  attributes(out) <- NULL
  attr(out, "label") <- label %||% attr(x, "label", exact = TRUE)
  attr(out, "format") <- format %||% attr(x, "format", exact = TRUE)
  attr(out, "storage") <- storage
  if (!is.null(labels)) {
    if (is.null(names(labels))) stop("dta_num: labels must be named")
    # A factor's numbers are its levels' positions, not the codes it shows.
    # Nor are a Date's days the codes it shows; a dta_num, as c(.d, 1) makes, is numbers.
    if ((is.object(labels) && !inherits(labels, "dta_num")) || !is.numeric(unclass(labels))) {
      stop("dta_num: labels must be numbers named by their text")
    }
    attr(out, "labels") <- stats::setNames(as.double(unclass(labels)), names(labels))
  }
  class(out) <- "dta_num"
  out
}

# Copy the dta_num attributes of `from` onto the plain vector `x`.
# R gives a vector of 64 or more values new attributes on a wrapper that
# shares its data, which C code cannot ask for, so only shorter ones (a
# prototype, a group's values) go to C.
restore <- function(x, from) {
  if (length(x) < 64L) return(.Call(C_dta_restore, x, from))
  for (a in DTA_ATTRIBUTES) attr(x, a) <- attr(from, a, exact = TRUE)
  class(x) <- "dta_num"
  x
}

# The numbers alone: a plain double, every missing code as an NA.
numbers <- function(x) {
  x <- unclass(x)
  attributes(x) <- NULL
  x
}

# Missing codes: 0 for a number, 1 for `.`, 2 to 27 for `.a` to `.z`.
# Works on any numeric vector, classed or not.
dta_codes <- function(x) .Call(C_dta_codes, x)

# Keys that compare and sort as Stata does: numbers as themselves, `.`
# to `.z` as 27 increasing doubles above every number Stata stores.
# With keep_na, `.` stays NA, as match() needs (see mtfrm.dta_num).
dta_keys <- function(x, keep_na = FALSE) .Call(C_dta_keys, x, keep_na)

# The text Stata shows for each value: 3, 1.5, ., .a.
code_text <- function(x) {
  v <- numbers(x)
  codes <- dta_codes(x)
  v <- v + 0  # -0 shows as 0
  out <- ifelse(is.finite(v) & v == round(v) & abs(v) < 1e15, sprintf("%.0f", v), as.character(v))
  out[codes > 0] <- MISSING_NAMES[codes[codes > 0]]
  out
}

# C (src/ops.c) does every operator but `^`, `%%` and `%/%` on plain
# operands: dta_nums, numbers and logicals without names or dims, of one
# length or one value. It gives NULL for the rest, which the R code below
# handles or refuses; the two must give the same values.
#' @export
Ops.dta_num <- function(e1, e2) {
  out <- if (!missing(e2)) {
    .Call(C_dta_ops, e1, e2, .Generic)
  } else {
    switch(.Generic,
      `-` = .Call(C_dta_ops, e1, -1, "*"),
      `+` = .Call(C_dta_ops, e1, 1, "*"),
      `!` = .Call(C_dta_ops, e1, 0, "==")
    )
  }
  if (!is.null(out)) return(out)
  if (.Generic %in% c("==", "!=", "<", "<=", ">", ">=")) {
    if (is.character(e1) || is.character(e2)) {
      # NA is `.`, as `x == NA` has it.
      text <- function(e) if (inherits(e, "dta_num")) code_text(e) else replace(e, is.na(e), ".")
      return(get(.Generic)(text(e1), text(e2)))
    }
    # Stata's comparisons: never NA; missing values above every number.
    return(get(.Generic)(dta_keys(e1), dta_keys(e2)))
  }
  plain <- function(e) if (inherits(e, "dta_num")) named_numbers(e) else e
  if (.Generic %in% c("&", "|", "!")) {
    # As in Stata, a value is true when nonzero or missing (R's NA too).
    truthy <- function(e) {
      v <- plain(e)
      if (!is.numeric(v) && !is.logical(v)) {
        stop("dtatools: ", .Generic, " needs numbers or logicals, not ", class(e)[[1]], call. = FALSE)
      }
      is.na(v) | v != 0
    }
    if (missing(e2)) return(!truthy(e1))
    return(get(.Generic)(truthy(e1), truthy(e2)))
  }
  # Arithmetic: R's operation on the numbers, but any missing operand,
  # and any result Stata cannot hold (NaN, Inf), is `.`. (R's own rules
  # give NA^0 == 1 and 1^NA == 1.)
  if (missing(e2)) return(stata_number(get(.Generic)(plain(e1))))
  a <- plain(e1)
  b <- plain(e2)
  r <- get(.Generic)(a, b)
  r[is.na(a) | is.na(b)] <- NA
  stata_number(r)
}

# R's function on the numbers (so round() is R's, to digits), with
# missing values as Stata's: `.` in, or NaN or Inf out, gives `.`. Stata
# gives `.` without a warning where R warns "NaNs produced".
#' @export
Math.dta_num <- function(x, ...) stata_number(suppressWarnings(get(.Generic)(named_numbers(x), ...)))

#' Parallel maxima and minima of Stata numbers
#'
#' R's `pmax()` and `pmin()` on the numbers, with missing values as in
#' Stata's arithmetic: every missing result is `.`, never `.a` to `.z`,
#' and the result is a new `dta_num` (storage double, no labels, label or
#' format), as from `x + y`.
#'
#' Base `pmax()` and `pmin()` given a `dta_num` run slower R code that
#' keeps a letter where every argument is missing (the last argument's,
#' so the result depends on their order) and copies the first argument's
#' labels onto the result.
#'
#' @param ... `dta_num` vectors, doubles, integers or logicals, recycled
#'   to a common length as `pmax()` recycles them. R's `NA` and `NaN` are `.`.
#' @param na.rm `FALSE`: a row with any missing value gives `.`. `TRUE`:
#'   missing values are skipped, and a row with no number gives `.`.
#' @return A `dta_num` vector, named as the first argument when it is as
#'   long as the result. An infinite result is `.`; an infinite argument
#'   that is not the result does not matter.
#' @examples
#' x <- dta_num(c(1, 5, NA, NA))
#' y <- dta_num(c(2, .a, .b, NA))
#' dta_pmax(x, y)                # 2 . . .
#' dta_pmax(x, y, na.rm = TRUE)  # 2 5 . .
#' dta_pmin(x, 3, na.rm = TRUE)  # 1 3 3 3
#' @export
dta_pmax <- function(..., na.rm = FALSE) parallel_extreme(base::pmax, "dta_pmax", list(...), na.rm)

#' @rdname dta_pmax
#' @export
dta_pmin <- function(..., na.rm = FALSE) parallel_extreme(base::pmin, "dta_pmin", list(...), na.rm)

# Base pmax or pmin on the plain numbers (its fast C code, which a
# classed argument would bypass), then every NA, NaN or Inf made `.`.
parallel_extreme <- function(f, name, args, na.rm) {
  if (!isTRUE(na.rm) && !isFALSE(na.rm)) stop(name, ": na.rm must be TRUE or FALSE", call. = FALSE)
  plain <- lapply(args, function(a) {
    if ((!is.numeric(a) && !is.logical(a) && !is.null(a)) ||
        (is.object(a) && !inherits(a, "dta_num")) || !is.null(dim(a))) {
      stop(name, ": arguments must be numbers, not ", class(a)[[1]], call. = FALSE)
    }
    named_numbers(a)
  })
  stata_number(do.call(f, c(plain, na.rm = na.rm)))
}

# The numbers with their names, so R's operations name results as usual.
named_numbers <- function(x) {
  v <- numbers(x)
  names(v) <- names(x)
  v
}

# A new dta_num from the result of arithmetic: every NA, NaN or Inf is `.`
# (an NA without a letter), as in Stata. No labels, label or format; the
# names R gave the result.
stata_number <- function(x) {
  nm <- names(x)
  x <- as.double(x)
  attributes(x) <- NULL
  x[!is.finite(x)] <- NA_real_
  out <- dta_num(x)
  names(out) <- nm
  out
}

#' @export
`[.dta_num` <- function(x, ...) restore(NextMethod(), x)

#' @export
`[[.dta_num` <- function(x, ...) restore(NextMethod(), x)

#' @export
rep.dta_num <- function(x, ...) restore(NextMethod(), x)

# Assigned values are numbers: R stores a factor's level positions, and
# a dta_num's labels would be dropped, so one with other text for a code
# is an error.
#' @export
`[<-.dta_num` <- function(x, ..., value) {
  plain_or_dta(value, "cannot assign to a dta_num a ")
  if (inherits(value, "dta_num")) merged_labels(list(attr(x, "labels", exact = TRUE), attr(value, "labels", exact = TRUE)))
  NextMethod()
}

#' @export
`[[<-.dta_num` <- `[<-.dta_num`

# As base R's method, so that ave(x, g) is fast: a loop over the groups,
# but on the plain numbers, since each `[<-.dta_num` copies all of x. The
# groups' values mostly share one label set, so it is checked once.
#' @export
`split<-.dta_num` <- function(x, f, drop = FALSE, ..., value) {
  attrs <- attributes(x)
  labels <- attr(x, "labels", exact = TRUE)
  checked <- NULL
  rows <- split(seq_along(x), f, drop = drop, ...)
  x <- unclass(x)
  n <- length(value)
  j <- 0
  for (i in rows) {
    j <- j %% n + 1  # values are reused in turn, as in base R
    v <- value[[j]]
    plain_or_dta(v, "cannot assign to a dta_num a ")
    if (inherits(v, "dta_num")) {
      set <- attr(v, "labels", exact = TRUE)
      # single.NA = FALSE, or `.a` and `.b` would be the same.
      if (!identical(set, checked, single.NA = FALSE)) merged_labels(list(labels, set))
      checked <- set
    }
    x[i] <- v
  }
  attributes(x) <- attrs
  x
}

# NULL, a dta_num, or plain numbers or logicals; anything else is an
# error starting `what`. A factor's numbers are its levels' positions, a
# Date's are days from 1970, and a list or string would become text.
plain_or_dta <- function(a, what) {
  if (is.null(a) || inherits(a, "dta_num")) return(invisible())
  if (is.object(a) || !(is.numeric(a) || is.logical(a))) {
    stop(what, if (is.object(a)) class(a)[[1]] else typeof(a), "; convert it to numbers first", call. = FALSE)
  }
}

#' @export
c.dta_num <- function(..., recursive = FALSE, use.names = TRUE) {
  args <- list(...)
  for (a in args) plain_or_dta(a, "c(): cannot combine a dta_num with ")
  parts <- lapply(args, function(x) {
    names <- if (use.names) names(x)
    x <- unclass(x)
    attributes(x) <- NULL
    names(x) <- names
    x
  })
  with_attributes(unlist(parts, use.names = use.names), combined_attributes(args))
}

# The dta_num attributes of several vectors combined: the first label,
# format and label set found; storage that holds every dta_num's values;
# and the union of their value labels, a code with two texts being an
# error (as dtaparser's labelled columns combine).
combined_attributes <- function(parts) {
  plain <- Filter(function(p) !inherits(p, "dta_num") && (is.numeric(p) || is.logical(p)), parts)
  parts <- Filter(function(p) inherits(p, "dta_num"), parts)
  first <- function(a) {
    for (p in parts) if (!is.null(v <- attr(p, a, exact = TRUE))) return(v)
    NULL
  }
  storages <- vapply(parts, function(p) attr(p, "storage", exact = TRUE) %||% "double", "")
  # Plain numbers widen the storage to hold them; a float takes no plain
  # number, which could round.
  values <- as.double(unlist(plain))
  storage <- common_storage(storages)
  storage <- if (storage == "float" && any(!is.na(values))) "double" else widened(storage, values)
  labels <- merged_labels(lapply(parts, attr, "labels", exact = TRUE))
  # A set name stays only with its own labels: other columns may share
  # the set, and save_dta() refuses one set with two contents.
  set <- NULL
  for (p in parts) {
    if (is.null(set <- attr(p, "label_set", exact = TRUE))) next
    if (!same_labels(attr(p, "labels", exact = TRUE), labels)) set <- NULL
    break
  }
  list(label = first("label"), format = first("format"), storage = storage, labels = labels, label_set = set)
}

same_labels <- function(a, b) {
  length(a) == length(b) && setequal(paste(dta_keys(a), names(a)), paste(dta_keys(b), names(b)))
}

# The narrowest storage holding every one of `storages`: the widest, but
# double for long with float, which rounds past 2^24.
common_storage <- function(storages) {
  at <- match(storages, STORAGE_ORDER)
  if (!length(at) || anyNA(at)) return("double")
  storage <- STORAGE_ORDER[[max(at)]]
  if (storage == "float" && "long" %in% storages) "double" else storage
}

merged_labels <- function(sets) {
  sets <- Filter(Negate(is.null), sets)
  if (length(sets) < 2) return(if (length(sets)) sets[[1]])
  out <- sets[[1]]
  for (set in sets[-1]) {
    at <- match(dta_keys(set), dta_keys(out))
    clash <- which(!is.na(at) & names(set) != names(out)[at])
    if (length(clash)) {
      k <- clash[[1]]
      stop("dtatools: cannot combine labels: ", code_text(set[k]), " is \"", printable(names(out)[at[k]]),
           "\" in one and \"", printable(names(set)[k]), "\" in the other; relabel one first", call. = FALSE)
    }
    out <- c(out, set[is.na(at)])
  }
  out
}

widen_to <- function(x, storage) {
  attr(x, "storage") <- common_storage(c(attr(x, "storage", exact = TRUE) %||% "double", storage))
  x
}

with_attributes <- function(x, attrs) {
  for (a in DTA_ATTRIBUTES) attr(x, a) <- attrs[[a]]
  class(x) <- "dta_num"
  x
}

#' @export
duplicated.dta_num <- function(x, incomparables = FALSE, ...) {
  # fromLast and incomparables were ignored.
  if (!isFALSE(incomparables)) incomparables <- dta_keys(incomparables)
  duplicated(dta_keys(x), incomparables = incomparables, ...)
}

#' @export
unique.dta_num <- function(x, incomparables = FALSE, ...) x[!duplicated.dta_num(x, incomparables, ...)]

#' @export
mtfrm.dta_num <- function(x) dta_keys(x, keep_na = TRUE)

#' @export
xtfrm.dta_num <- function(x) dta_keys(x)

#' @export
as.character.dta_num <- function(x, ...) code_text(x)

#' @export
format.dta_num <- function(x, ...) {
  out <- format(numbers(x), ...)
  codes <- dta_codes(x)
  if (any(codes > 0)) out[codes > 0] <- format(MISSING_NAMES[codes[codes > 0]], width = max(nchar(out)))
  names(out) <- names(x)
  out
}

# unname(format(x)[1:n]), making no text for the other values. format()
# gives all values the width and decimals the whole column needs, and
# format.info() finds those without making text.
format_first <- function(x, n) {
  layout <- format.info(x)
  # formatC() warns from 50 decimals, which only a high `scipen` gives.
  if (layout[2] >= 50) return(unname(format(x)[seq_len(n)]))
  first <- numbers(x[seq_len(n)])
  out <- formatC(first + 0, width = layout[1], digits = layout[2], format = if (layout[3] > 0) "e" else "f")
  codes <- dta_codes(first)
  out[codes > 0] <- format(MISSING_NAMES[codes[codes > 0]], width = layout[1])
  out
}

#' @export
print.dta_num <- function(x, ...) {
  label <- attr(x, "label", exact = TRUE)
  if (!is.null(label)) cat("<", printable(label), ">\n", sep = "")
  # R shows the first max.print values, and one more rather than omit one.
  most <- getOption("max.print") + 1
  # A subclass may have its own format().
  if (length(x) <= most || !identical(class(x), "dta_num")) {
    text <- format(x)
  } else {
    # The rest stay "", for R to count in its line on what it omitted.
    text <- character(length(x))
    text[seq_len(most)] <- format_first(x, most)
    names(text) <- names(x)
  }
  print(text, quote = FALSE)
  labels <- attr(x, "labels", exact = TRUE)
  if (length(labels)) {
    labels <- labels[order(dta_keys(labels))]
    cat("\nLabels:\n")
    print(data.frame(value = code_text(labels), label = names(labels)), row.names = FALSE)
  }
  invisible(x)
}

# In a tibble, a labelled column shows each code with its label, as
# haven's labelled columns do: `1 [Yes]`, `.r [Refused]`. The codes are
# right-aligned and the labels dimmed; a narrow column cuts the labels
# short first.
pillar_shaft.dta_num <- function(x, ...) {
  labels <- attr(x, "labels", exact = TRUE)
  if (!length(labels)) return(NextMethod())
  codes <- trimws(format(x))
  codes <- formatC(codes, width = max(0L, nchar(codes)))
  text <- printable(val_label(x))
  shown <- ifelse(is.na(text), "", pillar::style_subtle(paste0(" [", text, "]")))
  pillar::new_pillar_shaft_simple(paste0(codes, shown), align = "left",
                                  min_width = max(0L, nchar(codes)) + if (any(!is.na(text))) 4L else 0L)
}

#' @export
as.data.frame.dta_num <- function(x, ...) as.data.frame.vector(x, ...)

# vctrs: slicing, combining and grouping keep the class, the attributes,
# and `.a` apart from `.b` (tibble's own `[` goes through these).

vec_proxy.dta_num <- function(x, ...) numbers(x)
vec_restore.dta_num <- function(x, to, ...) restore(x, to)
# `.` is NA, so vctrs takes it as missing (coalesce(), drop_na()); `.a` to `.z` keep their keys.
vec_proxy_equal.dta_num <- function(x, ...) dta_keys(x, keep_na = TRUE)
vec_proxy_compare.dta_num <- function(x, ...) dta_keys(x)
vec_proxy_order.dta_num <- function(x, ...) dta_keys(x)
vec_ptype_abbr.dta_num <- function(x, ...) if (length(attr(x, "labels", exact = TRUE))) "dta+lbl" else "dta"
# vctrs asks for the prototype four times for each pair of columns it
# combines; without a method it slices the column each time. The C
# functions here give NULL for what they leave to the R code.
vec_ptype.dta_num <- function(x, ...) .Call(C_dta_ptype, x) %||% vctrs::vec_slice(x, 0L)
vec_ptype2.dta_num.dta_num <- function(x, y, ...) {
  .Call(C_dta_ptype2, x, y) %||% with_attributes(double(), combined_attributes(list(x, y)))
}
# Plain numbers' values are not known here, so the result is double,
# which holds them all (R's integers pass long's limit).
vec_ptype2.dta_num.double <- function(x, y, ...) widen_to(restore(double(), x), "double")
vec_ptype2.double.dta_num <- function(x, y, ...) widen_to(restore(double(), y), "double")
vec_ptype2.dta_num.integer <- function(x, y, ...) widen_to(restore(double(), x), "double")
vec_ptype2.integer.dta_num <- function(x, y, ...) widen_to(restore(double(), y), "double")
vec_ptype2.dta_num.logical <- function(x, y, ...) restore(double(), x)
vec_ptype2.logical.dta_num <- function(x, y, ...) restore(double(), y)
vec_cast.dta_num.dta_num <- function(x, to, ...) {
  out <- .Call(C_dta_cast, x, to)
  # An empty one for a longer `x` says that `to` holds it as it is.
  if (!is.null(out)) return(if (length(out) == length(x)) out else restore(numbers(x), to))
  # A code `x` labels otherwise would show `to`'s text (rows_update()).
  from <- attr(x, "labels", exact = TRUE)
  into <- attr(to, "labels", exact = TRUE)
  # single.NA = FALSE, or `.a` and `.b` would be the same.
  if (!is.null(from) && !identical(from, into, single.NA = FALSE)) {
    merged_labels(list(into, from))
    # A value `x` labels and `to` does not would lose its label.
    lost <- from[dta_keys(from) %in% setdiff(dta_keys(x), dta_keys(into))]
    if (length(lost)) {
      stop("dtatools: cannot cast: ", code_text(lost[1]), " is labelled \"", printable(names(lost)[[1]]),
           "\" here but not in the column it goes into; label it there first", call. = FALSE)
    }
  }
  fits_storage(x, to)
  restore(numbers(x), to)
}
vec_cast.dta_num.double <- function(x, to, ...) {
  fits_storage(x, to)
  restore(numbers(x), to)
}
vec_cast.dta_num.integer <- function(x, to, ...) {
  fits_storage(x, to)
  restore(as.double(x), to)
}

# A float column holds only floats: a number cast into one would be
# rounded when saved (16777217 written as 16777216).
fits_storage <- function(x, to) {
  if (!identical(attr(to, "storage", exact = TRUE), "float")) return(invisible())
  v <- as.double(numbers(x))
  v <- v[!is.na(v)]
  # 2^127 and up are float's missing codes, which the writer refuses.
  off <- v[v != readBin(writeBin(v, raw(), size = 4), "double", n = length(v), size = 4) | abs(v) >= 2^127]
  if (length(off)) {
    stop("dtatools: cannot cast: a float column cannot hold ", format(off[[1]], digits = 17),
         " exactly; make the column double first", call. = FALSE)
  }
}
vec_cast.dta_num.logical <- function(x, to, ...) restore(as.double(x), to)
vec_cast.double.dta_num <- function(x, to, ...) numbers(x)

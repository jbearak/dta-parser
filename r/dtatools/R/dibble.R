#' Stata-typed tibbles
#'
#' A dibble is a tibble whose numeric columns are `dta_num`. `read_dta`
#' returns one. `dibble()` builds one from plain columns, following
#' `tibble()` for names and recycling, so fixtures need no classes:
#' doubles become `dta_num` with storage `double`, integers `long`,
#' logicals `byte`; `.a` to `.z` written inline (`c(1, NA, .d)`) keep
#' their codes; a factor becomes character; a `Date` becomes days since
#' 1960-01-01 with format `%td`; a haven `labelled` column keeps its
#' labels; character columns stay character. Any other class is an
#' error. `as_dibble()` converts a data frame by the same rules, keeping
#' its `label`, `timestamp`, `notes`, `characteristics` and `sort_order`
#' attributes (see [read_dta()]). Assigning into a dibble with `$<-`,
#' `[[<-` or tibble's other forms stores values as given;
#' `d[i, name] := value` and `d[i, name] <- value` convert them and follow
#' Stata's `generate` and `replace` (see [dibble-assign]).
#'
#' @param ... Columns, as for `tibble::tibble()`.
#' @param x A data frame.
#' @return A dibble.
#' @examples
#' dibble(x = c(1, NA, .d), when = as.Date("2024-03-01"), s = "a")
#' @export
dibble <- function(...) as_dibble(tibble::tibble(...))

#' @rdname dibble
#' @export
as_dibble <- function(x) {
  keep <- c("label", "timestamp", "notes", "characteristics", "sort_order")
  meta <- lapply(keep, function(a) attr(x, a, exact = TRUE))
  # By position: by name, a second column of one name got the first's data.
  cols <- lapply(seq_along(x), function(i) dta_column(x[[i]], names(x)[[i]]))
  names(cols) <- names(x)
  # new_tibble() does not check that each column has a value per row, so
  # a data frame whose row names say fewer rows than its columns hold
  # gave a dibble of mismatched columns.
  for (i in seq_along(cols)) {
    if (length(cols[[i]]) != nrow(x)) {
      stop("dibble: column ", names(x)[[i]], " does not hold one value per row (", nrow(x), " rows)")
    }
  }
  out <- tibble::new_tibble(cols, nrow = nrow(x), class = "dibble")
  for (i in seq_along(keep)) attr(out, keep[[i]]) <- meta[[i]]
  out
}

dta_column <- function(x, name) {
  # dta_num() and a character column would keep a matrix's cells as one
  # column of them all.
  if (!is.null(dim(x))) stop("dibble: cannot make column ", name, ", of ", length(dim(x)), " dimensions, a Stata column")
  if (inherits(x, "dta_num") || is.character(x)) return(x)
  if (is.factor(x)) return(as.character(x))
  if (inherits(x, "Date")) {
    days <- as.numeric(x - as.Date("1960-01-01"))
    return(dta_num(days, label = attr(x, "label", exact = TRUE), storage = "long", format = "%td"))
  }
  if (inherits(x, "haven_labelled")) {
    return(dta_num(as.double(unclass(x)), labels = attr(x, "labels", exact = TRUE),
                   label = attr(x, "label", exact = TRUE)))
  }
  if (is.object(x)) stop("dibble: cannot make column ", name, " of class ", class(x)[[1]], " a Stata column")
  if (is.numeric(x) || is.logical(x)) return(dta_num(x))
  stop("dibble: cannot make column ", name, " a Stata column")
}

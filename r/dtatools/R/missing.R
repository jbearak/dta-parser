#' Stata's missing values
#'
#' `is_missing()` is TRUE for `.` and `.a` to `.z` (and for `""` in a
#' character vector, as in Stata). `is_tagged_missing()` is TRUE for `.a`
#' to `.z`, or for the letters in `tag`. Both read the codes from any
#' numeric vector, so they work on plain doubles such as `c(NA, .i)`.
#'
#' `%in%` and `match()` keep the codes apart only when both sides are
#' `dta_num` or plain numbers: base R transforms only classed values for
#' matching, so in `x %in% c(1, .a)` (a plain double, since `c()` takes
#' its class from `1`) the `.a` is just `NA`. Put a code first,
#' `c(.a, 1)`, or use [dta_setdiff()] and friends, which read the codes
#' from plain doubles too.
#'
#' @param x A vector.
#' @param tag Letters, such as `"g"`; NULL for any of them.
#' @return A logical vector as long as `x`.
#' @examples
#' x <- c(1, NA, .a, .z)
#' is_missing(x)
#' is_tagged_missing(x)
#' is_tagged_missing(x, "z")
#' @export
is_missing <- function(x) {
  dict <- if (is.character(x)) dictionary(x)
  if (!is.null(dict)) return((dict$values == "")[dict$codes + 1L])
  if (is.character(x)) return(unname(!is.na(x) & x == ""))
  if (is.double(x)) return(.Call(C_dta_is_missing, x))
  dta_codes(x) > 0
}

#' @rdname is_missing
#' @export
is_tagged_missing <- function(x, tag = NULL) {
  codes <- dta_codes(x)
  if (is.null(tag)) return(codes >= 2)
  codes %in% (match(tag, letters) + 1)
}

#' Stata's extended missing values `.a` to `.z`
#'
#' `.a`, `.b`, ..., `.z` are the 26 extended missing values, each a
#' one-element [dta_num()]. Write them where you would write a number:
#' `c(1, NA, .d)` is a column holding 1, `.` and `.d`, and
#' `x[i] <- .r` makes a value `.r`. Each is an `NA` with its letter
#' stored in the bits of the `NA` (as in haven's `tagged_na()`), so base R
#' sees `NA` and dtatools sees the letter.
#'
#' @format A `dta_num` of length 1.
#' @seealso [is_tagged_missing()], [dta_num()]
#' @examples
#' x <- dta_num(c(1, NA, .d))
#' is_tagged_missing(x, "d")
#' @name extended-missing
#' @aliases .a .b .c .d .e .f .g .h .i .j .k .l .m .n .o .p .q .r .s .t .u .v .w .x .y .z
NULL

# `.a` to `.z`, as one-element dta_num vectors. Built in plain R at
# install time: NA_real_ with the letter in bits 32 to 39.
tagged_na <- function(letter) {
  bytes <- c(as.raw(c(0xa2, 0x07, 0, 0)), charToRaw(letter), as.raw(c(0, 0xf0, 0x7f)))
  readBin(bytes, "double", size = 8, endian = "little")
}
for (letter in letters) assign(paste0(".", letter), dta_num(tagged_na(letter)))
rm(letter)

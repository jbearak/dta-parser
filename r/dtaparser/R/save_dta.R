#' Write a data frame as a Stata .dta file (release 118)
#'
#' Writes what [read_dta()] returns, and any other data frame, as release
#' 118. Only the columns' types and attributes say how; nothing depends
#' on the package that made them.
#'
#' **Numbers.** A numeric column keeps its `storage` attribute when it
#' has one (dtatools' `dta_num` columns do); otherwise integers are
#' written as long, doubles as double and logicals as byte. An integer
#' column holding a value past what a long holds (-2,147,483,647 to
#' 2,147,483,620; the 27 values above are Stata's missing values) is
#' written as double, which holds every integer exactly. `NA` is
#' `.`, and a tagged NA ([tagged_na()]) is its letter, `.a` to `.z`. A
#' value that does not fit a `storage` attribute's type is an error.
#'
#' **Value labels.** A column's `labels` attribute, as a
#' [`dtaparser_labelled`][with_labels] column has, is written as a value
#' label set named by its `label_set` attribute or else the column's
#' name; `.a` to `.z` may be labelled. Columns sharing a set must have
#' the same labels. A column named after a set that another column names
#' with other labels takes a name such as `x_2` for its own set.
#'
#' **Dates.** A `Date` is written as days since 1 January 1960 with
#' display format `%td`: as long when every day is a whole number, as
#' double otherwise. A `POSIXct` is written as milliseconds since
#' 1960 as double, with `%tc`. Stata's datetimes have no time zone, so
#' the clock time written is the UTC one, which is what `read_dta()`
#' gives back. A `format` or `storage` attribute takes the place of
#' either default; the format must be a `%td` one for a `Date` and a
#' `%tc` one for a `POSIXct`, as `read_dta()` reads them back.
#'
#' **Factors.** A factor is written as Stata's `encode` would make it:
#' codes 1 to k, stored as long, labelled with the levels in order. A
#' factor from `read_dta(factors = TRUE)` therefore comes back with
#' codes 1 to k, not the file's own codes, which that read did not
#' keep. To keep them, read with `factors = FALSE`, the default.
#'
#' Each factor also gets a characteristic, `dtaparser_factor`, saying
#' whether it was ordered and naming its label set (`"ordered size"`),
#' so that [read_dta()] reads it back as the same factor. Stata keeps
#' the characteristic, and other readers do not act on it. Markers already in
#' the `characteristics` attribute, `dtaparser_factor` and the
#' `dtaparser_categorical` that datakit wrote for a categorical,
#' are dropped and written afresh, so a column that is no longer a factor
#' loses its marker.
#'
#' **Strings.** Character columns are strN, or strL beyond 2045 bytes;
#' `NA` is written as `""`, since Stata strings have no missing value.
#' Strings are written as UTF-8: those marked latin1 are converted (see
#' [enc2utf8()]).
#'
#' Other classes, such as `POSIXlt`, `difftime` or lists, are an error,
#' except numeric ones such as `units` or `ts`: their numbers are written
#' and the class is dropped.
#'
#' **Names.** A column named with a word Stata reserves (`_all`, `_b`,
#' `byte`, `_coef`, `_cons`, `double`, `float`, `if`, `in`, `int`,
#' `long`, `_n`, `_N`, `_pi`, `_pred`, `_rc`, `_skip`, `strL`, `using`,
#' `with`, or `str` followed by digits) is written as named, with a
#' warning, since Stata cannot use the variable until it is renamed.
#'
#' **Metadata.** A column's `label` attribute is its variable label and
#' its `format` its display format. The data frame's attributes give the
#' file's: `label`, `notes`, `characteristics` (a data frame with
#' character columns `variable`, `name`, `value`; those of variables not
#' in `data` are dropped), `sort_order` (column names; only its leading
#' keys found in `data` and followed by its rows are written, so rows
#' reordered after reading are not written as sorted) and `timestamp`,
#' written as given.
#' Without a `timestamp` attribute the file is stamped with the current
#' time.
#'
#' @param data A data frame, such as one `read_dta()` returned.
#' @param file Path to write. The file is written beside it and renamed
#'   over it once whole, so a failed write leaves any file already there;
#'   a link is followed to the file it points to.
#' @return `file`, invisibly.
#' @seealso [read_dta()] to read it back.
#' @examples
#' df <- data.frame(
#'   id = 1:3,
#'   smoker = with_labels(c(1, 0, tagged_na("d")),
#'                        c(No = 0, Yes = 1, tagged_na(c("Don't know" = "d"))),
#'                        label = "Smokes daily"),
#'   seen = as.Date(c("2024-01-15", NA, "2024-03-02"))
#' )
#' attr(df, "label") <- "Smoking"
#' path <- tempfile(fileext = ".dta")
#' save_dta(df, path)
#' back <- read_dta(path)
#' val_label(back$smoker)  # "Yes" "No" "Don't know"
#' back$seen               # a Date again
#' @export
save_dta <- function(data, file) {
  stopifnot(is.data.frame(data))
  # Columns go to the writer as they are, without copies; it reads
  # doubles, integers, logicals and UTF-8 strings in place. Dates and
  # factors become the numbers Stata stores.
  cols <- Map(written_column, data, names(data))
  reserved <- names(data)[is_reserved_name(names(data))]
  if (length(reserved)) {
    warning("save_dta: ", paste0("\"", reserved, "\"", collapse = ", "),
            if (length(reserved) == 1) " is a word" else " are words",
            " Stata reserves; rename ", if (length(reserved) == 1) "it" else "them",
            " before using the file in Stata", call. = FALSE)
  }
  # Set names are UTF-8 where they name a set and where a column names
  # one, else a latin1 name would leave its column without labels.
  label_sets <- enc2utf8(vapply(cols, function(c) c$label_set, "", USE.NAMES = FALSE))
  # A column without a label_set names its set after itself. If a set
  # given by name already has that name with other labels, it takes an
  # unused name instead.
  named <- vapply(cols, function(c) isTRUE(c$named), NA, USE.NAMES = FALSE)
  set_of <- function(k) {
    labels <- in_code_order(cols[[k]]$labels)
    list(as.double(unclass(labels)), na_tag(unname(as.double(unclass(labels)))), enc2utf8(as.character(names(labels))))
  }
  # Only names some set is given by name are looked at: a wide file has
  # thousands of sets named after their columns.
  for (k in which(!named & nzchar(label_sets) & label_sets %in% label_sets[named])) {
    key <- label_sets[[k]]
    others <- which(named & label_sets == key)
    if (!length(others) || all(vapply(others, function(j) identical(set_of(j), set_of(k)), NA))) next
    i <- 2L
    repeat {
      new <- paste0(substr(key, 1, 32 - nchar(i) - 1), "_", i)
      if (!(new %in% label_sets)) break
      i <- i + 1L
    }
    label_sets[[k]] <- new
    cols[[k]]$label_set <- new
  }
  # Each set once, in the order columns first name it. Environments, as
  # a list looked up by name scans it: a file of thousands of sets, one
  # per column, spent a tenth of its write there.
  sets <- new.env(hash = TRUE, parent = emptyenv())
  tags <- new.env(hash = TRUE, parent = emptyenv())
  first <- logical(length(cols))
  for (k in seq_along(cols)) {
    c <- cols[[k]]
    key <- label_sets[[k]]
    if (!nzchar(key)) next
    # Sets that differ only in order are one set.
    labels <- in_code_order(c$labels)
    entry <- list(name = key, codes = as.double(unclass(labels)), texts = enc2utf8(as.character(names(labels))))
    # identical() takes every NA as one, so .a and .b are compared by tag.
    tag <- na_tag(unname(entry$codes))
    if (is.null(sets[[key]])) {
      first[[k]] <- TRUE
      sets[[key]] <- entry
      tags[[key]] <- tag
    } else if (!(identical(sets[[key]], entry) && identical(tags[[key]], tag))) {
      stop("save_dta: columns sharing label set \"", printable(key), "\" have different labels")
    }
  }
  sets <- lapply(label_sets[first], function(key) sets[[key]])
  # The writer takes NA text as "", and only the first of several, so
  # each text is checked here rather than changed without a word.
  text_attr <- function(name) {
    vapply(seq_along(data), function(k) {
      one_text(attr(data[[k]], name, exact = TRUE), paste0("the ", name, " of ", names(data)[[k]]))
    }, "", USE.NAMES = FALSE)
  }
  notes <- attr(data, "notes", exact = TRUE) %||% character()
  if (!is.character(notes) || anyNA(notes)) stop("save_dta: notes must be text, without NA")
  notes <- enc2utf8(notes)
  chars <- with_factor_marks(kept_characteristics(attr(data, "characteristics", exact = TRUE), names(data)), data, cols)
  chars <- lapply(c("variable", "name", "value"), function(n) enc2utf8(as.character(chars[[n]])))
  # Again after as.character: a factor with an NA level is not anyNA().
  if (anyNA(unlist(chars))) stop("save_dta: a characteristic's variable, name or value is NA")
  keys <- kept_sort_order(attr(data, "sort_order", exact = TRUE), names(data))
  timestamp <- one_text(attr(data, "timestamp", exact = TRUE) %||% stata_timestamp(Sys.time()), "the timestamp")
  spec <- list(
    columns = unname(lapply(cols, `[[`, "x")),
    names = enc2utf8(names(data)),
    storage = vapply(cols, function(c) c$storage, "", USE.NAMES = FALSE),
    formats = vapply(cols, function(c) enc2utf8(c$format), "", USE.NAMES = FALSE),
    labels = text_attr("label"),
    label_sets = label_sets,
    sets = unname(sets),
    data_label = one_text(attr(data, "label", exact = TRUE), "the data label"),
    timestamp = timestamp,
    notes = notes,
    characteristics = chars,
    sort_order = match(keys, names(data)) - 1L,
    nobs = as.double(nrow(data))
  )
  .Call(C_dta_write, path.expand(file), spec)
  invisible(file)
}

# `x` as one UTF-8 text, "" for NULL; an error for NA or several.
one_text <- function(x, what) {
  if (is.null(x)) return("")
  if (!is.character(x) || length(x) != 1 || is.na(x)) {
    stop("save_dta: ", printable(what), " must be one text, not NA or several")
  }
  enc2utf8(x)
}

# Days from 1960-01-01, Stata's origin, to 1970-01-01, R's.
DAYS_1960_TO_1970 <- 3653

# A Date's or POSIXct's own format must be one read_dta() reads back as
# that class (`%td...` or the old `%d...`, or `%tc...`): days written
# under `%tc` came back as milliseconds.
check_time_format <- function(format, what, unit, name) {
  if (is.null(format)) return()
  f <- sub("^%-?", "", format)
  if (startsWith(format, "%") && (startsWith(f, unit) || (unit == "td" && startsWith(f, "d")))) return()
  stop("save_dta: ", printable(name), " is ", what, " but its format ", printable(format),
       " is not a %", unit, " format; drop the format or give a %", unit, " one")
}

# What the writer gets for column `x` named `name`: the values, storage
# type, display format and value labels with their set's name ("" for
# none).
written_column <- function(x, name) {
  storage <- attr(x, "storage", exact = TRUE)
  format <- attr(x, "format", exact = TRUE)
  labels <- attr(x, "labels", exact = TRUE)
  label_set <- attr(x, "label_set", exact = TRUE)
  # An NA format was written as none, so a Date came back as a number.
  if (!is.null(format) && (!is.character(format) || length(format) != 1 || is.na(format))) {
    stop("save_dta: ", printable(name), "'s format must be one string")
  }
  # "" is no format: the writer gives a number's, so a Date read back as one.
  if (!is.null(format) && !nzchar(format)) format <- NULL
  if (!is.null(dim(x))) {
    # A matrix or array column would be written as one column of all its
    # cells.
    stop("save_dta: cannot write ", printable(name), ", a column of ", length(dim(x)), " dimensions")
  }
  if (is.factor(x)) {
    levels <- levels(x)
    # A label cannot be NA: the level would come back as "".
    if (anyNA(levels)) {
      stop("save_dta: ", printable(name), " has NA as a level; make those rows missing (NA) or name the level")
    }
    x <- as.integer(x)
    labels <- stats::setNames(as.double(seq_along(levels)), levels)
    storage <- storage %||% "long"
  } else if ((inherits(x, "Date") || inherits(x, "POSIXct") || is.character(x)) && !is.null(labels)) {
    # Stata labels only numbers, and these were dropped without a word.
    stop("save_dta: ", printable(name), " has value labels, which a .dta file holds only on numbers; ",
         "recode it as labelled numbers or drop its labels")
  } else if (inherits(x, "Date")) {
    check_time_format(format, "a Date", "td", name)
    x <- as.double(x) + DAYS_1960_TO_1970
    known <- x[is.finite(x)]
    storage <- storage %||% if (all(known == trunc(known))) "long" else "double"
    format <- format %||% "%td"
    labels <- NULL
  } else if (inherits(x, "POSIXct")) {
    check_time_format(format, "a POSIXct", "tc", name)
    # Seconds to milliseconds before the offset is added, which then adds
    # exactly: adding first rounds the milliseconds away.
    seconds <- as.double(x)
    x <- seconds * 1000 + DAYS_1960_TO_1970 * 86400000
    # read_dta() gave seconds (ms - offset) / 1000, which times 1000 can
    # miss the whole millisecond read by a hair: take the whole
    # millisecond back when it gives exactly these seconds.
    whole <- round(x)
    back <- is.finite(x) & (whole - DAYS_1960_TO_1970 * 86400000) / 1000 == seconds
    x[back] <- whole[back]
    storage <- storage %||% "double"
    format <- format %||% "%tc"
    labels <- NULL
  } else if (is.character(x)) {
    # The writer takes each string's bytes as UTF-8, so a string marked
    # latin1 (or native, in a locale that is not UTF-8) is converted
    # first: else "\u00c3\u00a9" in latin1, whose bytes are also UTF-8, would
    # be written as "\u00e9". A column read_dta packed is UTF-8 already and
    # stays packed (converting it would make every string).
    if (.Call(C_dta_packed_state, x)[[1]] < 0) x <- enc2utf8(x)
    storage <- "str"
    labels <- NULL
  } else if (inherits(x, "integer64")) {
    # bit64's integer64 is a double vector holding the integers' bits, so
    # writing it as numbers would write nonsense.
    stop("save_dta: cannot write ", printable(name), ", an integer64 column; convert it with as.double() or as.integer() first")
  } else if (is.numeric(x) || is.logical(x)) {
    storage <- storage %||% if (is.logical(x)) "byte" else if (is.integer(x)) integer_storage(x) else "double"
  } else {
    stop("save_dta: cannot write ", printable(name), ", a column of class ", class(x)[[1]])
  }
  named <- !is.null(label_set)
  label_set <- if (is.null(labels)) "" else label_set %||% name
  if (!is.null(labels)) {
    # An empty set name would write the column without its labels, and
    # an NA label as "".
    if (!is.character(label_set) || length(label_set) != 1 || is.na(label_set) || !nzchar(label_set)) {
      stop("save_dta: ", printable(name), " has labels but its label_set is not a set name")
    }
    # Codes without names were written as an empty set.
    if (length(labels) && is.null(names(labels))) {
      stop("save_dta: ", printable(name), "'s labels must be numbers named by their text")
    }
    if (anyNA(names(labels))) {
      stop("save_dta: ", printable(name), " has a value label that is NA; give it a text")
    }
    # A factor's numbers are its levels' positions, not the codes it shows.
    if (!is.numeric(labels) || is.object(labels)) {
      stop("save_dta: ", printable(name), "'s labels must be numbers named by their text, not ", class(labels)[[1]])
    }
  }
  list(x = x, storage = storage, format = format %||% "", labels = labels, label_set = label_set, named = named)
}

# long, or double when a value is past what a long holds: an R integer
# reaches 2,147,483,647, but a long's numbers stop at 2,147,483,620 (the
# codes above are `.` to `.z`). R's integer NA is -2,147,483,648, so the
# lower end, -2,147,483,647, is always within.
integer_storage <- function(x) {
  # In C: a labelled column's `>` goes through vctrs, which took half of
  # a DHS file's write, and unclass() copies the column.
  if (.Call(C_dta_int_past, x, 2147483620L)) "double" else "long"
}

# Words Stata reserves, which it cannot use as variable names (the list
# TypeScript's writer checks too), and str followed by digits.
reserved_names <- c("_all", "_b", "byte", "_coef", "_cons", "double", "float", "if", "in", "int", "long",
                    "_n", "_N", "_pi", "_pred", "_rc", "_skip", "strL", "using", "with")
is_reserved_name <- function(names) {
  names %in% reserved_names | grepl("^str[0-9]+$", names)
}

# "28 Oct 2026 14:38", with English month names whatever the locale.
stata_timestamp <- function(time) {
  lt <- as.POSIXlt(time)
  sprintf("%02d %s %d %02d:%02d", lt$mday, month.abb[lt$mon + 1], lt$year + 1900, lt$hour, lt$min)
}

# The characteristics of the variables in `names`, and the dataset's
# other than notes (the `notes` attribute holds those); NULL if none.
kept_characteristics <- function(chars, names) {
  if (is.null(chars)) return(NULL)
  if (!is.data.frame(chars) || !all(c("variable", "name", "value") %in% names(chars))) {
    stop("characteristics must be a data frame with columns variable, name and value")
  }
  # Before the filter, which drops a row whose variable is NA; the writer
  # would take an NA name or value as "".
  if (anyNA(chars$variable) || anyNA(chars$name) || anyNA(chars$value)) {
    stop("save_dta: a characteristic's variable, name or value is NA")
  }
  note <- chars$variable == "_dta" & grepl("^note(0|[1-9][0-9]*)$", chars$name)
  chars <- chars[chars$variable %in% c("_dta", names) & !note, c("variable", "name", "value"), drop = FALSE]
  rownames(chars) <- NULL
  if (nrow(chars)) chars
}

# The characteristic that marks a factor column (plan 0020); its value
# is "ordered" or "unordered", a space, and the column's label set.
FACTOR_MARK <- "dtaparser_factor"

# The characteristic that marks a categorical column, which may hold .a
# to .z (plan 0023); its value is as a factor mark's. datakit writes
# it (TypeScript's; R's did for a polars frame); save_dta() only drops
# it.
CATEGORICAL_MARK <- "dtaparser_categorical"

# `chars` without factor or categorical marks, plus one for each factor
# in `data`.
with_factor_marks <- function(chars, data, cols) {
  if (!is.null(chars)) chars <- chars[!(chars$name %in% c(FACTOR_MARK, CATEGORICAL_MARK)), , drop = FALSE]
  factor <- vapply(data, is.factor, NA, USE.NAMES = FALSE)
  if (!any(factor)) return(chars)
  marks <- data.frame(
    variable = names(data)[factor],
    name = FACTOR_MARK,
    value = paste(ifelse(vapply(data[factor], is.ordered, NA), "ordered", "unordered"),
                  vapply(cols[factor], function(c) c$label_set, "", USE.NAMES = FALSE)),
    stringsAsFactors = FALSE
  )
  rbind(chars, marks)
}

# The leading keys of a sort order that are among `names`: data sorted
# by a, b, c is still sorted by a once b is dropped, but not by a then c.
# NULL if none.
kept_sort_order <- function(keys, names) {
  gone <- which(!(keys %in% names))
  if (length(gone)) keys <- keys[seq_len(gone[[1]] - 1)]
  if (length(keys)) keys
}

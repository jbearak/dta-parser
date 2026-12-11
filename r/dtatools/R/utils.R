# Base R has %||% only from 4.4.
`%||%` <- function(x, y) if (is.null(x)) y else x

# Text from a file, made safe to print: control characters (C0, DEL and
# C1) are shown as escapes, so a label cannot move the cursor, clear the
# screen or retitle the terminal. Everything else is left as it is.
printable <- function(x) {
  bad <- !is.na(x) & grepl("[\\x{00}-\\x{1f}\\x{7f}-\\x{9f}]", x, perl = TRUE)
  x[bad] <- vapply(x[bad], function(s) {
    cp <- utf8ToInt(enc2utf8(s))
    if (anyNA(cp)) return(gsub("[\x01-\x1f\x7f]", "?", s, useBytes = TRUE))
    ctrl <- cp < 0x20L | (cp >= 0x7fL & cp <= 0x9fL)
    parts <- vapply(cp, intToUtf8, "")
    parts[ctrl] <- sprintf("\\u%04x", cp[ctrl])
    paste(parts, collapse = "")
  }, "", USE.NAMES = FALSE)
  x
}

# The fixtures live in the dta-parser repository (compat/fixtures), not in
# the package; tests that need them skip when the package is tested
# outside a checkout.
fixture_dir <- normalizePath(file.path(testthat::test_path(), "..", "..", "..", "..", "compat", "fixtures"),
                             mustWork = FALSE)

fixtures <- function() {
  testthat::skip_if_not(dir.exists(fixture_dir), "compat/fixtures is not here")
  Sys.glob(file.path(fixture_dir, "*.dta"))
}

# A column for write_fixture(): values (doubles may hold haven's tagged
# NAs for .a to .z), storage type, display format and value labels.
col <- function(x, storage, format = "%9.0g", labels = NULL) {
  list(x = x, storage = storage, format = format, labels = labels)
}

# Write a release-118 file through dtaparser's writer directly (the one
# save_dta uses), with the storage types and formats save_dta and
# haven's writer cannot make from R vectors. Each labelled column gets a
# label set of its name; `sort_order` names the columns the file says it
# is sorted by.
write_fixture <- function(..., sort_order = character(), data_label = "") {
  cols <- list(...)
  path <- tempfile(fileext = ".dta")
  labelled <- names(cols)[vapply(cols, function(c) !is.null(c$labels), TRUE)]
  spec <- list(
    columns = unname(lapply(cols, `[[`, "x")),
    names = names(cols),
    storage = unname(vapply(cols, `[[`, "", "storage")),
    formats = unname(vapply(cols, `[[`, "", "format")),
    labels = rep("", length(cols)),
    label_sets = ifelse(names(cols) %in% labelled, names(cols), ""),
    sets = unname(lapply(labelled, function(n) {
      labels <- cols[[n]]$labels
      list(name = n, codes = as.double(unname(labels)), texts = names(labels))
    })),
    data_label = data_label,
    timestamp = "01 Jan 2026 00:00",
    notes = character(),
    characteristics = list(character(), character(), character()),
    sort_order = match(sort_order, names(cols)) - 1L,
    nobs = as.double(length(cols[[1]]$x))
  )
  .Call(dtaparser:::C_dta_write, path, spec)
  path
}

# -2: not a packed column; -1: packed once, now made; else the number of
# cache slots made so far.
state <- function(x) .Call(dtaparser:::C_dta_packed_state, x)[[1]]

# Run R code in a fresh R process with this session's library paths;
# returns its output lines. The code goes in a file and R_LIBS through
# the environment, since system2() quotes differently on Windows and
# ignores its `env` there.
fresh_r <- function(code) {
  script <- tempfile(fileext = ".R")
  writeLines(code, script)
  old <- Sys.getenv("R_LIBS", unset = NA)
  Sys.setenv(R_LIBS = paste(.libPaths(), collapse = .Platform$path.sep))
  on.exit(if (is.na(old)) Sys.unsetenv("R_LIBS") else Sys.setenv(R_LIBS = old))
  rscript <- file.path(R.home("bin"), "Rscript")
  out <- suppressWarnings(system2(rscript, shQuote(script), stdout = TRUE, stderr = TRUE))
  out[!grepl("^OMP:", out)]
}

# The Stata display format haven read for column `x`: haven 2.6 keeps it
# in a haven_meta object, earlier versions in the format.stata attribute.
haven_format <- function(x) {
  meta <- attr(x, "haven_meta", exact = TRUE)
  if (is.null(meta)) attr(x, "format.stata", exact = TRUE) else meta@format
}

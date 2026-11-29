# dtatools exports :=, so it ships a Raven sidecar saying how := evaluates its arguments.

test_that("the Raven sidecar is installed", {
  path <- system.file("raven", "nse.toml", package = "dtatools")
  expect_true(nzchar(path))
  expect_true("`:=`" %in% paste0("`", getNamespaceExports("dtatools"), "`"))
})

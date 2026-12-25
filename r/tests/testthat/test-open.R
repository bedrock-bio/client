test_that("Open arguments are validated before network access", {
  expect_error(bedrockbio::context("plus"), "Expected open")
  expect_error(bedrockbio::context(NA_character_), "single string")
  expect_error(bedrockbio::query(c("SELECT 1", "SELECT 2")), "single string")
})

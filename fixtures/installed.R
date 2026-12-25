library(bedrockbio)
stopifnot(setequal(getNamespaceExports("bedrockbio"), c("context", "query")))
stopifnot(as.character(packageVersion("bedrockbio")) == "3.0.0")
stopifnot(context()$namespaces[[1]] == "example")
stopifnot(context("open.example.genes")$details$grain == "One gene")
stopifnot(context("open.example")$source$license == "CC0")
stopifnot(context("open")$namespaces$example[[1]] == "genes")
sql <- "SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5"
stopifnot(all(dplyr::collect(query(sql))$id == c(1, 2)))
rel <- query("SELECT * FROM open.example.genes")
stopifnot(inherits(rel, "tbl_lazy"))
filtered <- dplyr::select(dplyr::filter(rel, taxon_id == 9606L), id)
other <- query("SELECT * FROM open.other.genes")
stopifnot(nrow(dplyr::collect(dplyr::inner_join(filtered, other, by = "id"))) == 2)
for (bad in c("select 1; select 2", "create table test(i int)", "select from")) {
  stopifnot(inherits(try(dplyr::collect(query(bad)), silent = TRUE), "try-error"))
}
stopifnot(dplyr::collect(query("SELECT ';' AS x"))$x == ";")
missing <- try(dplyr::collect(query("SELECT * FROM open.example.missing")), silent = TRUE)
stopifnot(inherits(missing, "try-error"))
# The fixture fails the first reattachment with HTTP 503.
try(dplyr::collect(query(sql)), silent = TRUE)
stopifnot(nrow(dplyr::collect(query(sql))) == 2)

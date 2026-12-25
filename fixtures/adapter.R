# One in-memory DuckDB connection per experiment.
con <- DBI::dbConnect(duckdb::duckdb(shared_home = FALSE))
query_table <- function(sql) {
  quoted <- DBI::dbQuoteString(con, sql)
  dplyr::tbl(con, dbplyr::sql(paste0("SELECT * FROM query(", quoted, ")")))
}
input <- file("stdin", "r")
repeat {
  line <- readLines(input, n = 1, warn = FALSE)
  if (!length(line)) break
  req <- jsonlite::fromJSON(line)
  sql <- req$sql
  reply <- tryCatch({
    result <- switch(req$op,
      exec = { DBI::dbExecute(con, sql); NULL },
      parse = as.character(DBI::dbGetQuery(con,
        "SELECT json_serialize_sql(?)::VARCHAR", params = list(sql))[[1]]),
      scalar = as.character(DBI::dbGetQuery(con, sql)[[1]]),
      lazy_query = ,
      lazy = {
        rel <- if (req$op == "lazy_query") query_table(sql) else dplyr::tbl(con, dbplyr::sql(sql))
        stopifnot(inherits(rel, "tbl_lazy"))
        rel <- dplyr::select(dplyr::filter(rel, taxon_id == 9606L), id)
        NULL
      },
      unrelated = {
        user <- DBI::dbConnect(duckdb::duckdb(shared_home = FALSE))
        NULL
      },
      join = {
        other <- query_table(sql)
        joined <- dplyr::inner_join(rel, other, by = "id")
        stopifnot(inherits(joined, "tbl_lazy"))
        paste(dplyr::collect(joined)$id, collapse = ",")
      },
      collect = paste(sort(dplyr::collect(rel)$id), collapse = ",")
    )
    list(result = result)
  }, error = function(e) list(error = conditionMessage(e)))
  cat(jsonlite::toJSON(reply, auto_unbox = TRUE, null = "null"), "\n")
  flush(stdout())
}
DBI::dbDisconnect(con, shutdown = TRUE)
stopifnot(!DBI::dbIsValid(con))
if (exists("user", inherits = FALSE)) {
  stopifnot(DBI::dbIsValid(user))
  stopifnot(!"open" %in% DBI::dbGetQuery(user, "FROM duckdb_databases()")$database_name)
  DBI::dbDisconnect(user, shutdown = TRUE)
}

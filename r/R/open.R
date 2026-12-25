#' Discover Bedrock Bio Open data
#'
#' @param name NULL, "open", or a qualified namespace or table name.
#' @return A list describing the requested scope.
#' @export
context <- function(name = NULL) {
  if (!is.null(name)) check_string(name, "name")
  response <- .Call(wrap__context_json, name)
  if (!is.null(response$error)) stop(response$error, call. = FALSE)
  jsonlite::fromJSON(response$json, simplifyVector = FALSE)
}

check_string <- function(x, arg) {
  if (!is.character(x) || length(x) != 1L || is.na(x)) {
    stop(arg, " must be a single string", call. = FALSE)
  }
}

open_connection <- function() {
  if (!is.null(pkg$open_conn)) return(pkg$open_conn)
  home <- file.path(tools::R_user_dir("bedrockbio", "cache"), "open")
  con <- DBI::dbConnect(duckdb::duckdb(home = home))
  on.exit(if (is.null(pkg$open_conn)) DBI::dbDisconnect(con, shutdown = TRUE))
  for (statement in .Call(wrap__setup_sql)) {
    DBI::dbExecute(con, statement)
  }
  pkg$open_conn <- con
  con
}

#' Query Bedrock Bio Open with DuckDB
#'
#' @param sql One trusted SELECT statement. SQL can read local files.
#' @return A lazy dbplyr table.
#' @export
query <- function(sql) {
  check_string(sql, "sql")
  con <- open_connection()
  quoted <- DBI::dbQuoteString(con, sql)
  tryCatch(
    dplyr::tbl(con, dbplyr::sql(paste0("SELECT * FROM query(", quoted, ")"))),
    error = function(e) {
      # A missing table can leave a cached negative namespace lookup.
      if (grepl("because schema", conditionMessage(e), fixed = TRUE)) {
        pkg$open_conn <- NULL
      }
      stop(e)
    }
  )
}

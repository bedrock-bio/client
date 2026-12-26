state <- new.env(parent = emptyenv())

context <- function(name = NULL) {
  if (!is.null(name) && (!is.character(name) || length(name) != 1L || is.na(name))) {
    stop("name must be a single string", call. = FALSE)
  }
  response <- .Call(wrap__context_json, name)
  if (!is.null(response$error)) stop(response$error, call. = FALSE)
  jsonlite::fromJSON(response$json, simplifyVector = FALSE)
}

query <- function(sql) {
  if (!is.character(sql) || length(sql) != 1L || is.na(sql)) {
    stop("sql must be a single string", call. = FALSE)
  }

  con <- state$con
  if (is.null(con)) {
    home <- file.path(tools::R_user_dir("bedrockbio", "cache"), "open")
    con <- DBI::dbConnect(duckdb::duckdb(home = home))
    on.exit(DBI::dbDisconnect(con, shutdown = TRUE))
    for (statement in .Call(wrap__setup_sql)) {
      DBI::dbExecute(con, statement)
    }
    state$con <- con
    on.exit(NULL)
  }

  quoted <- DBI::dbQuoteString(con, sql)
  statement <- dbplyr::sql(paste0("SELECT * FROM query(", quoted, ")"))
  tryCatch(
    dplyr::tbl(con, statement),
    error = function(e) {
      if (grepl("because schema", conditionMessage(e), fixed = TRUE)) {
        state$con <- NULL
      }
      stop(e)
    }
  )
}

.onUnload <- function(libpath) {
  if (!is.null(state$con)) DBI::dbDisconnect(state$con, shutdown = TRUE)
}

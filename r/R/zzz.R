pkg <- new.env(parent = emptyenv())

set_host_urls <- function() {
  host <- if (identical(Sys.getenv("BB_ENV"), "dev")) {
    "https://datasets-dev.bedrock.bio"
  } else {
    "https://datasets.bedrock.bio"
  }
  pkg$manifest_url <- paste0(host, "/manifest.json")
}

.onLoad <- function(libname, pkgname) {
  set_host_urls()
}

.onUnload <- function(libpath) {
  if (!is.null(pkg$open_conn)) {
    DBI::dbDisconnect(pkg$open_conn, shutdown = TRUE)
  }
  if (!is.null(pkg$conn)) {
    DBI::dbDisconnect(pkg$conn, shutdown = TRUE)
  }
}

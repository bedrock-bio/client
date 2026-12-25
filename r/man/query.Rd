\name{query}
\alias{query}
\title{Query Bedrock Bio Open with DuckDB}
\usage{query(sql)}
\arguments{\item{sql}{One trusted SELECT statement. SQL can read local files.}}
\value{A lazy dbplyr table.}
\description{Execute SQL locally against the read-only Open catalog.}

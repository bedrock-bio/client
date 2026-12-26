# Local integration tests

Run `fixtures/check.sh` from the client repository root with Cargo, uv and R on the path. The script builds the CLI, installs a Python wheel and an R source archive under `target/`, and runs all four interfaces against two synthetic Iceberg tables. No Bedrock credentials or live datasets are needed.

1. Set `DUCKDB_LIB_DIR` to the directory containing the [DuckDB 2.0.1 shared library](https://github.com/duckdb/duckdb/releases/tag/v2.0.1).
2. Install duckdb 2.0.1, DBI, jsonlite, dplyr and dbplyr in R. Set `R_LIBS` if using a separate library.
3. Set `BB_EXT` to an absolute directory containing `v2.0.1/<platform>/` with the signed httpfs, avro, iceberg and json extensions. Built-in extensions need no extra files. Use the same platform across runtimes.

The test builds use `--cfg bb_fixture` to route discovery, catalog requests and object reads to one loopback server. They disable HTTP retries and extension installation. Production builds use HTTPS and virtual-host addressing and ignore the test port.

The suite checks anonymous requests, partition pruning, byte ranges, discovery caching, streaming, lazy results, CLI formatting and recovery from errors. It also checks that the Python and R bindings link no additional DuckDB runtime.

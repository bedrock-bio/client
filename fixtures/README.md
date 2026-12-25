# Phase 1 · local DuckDB binding experiment

Run from the client repository root. These are test programs, separate from the shipped clients. They generate two Iceberg tables under a temporary directory, 98 inaccessible index entries and a local Parquet file. No Bedrock account or published data is needed.

## Reproduce

Tested on macOS arm64 with Rust 1.91.1, Python 3.13, R 4.6, DuckDB 2.0.1 in all three runtimes and duckdb-rs 1.20001.0.

1. Extract the matching [DuckDB shared libraries](https://github.com/duckdb/duckdb/releases/tag/v2.0.1) into a directory and point `DUCKDB_LIB_DIR` and your dynamic library search path at it.
2. In an isolated R library install duckdb 2.0.1, jsonlite, DBI, dplyr and dbplyr (tested with 2.6.1). Set `R_LIBS` to that library if needed.
3. Set `BB_EXT` to an absolute extension root containing `v2.0.1/<platform>/` with the signed httpfs, avro, iceberg and json extensions. Use the same platform across runtimes. The experiment disables automatic installation. The official compressed files are at `https://extensions.duckdb.org/v2.0.1/<platform>/<name>.duckdb_extension.gz`. Decompress them before running. Built-in extensions need no extra files.
4. Build and run the probes.

```sh
cargo build --locked
uv venv --python 3.13 target/venv
uv pip install --python target/venv/bin/python duckdb==2.0.1 pyiceberg==0.12.0 pyarrow==27.0.0 sqlalchemy==2.1.10
target/venv/bin/python fixtures/run.py
target/venv/bin/python fixtures/rest.py
```

The first command after setup writes request paths, byte ranges, response sizes, extension versions and timings to `target/phase1.json`. The REST comparison prints observed calls. Both use loopback HTTP and a temporary unsigned S3 configuration scoped to the fixture bucket. This tests path-style addressing. Production HTTPS, virtual hosting and concurrent cursors remain separate checks. An early trial with global endpoint settings returned HTTP 403 instead of reaching the fixture. Verify routing before adopting any production connection settings.

## Manifest result (historical control)

The experiment used DuckDB's parameterized `json_serialize_sql` for ordinary SELECTs and walked qualified base-table nodes in shared Rust. It registered one view per referenced table and ran the original SQL. No SQL text rewriting. Keep the serialized tree shape under test on upgrades. The Python 2.0.1 alternative `connection.get_table_names(JOIN, qualified=True)` failed before registration because the binder could not find `id` for the unresolved CTE join. No equivalent public R helper was established.

Each mode starts with a fresh in-memory database and the same fixture. In all three runtimes, the direct scan and the view made identical requests. One index GET at initialization, then five cold GETs (one metadata JSON, two Avro, two Parquet ranges). Zero repeat GETs. One of two partitions was read and only 23,968 bytes of its 10,001,824-byte Parquet file were transferred. Zero unrelated tables opened. Both native lazy adapters read only metadata JSON before collection, even with projection and filtering added after binding. Use an integer literal in the R filter. A preliminary run using a double lost partition pruning.

One representative local run in milliseconds follows. Initialization includes adapter setup, extension loads and index retrieval. Measurements include test-process communication and scheduling. Compare request traces first. These timings cannot predict production latency.

| Runtime | Direct init | View init | Direct cold / warm | View cold / warm | 20 parse calls |
|---|---:|---:|---:|---:|---:|
| Python | 46.75 | 36.80 | 5.45 / 0.74 | 5.62 / 1.11 | 2.75 |
| Rust | 56.63 | 58.71 | 8.87 / 1.07 | 10.85 / 1.64 | 5.30 |
| R | 297.63 | 295.71 | 7.93 / 1.41 | 10.92 / 2.17 | 10.77 |

The subprocess protocol shares a Rust resolver before bindings exist. Python drives registration and assertions. Rust, Python and R each parse and execute through their own DuckDB connection. Test cases cover quotes, case folding, aliases, CTEs, self-joins, nested empty results, nulls, duplicate keys, overlapping names, local files and catalogs, invalid SQL and missing tables. Dynamic SQL and references hidden in macros fall outside this experiment.

## REST comparison

**Selected 25 December 2026.** Use native Iceberg REST attachment for the shared client. Keep the manifest resolver as an experimental control. Infra #435 deployed the Worker endpoints. Live attachment passed in all three Open environments. Named table queries below use synthetic local responses. A live named-table check is still pending.

The second program models only the client-facing responses for config and table loads. DuckDB attaches read-only with anonymous catalog access and credential delegation disabled. Each adapter made one config request. Python then made 1, 1 and 2 table loads for cold, repeat and join queries. Rust and R made 2, 2 and 4. All three reused cached object data on repeat. Counts include adapter preparation and may change with versions or execution APIs.

This proves native qualified SQL against a local REST endpoint. It does not test a deployed Worker, upstream authentication, real Basin responses, endpoint redirects, credential filtering, edge caching or service latency. A gateway must independently restrict methods, paths, catalog scope and response contents. An anonymous client cannot be trusted to disable credential vending.

## Mixed Open and Plus experiment

Run `target/venv/bin/python fixtures/mixed.py` with the same dependencies. This is an optional design comparison. It uses separate loopback origins for each catalog and each bucket. All credentials are synthetic.

DuckDB 2.0.1 completed the same cross-catalog join through Python, Rust and R with both candidate private file paths. Open accepted only anonymous reads. The Plus REST endpoint required a separate bearer token. File endpoints checked header separation. One private mode checked the presence of the expected signing identity and session token. The other required a custom session header on Plus requests. Both modes explicitly disabled catalog credential delegation. Temporary DuckDB secrets were configured by the harness.

The join used four Open and three Plus object requests in each run. Including attachment, Python made two REST calls per catalog and Rust and R made three each. A separate Plus table returned valid catalog metadata but denied object access. All six runs surfaced the denial and then completed an Open query without contacting Plus.

These checks demonstrate client routing. They do not verify signatures, authenticate real subscribers, test expiring credentials or implement a Worker. A live test would need to validate upstream permissions, sanitize returned configuration and credentials, measure range-read latency and verify revocation policy.

## Phase 3 · streaming and native results

Run the [Rust tests](../rust/README.md#development), including the separate loopback test. For the native language probes, activate the Python environment above and use the same R library and extension directory.

```sh
AWS_ACCESS_KEY_ID=fixture_dummy AWS_SECRET_ACCESS_KEY=fixture_dummy AWS_SESSION_TOKEN=fixture_dummy \
  python fixtures/phase3.py
```

DuckDB 2.0.1 on macOS arm64 passed these local checks. The Python and R probes exercise their own DuckDB runtimes. Packaged bindings remain Phase 4 work.

- Rust uses one private database and a cloned connection per query. Four simultaneous first queries shared one attachment. Concurrent cold scans can repeat object reads. The iterator owns its statement and connection and releases both on exhaustion, error or drop. An already returned batch survives early drop.
- Python uses a cursor per relation. An unconsumed Arrow reader keeps that cursor busy and DuckDB raises `ResourceInUseException` on reuse. Four parallel calls on other cursors succeeded. DuckDB rejects `.join()` across different cursors. Put the join in a single SQL query. A settings check on a cursor must fully consume its result before reuse.
- R uses one private DBI connection. Two lazy dbplyr tables on it composed with `inner_join()` and collected successfully. Disconnecting left an independent database usable.
- Python and R used DuckDB's single-SELECT `query()` table function. Both deferred Parquet reads until collection and preserved projection and partition pruning after a native filter and select. Use `9606L` in R for this integer partition.

## Phase 4 · installed interfaces

Use the Phase 1 Python environment and matching R libraries with DuckDB 2.0.1. Set `DUCKDB_LIB_DIR`, `BB_EXT` and, if needed, `R_LIBS`. From the workspace root run `fixtures/phase4.sh`. This builds the CLI, installs the Python wheel and installs the R source archive under `target/`. Cargo, uv and R build tools are required. Package installation can download dependencies. Data requests use synthetic loopback servers.

The script compiles with `--cfg bb_fixture` to enable loopback ports in those test artifacts only. Never distribute fixture builds. The test checks version alignment, scope selection, anonymous access, SQL validation, result types, preview truncation, error recovery and native lazy composition. It checks each binding's Cargo dependencies separately. Run the public Rust integration test separately as described in the [Rust README](../rust/README.md#development).

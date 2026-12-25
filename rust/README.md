# Bedrock Bio for Rust

Development preview. The example uses synthetic names. Live named-table access and the publisher's discovery format still need verification.

```rust,no_run
use bedrock_bio as bb;

fn main() -> Result<(), bb::Error> {
    let result = bb::query(
        "SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5"
    )?;
    for batch in result {
        let batch = batch?;
        println!("{batch:?}");
    }
    println!("{:?}", bb::context(Some("open.example.genes"))?);
    Ok(())
}
```

Use trusted analytical SQL only. DuckDB can read local files and access the network. The Open catalog is attached read-only in a private in-memory database on first query. Each call gets its own connection to that database. DuckDB's parameterized `query(?)` function accepts a single SELECT, including CTEs. The returned `QueryResult` owns its connection and exposes `schema` even when there are no rows. Iterate over `Result<RecordBatch, Error>` on the calling thread. Dropping the iterator releases the statement and connection. A fetch error ends iteration. The client fetches one batch at a time. DuckDB can still buffer data for operators such as sorting. The crate re-exports `SchemaRef` and `RecordBatch` from the Arrow version supplied by duckdb-rs. Separate threads can call `query` concurrently. Consume each iterator on the thread that created it.

Discovery is independent of DuckDB. Use `context(None)` for namespaces, or pass `Some("open")`, a namespace or a table. The provisional implementation reads `release.json` at most once per minute after success and fetches versioned namespace documents on demand. The synthetic documents contain a `tables` object keyed by table name. Queries use the catalog head and can see changes before discovery refreshes.

## Development

Use DuckDB 2.0.1 with its matching shared library and signed extensions. Set `DUCKDB_LIB_DIR` and the platform's dynamic library search path. Run the following commands from the client workspace.

```sh
cargo test --locked --workspace
cargo test --locked -p bedrock-bio --no-default-features --features bindings
```

The default feature enables native Rust execution. The second build exposes context and internal setup SQL for future language bindings without linking DuckDB. For the end-to-end test, follow the Phase 1 setup in `fixtures/README.md`, activate its Python environment so `python3` finds the dependencies, and set `BB_EXT` to the extension root. No R installation is needed for this test.

```sh
AWS_ACCESS_KEY_ID=fixture_dummy AWS_SECRET_ACCESS_KEY=fixture_dummy AWS_SESSION_TOKEN=fixture_dummy \
  cargo test --locked -p bedrock-bio local_rest -- --ignored --nocapture
```

The test uses loopback HTTP and path-style objects. It disables HTTP retries to exercise individual status codes. Production uses HTTPS, virtual-host addressing and DuckDB's retry defaults. Test routing is compiled only into the unit test binary.

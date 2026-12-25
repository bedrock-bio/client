# bedrock-bio

Open-Access Computational Biology Datasets

## Description

Efficiently access a curated library of open-access computational biology 
datasets. Datasets support predicate pushdown and projection to the cloud 
storage backend, enabling quick, iterative access to otherwise massive, 
unwieldy datasets.

## Open client 3.0.0 development preview

Use `context` to discover data and `query` to run one trusted DuckDB SELECT locally. SQL has access to local files and the network. The Open catalog is read-only. The examples use synthetic tables. Live table access and the publisher's discovery format still need verification.

| Interface | Discover | Query |
|---|---|---|
| [Rust](rust/README.md) | `bb::context(None)?` | `bb::query(sql)?` |
| CLI | `bb context open` | `bb query "SELECT id FROM open.example.genes"` |
| [Python](python/README.md) | `bb.context("open.example")` | `bb.query(sql).fetchall()` |
| [R](r/README.md) | `bedrockbio::context("open.example.genes")` | `bedrockbio::query(sql) |> dplyr::collect()` |

Rust and the CLI use the Rust core's DuckDB connection. Python and R compile the same core with its native DuckDB feature disabled. They use the DuckDB package in their own runtime and return native lazy results. The public API consists of `context` and `query`.

### CLI

With the [DuckDB development libraries and extensions](rust/README.md#development) available, run `cargo build --locked -p bedrock-bio-cli`. Keep the matching DuckDB library on the dynamic loader path.

```sh
target/debug/bb --version
target/debug/bb context
target/debug/bb context open.example.genes --json
target/debug/bb query "SELECT id FROM open.example.genes ORDER BY id" --json
```

The CLI displays up to 20 rows in query order and checks for a 21st row. This bounds the preview only. JSON includes `columns`, Arrow `types`, positional `rows` and `truncated`. Nulls are JSON null. Decimals, timestamps, integers outside the safe JSON range and complex values use strings. Diagnostics go to stderr.

### Development

All four interfaces use version 3.0.0. From this checkout, build the Python wheel with `cd python && uv build`. Build the R source archive with `R CMD build r` from the workspace root. The R source tree links to the shared Rust crate and R copies it into the archive. R installation currently requires Cargo with access to its dependencies. See the [local verification steps](fixtures/README.md#phase-4--installed-interfaces).

See [bedrock.bio](https://bedrock.bio) for the dataset catalog, usage, and
guidance on choosing an access method.

## Dataset Requests

To request the addition of a new dataset to the library, open an
[issue](https://github.com/bedrock-bio/bedrock-bio-client/issues).

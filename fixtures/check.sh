#!/bin/sh
set -eu
: "${BB_EXT:?Set BB_EXT to the signed DuckDB extension directory}"
export RUSTFLAGS="--cfg bb_fixture"
export CARGO_TARGET_DIR="$PWD/target/fixture-build"
mkdir -p target/r-test-library
cargo tree --locked -e normal -p bedrock-bio-python >target/python-deps.txt
cargo tree --locked -e normal --manifest-path r/src/rust/Cargo.toml -p bedrock-bio-r >target/r-deps.txt
if grep -E '(libduckdb-sys|duckdb) v' target/python-deps.txt target/r-deps.txt; then
  echo "Unexpected second DuckDB runtime in a language binding" >&2
  exit 1
fi
uv venv --allow-existing target/fixture-python
uv pip install --python target/fixture-python/bin/python 'maturin>=1.10,<2' duckdb==2.0.1 pyarrow==27.0.0 pyiceberg==0.12.0 sqlalchemy==2.1.10
cargo build --locked -p bedrock-bio-cli
cargo test --locked -p bedrock-bio --test open --no-run
target/fixture-python/bin/maturin build --locked -m python/Cargo.toml \
  -i target/fixture-python/bin/python -o target/fixture-python-wheels
uv pip install --reinstall --no-deps --python target/fixture-python/bin/python target/fixture-python-wheels/bedrock_bio-3.0.0-*.whl
(
  cd target
  R CMD build --no-manual ../r
  R CMD INSTALL -l r-test-library bedrockbio_3.0.0.tar.gz
)
if [ -n "${DUCKDB_LIB_DIR:-}" ]; then
  export DYLD_LIBRARY_PATH="$DUCKDB_LIB_DIR:${DYLD_LIBRARY_PATH:-}"
  export LD_LIBRARY_PATH="$DUCKDB_LIB_DIR:${LD_LIBRARY_PATH:-}"
fi
target/fixture-python/bin/python fixtures/check.py

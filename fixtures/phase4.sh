#!/bin/sh
# Run in the client workspace with Phase 1 libraries, extensions and Python active.
set -eu
: "${BB_EXT:?Set BB_EXT to the signed DuckDB extension directory}"
export RUSTFLAGS="--cfg bb_fixture"
export CARGO_TARGET_DIR="$PWD/target/fixture-build"
mkdir -p target/r4
# Resolve each binding independently, as its packaging backend does.
cargo tree --locked -e normal -p bedrock-bio-python >target/python-deps.txt
cargo tree --locked -e normal --manifest-path r/src/rust/Cargo.toml -p bedrock-bio-r >target/r-deps.txt
if grep -E '(libduckdb-sys|duckdb) v' target/python-deps.txt target/r-deps.txt; then
  echo "Unexpected second DuckDB runtime in a language binding" >&2
  exit 1
fi
uv venv --allow-existing target/phase4
uv pip install --python target/phase4/bin/python 'maturin>=1.10,<2' duckdb==2.0.1 pyarrow
cargo build --locked -p bedrock-bio-cli
target/phase4/bin/maturin build --locked -m python/Cargo.toml \
  -i target/phase4/bin/python -o target/phase4-wheels
uv pip install --reinstall --no-deps --python target/phase4/bin/python target/phase4-wheels/bedrock_bio-3.0.0-*.whl
(
  cd target
  R CMD build --no-manual ../r
  R CMD INSTALL -l r4 bedrockbio_3.0.0.tar.gz
)
# macOS clears DYLD_LIBRARY_PATH on entry to /bin/sh.
if [ -n "${DUCKDB_LIB_DIR:-}" ]; then
  export DYLD_LIBRARY_PATH="$DUCKDB_LIB_DIR:${DYLD_LIBRARY_PATH:-}"
  export LD_LIBRARY_PATH="$DUCKDB_LIB_DIR:${LD_LIBRARY_PATH:-}"
fi
python fixtures/phase4.py

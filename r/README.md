
# bedrockbio

Open-Access Computational Biology Datasets

## Description

Efficiently access a curated library of open-access computational biology
datasets. Tables support predicate pushdown and projection to the cloud
storage backend, enabling quick, iterative access to otherwise massive,
unwieldy tables.

## Open preview in 3.0.0

These examples use synthetic tables. The live discovery format remains provisional. Run only trusted SELECT statements. SQL runs locally and can access files and the network. Queries return lazy dbplyr tables on one private connection.

```r
bedrockbio::context("open.example.genes")
bedrockbio::query("SELECT * FROM open.example.genes") |>
  dplyr::filter(taxon_id == 9606L) |>
  dplyr::select(id) |>
  dplyr::collect()
```

## Development build

From the repository root, run `R CMD build r` and then `R CMD INSTALL bedrockbio_3.0.0.tar.gz`. The native binding requires Rust and Cargo.

## Dataset Requests

To request the addition of a new table to the library, open an
[issue](https://github.com/bedrock-bio/bedrock-bio-client/issues).

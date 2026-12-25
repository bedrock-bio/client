from concurrent.futures import ThreadPoolExecutor

import bedrock_bio as bb
import duckdb

assert set(bb.__all__) == {"context", "query"}
assert bb.__version__ == "3.0.0"
assert bb.context()["namespaces"] == ["example"]
assert bb.context("open.example.genes")["details"]["units"] is None
assert bb.context("open.example.genes")["details"]["partition_fields"] == ["taxon_id"]
assert bb.context("open.example")["interpretation"] == "Synthetic records"
assert bb.context("open.example")["source"]["license"] == "CC0"
assert bb.context("open")["namespaces"]["example"] == ["genes"]
sql = "SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5"
with ThreadPoolExecutor(4) as pool:
    assert (
        list(pool.map(lambda _: bb.query(sql).fetchall(), range(4)))
        == [[(1,), (2,)]] * 4
    )
reader = bb.query("FROM range(1000000)").arrow(1024)
assert reader.read_next_batch().num_rows == 1024
rel = bb.query("SELECT * FROM open.example.genes")
assert isinstance(rel, duckdb.DuckDBPyRelation)
assert sorted(rel.filter("taxon_id=9606").select("id").fetchall()) == [(1,), (2,)]
assert reader.read_next_batch().num_rows == 1024
reader.close()
for bad in ["select 1; select 2", "create table test(i int)", "select from"]:
    try:
        bb.query(bad).fetchall()
    except duckdb.Error:
        pass
    else:
        raise AssertionError(bad)
assert bb.query("SELECT ';'").fetchall() == [(";",)]
try:
    bb.query("SELECT * FROM open.example.missing").fetchall()
except duckdb.CatalogException:
    pass
else:
    raise AssertionError("Unknown table accepted")
try:
    bb.query(sql).fetchall()
except duckdb.HTTPException:
    pass  # Fixture fails one reattachment with HTTP 503.
assert bb.query(sql).fetchall() == [(1,), (2,)]

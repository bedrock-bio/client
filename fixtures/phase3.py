"""Check native lazy results against loopback Open before building bindings."""

import tempfile
from concurrent.futures import ThreadPoolExecutor
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Barrier, Thread

import duckdb
from origin import origin
from phase2 import CONFIG, GENES, worker
from run import JOIN, engine, setup

SQL = "SELECT * FROM open.example.genes"
SETTING = "SELECT current_setting('enable_global_s3_configuration')"


def projected(events):
    data = [e for e in events if "/data/" in e["path"]]
    assert data and all("/taxon_id=9606/" in e["path"] and e["range"] for e in data)
    assert sum(e["bytes"] for e in data) < 100_000


def python_results(host, attach, events):
    with duckdb.connect() as root, duckdb.connect() as unrelated:

        def execute(op, sql):
            result = root.execute(sql)
            if op == "scalar":
                return result.fetchall()

        setup(execute, host)
        root.execute(attach)

        def query(sql):
            cursor = root.cursor()
            assert cursor.execute(SETTING).fetchall() == [(False,)]
            rel = cursor.sql("FROM query(?)", params=[sql])
            assert isinstance(rel, duckdb.DuckDBPyRelation)
            return rel

        genes = query(SQL).filter("taxon_id=9606").select("id")
        assert not any("/data/" in e["path"] for e in events)
        assert sorted(genes.fetchall()) == [(1,), (2,)]
        projected(events)

        left, right = query(SQL), query("SELECT * FROM open.other.genes")
        try:
            left.join(right, "id")
        except duckdb.InvalidInputException as error:
            assert "different connections" in str(error)
        else:
            raise AssertionError("Revisit cross-cursor join support")
        assert query(JOIN).fetchall() == [("2",)]

        busy = root.cursor()
        reader = busy.sql("FROM range(1000000)").arrow(1024)
        assert reader.read_next_batch().num_rows == 1024
        try:
            busy.execute("SELECT 1")
        except duckdb.ResourceInUseException:
            pass
        else:
            raise AssertionError("Expected busy cursor")

        barrier = Barrier(4)

        def parallel(_):
            barrier.wait(timeout=10)
            return (
                query(SQL).filter("taxon_id=9606").select("id").order("id").fetchall()
            )

        with ThreadPoolExecutor(4) as pool:
            assert list(pool.map(parallel, range(4))) == [[(1,), (2,)]] * 4
        assert reader.read_next_batch().num_rows == 1024
        reader.close()
        busy.close()
        assert not unrelated.execute(
            "SELECT * FROM duckdb_databases() WHERE database_name='open'"
        ).fetchall()


def r_results(host, attach, events):
    with engine("r") as db:
        db("unrelated")
        setup(db, host)
        db("exec", attach)
        assert db("scalar", SETTING) == "FALSE"
        db("lazy_query", SQL)
        assert not any("/data/" in e["path"] for e in events)
        assert db("collect") == "1,2"
        projected(events)
        assert db("join", "SELECT * FROM open.other.genes") == "1,1"


def verify(run, root):
    requests = []
    with (
        origin(root) as (host, events),
        ThreadingHTTPServer(("127.0.0.1", 0), worker(root, requests, {})) as server,
    ):
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(
                host,
                f"""ATTACH 'open' AS open (TYPE iceberg,
                ENDPOINT 'http://127.0.0.1:{server.server_port}',
                AUTHORIZATION_TYPE 'none', ACCESS_DELEGATION_MODE 'none', READ_ONLY)""",
                events,
            )
            assert requests.pop(0) in (CONFIG, "/v1/config")
            assert set(requests) == {GENES, GENES.replace("example", "other")}
            assert not any(e.get("rejected") for e in events)
            print(run.__name__, "passed")
        finally:
            server.shutdown()


if __name__ == "__main__":
    for run in (python_results, r_results):
        with tempfile.TemporaryDirectory() as tmp:
            verify(run, Path(tmp).resolve())

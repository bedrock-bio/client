"""Local Phase 1 experiment. Run from the Cargo workspace root."""

import json
import os
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path
from time import perf_counter
from urllib.request import urlopen

import duckdb
from origin import origin

PROBE = "target/debug/binding-probe"
GENES = "open.example.genes"
JOIN = """WITH genes AS (SELECT * FROM open.example.genes)
SELECT count(*)::VARCHAR FROM genes g JOIN "open"."other"."genes" o USING(id)"""
QUERY = "SELECT string_agg(id::VARCHAR, ',' ORDER BY id) FROM {} WHERE taxon_id=9606"


def literal(s):
    return "'" + s.replace("'", "''") + "'"


@contextmanager
def process(*command):
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as child:

        def call(op, sql="", value=None):
            print(
                json.dumps({"op": op, "sql": sql, "value": value}),
                file=child.stdin,
                flush=True,
            )
            reply = json.loads(child.stdout.readline())
            if "error" in reply:
                raise ValueError(reply["error"])
            return reply["result"]

        try:
            yield call
        finally:
            child.stdin.close()
            child.wait(timeout=10)
            assert child.returncode == 0


@contextmanager
def engine(runtime):
    if runtime == "python":
        with duckdb.connect() as conn:
            rel = None

            def call(op, sql=""):
                nonlocal rel
                if op == "exec":
                    conn.execute(sql)
                elif op == "scalar":
                    return conn.execute(sql).fetchone()[0]
                elif op == "parse":
                    return conn.execute(
                        "SELECT json_serialize_sql(?)::VARCHAR", [sql]
                    ).fetchone()[0]
                elif op == "lazy":
                    rel = conn.sql(sql).filter("taxon_id=9606").select("id")
                    assert isinstance(rel, duckdb.DuckDBPyRelation)
                elif op == "collect":
                    return ",".join(str(i) for (i,) in sorted(rel.fetchall()))

            yield call
    else:
        args = (
            [PROBE]
            if runtime == "rust"
            else ["Rscript", "--vanilla", "fixtures/adapter.R"]
        )
        with process(*args) as call:
            yield call


def setup(db, host):
    if ext := os.getenv("BB_EXT"):
        db("exec", "SET extension_directory=" + literal(ext))
    for stmt in [
        "SET autoinstall_known_extensions=false",
        "LOAD json",
        "LOAD httpfs",
        "LOAD avro",
        "LOAD iceberg",
        "SET GLOBAL enable_global_s3_configuration=false",
        # Keep all Iceberg requests on the synthetic bucket's loopback origin.
        f"""CREATE TEMPORARY SECRET fixture (
            TYPE s3, SCOPE 's3://open/', ENDPOINT {literal(host)}, URL_STYLE 'path',
            USE_SSL false, REGION 'auto', KEY_ID '', SECRET '')""",
    ]:
        db("exec", stmt)
    return db(
        "scalar",
        """SELECT version() || ' ' || string_agg(extension_name || '=' ||
        extension_version, ', ' ORDER BY extension_name) FROM duckdb_extensions()
        WHERE loaded AND extension_name IN ('json','httpfs','avro','iceberg')""",
    )


def experiment(root, host, events, runtime, mode):
    events.clear()
    samples = {}
    registered = set()
    with engine(runtime) as db, process(PROBE) as rust:

        def measure(label, fn):
            pos = len(events)
            start = perf_counter()
            result = fn()
            samples[label] = {
                "ms": round((perf_counter() - start) * 1000, 3),
                "requests": events[pos:],
            }
            return result

        def init():
            version = setup(db, host)
            with urlopen(f"http://{host}/open/release.json", timeout=5) as f:
                index = json.load(f)
            rust("index", value=index)
            if mode != "control":
                db("exec", "ATTACH ':memory:' AS open")
                for ns in index["namespaces"]:
                    db("exec", 'CREATE SCHEMA open."' + ns.replace('"', '""') + '"')
            return version, index

        version, index = measure("init", init)
        assert [e["path"] for e in events] == ["/open/release.json"]

        def prepare(sql):
            ast = json.loads(db("parse", sql))
            views = rust("resolve", value=ast)
            for name, ddl in views.items():
                if name not in registered:
                    db("exec", ddl)
                    registered.add(name)
            return sql

        def query(sql):
            return db("scalar", prepare(sql))

        assert sum(len(ns["tables"]) for ns in index["namespaces"].values()) == 100
        if mode == "lazy":
            measure("build", lambda: db("lazy", prepare("SELECT * FROM " + GENES)))
            assert not any("/data/" in e["path"] for e in events)
            assert measure("collect", lambda: db("collect")) == "1,2"
        else:
            key = index["namespaces"]["example"]["tables"]["genes"]["metadata_json"]
            scan = "iceberg_scan(" + literal("s3://open/" + key) + ")"
            run = (
                (lambda: db("scalar", QUERY.format(scan)))
                if mode == "control"
                else (lambda: query(QUERY.format(GENES)))
            )
            for label in ("cold", "warm"):
                assert measure(label, run) == "1,2"
        data = [e for e in events if "/data/" in e["path"]]
        assert data and all("/taxon_id=9606/" in e["path"] for e in data), data
        assert all(e["path"].startswith("/open/example/genes/") for e in events[1:])
        assert any(e["range"] for e in data), data
        assert (
            sum(e["bytes"] for e in data) < (root / data[0]["path"][1:]).stat().st_size
        )
        if mode == "view":
            assert len(registered) == 1
            assert not samples["warm"]["requests"]
            measure("parse_20", lambda: [db("parse", JOIN) for _ in range(20)])
            db("exec", "ATTACH ':memory:' AS localdb")
            db("exec", "CREATE TABLE localdb.main.ids AS SELECT 1 AS id")
            parquet = literal(str(root / "local.parquet"))
            for sql, expected in [
                (JOIN, "2"),
                (
                    'SELECT count(*)::VARCHAR FROM "OPEN"."EXAMPLE"."GENES" WHERE symbol IS NULL',
                    "1",
                ),
                (
                    f"SELECT count(*)::VARCHAR FROM {GENES} a JOIN {GENES} b USING(id)",
                    "3",
                ),
                (
                    f"SELECT count(*)::VARCHAR FROM (SELECT * FROM {GENES} WHERE id<0)",
                    "0",
                ),
                (
                    f"SELECT sum(id)::VARCHAR FROM {GENES} JOIN read_parquet({parquet}) USING(id)",
                    "2",
                ),
                (
                    f"SELECT sum(id)::VARCHAR FROM {GENES} JOIN localdb.main.ids USING(id)",
                    "1",
                ),
                ("WITH genes AS (SELECT 42 AS id) SELECT id::VARCHAR FROM genes", "42"),
            ]:
                assert query(sql) == expected, sql
            assert len(registered) == 2
            for sql, msg in [
                ("SELECT FROM", "expected one SELECT"),
                ("SELECT * FROM open.example.missing", "unknown table"),
            ]:
                try:
                    prepare(sql)
                except ValueError as e:
                    assert msg in str(e), e
                else:
                    raise AssertionError(sql)
        assert not any(e.get("rejected") for e in events)
    print(
        runtime,
        mode,
        version,
        {k: v["ms"] for k, v in samples.items()},
        sum(e["bytes"] for e in data),
        flush=True,
    )
    return {"version": version, "samples": samples, "events": list(events)}


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("This probe requires assertions enabled")
    os.environ.update(
        AWS_ACCESS_KEY_ID="dummy",
        AWS_SECRET_ACCESS_KEY="dummy",
        AWS_SESSION_TOKEN="dummy",
        AWS_EC2_METADATA_DISABLED="true",
    )
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        with origin(root) as (host, events):
            report = {}
            for runtime in ["python", "rust", "r"]:
                for mode in ["control", "view"] + (
                    [] if runtime == "rust" else ["lazy"]
                ):
                    report[runtime + "_" + mode] = experiment(
                        root, host, events, runtime, mode
                    )
                control = report[runtime + "_control"]["samples"]
                view = report[runtime + "_view"]["samples"]
                for label in ("cold", "warm"):
                    assert control[label]["requests"] == view[label]["requests"]
            Path("target/phase1.json").write_text(json.dumps(report, indent=2))

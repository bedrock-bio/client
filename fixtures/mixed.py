"""Exercise separate synthetic catalog and file credentials on loopback only."""

import tempfile
from contextlib import contextmanager
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

import duckdb
from origin import origin
from rest import handler
from run import GENES, QUERY, engine, setup


@contextmanager
def catalog(root, name):
    calls = []
    token = "Bearer fixture-catalog" if name == "plus" else None
    with ThreadingHTTPServer(
        ("127.0.0.1", 0), handler(root, calls, name, token)
    ) as srv:
        Thread(target=srv.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{srv.server_port}", calls
        finally:
            srv.shutdown()


def probe(root, public, private, mode, runtime):
    host, reads = public
    endpoint, paid_reads = private
    # The private origin denies its example namespace to simulate a file policy change.
    reads.clear()
    paid_reads.clear()
    with (
        engine(runtime) as db,
        catalog(root, "open") as (free, free_calls),
        catalog(root, "plus") as (paid, paid_calls),
    ):
        setup(db, host)
        credentials = (
            "KEY_ID 'fixture-id', SECRET 'fixture-key', SESSION_TOKEN 'fixture-token'"
            if mode == "signed"
            else "KEY_ID '', SECRET '', EXTRA_HTTP_HEADERS MAP {'X-Fixture-Session':'fixture-session'}"
        )
        db(
            "exec",
            f"""CREATE TEMPORARY SECRET files (TYPE s3, SCOPE 's3://plus/',
            ENDPOINT '{endpoint}', URL_STYLE 'path', USE_SSL false, REGION 'auto', {credentials})""",
        )
        db(
            "exec",
            "CREATE TEMPORARY SECRET subscriber (TYPE iceberg, TOKEN 'fixture-catalog')",
        )
        db(
            "exec",
            f"""ATTACH 'open' AS open (TYPE iceberg, ENDPOINT '{free}',
           AUTHORIZATION_TYPE 'none', ACCESS_DELEGATION_MODE 'none', READ_ONLY)""",
        )
        db(
            "exec",
            f"""ATTACH 'plus' AS plus (TYPE iceberg, ENDPOINT '{paid}',
            SECRET subscriber, ACCESS_DELEGATION_MODE 'none', READ_ONLY)""",
        )
        sql = """SELECT count(*)::VARCHAR FROM open.example.genes g
               JOIN plus.other.genes p USING(id) WHERE g.taxon_id=9606"""
        result = db("scalar", sql)
        assert result == "2" and free_calls and paid_calls
        for events in (reads, paid_reads):
            assert any(e["path"].endswith(".parquet") for e in events)
            assert not any(e.get("rejected") for e in events)
        print(
            runtime,
            mode,
            "catalog calls",
            len(free_calls),
            len(paid_calls),
            "object reads",
            len(reads),
            len(paid_reads),
        )
        paid_calls.clear()
        paid_reads.clear()
        # Catalog access is still valid, but this table's objects are denied.
        try:
            db("scalar", QUERY.format("plus.example.genes"))
        except (ValueError, RuntimeError, duckdb.Error) as err:
            assert "403" in str(err) or "Forbidden" in str(err), str(err)
        else:
            raise AssertionError("private read unexpectedly succeeded")
        assert paid_calls and any(e.get("rejected") for e in paid_reads)
        paid_calls.clear()
        paid_reads.clear()
        assert db("scalar", QUERY.format(GENES)) == "1,2"
        assert not paid_calls and not paid_reads


def signed(headers, path):
    # Only inspect header routing. This is not a SigV4 verifier.
    return (
        "/example/" not in path
        and "Credential=fixture-id/" in headers.get("Authorization", "")
        and headers.get("X-Amz-Security-Token") == "fixture-token"
        and "X-Fixture-Session" not in headers
    )


def mediated(headers, path):
    return (
        "/example/" not in path
        and headers.get("X-Fixture-Session") == "fixture-session"
        and "Authorization" not in headers
        and "X-Amz-Security-Token" not in headers
    )


if __name__ == "__main__":
    for mode, check in [("signed", signed), ("mediated", mediated)]:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            with origin(root) as public, origin(root, "plus", check) as private:
                for runtime in ("python", "rust", "r"):
                    probe(root, public, private, mode, runtime)

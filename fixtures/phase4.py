"""Run from the workspace against installed fixture builds, never live endpoints."""

import json
import os
import subprocess
import tempfile
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from origin import origin
from phase2 import worker

SQL = "SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5"
TABLE = "open.example.genes"
BB = "target/fixture-build/debug/bb"
PYTHON = "target/phase4/bin/python"
KEY = "releases/v1/context/example.json"
DOCS = {
    "/release.json": {
        "schema_version": 1,
        "catalog": "open",
        "release": "v1",
        "namespaces": {
            "example": {
                "context": KEY,
                "source": {"license": "CC0", "citation": "Synthetic"},
                "tables": {"genes": {"partition_fields": ["taxon_id"]}},
            }
        },
    },
    "/" + KEY: {
        "interpretation": "Synthetic records",
        "tables": {"genes": {"grain": "One gene", "units": None}},
    },
}


def check(env, requests, events):
    def run(*args, fail=False):
        result = subprocess.run(
            args, check=False, capture_output=True, text=True, env=env, timeout=60
        )
        if fail:
            assert result.returncode and result.stderr and not result.stdout, result
        elif result.returncode:
            raise AssertionError(result.stderr)
        return result.stdout.strip()

    assert run(BB, "--version") == "bb 3.0.0"
    assert run(BB, "context") == "open.example"
    assert run(BB, "context", "open") == TABLE
    assert (
        json.loads(run(BB, "context", TABLE, "--json"))["details"]["grain"]
        == "One gene"
    )
    assert requests == ["/release.json"] * 3 + ["/" + KEY] and not events
    assert "grain  One gene" in run(BB, "context", TABLE)
    requests.clear()
    assert json.loads(run(BB, "--json", "query", SQL))["rows"] == [[1], [2]]
    assert "/release.json" not in requests
    for n in [0, 20, 21]:
        data = json.loads(
            run(BB, "query", f"FROM range({n}) ORDER BY range DESC", "--json")
        )
        assert data["truncated"] == (n > 20)
        assert data["rows"] == [[i] for i in range(n - 1, max(-1, n - 21), -1)]
    types = json.loads(
        run(
            BB,
            "query",
            """SELECT NULL, 9223372036854775807::BIGINT,
        12.30::DECIMAL(6,2), TIMESTAMP '2026-01-02 03:04:05', true""",
            "--json",
        )
    )
    assert types["rows"] == [
        [None, "9223372036854775807", "12.30", "2026-01-02T03:04:05", True]
    ], types
    assert run(BB, "query", SQL).splitlines() == ["id", "1", "2"]
    run(BB, "query", "SELECT 1; SELECT 2", fail=True)
    run(BB, "context", "plus", fail=True)
    print("CLI passed", flush=True)

    for command in [
        (PYTHON, "fixtures/installed.py"),
        ("Rscript", "--vanilla", "fixtures/installed.R"),
    ]:
        requests.clear()
        events.clear()
        run(*command)
        assert requests[:2] == ["/release.json", "/" + KEY], requests
        assert not any(event.get("rejected") for event in events)
        print(command[0], "passed", flush=True)


if __name__ == "__main__":
    requests = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        with (
            origin(root) as (host, events),
            ThreadingHTTPServer(
                ("127.0.0.1", 0), worker(root, requests, DOCS)
            ) as server,
        ):
            Thread(target=server.serve_forever, daemon=True).start()
            try:
                env = dict(
                    os.environ,
                    BB_FILES_PORT=host.split(":")[1],
                    BB_REST_PORT=str(server.server_port),
                    AWS_ACCESS_KEY_ID="fixture_dummy",
                    AWS_SECRET_ACCESS_KEY="fixture_dummy",
                    AWS_SESSION_TOKEN="fixture_dummy",
                    HOME=str(root),
                    R_LIBS=f"{Path('target/r4').resolve()}:{os.environ.get('R_LIBS', '')}",
                )
                check(env, requests, events)
            finally:
                server.shutdown()

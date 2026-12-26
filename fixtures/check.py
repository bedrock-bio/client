import json
import os
import subprocess
import tempfile
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from origin import KEY, worker

SQL = "SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5"
TABLE = "open.example.genes"
BB = "target/fixture-build/debug/bb"
PYTHON = "target/fixture-python/bin/python"


def check(env, requests, ranges):
    def run(*args, fail=False):
        result = subprocess.run(
            args, check=False, capture_output=True, text=True, env=env, timeout=60
        )
        if fail:
            assert result.returncode and result.stderr and not result.stdout, result
        elif result.returncode:
            raise AssertionError(result.stdout + result.stderr)
        return result.stdout.strip()

    run("cargo", "test", "--locked", "-p", "bedrock-bio", "--test", "open")
    assert requests[0].startswith("/v1/config")
    assert sum(path.startswith("/v1/config") for path in requests) == 3, requests
    assert requests.count("/release.json") == 1
    assert requests.count("/" + KEY) == 1
    assert "credentials" not in requests
    assert not any(
        path.startswith("/open/")
        for path in requests[requests.index("/release.json") :]
    )
    requests.clear()
    ranges.clear()
    print("Rust passed", flush=True)

    assert run(BB, "--version") == "bb 3.0.0"
    assert run(BB, "context") == "open.example"
    assert run(BB, "context", "open") == TABLE
    assert (
        json.loads(run(BB, "context", TABLE, "--json"))["details"]["grain"]
        == "One gene"
    )
    assert requests == ["/release.json"] * 3 + ["/" + KEY] and not ranges
    assert "grain  One gene" in run(BB, "context", TABLE)
    requests.clear()
    assert json.loads(run(BB, "--json", "query", SQL))["rows"] == [[1], [2]]
    assert "/release.json" not in requests
    assert ranges and all(
        "/taxon_id=9606/" in path and status == 206 for path, status, _ in ranges
    )
    assert sum(size for _, _, size in ranges) < 100000
    assert all(
        path.startswith(
            (
                "/v1/config",
                "/v1/open/namespaces/example/tables/genes",
                "/open/example/genes/",
            )
        )
        for path in requests
    )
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
        ranges.clear()
        run(*command)
        assert requests[:2] == ["/release.json", "/" + KEY], requests
        assert "credentials" not in requests
        assert requests.count("/release.json") == 1
        assert requests.count("/" + KEY) == 1
        assert ranges and all(status == 206 for _, status, _ in ranges)
        assert all(
            "/taxon_id=9606/" in path for path, _, _ in ranges if "/example/" in path
        )
        print(command[0], "passed", flush=True)


if __name__ == "__main__":
    requests = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        ranges = []
        with ThreadingHTTPServer(
            ("127.0.0.1", 0), worker(root, requests, ranges)
        ) as server:
            Thread(target=server.serve_forever, daemon=True).start()
            try:
                env = dict(
                    os.environ,
                    BB_TEST_PORT=str(server.server_port),
                    AWS_ACCESS_KEY_ID="fixture_dummy",
                    AWS_SECRET_ACCESS_KEY="fixture_dummy",
                    AWS_SESSION_TOKEN="fixture_dummy",
                    R_LIBS=f"{Path('target/r-test-library').resolve()}:{os.environ.get('R_LIBS', '')}",
                )
                check(env, requests, ranges)
            finally:
                server.shutdown()

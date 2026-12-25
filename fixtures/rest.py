"""Optional comparison with a local stand-in for the public side of an Iceberg gateway."""

import json
import tempfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
from urllib.parse import urlsplit

from origin import origin
from run import GENES, JOIN, QUERY, engine, setup


def handler(root, requests, catalog="open", token=None):
    release = json.loads((root / catalog / "release.json").read_text())
    responses = {"/v1/config": {"defaults": {}, "overrides": {"prefix": catalog}}}
    for ns, entry in release["namespaces"].items():
        key = entry["tables"]["genes"]["metadata_json"]
        responses[f"/v1/{catalog}/namespaces/{ns}/tables/genes"] = {
            "metadata-location": f"s3://{catalog}/" + key,
            "metadata": json.loads((root / catalog / key).read_text()),
        }

    class REST(BaseHTTPRequestHandler):
        def do_GET(self):
            path = urlsplit(self.path).path
            if (
                self.headers.get("Authorization") != token
                or path not in responses
                or "X-Amz-Security-Token" in self.headers
                or "X-Fixture-Session" in self.headers
            ):
                return self.send_error(403)
            requests.append(path)
            encoded = json.dumps(responses[path]).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(encoded)))
            self.end_headers()
            self.wfile.write(encoded)

    return REST


def compare(root, host, events, runtime):
    requests = []
    with (
        engine(runtime) as db,
        ThreadingHTTPServer(("127.0.0.1", 0), handler(root, requests)) as srv,
    ):
        print(runtime, setup(db, host))
        Thread(target=srv.serve_forever, daemon=True).start()
        try:
            db(
                "exec",
                f"""ATTACH 'open' AS open (TYPE iceberg,
                ENDPOINT 'http://127.0.0.1:{srv.server_port}',
                AUTHORIZATION_TYPE 'none', ACCESS_DELEGATION_MODE 'none', READ_ONLY)""",
            )
            print("attach", requests)
            for label, sql, expected in [
                ("cold", QUERY.format(GENES), "1,2"),
                ("warm", QUERY.format(GENES), "1,2"),
                ("join", JOIN, "2"),
            ]:
                events.clear()
                requests.clear()
                result = db("scalar", sql)
                assert result == expected and not any(e.get("rejected") for e in events)
                print(
                    label, len(requests), "catalog calls,", len(events), "object reads"
                )
        finally:
            srv.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        with origin(root) as (host, events):
            for runtime in ("python", "rust", "r"):
                compare(root, host, events, runtime)

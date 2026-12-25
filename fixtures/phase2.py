"""Loopback Worker subset driven by the Rust end-to-end test."""

import json
import sys
import tempfile
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from origin import anonymous, origin
from rest import handler

CONFIG = "/v1/config?warehouse=open"
GENES = "/v1/open/namespaces/example/tables/genes"


def worker(root, requests, documents):
    fail_attach = False

    class Worker(handler(root, [])):
        def log_message(self, *args):
            pass

        def do_GET(self):
            nonlocal fail_attach
            if not anonymous(self.headers):
                requests.append("unexpected credentials")
                return self.send_error(403)
            requests.append(self.path)
            if self.path in documents:
                return self.json_response(200, documents[self.path])
            if fail_attach:
                fail_attach = False
                return self.error_response(503)
            if self.path in (CONFIG, GENES, GENES.replace("example", "other")):
                return super().do_GET()
            if self.path == "/v1/config":
                return super().do_GET()
            # After the simulated namespace miss, fail the next attachment once.
            if self.path == "/v1/open/namespaces/example":
                fail_attach = True
            status = {"busy": 429, "bad": 502, "down": 503}.get(
                self.path.split("/")[-1], 404
            )
            self.error_response(status)

        def error_response(self, status):
            message = (
                "Unknown Open table" if status == 404 else "Catalog request failed"
            )
            kind = "NoSuchTableException" if status == 404 else "RESTException"
            self.json_response(
                status, {"error": {"code": status, "type": kind, "message": message}}
            )

        def json_response(self, status, value):
            body = json.dumps(value).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    return Worker


def serve(root):
    requests = []
    documents = {}
    key = "releases/v1/context/example.json"
    with (
        origin(root) as (host, events),
        ThreadingHTTPServer(
            ("127.0.0.1", 0), worker(root, requests, documents)
        ) as server,
    ):
        # The old fixture index is only needed to generate the REST responses.
        (root / "open/release.json").unlink()
        Thread(target=server.serve_forever, daemon=True).start()
        print(host.split(":")[1], server.server_port, flush=True)
        for line in sys.stdin:
            label = line.strip()
            print(
                label,
                len(requests),
                "REST/JSON calls,",
                len(events),
                "object reads,",
                sum(e["bytes"] for e in events if "/data/" in e["path"]),
                "Parquet bytes",
                file=sys.stderr,
            )
            assert not any(e.get("rejected") for e in events)
            if label == "publish":
                assert requests == ["/release.json"] and not events
                documents["/release.json"] = {
                    "schema_version": 1,
                    "catalog": "open",
                    "release": "v1",
                    "namespaces": {
                        "example": {
                            "context": key,
                            "source": {"license": "CC0-1.0"},
                            "tables": {"genes": {}},
                        }
                    },
                }
                documents["/" + key] = {
                    "tables": {"genes": {"grain": "One synthetic gene per row"}}
                }
            elif label == "details":
                assert requests == ["/release.json", "/" + key] and not events
            elif label == "attach":
                assert requests in ([CONFIG], ["/v1/config"]) and not events
            elif label == "cold":
                assert requests.pop(0) in (CONFIG, "/v1/config")
                assert requests and set(requests) == {GENES}
                assert all(e["path"].startswith("/open/example/genes/") for e in events)
                data = [e for e in events if "/data/" in e["path"]]
                assert data and all("/taxon_id=9606/" in e["path"] for e in data)
                assert all(e["range"] for e in data)
                assert sum(e["bytes"] for e in data) < 100_000
            elif label == "warm":
                assert requests and set(requests) == {GENES}
                assert not events
            elif label == "join":
                assert set(requests) == {GENES, GENES.replace("example", "other")}
            else:
                if label == "missing":
                    assert requests.pop() == "/v1/open/namespaces/example"
                assert set(requests) == {GENES.replace("/genes", "/" + label)}
                assert not events
            requests.clear()
            events.clear()
            print("ok", flush=True)
        server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        serve(Path(tmp).resolve())

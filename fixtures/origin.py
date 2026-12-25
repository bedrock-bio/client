"""Generate real Iceberg objects without an object store, and serve them on loopback."""

import json
import random
import re
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import unquote, urlsplit

import pyarrow as pa
import pyarrow.parquet as pq
from pyiceberg.catalog.memory import InMemoryCatalog
from pyiceberg.io.pyarrow import PyArrowFileIO


class LocalObjects(PyArrowFileIO):
    @staticmethod
    def parse_location(location, properties):
        assert location.startswith(("s3://open/", "s3://plus/"))
        return "file", "", properties["root"] + "/" + location[5:]


def generate(root, bucket):
    catalog = InMemoryCatalog(
        "fixture",
        warehouse=f"s3://{bucket}",
        **{"py-io-impl": "origin.LocalObjects", "root": str(root)},
    )
    index = {"catalog": bucket, "schema_version": 1, "namespaces": {}}
    rng = random.Random(42)
    for namespace, ids in [("example", [1, 2, 3]), ("other", [1, 1, 4])]:
        catalog.create_namespace(namespace)
        data = pa.table(
            {
                "id": ids,
                "taxon_id": [9606, 9606, 10090],
                "symbol": ["A", None, "C"],
                "payload": [
                    rng.randbytes(5000000 if namespace == "example" else 64)
                    for _ in ids
                ],
            }
        )
        table = catalog.create_table((namespace, "genes"), schema=data.schema)
        with table.update_spec() as update:
            update.add_identity("taxon_id")
        table.append(data)
        key = table.metadata_location.removeprefix(f"s3://{bucket}/")
        index["namespaces"][namespace] = {"tables": {"genes": {"metadata_json": key}}}
    for n in range(98):
        index["namespaces"]["example"]["tables"][f"unused_{n}"] = {
            "metadata_json": f"trap/{n}.metadata.json"
        }
    (root / bucket / "release.json").write_text(json.dumps(index))
    pq.write_table(pa.table({"id": [2]}), root / "local.parquet")


def anonymous(headers):
    return all(
        name not in headers
        for name in ("Authorization", "X-Amz-Security-Token", "X-Fixture-Session")
    )


@contextmanager
def origin(root, bucket="open", authorize=None):
    generate(root, bucket)
    events = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_HEAD(self):
            self.serve(False)

        def do_GET(self):
            self.serve(True)

        def serve(self, body):
            path = unquote(urlsplit(self.path).path)
            file = (root / path.lstrip("/")).resolve()
            event = {
                "method": self.command,
                "path": path,
                "range": self.headers.get("Range"),
                "bytes": 0,
            }
            events.append(event)
            if (
                not (
                    authorize(self.headers, path)
                    if authorize
                    else anonymous(self.headers)
                )
                or "?" in self.path
                or not file.is_relative_to(root / bucket)
                or not file.is_file()
            ):
                event["rejected"] = True
                self.send_error(403)
                return
            size = file.stat().st_size
            start, end = 0, size - 1
            if event["range"]:
                match = re.fullmatch(r"bytes=(\d+)-(\d*)", event["range"])
                start = int(match[1])
                end = min(end, int(match[2] or end))
                self.send_response(206)
                self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            else:
                self.send_response(200)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(end - start + 1))
            if body:
                event["bytes"] = end - start + 1
            self.end_headers()
            if body:
                with file.open("rb") as f:
                    f.seek(start)
                    self.wfile.write(f.read(event["bytes"]))

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"127.0.0.1:{server.server_port}", events
        finally:
            server.shutdown()
            thread.join()

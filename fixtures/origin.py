import json
import random
import re
from http.server import BaseHTTPRequestHandler
from urllib.parse import unquote

import pyarrow as pa
from pyiceberg.catalog.memory import InMemoryCatalog
from pyiceberg.io.pyarrow import PyArrowFileIO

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


class LocalObjects(PyArrowFileIO):
    @staticmethod
    def parse_location(location, properties):
        assert location.startswith("s3://open/")
        return "file", "", properties["root"] + "/" + location[5:]


def worker(root, requests, ranges):
    catalog = InMemoryCatalog(
        "fixture",
        warehouse="s3://open",
        **{"py-io-impl": "origin.LocalObjects", "root": str(root)},
    )
    config = {"defaults": {}, "overrides": {"prefix": "open"}}
    documents = {"/v1/config": config, "/v1/config?warehouse=open": config}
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
        metadata = root / table.metadata_location.removeprefix("s3://")
        documents[f"/v1/open/namespaces/{namespace}/tables/genes"] = {
            "metadata-location": table.metadata_location,
            "metadata": json.loads(metadata.read_text()),
        }
    documents.update(DOCS)

    fail_attach = False

    class Worker(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            nonlocal fail_attach
            if (
                "Authorization" in self.headers
                or "X-Amz-Security-Token" in self.headers
            ):
                requests.append("credentials")
                return self.send_error(403)

            path = self.path
            requests.append(path)
            status = 200
            if path.startswith("/open/"):
                file = (root / unquote(path[1:])).resolve()
                if (
                    "?" in path
                    or not file.is_relative_to(root / "open")
                    or not file.is_file()
                ):
                    return self.send_error(403)
                size = file.stat().st_size
                start, end = 0, size - 1
                if header := self.headers.get("Range"):
                    match = re.fullmatch(r"bytes=(\d+)-(\d*)", header)
                    start = int(match[1])
                    end = min(end, int(match[2] or end))
                    status = 206
                with file.open("rb") as data:
                    data.seek(start)
                    body = data.read(end - start + 1)
                if file.suffix == ".parquet":
                    ranges.append((unquote(path), status, len(body)))
                self.send_response(status)
                self.send_header("Accept-Ranges", "bytes")
                if status == 206:
                    self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            else:
                if path == "/v1/open/namespaces/example":
                    fail_attach = True
                if fail_attach and path.startswith("/v1/config"):
                    fail_attach = False
                    status = 503
                elif path not in documents:
                    status = {"busy": 429, "bad": 502, "down": 503}.get(
                        path.split("/")[-1], 404
                    )
                if status == 200:
                    body = json.dumps(documents[path]).encode()
                else:
                    kind = "NoSuchTableException" if status == 404 else "RESTException"
                    body = json.dumps(
                        {
                            "error": {
                                "code": status,
                                "type": kind,
                                "message": "Catalog request failed",
                            }
                        }
                    ).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    return Worker

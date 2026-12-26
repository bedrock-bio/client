import json
from importlib.metadata import version as _version
from threading import Lock

import duckdb

from . import _native

__version__ = _version("bedrock-bio")
__all__ = ["context", "query"]

_lock = Lock()
_database: duckdb.DuckDBPyConnection | None = None


def context(name: str | None = None) -> dict:
    return json.loads(_native.context_json(name))


def query(sql: str) -> duckdb.DuckDBPyRelation:
    global _database
    if not isinstance(sql, str):
        raise TypeError("Expected a SQL string")

    with _lock:
        if _database is None:
            db = duckdb.connect()
            try:
                for statement in _native.setup_sql():
                    db.execute(statement)
            except Exception:
                db.close()
                raise
            _database = db
        db = _database

    try:
        return db.cursor().sql("FROM query(?)", params=[sql])
    except duckdb.CatalogException as error:
        if "because schema" in str(error):
            with _lock:
                if _database is db:
                    _database = None
        raise

"""Native DuckDB access to the Open catalog."""

import json
from threading import Lock

import duckdb

from . import _native

_lock = Lock()
_database: duckdb.DuckDBPyConnection | None = None


def context(name: str | None = None) -> dict:
    """Discover namespaces or describe open, open.namespace or open.namespace.table."""
    return json.loads(_native.context_json(name))


def _connection() -> duckdb.DuckDBPyConnection:
    global _database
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
        return _database


def query(sql: str) -> duckdb.DuckDBPyRelation:
    """Return a lazy relation for one trusted SELECT. SQL can read local files.

    Each call uses its own cursor. Join tables within a single SQL statement.
    """
    global _database
    if not isinstance(sql, str):
        raise TypeError("Expected a SQL string")
    db = _connection()
    try:
        return db.cursor().sql("FROM query(?)", params=[sql])
    except duckdb.CatalogException as error:
        # DuckDB can cache a negative namespace lookup after a table miss.
        if "because schema" in str(error):
            with _lock:
                if _database is db:
                    _database = None
        raise

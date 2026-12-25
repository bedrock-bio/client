use crate::{Error, RecordBatch, SchemaRef, attachment};
use duckdb::{Connection, Statement};
use std::sync::Mutex;

static DATABASE: Mutex<Option<Connection>> = Mutex::new(None);

fn initialize() -> Result<Connection, Error> {
    let db = Connection::open_in_memory().map_err(|_| Error::Initialization)?;
    db.execute_batch(&attachment::extensions())
        .map_err(|_| Error::Extension)?;
    db.execute_batch(&attachment::open_sql())
        .map_err(|e| classify(e, Error::Network))?;
    Ok(db)
}

fn connection() -> Result<Connection, Error> {
    let mut guard = DATABASE.lock().map_err(|_| Error::Initialization)?;
    let db = match guard.as_ref() {
        Some(db) => db,
        None => guard.insert(initialize()?),
    };
    db.try_clone().map_err(|_| Error::Initialization)
}

fn classify(e: duckdb::Error, fallback: Error) -> Error {
    let msg = e.to_string();
    // DuckDB embeds request URLs and SQL literals in diagnostics. Expose
    // categories only, never the source message or credential-bearing SQL.
    if msg.starts_with("Catalog Error: Table with name") {
        // A miss triggers a namespace lookup unsupported by the Worker.
        // DuckDB 2.0.1 caches that 404 even for valid sibling tables.
        if fallback == Error::Sql
            && msg.contains("because schema")
            && let Ok(mut db) = DATABASE.lock()
        {
            db.take();
        }
        return Error::MissingTable;
    }
    if msg.starts_with("HTTP Error:") || msg.starts_with("IO Error:") {
        for code in [429, 502, 503] {
            if msg.contains(&format!("HTTP {code} ")) {
                return Error::Service(code);
            }
        }
        return Error::Network;
    }
    fallback
}

// DuckDB stores the active result in the statement. Keep its connection
// stable until the statement is released, including on early drop.
self_cell::self_cell! {
    struct Cursor {
        owner: Connection,
        #[covariant]
        dependent: Statement,
    }
}

/// A fallible Arrow batch iterator. Consume on the creating thread.
#[must_use]
pub struct QueryResult {
    pub schema: SchemaRef,
    cursor: Option<Cursor>,
}

impl std::fmt::Debug for QueryResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueryResult")
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

impl Iterator for QueryResult {
    type Item = Result<RecordBatch, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        // Same fetch path as duckdb::ArrowStream, without borrowing a local statement.
        let step = self.cursor.as_ref()?.borrow_dependent().step();
        match step {
            Ok(Some(array)) => Some(Ok(RecordBatch::from(&array))),
            end => {
                self.cursor = None;
                end.err().map(|e| Err(classify(e, Error::Sql)))
            }
        }
    }
}

impl std::iter::FusedIterator for QueryResult {}

/// Run one trusted analytical SELECT locally. SQL can read local resources.
/// Both starting the query and fetching individual batches can fail.
pub fn query(sql: &str) -> Result<QueryResult, Error> {
    execute(connection()?, sql)
}

fn execute(db: Connection, sql: &str) -> Result<QueryResult, Error> {
    let cursor = Cursor::try_new(db, |db| {
        // Direct prepare can execute earlier statements in a script.
        let mut stmt = db.prepare("FROM query(?)")?;
        let _ = stmt.stream_arrow([sql])?;
        Ok(stmt)
    })
    .map_err(|e| classify(e, Error::Sql))?;
    let schema = cursor.borrow_dependent().schema();
    Ok(QueryResult {
        schema,
        cursor: Some(cursor),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_queries_and_early_drop() {
        let root = Connection::open_in_memory().unwrap();
        let mut rows = execute(root.try_clone().unwrap(), "FROM range(10000000)").unwrap();
        let first = rows.next().unwrap().unwrap();
        assert!(first.num_rows() < 10_000_000);
        let mut other = execute(root.try_clone().unwrap(), "SELECT 42").unwrap();
        assert_eq!(other.next().unwrap().unwrap().num_rows(), 1);
        drop(rows);
        assert!(first.num_rows() > 0);
        assert!(other.next().is_none());
        assert!(other.cursor.is_none());
        let mut empty = execute(root, "SELECT 1 AS id WHERE false").unwrap();
        assert_eq!(empty.schema.field(0).name(), "id");
        assert!(empty.next().is_none());
    }

    #[test]
    fn late_error_ends_stream() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("SET threads=1").unwrap();
        let mut rows = execute(
            db,
            "SELECT IF(i=9999999,error('late'),i) FROM range(10000000) t(i)",
        )
        .unwrap();
        assert!(rows.next().unwrap().is_ok());
        assert_eq!(rows.find_map(Result::err), Some(Error::Sql));
        assert!(rows.next().is_none());
        assert!(rows.cursor.is_none());
    }
}

use crate::{Error, RecordBatch, SchemaRef, attachment};
use duckdb::{Connection, Statement};
use std::sync::Mutex;

static DATABASE: Mutex<Option<Connection>> = Mutex::new(None);

fn classify(e: duckdb::Error, fallback: Error) -> Error {
    let msg = e.to_string();
    if msg.starts_with("Catalog Error: Table with name") {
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

self_cell::self_cell! {
    struct Cursor {
        owner: Connection,
        #[covariant]
        dependent: Statement,
    }
}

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
        let cursor = self.cursor.as_ref()?;
        match cursor.borrow_dependent().step() {
            Ok(Some(array)) => Some(Ok(RecordBatch::from(&array))),
            Ok(None) => {
                self.cursor = None;
                None
            }
            Err(error) => {
                self.cursor = None;
                Some(Err(classify(error, Error::Sql)))
            }
        }
    }
}

impl std::iter::FusedIterator for QueryResult {}

pub fn query(sql: &str) -> Result<QueryResult, Error> {
    let db = {
        let mut root = DATABASE.lock().map_err(|_| Error::Initialization)?;
        let db = match root.as_ref() {
            Some(db) => db,
            None => {
                let db = Connection::open_in_memory().map_err(|_| Error::Initialization)?;
                let [extensions, attach] = attachment::setup_sql();
                db.execute_batch(&extensions)
                    .map_err(|_| Error::Extension)?;
                db.execute_batch(&attach)
                    .map_err(|e| classify(e, Error::Network))?;
                root.insert(db)
            }
        };
        db.try_clone().map_err(|_| Error::Initialization)?
    };
    execute(db, sql)
}

fn execute(db: Connection, sql: &str) -> Result<QueryResult, Error> {
    let cursor = Cursor::try_new(db, |db| {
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

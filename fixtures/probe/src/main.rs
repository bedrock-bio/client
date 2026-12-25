//! Phase 1 only. One line of JSON per call so all runtimes can exercise the
//! same Rust resolver without introducing Python or R bindings yet.
use duckdb::Connection;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, BufRead},
};

fn collect(node: &Value, names: &mut BTreeSet<(String, String)>) {
    match node {
        Value::Object(fields) => {
            if fields.get("type").and_then(Value::as_str) == Some("BASE_TABLE")
                && node["catalog_name"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("open"))
                && let (Some(ns), Some(name)) =
                    (node["schema_name"].as_str(), node["table_name"].as_str())
                && !ns.is_empty()
            {
                names.insert((ns.to_ascii_lowercase(), name.to_ascii_lowercase()));
            }
            for child in fields.values() {
                collect(child, names);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect(child, names);
            }
        }
        _ => (),
    }
}

fn resolve(index: &Value, ast: &Value) -> Result<Value, String> {
    if ast["error"] == true || ast["statements"].as_array().map(Vec::len) != Some(1) {
        return Err("expected one SELECT".into());
    }
    let mut names = BTreeSet::new();
    collect(&ast["statements"], &mut names);
    let mut views = json!({});
    for (ns, name) in names {
        let key = index["namespaces"][&ns]["tables"][&name]["metadata_json"]
            .as_str()
            .ok_or_else(|| format!("unknown table open.{ns}.{name}"))?;
        if key.split('/').any(|s| matches!(s, "" | "." | ".."))
            || key.contains([':', '\\', '?', '#', '%'])
        {
            return Err("invalid fixture key".into());
        }
        let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let table = format!("open.{}.{}", quote(&ns), quote(&name));
        let sql = format!(
            "CREATE VIEW {table} AS SELECT * FROM iceberg_scan('s3://open/{}')",
            key.replace('\'', "''")
        );
        views[table] = json!(sql);
    }
    Ok(views)
}

fn run(db: &Connection, index: &mut Value, request: Value) -> Result<Value, String> {
    let sql = request["sql"].as_str().unwrap_or_default();
    match request["op"].as_str().unwrap() {
        "index" => {
            *index = request["value"].clone();
            Ok(Value::Null)
        }
        "resolve" => resolve(index, &request["value"]),
        "parse" => db
            .query_row("SELECT json_serialize_sql(?)::VARCHAR", [sql], |r| {
                r.get::<_, String>(0)
            })
            .map(Value::String)
            .map_err(|e| e.to_string()),
        "exec" => db
            .execute_batch(sql)
            .map(|_| Value::Null)
            .map_err(|e| e.to_string()),
        "scalar" => db
            .query_row(sql, [], |r| r.get::<_, String>(0))
            .map(Value::String)
            .map_err(|e| e.to_string()),
        _ => Err("unknown probe operation".into()),
    }
}

fn main() {
    let db = Connection::open_in_memory().unwrap();
    let mut index = Value::Null;
    for line in io::stdin().lock().lines() {
        let request = serde_json::from_str(&line.unwrap()).unwrap();
        let reply = match run(&db, &mut index, request) {
            Ok(value) => json!({"result":value}),
            Err(error) => json!({"error":error}),
        };
        println!("{reply}");
    }
}

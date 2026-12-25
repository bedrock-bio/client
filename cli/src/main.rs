use arrow_cast::display::{ArrayFormatter, FormatOptions};
use arrow_schema::DataType;
use bedrock_bio as bb;
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::{error::Error, process::ExitCode};

const LIMIT: usize = 20;

#[derive(Parser)]
#[command(
    name = "bb",
    version,
    about = "Explore Bedrock Bio Open with local DuckDB"
)]
struct Args {
    /// Print machine-readable JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Discover namespaces or inspect open, open.namespace or open.namespace.table.
    Context { name: Option<String> },
    /// Preview 20 rows of a trusted SELECT. SQL can read local files.
    Query { sql: String },
}

// Preserve decimal scale, temporal precision and integers outside the safe
// JSON range. Column types distinguish these strings from text values.
fn cell(kind: &DataType, text: String) -> Value {
    match kind {
        DataType::Boolean => Value::Bool(text == "true"),
        t if t.is_integer() => {
            if let Ok(n) = text.parse::<i64>()
                && n.unsigned_abs() < (1 << 53)
            {
                return json!(n);
            }
            Value::String(text)
        }
        t if t.is_floating() => {
            if let Ok(n) = text.parse::<f64>()
                && n.is_finite()
            {
                return json!(n);
            }
            Value::String(text)
        }
        _ => Value::String(text),
    }
}

fn preview(result: bb::QueryResult) -> Result<Value, Box<dyn Error>> {
    let fields = result.schema.fields().clone();
    let columns: Vec<_> = fields.iter().map(|f| f.name()).collect();
    let types: Vec<_> = fields.iter().map(|f| f.data_type().to_string()).collect();
    let mut rows = Vec::new();
    let mut truncated = false;
    let options = FormatOptions::default();
    'batches: for batch in result {
        let batch = batch?;
        let formats = batch
            .columns()
            .iter()
            .map(|array| ArrayFormatter::try_new(array.as_ref(), &options))
            .collect::<Result<Vec<_>, _>>()?;
        for i in 0..batch.num_rows() {
            if rows.len() == LIMIT {
                truncated = true;
                break 'batches;
            }
            let mut row = Vec::new();
            for (column, format) in batch.columns().iter().zip(&formats) {
                row.push(
                    if column.data_type() == &DataType::Null || column.is_null(i) {
                        Value::Null
                    } else {
                        let mut text = String::new();
                        format.value(i).write(&mut text)?;
                        cell(column.data_type(), text)
                    },
                );
            }
            rows.push(row);
        }
    }
    Ok(json!({"columns": columns, "types": types, "rows": rows, "truncated": truncated}))
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) if !s.chars().any(char::is_control) => s.clone(),
        Value::Null => "NULL".into(),
        value => value.to_string(),
    }
}

fn line(values: &Value) -> String {
    values
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect::<Vec<_>>()
        .join("\t")
}

fn run(args: Args) -> Result<(), Box<dyn Error>> {
    match args.command {
        Command::Query { sql } => {
            let data = preview(bb::query(&sql)?)?;
            if args.json {
                println!("{data}");
            } else {
                println!("{}", line(&data["columns"]));
                for row in data["rows"].as_array().unwrap() {
                    println!("{}", line(row));
                }
                if data["truncated"] == true {
                    println!("Showing the first {LIMIT} rows.");
                }
            }
        }
        Command::Context { name } => {
            let context = bb::context(name.as_deref())?;
            if args.json {
                println!("{}", serde_json::to_string(&context)?);
            } else {
                match context {
                    bb::Context::Root { namespaces } => {
                        for ns in namespaces {
                            println!("open.{ns}");
                        }
                    }
                    bb::Context::Catalog { namespaces } => {
                        for (ns, tables) in namespaces {
                            for table in tables {
                                println!("open.{ns}.{table}");
                            }
                        }
                    }
                    bb::Context::Namespace {
                        name,
                        source,
                        interpretation,
                        tables,
                    } => {
                        println!("{name}");
                        println!("Source  {}", text(&source));
                        println!("Interpretation  {}", text(&interpretation));
                        for table in tables.keys() {
                            println!("{name}.{table}");
                        }
                    }
                    bb::Context::Table {
                        name,
                        source,
                        interpretation,
                        details,
                    } => {
                        println!("{name}");
                        println!("Source  {}", text(&source));
                        println!("Interpretation  {}", text(&interpretation));
                        if let Value::Object(fields) = details {
                            for (key, value) in fields {
                                println!("{}  {}", text(&Value::String(key)), text(&value));
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bb: {e}");
            ExitCode::FAILURE
        }
    }
}

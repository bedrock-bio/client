use arrow_cast::display::array_value_to_string;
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
    #[arg(long, global = true, help = "Print machine-readable JSON")]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(
        about = "Discover namespaces or inspect open, open.namespace or open.namespace.table."
    )]
    Context { name: Option<String> },
    #[command(about = "Preview 20 rows of a trusted SELECT. SQL can read local files.")]
    Query { sql: String },
}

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

fn print_query(sql: &str, json: bool) -> Result<(), Box<dyn Error>> {
    let result = bb::query(sql)?;
    let fields = result.schema.fields().clone();
    let columns: Vec<_> = fields
        .iter()
        .map(|f| Value::String(f.name().clone()))
        .collect();
    let mut rows = Vec::new();
    let mut truncated = false;
    'batches: for batch in result {
        let batch = batch?;
        for i in 0..batch.num_rows() {
            if rows.len() == LIMIT {
                truncated = true;
                break 'batches;
            }
            let mut row = Vec::new();
            for column in batch.columns() {
                let kind = column.data_type();
                row.push(if kind == &DataType::Null || column.is_null(i) {
                    Value::Null
                } else {
                    cell(kind, array_value_to_string(column.as_ref(), i)?)
                });
            }
            rows.push(row);
        }
    }
    if json {
        let types: Vec<_> = fields.iter().map(|f| f.data_type().to_string()).collect();
        println!(
            "{}",
            json!({"columns": columns, "types": types, "rows": rows, "truncated": truncated})
        );
    } else {
        for row in std::iter::once(&columns).chain(&rows) {
            println!("{}", row.iter().map(text).collect::<Vec<_>>().join("\t"));
        }
        if truncated {
            println!("Showing the first {LIMIT} rows.");
        }
    }
    Ok(())
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) if !s.chars().any(char::is_control) => s.clone(),
        Value::Null => "NULL".into(),
        value => value.to_string(),
    }
}

fn print_context(name: Option<&str>, json: bool) -> Result<(), Box<dyn Error>> {
    let context = bb::context(name)?;
    if json {
        println!("{}", serde_json::to_string(&context)?);
        return Ok(());
    }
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
    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();
    let result = match args.command {
        Command::Query { sql } => print_query(&sql, args.json),
        Command::Context { name } => print_context(name.as_deref(), args.json),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bb: {e}");
            ExitCode::FAILURE
        }
    }
}

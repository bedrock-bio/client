#![cfg_attr(feature = "native", doc = include_str!("../README.md"))]
use std::fmt;

fn open_url() -> String {
    #[cfg(bb_fixture)]
    {
        let port: u16 = std::env::var("BB_TEST_PORT").unwrap().parse().unwrap();
        format!("http://127.0.0.1:{port}")
    }
    #[cfg(not(bb_fixture))]
    "https://open.bedrock.bio".into()
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    Extension,
    Initialization,
    Network,
    MissingTable,
    Service(u16),
    Sql,
    InvalidName,
    InvalidDocument,
    DiscoveryUnavailable,
    UnknownContext,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Extension => "Check the DuckDB httpfs, avro and iceberg extension installation",
            Self::Initialization => "Could not configure the private DuckDB database",
            Self::Network => "Could not reach Open. Check your connection and retry",
            Self::MissingTable => "Unknown table. Check the qualified table name",
            Self::Service(code) => return write!(f, "Open returned HTTP {code}. Retry later"),
            Self::Sql => "DuckDB query failed. Check the SQL, columns and types",
            Self::InvalidName => "Expected open, open.namespace or open.namespace.table",
            Self::InvalidDocument => "Invalid Open discovery document",
            Self::DiscoveryUnavailable => "Open discovery unavailable. Try querying a known table",
            Self::UnknownContext => "Unknown name in the discovery index",
        })
    }
}
impl std::error::Error for Error {}

#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
pub use duckdb::arrow::{datatypes::SchemaRef, record_batch::RecordBatch};
#[cfg(feature = "native")]
pub use native::{QueryResult, query};

mod discovery;
pub use discovery::{Context, context};

#[cfg(any(feature = "bindings", feature = "native"))]
mod attachment;
#[cfg(feature = "bindings")]
#[doc(hidden)]
pub mod bindings {
    pub use crate::attachment::setup_sql;

    pub fn context_json(name: Option<&str>) -> Result<String, crate::Error> {
        serde_json::to_string(&crate::context(name)?).map_err(|_| crate::Error::InvalidDocument)
    }
}

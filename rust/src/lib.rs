#![cfg_attr(feature = "native", doc = include_str!("../README.md"))]
use std::fmt;

const OPEN: &str = "https://open.bedrock.bio";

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

#[cfg(all(test, feature = "native"))]
static PORTS: std::sync::OnceLock<(u16, u16)> = std::sync::OnceLock::new();
#[cfg(all(test, feature = "native"))]
mod tests;

mod discovery;
pub use discovery::{Context, context};

#[cfg(any(feature = "bindings", feature = "native"))]
mod attachment;
#[cfg(feature = "bindings")]
#[doc(hidden)]
pub mod bindings {
    pub fn setup_sql() -> [String; 2] {
        [
            crate::attachment::extensions(),
            crate::attachment::open_sql(),
        ]
    }

    pub fn context_json(name: Option<&str>) -> Result<String, crate::Error> {
        serde_json::to_string(&crate::context(name)?).map_err(|_| crate::Error::InvalidDocument)
    }
}

// Only fixture builds can route to loopback. Release artifacts have no override.
#[cfg(any(bb_fixture, all(test, feature = "native")))]
fn fixture_ports() -> Option<(u16, u16)> {
    #[cfg(all(test, feature = "native"))]
    if let Some(ports) = PORTS.get() {
        return Some(*ports);
    }
    #[cfg(bb_fixture)]
    {
        let port = |name| std::env::var(name).unwrap().parse::<u16>().unwrap();
        Some((port("BB_FILES_PORT"), port("BB_REST_PORT")))
    }
    #[cfg(not(bb_fixture))]
    None
}

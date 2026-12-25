//! Provisional discovery format. Never use these documents to bind SQL.
use crate::{Error, OPEN};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Serialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum Context {
    Root {
        namespaces: Vec<String>,
    },
    Catalog {
        namespaces: BTreeMap<String, Vec<String>>,
    },
    Namespace {
        name: String,
        source: Value,
        interpretation: Value,
        tables: BTreeMap<String, Value>,
    },
    Table {
        name: String,
        source: Value,
        interpretation: Value,
        details: Value,
    },
}

#[derive(Deserialize)]
struct Index {
    schema_version: u32,
    catalog: String,
    release: String,
    namespaces: BTreeMap<String, Entry>,
}
#[derive(Deserialize)]
struct Entry {
    context: String,
    source: Value,
    tables: BTreeMap<String, Value>,
}
#[derive(Deserialize)]
struct Document {
    #[serde(default)]
    interpretation: Value,
    tables: BTreeMap<String, Value>,
}

fn identifier(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

impl Index {
    fn validate(&self) -> Result<(), Error> {
        let id = &self.release;
        if self.schema_version != 1
            || self.catalog != "open"
            || matches!(id.as_str(), "" | "." | "..")
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        {
            return Err(Error::InvalidDocument);
        }
        for (name, entry) in &self.namespaces {
            if !identifier(name)
                || !entry.tables.keys().all(|t| identifier(t))
                || !entry.source.is_object()
                || entry.context != format!("releases/{id}/context/{name}.json")
            {
                return Err(Error::InvalidDocument);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Cache {
    index: Option<(Instant, Index)>,
    documents: BTreeMap<String, Document>,
}

impl Cache {
    fn lookup(
        &mut self,
        name: Option<&str>,
        mut fetch: impl FnMut(&str) -> Result<Vec<u8>, Error>,
    ) -> Result<Context, Error> {
        let parts: Vec<_> = name.into_iter().flat_map(|s| s.split('.')).collect();
        if parts.len() > 3
            || parts.first().is_some_and(|s| *s != "open")
            || !parts.iter().all(|s| identifier(s))
        {
            return Err(Error::InvalidName);
        }
        if self
            .index
            .as_ref()
            .is_none_or(|(time, _)| time.elapsed() >= Duration::from_secs(60))
        {
            let index: Index = serde_json::from_slice(&fetch("release.json")?)
                .map_err(|_| Error::InvalidDocument)?;
            index.validate()?;
            if self
                .index
                .as_ref()
                .is_some_and(|(_, old)| old.release != index.release)
            {
                self.documents.clear();
            }
            self.index = Some((Instant::now(), index));
        }
        let namespaces = &self.index.as_ref().unwrap().1.namespaces;
        let Some(ns) = parts.get(1) else {
            return Ok(if name.is_none() {
                Context::Root {
                    namespaces: namespaces.keys().cloned().collect(),
                }
            } else {
                Context::Catalog {
                    namespaces: namespaces
                        .iter()
                        .map(|(k, v)| (k.clone(), v.tables.keys().cloned().collect()))
                        .collect(),
                }
            });
        };
        let entry = namespaces.get(*ns).ok_or(Error::UnknownContext)?;
        if parts.get(2).is_some_and(|t| !entry.tables.contains_key(*t)) {
            return Err(Error::UnknownContext);
        }
        let key = &entry.context;
        if !self.documents.contains_key(key) {
            let mut doc: Document =
                serde_json::from_slice(&fetch(key)?).map_err(|_| Error::InvalidDocument)?;
            if !doc.tables.keys().eq(entry.tables.keys())
                || !doc.tables.values().all(Value::is_object)
            {
                return Err(Error::InvalidDocument);
            }
            // Some publishers put partition hints only in the index.
            // Keep physical locations and snapshot IDs out of query setup.
            for (name, details) in &mut doc.tables {
                let metadata = &entry.tables[name];
                if details.get("partition_fields").is_none()
                    && let Some(fields) = metadata.get("partition_fields")
                {
                    details["partition_fields"] = fields.clone();
                }
            }
            self.documents.insert(key.clone(), doc);
        }
        let tables = &self.documents[key].tables;
        let source = entry.source.clone();
        let interpretation = self.documents[key].interpretation.clone();
        let name = parts.join(".");
        match parts.get(2) {
            Some(t) => Ok(Context::Table {
                name,
                source,
                interpretation,
                details: tables.get(*t).ok_or(Error::InvalidDocument)?.clone(),
            }),
            None => Ok(Context::Namespace {
                name,
                source,
                interpretation,
                tables: tables.clone(),
            }),
        }
    }
}

fn fetch(key: &str) -> Result<Vec<u8>, Error> {
    static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .max_redirects(0)
            .build()
            .into()
    });
    let url = format!("{OPEN}/{key}");
    #[cfg(any(bb_fixture, all(test, feature = "native")))]
    let url = match crate::fixture_ports() {
        Some((_, rest)) => format!("http://127.0.0.1:{rest}/{key}"),
        None => url,
    };
    let mut response = HTTP.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => Error::DiscoveryUnavailable,
        ureq::Error::StatusCode(code) => Error::Service(code),
        _ => Error::Network,
    })?;
    if response.status() != 200 {
        return Err(Error::InvalidDocument);
    }
    response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| Error::DiscoveryUnavailable)
}

/// Discover Open namespaces or inspect a qualified name, independently of DuckDB.
/// The index and namespace formats are provisional pending publication.
pub fn context(name: Option<&str>) -> Result<Context, Error> {
    static CACHE: Mutex<Cache> = Mutex::new(Cache {
        index: None,
        documents: BTreeMap::new(),
    });
    CACHE
        .lock()
        .map_err(|_| Error::DiscoveryUnavailable)?
        .lookup(name, fetch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn index(version: &str) -> Value {
        json!({"schema_version":1,"catalog":"open","release":version,"namespaces":{
            "example":{"context":format!("releases/{version}/context/example.json"),
                "source":{"license":"CC0-1.0"},"tables":{"genes":{}}}
        }})
    }

    fn bytes(value: Value) -> Result<Vec<u8>, Error> {
        Ok(serde_json::to_vec(&value).unwrap())
    }

    #[test]
    fn discovery_is_lazy_and_versioned() {
        let mut cache = Cache::default();
        let no_fetch = |_: &str| panic!("unexpected fetch");
        let root = cache
            .lookup(None, |key| {
                assert_eq!(key, "release.json");
                bytes(index("v1"))
            })
            .unwrap();
        assert!(matches!(root, Context::Root { namespaces } if namespaces == ["example"]));
        let catalog = cache.lookup(Some("open"), no_fetch).unwrap();
        assert!(
            matches!(catalog, Context::Catalog { namespaces } if namespaces["example"] == ["genes"])
        );
        assert_eq!(
            cache
                .lookup(Some("open.example.missing"), no_fetch)
                .unwrap_err(),
            Error::UnknownContext
        );
        let table = Some("open.example.genes");
        assert_eq!(
            cache
                .lookup(table, |_| bytes(json!({"tables":{}})))
                .unwrap_err(),
            Error::InvalidDocument
        );
        let doc = |version| bytes(json!({"tables":{"genes":{"description":version}}}));
        let detail = cache
            .lookup(table, |key| {
                assert_eq!(key, "releases/v1/context/example.json");
                doc(1)
            })
            .unwrap();
        assert!(matches!(detail, Context::Table { details, .. } if details["description"] == 1));
        assert!(matches!(
            cache.lookup(Some("open.example"), no_fetch).unwrap(),
            Context::Namespace { .. }
        ));
        cache.index.as_mut().unwrap().0 -= Duration::from_secs(61);
        let updated = cache
            .lookup(table, |key| match key {
                "release.json" => bytes(index("v2")),
                "releases/v2/context/example.json" => doc(2),
                _ => panic!("unexpected path"),
            })
            .unwrap();
        assert!(matches!(updated, Context::Table { details, .. } if details["description"] == 2));
    }

    #[test]
    fn invalid_names_and_paths_never_trigger_detail_reads() {
        for name in [
            "",
            "plus",
            "Open",
            "open.1",
            "open..genes",
            "open.example.genes.extra",
            "open.example/genes",
        ] {
            assert_eq!(context(Some(name)).unwrap_err(), Error::InvalidName);
        }
        for key in [
            "https://elsewhere.invalid/x",
            "v1/config",
            "../private",
            "/root",
            "%2e%2e",
            "releases/v1/context/example.json?x",
        ] {
            let mut bad = index("v1");
            bad["namespaces"]["example"]["context"] = json!(key);
            assert_eq!(
                Cache::default()
                    .lookup(Some("open.example"), |path| {
                        assert_eq!(path, "release.json");
                        bytes(bad.clone())
                    })
                    .unwrap_err(),
                Error::InvalidDocument
            );
        }
        for version in ["..", "x/y", "x?token", "x%2fy"] {
            assert!(
                serde_json::from_value::<Index>(index(version))
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
    }
}

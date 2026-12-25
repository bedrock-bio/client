use crate::OPEN;

const EXTENSIONS: &str = "LOAD httpfs; LOAD avro; LOAD iceberg;";

pub fn extensions() -> String {
    #[cfg(any(bb_fixture, all(test, feature = "native")))]
    if let Ok(dir) = std::env::var("BB_EXT") {
        let dir = dir.replace('\'', "''");
        return format!(
            "SET autoinstall_known_extensions=false; SET extension_directory='{dir}'; {EXTENSIONS} SET GLOBAL http_retries=0;"
        );
    }
    EXTENSIONS.into()
}

/// Shared by the Rust engine and native language adapters.
pub fn open_sql() -> String {
    #[cfg(any(bb_fixture, all(test, feature = "native")))]
    if let Some((files, rest)) = crate::fixture_ports() {
        return settings(
            &format!("http://127.0.0.1:{rest}"),
            &format!("127.0.0.1:{files}"),
            false,
        );
    }
    settings(OPEN, "bedrock.bio", true)
}

pub(crate) fn settings(catalog: &str, host: &str, production: bool) -> String {
    let style = if production { "vhost" } else { "path" };
    format!(
        "SET GLOBAL enable_global_s3_configuration = false;
    CREATE TEMPORARY SECRET open_files (
        TYPE s3, SCOPE 's3://open/', ENDPOINT '{host}',
        URL_STYLE '{style}', USE_SSL {production}, REGION 'auto', KEY_ID '', SECRET ''
    );
    ATTACH 'open' AS open (
        TYPE iceberg, ENDPOINT '{catalog}',
        AUTHORIZATION_TYPE 'none', ACCESS_DELEGATION_MODE 'none', READ_ONLY
    );"
    )
}

#[test]
fn production_settings() {
    let sql = open_sql();
    for value in [
        "SCOPE 's3://open/'",
        "ENDPOINT 'bedrock.bio'",
        "URL_STYLE 'vhost'",
        "USE_SSL true",
        "REGION 'auto'",
        "KEY_ID ''",
        "SECRET ''",
        "SET GLOBAL enable_global_s3_configuration = false",
        "ATTACH 'open' AS open",
        "ENDPOINT 'https://open.bedrock.bio'",
        "AUTHORIZATION_TYPE 'none'",
        "ACCESS_DELEGATION_MODE 'none'",
        "READ_ONLY",
    ] {
        assert!(sql.contains(value), "{value}");
    }
}

pub fn setup_sql() -> [String; 2] {
    let catalog = crate::open_url();
    let extensions = "LOAD httpfs; LOAD avro; LOAD iceberg;";
    #[cfg(not(bb_fixture))]
    let (host, style, tls) = ("bedrock.bio", "vhost", true);
    #[cfg(bb_fixture)]
    let (host, style, tls) = (catalog.strip_prefix("http://").unwrap(), "path", false);
    #[cfg(bb_fixture)]
    let extensions = {
        let dir = std::env::var("BB_EXT").unwrap().replace('\'', "''");
        format!(
            "SET autoinstall_known_extensions=false; SET extension_directory='{dir}'; {extensions} SET GLOBAL http_retries=0;"
        )
    };
    let attach = format!(
        "SET GLOBAL enable_global_s3_configuration = false;
    CREATE TEMPORARY SECRET open_files (
        TYPE s3, SCOPE 's3://open/', ENDPOINT '{host}',
        URL_STYLE '{style}', USE_SSL {tls}, REGION 'auto', KEY_ID '', SECRET ''
    );
    ATTACH 'open' AS open (
        TYPE iceberg, ENDPOINT '{catalog}',
        AUTHORIZATION_TYPE 'none', ACCESS_DELEGATION_MODE 'none', READ_ONLY
    );"
    );
    [extensions.to_string(), attach]
}

#[cfg(not(bb_fixture))]
#[test]
fn production_settings() {
    let [_, sql] = setup_sql();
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

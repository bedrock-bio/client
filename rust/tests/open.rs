#![cfg(all(bb_fixture, feature = "native"))]
use bedrock_bio::{Context, Error, context, query};
use duckdb::arrow::array::Int64Array;

#[test]
fn open() {
    let unrelated = duckdb::Connection::open_in_memory().unwrap();
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                barrier.wait();
                let mut result = query(
                    "SELECT id FROM open.example.genes WHERE taxon_id=9606
                     AND NOT current_setting('enable_global_s3_configuration')",
                )
                .unwrap();
                assert_eq!(result.next().unwrap().unwrap().num_rows(), 2);
            });
        }
    });
    assert_eq!(
        unrelated
            .query_row(
                "SELECT count(*) FROM duckdb_databases() WHERE database_name='open'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    let mut rows =
        query("SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5")
            .unwrap();
    let batch = rows.next().unwrap().unwrap();
    let ids = batch
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(ids.values(), &[1, 2]);
    assert!(rows.next().is_none());
    let mut joined = query(
        r#"WITH genes AS (SELECT * FROM open.example.genes)
        SELECT count(*) FROM genes g JOIN "open"."other"."genes" o USING(id)"#,
    )
    .unwrap();
    assert_eq!(
        joined
            .next()
            .unwrap()
            .unwrap()
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        2
    );
    drop(joined);
    for (name, expected) in [
        ("busy", Error::Service(429)),
        ("bad", Error::Service(502)),
        ("down", Error::Service(503)),
        ("missing", Error::MissingTable),
    ] {
        let e = query(&format!("SELECT * FROM open.example.{name}")).unwrap_err();
        assert_eq!(e, expected);
    }
    assert_eq!(query("SELECT 1").unwrap_err(), Error::Service(503));
    query("SELECT id FROM open.example.genes WHERE taxon_id=9606 ORDER BY id LIMIT 5")
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    for sql in ["select from", "select 1;select 2", "create table x(i int)"] {
        assert_eq!(query(sql).unwrap_err(), Error::Sql);
    }
    let error = query("SELECT error('private_sentinel')")
        .and_then(|mut r| r.next().transpose())
        .unwrap_err();
    assert_eq!(error, Error::Sql);
    assert!(!format!("{error:?} {error}").contains("private_sentinel"));
    let mut empty = query("SELECT 1 AS id WHERE false").unwrap();
    assert_eq!(empty.schema.field(0).name(), "id");
    assert!(empty.next().is_none());

    assert!(matches!(context(None).unwrap(), Context::Root { .. }));
    let Context::Table { details, .. } = context(Some("open.example.genes")).unwrap() else {
        panic!("expected table context");
    };
    assert_eq!(details["grain"], "One gene");
    assert!(context(Some("open.example")).is_ok());
    query("select id from open.example.genes where taxon_id = 9606")
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
}

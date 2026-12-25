use super::*;
use duckdb::arrow::array::Int64Array;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
#[ignore = "requires Phase 1 Python environment and DuckDB extensions"]
fn local_rest() {
    let mut child = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fixtures/phase2.py"
        ))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ports = lines.next().unwrap().unwrap();
    let (files, catalog) = ports.split_once(' ').unwrap();
    PORTS
        .set((files.parse().unwrap(), catalog.parse().unwrap()))
        .unwrap();
    let mut check = |label: &str| {
        writeln!(child.stdin.as_mut().unwrap(), "{label}").unwrap();
        assert_eq!(lines.next().unwrap().unwrap(), "ok");
    };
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
    check("cold");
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
    {
        let result =
            query("SELECT id FROM open.example.genes WHERE taxon_id = 9606 ORDER BY id LIMIT 5")
                .unwrap();
        let batches = result.collect::<Result<Vec<_>, _>>().unwrap();
        let ids: Vec<_> = batches
            .iter()
            .flat_map(|b| {
                b.column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .iter()
            })
            .collect();
        assert_eq!(ids, [Some(1), Some(2)]);
        check("warm");
    }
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
    check("join");
    for (name, expected) in [
        ("busy", Error::Service(429)),
        ("bad", Error::Service(502)),
        ("down", Error::Service(503)),
        ("missing", Error::MissingTable),
    ] {
        let e = query(&format!("SELECT * FROM open.example.{name}")).unwrap_err();
        assert_eq!(e, expected);
        check(name);
    }
    assert_eq!(query("SELECT 1").unwrap_err(), Error::Service(503));
    check("attach");
    query("SELECT id FROM open.example.genes WHERE taxon_id=9606 ORDER BY id LIMIT 5")
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    check("cold");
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
    assert_eq!(context(None).unwrap_err(), Error::DiscoveryUnavailable);
    check("publish");
    assert!(matches!(context(None).unwrap(), Context::Root { .. }));
    let Context::Table { details, .. } = context(Some("open.example.genes")).unwrap() else {
        panic!("expected table context");
    };
    assert_eq!(details["grain"], "One synthetic gene per row");
    assert!(context(Some("open.example")).is_ok());
    check("details");
    query("select id from open.example.genes where taxon_id = 9606")
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    check("warm");
    assert!(child.wait().unwrap().success());
}

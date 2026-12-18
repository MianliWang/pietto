//! A draft is a list of review questions. It grants no execution premises.
#![forbid(unsafe_code)]
#[path = "../src/bin/pietto-import/manifest_fixture.rs"]
mod fixture;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, process::Command};

fn check(kind: &str, text: &str, args: &[&str]) -> Result<Value, String> {
    let dir = std::env::temp_dir().join(format!(
        "draft-{}-{}",
        std::process::id(),
        std::thread::current().name().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("input");
    fs::write(&path, text).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pietto-import"))
        .args(["draft", kind])
        .arg(&path)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_file(&path).unwrap();
    fs::remove_dir(&dir).unwrap();
    if result.status.success() {
        assert!(result.stderr.is_empty());
        let v: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(v["kind"], "pietto_source_draft");
        assert_eq!(v["input"]["kind"], kind);
        assert_eq!(v["execution"], "unknown");
        assert!(v.get("sources").is_none());
        assert!(v.get("premises").is_none());
        assert!(v.get("format").is_none());
        Ok(v)
    } else {
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        let v: Value = serde_json::from_slice(&result.stderr).unwrap();
        Err(v["error"].as_str().unwrap().to_owned())
    }
}

#[test]
fn single_table_retains_ordinal_width_and_unknown_types() {
    let sql = "CREATE TABLE sales.facts (Id BIGINT NOT NULL, amount DECIMAL(12,2), extra BIGINT[])";
    let d = check("ddl", sql, &["postgres"]).unwrap();
    assert_eq!(
        d["fields"][0],
        json!({"column":"id","nullable":false,"ordinal":0,
        "suggestion":{"logical_type":"Int","storage":{"kind":"pg_int8"}}})
    );
    assert_eq!(
        d["fields"][1]["suggestion"]["storage"],
        json!({"kind":"pg_numeric","precision":12,"scale":2})
    );
    assert_eq!(d["fields"][2]["suggestion"], Value::Null);
    assert_ne!(
        d["input"]["sha256"],
        check("ddl", &format!("{sql} "), &["postgres"]).unwrap()["input"]["sha256"]
    );
    let my = check(
        "ddl",
        "CREATE TABLE t(k BIGINT UNSIGNED, money DECIMAL(65,30), amount DECIMAL(65,31))",
        &["mysql"],
    )
    .unwrap();
    assert_eq!(my["fields"][0]["suggestion"], Value::Null);
    assert_eq!(
        my["fields"][1]["suggestion"]["logical_type"],
        "Decimal(65, 30)"
    );
    assert_eq!(my["fields"][2]["suggestion"], Value::Null);
    let s = check(
        "ddl",
        "CREATE TABLE t (a INTEGER, b BLOB, c DATE, d, e NOT NULL)",
        &["sqlite"],
    )
    .unwrap();
    assert_eq!(
        s["fields"][0]["suggestion"]["storage"]["kind"],
        "sqlite_integer"
    );
    assert_eq!(s["fields"][1]["suggestion"]["logical_type"], "Bytes");
    assert_eq!(s["fields"][2]["suggestion"], Value::Null);
    assert_eq!(
        s["fields"][3],
        json!({"column":"d","ordinal":3,"suggestion":null,"nullable":null})
    );
    assert_eq!(
        s["fields"][4],
        json!({"column":"e","ordinal":4,"suggestion":null,"nullable":false})
    );
}

#[test]
fn ddl_rejects_mixed_or_incomplete_shapes() {
    for sql in [
        "CREATE TABLE t AS SELECT a FROM old",
        "CREATE TABLE t (x BIGINT) INHERITS (p)",
        "CREATE TABLE t (x BIGINT); DROP TABLE t",
        "CREATE TABLE IF NOT EXISTS t (x BIGINT)",
        "CREATE TABLE t (x BIGINT, X TEXT)",
        "CREATE TABLE t (x BIGINT UNIQUE)",
        "CREATE TABLE t (x INT NOT NULL NULL)",
        "CREATE TABLE t (x INTEGER PRIMARY KEY)",
        "CREATE TABLE t (x INT, CONSTRAINT a CHECK (x>0))",
        "CREATE TABLE t (x INT DEFAULT 1)",
        "SELECT 1",
        "CREATE TABLE {{ customer }} (k INT)",
    ] {
        assert!(check("ddl", sql, &["postgres"]).is_err(), "{sql}");
    }
}

#[test]
fn arrow_schema_leaves_embedded_semantics_unresolved() {
    let t = json!({"name":"int","bitWidth":64,"isSigned":true});
    let doc = json!({"fields":[
        {"name":"k","type":t,"nullable":false,"children":[]},
        {"name":"u","type":{"name":"int","bitWidth":64,"isSigned":false},"nullable":true,"children":[]},
        {"name":"d","type":{"name":"decimal","precision":38,"scale":38,"bitWidth":128},"nullable":true,"children":[]},
        {"name":"tags","type":t,"nullable":false,"children":[],"dictionary":{"id":1}},
        {"name":"ext","type":t,"nullable":false,"children":[],"metadata":[{"key":"ARROW:extension:name","value":"x"}]}
    ]});
    let d = check("arrow", &doc.to_string(), &[]).unwrap();
    assert_eq!(
        d["fields"][0]["suggestion"]["storage"]["kind"],
        "arrow_int64"
    );
    assert_eq!(
        d["fields"][2]["suggestion"]["logical_type"],
        "Decimal(38, 38)"
    );
    for i in [1, 3, 4] {
        assert_eq!(d["fields"][i]["suggestion"], Value::Null);
    }
    for text in [
        r#"{"fields":[],"fields":[]}"#,
        r#"{"fields":[{"name":"x","type":{"name":"int"}}]}"#,
    ] {
        assert!(check("arrow", text, &[]).is_err())
    }
}

#[test]
fn manifest_metadata_is_neither_ordinal_nor_nullable_evidence() {
    let mut m = fixture::sample();
    let id = fixture::UP;
    m["sources"][id]["columns"] = json!({"qty":{"name":"qty","data_type":"integer"},"order_id":{"name":"order_id","data_type":"bigint"}});
    let d = check("dbt", &m.to_string(), &[id]).unwrap();
    assert_eq!(d["relation"]["identifier"], "lines");
    for f in d["fields"].as_array().unwrap() {
        assert!(f["ordinal"].is_null() && f["nullable"].is_null());
        assert_eq!(f["suggestion"]["logical_type"], "Int");
    }
    for wrong in [fixture::ID, "source.trial.shop.unknown"] {
        assert!(check("dbt", &m.to_string(), &[wrong]).is_err());
    }
    let mut disabled = m["sources"][id].clone();
    disabled["config"]["enabled"] = json!(false);
    m["disabled"][id] = json!([disabled]);
    assert_eq!(
        check("dbt", &m.to_string(), &[id]).unwrap_err(),
        "draft_source"
    );
    m["disabled"] = json!({});
    m["metadata"]["dbt_version"] = json!("2.0.0");
    assert_eq!(
        check("dbt", &m.to_string(), &[id]).unwrap_err(),
        "dbt_version"
    );
}

#[test]
fn refuses_symlinks() {
    let link = std::env::temp_dir().join(format!("draft-link-{}", std::process::id()));
    symlink("absent", &link).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pietto-import"))
        .args(["draft", "arrow"])
        .arg(&link)
        .output()
        .unwrap();
    fs::remove_file(&link).unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

#[test]
fn incomplete_type_evidence_does_not_imply_nullable_or_exact_precision() {
    let result = check(
        "ddl",
        "CREATE TABLE t(k BIGSERIAL, dt TIMESTAMP, dt2 TIMESTAMP(3))",
        &["postgres"],
    )
    .unwrap();
    assert!(result["fields"][0]["nullable"].is_null());
    assert!(result["fields"][0]["suggestion"].is_null());
    assert_eq!(
        result["fields"][1]["suggestion"]["storage"],
        json!({"kind":"pg_timestamp","fractional_seconds":6})
    );
    assert!(result["fields"][2]["suggestion"].is_null());
    let schema = json!({"fields":[{"name":"d","nullable":false,"children":[],"type":{"name":"decimal","precision":12,"scale":2,"unknown":1}}]});
    let result = check("arrow", &schema.to_string(), &[]).unwrap();
    assert!(result["fields"][0]["suggestion"].is_null());
}

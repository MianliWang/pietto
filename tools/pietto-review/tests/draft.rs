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
    for (sql, reason) in [
        ("CREATE TABLE t AS SELECT a FROM old", "draft_ddl"),
        ("CREATE TABLE t (x BIGINT) INHERITS (p)", "draft_ddl"),
        ("CREATE TABLE t (LIKE p)", "draft_ddl"),
        // The SQL parser reads LIKE after the first item as a column of that name.
        ("CREATE TABLE t (x BIGINT, LIKE p)", "draft_ddl"),
        ("CREATE TABLE t (x BIGINT, like TEXT)", "draft_ddl"),
        ("CREATE TEMPORARY TABLE t (x BIGINT)", "draft_ddl"),
        (
            "CREATE TABLE c PARTITION OF t FOR VALUES FROM (0) TO (9)",
            "draft_ddl",
        ),
        ("CREATE TABLE t (x BIGINT); DROP TABLE t", "draft_ddl"),
        ("CREATE TABLE t (x BIGINT, X TEXT)", "draft_columns"),
        ("CREATE TABLE t (x INT NOT NULL NULL)", "draft_constraint"),
        // A key or SERIAL column that also says NULL contradicts itself.
        (
            "CREATE TABLE t (x INT NULL PRIMARY KEY)",
            "draft_constraint",
        ),
        (
            "CREATE TABLE t (x INT NULL, PRIMARY KEY (x))",
            "draft_constraint",
        ),
        ("CREATE TABLE t (x SERIAL NULL)", "draft_constraint"),
        // A key over a column the table does not declare, or over an expression.
        (
            "CREATE TABLE t (x INT, PRIMARY KEY (y))",
            "draft_constraint",
        ),
        // Generated and identity columns hold values the DDL computes.
        (
            "CREATE TABLE t (x INT, y INT GENERATED ALWAYS AS (x + 1) STORED)",
            "draft_constraint",
        ),
        (
            "CREATE TABLE t (x INT GENERATED ALWAYS AS IDENTITY)",
            "draft_constraint",
        ),
        ("SELECT 1", "draft_ddl"),
    ] {
        assert_eq!(
            check("ddl", sql, &["postgres"]),
            Err(reason.into()),
            "{sql}"
        );
    }
    assert!(check("ddl", "CREATE TABLE {{ customer }} (k INT)", &["postgres"]).is_err());
    // MySQL 8.4 makes an AUTO_INCREMENT column NOT NULL even when it says NULL.
    assert_eq!(
        check(
            "ddl",
            "CREATE TABLE t (u CHAR(36) PRIMARY KEY, seq BIGINT NULL AUTO_INCREMENT, KEY (seq))",
            &["mysql"]
        ),
        Err("draft_constraint".into())
    );
    // MySQL copies the columns of `p` for both spellings; the parser sees a column in one.
    for sql in ["CREATE TABLE t (LIKE p)", "CREATE TABLE t LIKE p"] {
        assert_eq!(
            check("ddl", sql, &["mysql"]),
            Err("draft_ddl".into()),
            "{sql}"
        );
    }
    // A quoted name is a column on every target, and SQLite has no such clause.
    for (sql, target) in [
        ("CREATE TABLE t (x BIGINT, \"like\" TEXT)", "postgres"),
        ("CREATE TABLE t (x BIGINT, `like` TEXT)", "mysql"),
        ("CREATE TABLE t (x INTEGER, like TEXT)", "sqlite"),
    ] {
        let draft = check("ddl", sql, &[target]).unwrap();
        let columns: Vec<_> = draft["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["column"].as_str().unwrap())
            .collect();
        assert_eq!(columns, ["x", "like"], "{sql}");
    }
}

/// The DDL reader keeps the importer's limit of 256 tokens in the whole statement: the
/// guide's 50 plain columns, and 49 when a schema precedes the table name.
#[test]
fn ddl_keeps_the_sql_token_limit() {
    let wide = |table: &str, columns: usize| {
        let list: Vec<_> = (0..columns).map(|i| format!("c{i} INT NOT NULL")).collect();
        check(
            "ddl",
            &format!("CREATE TABLE {table} ({});", list.join(", ")),
            &["postgres"],
        )
    };
    for (table, fits) in [("wide", 50), ("app.wide", 49)] {
        let draft = wide(table, fits).unwrap();
        assert_eq!(draft["fields"].as_array().unwrap().len(), fits, "{table}");
        assert_eq!(wide(table, fits + 1), Err("sql_limit".into()), "{table}");
    }
}

#[test]
fn ddl_reads_past_constraints_and_options_and_reports_each() {
    let unread = |d: &Value| -> Vec<(String, String)> {
        d["relation"]["unread"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| {
                assert_eq!(u["scope"] == "column", u.get("column").is_some());
                (
                    u["column"].as_str().unwrap_or("").to_owned(),
                    u["part"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let part = |column: &str, part: &str| (column.to_owned(), part.to_owned());
    let facts = |d: &Value| -> Vec<(String, Value, Value)> {
        d["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["column"].as_str().unwrap().to_owned(),
                    f["nullable"].clone(),
                    f["suggestion"]["storage"].clone(),
                )
            })
            .collect()
    };
    let fact =
        |column: &str, nullable: Value, storage: Value| (column.to_owned(), nullable, storage);

    // A plain table reads nothing past.
    let plain = check("ddl", "CREATE TABLE t (x BIGINT)", &["postgres"]).unwrap();
    assert_eq!(plain["relation"], json!({"table_sql":"t","unread":[]}));

    // PostgreSQL: a table key makes its columns NOT NULL, SERIAL too; types without a
    // storage kind stay open with their declared nullability.
    let pg = check(
        "ddl",
        "CREATE TABLE IF NOT EXISTS app.patients (row_id INT, subject_id BIGSERIAL, \
         gender VARCHAR(5) NOT NULL, born TIMESTAMP(0), note TEXT DEFAULT 'x' CHECK (note <> ''), \
         ward INT REFERENCES wards (id) UNIQUE, \
         CONSTRAINT pat_pk PRIMARY KEY (row_id), CONSTRAINT pat_u UNIQUE (subject_id), \
         FOREIGN KEY (ward) REFERENCES wards (id), CHECK (row_id > 0)) WITH (fillfactor = 70)",
        &["postgres"],
    )
    .unwrap();
    assert_eq!(
        unread(&pg),
        [
            part("", "if_not_exists"),
            part("", "primary_key"),
            part("", "unique"),
            part("", "foreign_key"),
            part("", "check"),
            part("", "table_options"),
            part("note", "default"),
            part("note", "check"),
            part("ward", "references"),
            part("ward", "unique"),
        ]
    );
    assert_eq!(
        facts(&pg),
        [
            fact("row_id", json!(false), json!({"kind":"pg_int4"})),
            fact("subject_id", json!(false), json!({"kind":"pg_int8"})),
            fact("gender", json!(false), Value::Null),
            fact("born", Value::Null, Value::Null),
            fact("note", json!(true), json!({"kind":"pg_text"})),
            fact("ward", json!(true), json!({"kind":"pg_int4"})),
        ]
    );

    // MySQL: an AUTO_INCREMENT column outside the primary key is NOT NULL as well.
    let counted = check(
        "ddl",
        "CREATE TABLE t (u CHAR(36) PRIMARY KEY, seq BIGINT AUTO_INCREMENT, n INT, KEY (seq))",
        &["mysql"],
    )
    .unwrap();
    assert_eq!(
        facts(&counted),
        [
            fact("u", json!(false), Value::Null),
            fact("seq", json!(false), json!({"kind":"my_bigint"})),
            fact("n", json!(true), json!({"kind":"my_int"})),
        ]
    );

    // A partitioned parent declares its columns itself; a partition of it does not.
    let parent = check(
        "ddl",
        "CREATE TABLE t (x BIGINT) PARTITION BY RANGE (x)",
        &["postgres"],
    )
    .unwrap();
    assert_eq!(unread(&parent), [part("", "partition_by")]);

    // MySQL: display widths, AUTO_INCREMENT, a column key, VARCHAR and DOUBLE.
    let my = check(
        "ddl",
        "CREATE TABLE authors (id BIGINT(20) NOT NULL AUTO_INCREMENT PRIMARY KEY, \
         name VARCHAR(64) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL COMMENT 'shown', \
         age INT(11), score DOUBLE, wide VARCHAR(16384), bio TEXT, \
         KEY by_name (name)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='people'",
        &["mysql"],
    )
    .unwrap();
    assert_eq!(
        unread(&my),
        [
            part("", "index"),
            part("", "table_options"),
            part("id", "auto_increment"),
            part("id", "primary_key"),
            part("name", "character_set"),
            part("name", "collation"),
            part("name", "comment"),
        ]
    );
    assert_eq!(
        facts(&my),
        [
            fact("id", json!(false), json!({"kind":"my_bigint"})),
            fact(
                "name",
                json!(false),
                json!({"kind":"my_varchar","length":64})
            ),
            fact("age", json!(true), json!({"kind":"my_int"})),
            fact("score", json!(true), json!({"kind":"my_double"})),
            fact("wide", Value::Null, Value::Null),
            fact("bio", Value::Null, Value::Null),
        ]
    );

    // SQLite keeps NULL in a key column that is not the rowid: the fact stays open.
    let lite = check(
        "ddl",
        "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT, k INTEGER, v TEXT NOT NULL, \
         PRIMARY KEY (k)) STRICT, WITHOUT ROWID",
        &["sqlite"],
    )
    .unwrap();
    assert_eq!(
        unread(&lite),
        [
            part("", "primary_key"),
            part("", "strict"),
            part("", "without_rowid"),
            part("id", "primary_key"),
            part("id", "auto_increment"),
        ]
    );
    assert_eq!(
        facts(&lite),
        [
            fact("id", Value::Null, json!({"kind":"sqlite_integer"})),
            fact("k", Value::Null, json!({"kind":"sqlite_integer"})),
            fact("v", json!(false), json!({"kind":"sqlite_text"})),
        ]
    );
}

/// The printer does not escape a table or index comment, nor a quote after a backslash.
#[test]
fn ddl_reads_strings_with_quotes_and_backslashes() {
    for (target, sql) in [
        (
            "mysql",
            "CREATE TABLE t (id INT AUTO_INCREMENT PRIMARY KEY, KEY k (id DESC) COMMENT 'it''s')",
        ),
        (
            "mysql",
            "CREATE TABLE t (id INT AUTO_INCREMENT PRIMARY KEY) COMMENT='Customer\\'s orders'",
        ),
        (
            "postgres",
            "CREATE TABLE t (y TEXT, CONSTRAINT c CHECK ((y !~ '[\\'']'::text)))",
        ),
        (
            "sqlite",
            "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT, y TEXT DEFAULT 'a\\''b')",
        ),
    ] {
        assert!(check("ddl", sql, &[target]).is_ok(), "{target}: {sql}");
    }
    let hidden = "CREATE TABLE t (x INT IDENTITY, y INT) COMMENT='the ''identity'' column'";
    assert_eq!(check("ddl", hidden, &["mysql"]), Err("draft_ddl".into()));
}

/// The SQL parser reads a column word of another dialect and keeps nothing of it. The
/// named database rejects the statement, or SQLite takes the word into the type name.
#[test]
fn ddl_refuses_a_column_word_that_the_dialect_lacks() {
    for (word, targets) in [
        ("AUTO_INCREMENT", "postgres sqlite"),
        ("AUTOINCREMENT", "postgres mysql"),
        ("ASC", "postgres mysql"),
        ("DESC", "postgres mysql"),
        ("ON UPDATE", "postgres sqlite"),
        ("AS", "postgres"),
        ("SRID", "postgres sqlite"),
        ("IDENTITY", "postgres mysql sqlite"),
        ("GENERATED", "postgres mysql sqlite"),
        ("GENERATED ALWAYS AS", "postgres mysql sqlite"),
    ] {
        for target in targets.split(' ') {
            for sql in [
                format!("CREATE TABLE t (x INT NOT NULL {word}, y INT)"),
                format!("CREATE TABLE t (y INT, x INT {word})"),
            ] {
                let draft = check("ddl", &sql, &[target]);
                assert_eq!(draft, Err("draft_ddl".into()), "{target}: {sql}");
            }
        }
    }
    for (sql, code) in [
        ("CREATE OR ALTER TABLE t (x INT)", "draft_ddl"),
        ("CREATE ALGORITHM = MERGE TABLE t (x INT)", "draft_ddl"),
        ("CREATE TABLE t (x INT) END; DROP TABLE t", "sql_syntax"),
    ] {
        for target in ["postgres", "mysql", "sqlite"] {
            assert_eq!(
                check("ddl", sql, &[target]),
                Err(code.into()),
                "{target}: {sql}"
            );
        }
    }
    // A bracketed name that spells the word does not stand for it.
    let draft = check(
        "ddl",
        "CREATE TABLE t ([identity] INT, x INT IDENTITY)",
        &["sqlite"],
    );
    assert_eq!(draft, Err("draft_ddl".into()));
    // The dialect's own use of such a word, a name, a string and a comment stay read.
    let column = |name: &str, part: &str| json!({"scope":"column","column":name,"part":part});
    for (target, sql, unread) in [
        (
            "postgres",
            "CREATE TABLE t (identity INT, \"asc\" INT REFERENCES p (a) ON UPDATE CASCADE, \
             note TEXT DEFAULT 'AUTO_INCREMENT' /* IDENTITY */)",
            json!([column("asc", "references"), column("note", "default")]),
        ),
        (
            "mysql",
            "CREATE TABLE t (id INT AUTO_INCREMENT, srid TIMESTAMP ON UPDATE CURRENT_TIMESTAMP \
             COMMENT 'ASC\\\\', PRIMARY KEY (id DESC))",
            json!([{"scope":"table","part":"primary_key"}, column("id", "auto_increment"),
                column("srid", "on_update"), column("srid", "comment")]),
        ),
        (
            "sqlite",
            "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT, identity, \
             srid INT DEFAULT (CAST('1' AS INT)))",
            json!([
                column("id", "primary_key"),
                column("id", "auto_increment"),
                column("srid", "default")
            ]),
        ),
    ] {
        let draft = check("ddl", sql, &[target]).unwrap();
        assert_eq!(draft["relation"]["unread"], unread, "{sql}");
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
        "CREATE TABLE t(k MONEY, dt TIMESTAMP, dt2 TIMESTAMP(3))",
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

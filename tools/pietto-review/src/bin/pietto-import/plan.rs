//! Compare two sets of explicit observations. Never obtain a credential,
//! expand a view or infer a missing grant from an observed column.
mod columns;
pub(super) mod federation;
use super::{R, digest, effects, evidence, read_json};
use pietto_import::parse::{parsed, unmarked};
use serde_json::{Map, Value, json};
use sqlparser::ast::Statement;
use std::{collections::BTreeSet, path::Path};

const FACTS: &[&str] = &[
    "provider",
    "catalog",
    "binding",
    "epoch",
    "snapshot",
    "role",
    "tenant",
    "view_authority",
    "policy_version",
    "row_filter",
    "grant",
    "equality",
    "order",
    "precision",
    "time_zone",
];
const COLUMN: &[&str] = &["name", "type", "nullable", "mask", "grant"];
const MAX_COLUMNS: usize = 256;

fn shape(object: &Value, fields: &[&str]) -> R<()> {
    let map = object.as_object().ok_or("plan_shape")?;
    if map.len() != fields.len() || fields.iter().any(|k| !map.contains_key(*k)) {
        return Err("plan_shape");
    }
    Ok(())
}

fn known(v: &Value) -> R<bool> {
    match v {
        Value::Null => Ok(false),
        Value::String(s)
            if !s.trim().is_empty()
                && s.len() <= 256
                && s.trim() == s
                && !s.chars().any(char::is_control) =>
        {
            Ok(!s.eq_ignore_ascii_case("unknown"))
        }
        _ => Err("plan_value"),
    }
}

fn side() -> Value {
    let mut value = Value::Object(
        FACTS
            .iter()
            .map(|k| (k.to_string(), Value::Null))
            .collect::<Map<_, _>>(),
    );
    value["columns"] = json!([]);
    value
}

fn template(file: &str, dialect: &str) -> R<Value> {
    let sql = unmarked(file);
    parsed(sql, dialect, |statements| {
        let [stmt @ Statement::Query(q)] = statements else {
            return Err("plan_query");
        };
        let observed = evidence::inspect(stmt, dialect);
        let inputs = observed["inputs"].as_array().ok_or("plan_query")?;
        let required = columns::required(sql, q, dialect).filter(|v| v.len() == inputs.len());
        let rows: Vec<_> = inputs
            .iter()
            .enumerate()
            .map(|(i, occurrence)| {
                json!({
                    "ordinal":i,"occurrence":occurrence,
                    "references":required.as_ref().map(|v|&v[i]),
                    "source":side(),"proposed":side(),"transfer":null
                })
            })
            .collect();
        Ok(
            json!({"format":"pietto-review-plan-v1","sql_sha256":digest(file),
            "dialect":dialect,"common_snapshot":null,"executor":null,"inputs":rows}),
        )
    })
}

fn compare(a: &Value, b: &Value, k: &str, issues: &mut Vec<Value>, column: Option<usize>) -> R<()> {
    let left = &a[k];
    let right = &b[k];
    let complete = match k {
        "nullable" => {
            if [left, right]
                .iter()
                .any(|v| !v.is_null() && !v.is_boolean())
            {
                return Err("plan_value");
            }
            left.is_boolean() && right.is_boolean()
        }
        "grant" => {
            if [left, right]
                .iter()
                .any(|v| !v.is_null() && !matches!(v.as_str(), Some("allow" | "deny" | "unknown")))
            {
                return Err("plan_value");
            }
            if left == "deny" || right == "deny" {
                issues.push(json!({"reason":"denied","field":k,"column":column}));
                return Ok(());
            }
            left == "allow" && right == "allow"
        }
        "view_authority" => {
            if [left, right].iter().any(|v| {
                !v.is_null() && !matches!(v.as_str(), Some("caller" | "owner" | "base" | "unknown"))
            }) {
                return Err("plan_value");
            }
            known(left)? & known(right)?
        }
        _ => known(left)? & known(right)?,
    };
    if !complete {
        issues.push(json!({"reason":"unknown","field":k,"column":column}));
    } else if left != right && k != "provider" {
        issues.push(json!({"reason":"changed","field":k,"column":column}));
    }
    Ok(())
}

fn columns(data: &Value) -> R<&[Value]> {
    let fields = data["columns"].as_array().ok_or("plan_columns")?;
    if fields.len() > MAX_COLUMNS {
        return Err("plan_columns");
    }
    let mut names = BTreeSet::new();
    for f in fields {
        shape(f, COLUMN)?;
        if !known(&f["name"])? || !names.insert(f["name"].as_str()) {
            return Err("plan_columns");
        }
    }
    Ok(fields)
}

fn reconcile(expected: &Value, supplied: &Value) -> R<Value> {
    shape(
        supplied,
        &[
            "format",
            "sql_sha256",
            "dialect",
            "common_snapshot",
            "executor",
            "inputs",
        ],
    )?;
    if ["format", "sql_sha256", "dialect"]
        .iter()
        .any(|k| expected[*k] != supplied[*k])
    {
        return Err("plan_identity");
    }
    let rows = supplied["inputs"].as_array().ok_or("plan_inputs")?;
    if Some(rows.len()) != expected["inputs"].as_array().map(Vec::len) {
        return Err("plan_inputs");
    }
    let mut holds = vec![];
    for k in ["common_snapshot", "executor"] {
        if !known(&supplied[k])? {
            holds.push(k);
        }
    }
    if rows.is_empty() || expected["inputs"][0]["references"].is_null() {
        holds.push("unresolved_query");
    }
    let mut work = vec![];
    let mut issues_found = false;
    let mut fields = FACTS.to_vec();
    fields.push("columns");
    for (i, row) in rows.iter().enumerate() {
        shape(
            row,
            &[
                "ordinal",
                "occurrence",
                "references",
                "source",
                "proposed",
                "transfer",
            ],
        )?;
        let factor = &row["occurrence"];
        if row["ordinal"] != i
            || row["references"] != expected["inputs"][i]["references"]
            || *factor != expected["inputs"][i]["occurrence"]
        {
            return Err("plan_inputs");
        }
        let a = &row["source"];
        let b = &row["proposed"];
        shape(a, &fields)?;
        shape(b, &fields)?;
        let mut issues = vec![];
        if factor["kind"] != "named" || !factor["name"].as_array().is_some_and(|v| v.len() >= 2) {
            issues.push(json!({"reason":"unresolved_relation"}));
        }
        for k in FACTS {
            compare(a, b, k, &mut issues, None)?;
        }
        if b["provider"] != supplied["executor"] {
            issues.push(json!({"reason":"executor_mismatch"}));
        }
        for (key, side) in [("source", a), ("proposed", b)] {
            if side["epoch"] != rows[0]["source"]["epoch"] {
                issues.push(json!({"reason":"mixed_epochs","side":key}));
            }
            if side["snapshot"] != supplied["common_snapshot"] {
                issues.push(json!({"reason":"snapshot_mismatch","side":key}));
            }
        }
        for previous in &rows[..i] {
            if previous["occurrence"]["name"] == factor["name"]
                && (previous["source"] != *a
                    || previous["proposed"] != *b
                    || previous["transfer"] != row["transfer"])
            {
                issues.push(
                    json!({"reason":"inconsistent_occurrences","previous":previous["ordinal"]}),
                );
                break;
            }
        }
        let src = columns(a)?;
        let dst = columns(b)?;
        if let Some(references) = row["references"].as_array() {
            for (index, name) in references.iter().enumerate() {
                for (key, list) in [("source", src), ("proposed", dst)] {
                    if !list.iter().any(|col| col["name"] == *name) {
                        issues.push(
                            json!({"reason":"missing_reference","side":key,"reference":index}),
                        );
                    }
                }
            }
        }
        if src.len() != dst.len() || src.is_empty() {
            issues.push(json!({"reason":"incomplete_columns"}));
        }
        for j in 0..src.len().max(dst.len()) {
            for k in COLUMN {
                compare(&a["columns"][j], &b["columns"][j], k, &mut issues, Some(j))?;
            }
        }
        let step = if !known(&a["provider"])? || !known(&b["provider"])? {
            "unknown"
        } else if a["provider"] == b["provider"] {
            "local"
        } else {
            "transfer"
        };
        let transfer = &row["transfer"];
        if !transfer.is_null() && !matches!(transfer.as_str(), Some("allow" | "deny" | "unknown")) {
            return Err("plan_value");
        }
        if step != "local" && transfer != "allow" {
            issues.push(
                json!({"reason":if transfer=="deny" {"transfer_denied"}else{"transfer_unknown"}}),
            );
        }
        issues_found |= !issues.is_empty();
        work.push(json!({"ordinal":i,"step":step,"issues":issues}));
    }
    Ok(
        json!({"operation":"review_plan","sql_sha256":expected["sql_sha256"],"dialect":expected["dialect"],
        "status":if issues_found || !holds.is_empty() {"hold"}else{"manual_review"},
        "holds":holds,"inputs":work,"lineage":"unknown","authorization":"unknown",
        "execution":"not_run","transport":"not_run","equivalence":"unknown"}),
    )
}

pub(super) fn review(file: &str, dialect: &str, document: Option<&str>) -> R<Value> {
    let sql = effects::read_sql(Path::new(file), dialect)?;
    let expected = template(&sql, dialect)?;
    match document {
        None => Ok(expected),
        Some(path) => reconcile(&expected, &read_json(path)?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REPORT: &str =
        "SELECT a.id,b.units FROM app.ledger a LEFT JOIN app.balances b ON a.id=b.id";
    fn filled(expected: &Value) -> Value {
        let mut doc = expected.clone();
        doc["common_snapshot"] = json!("cut42");
        doc["executor"] = json!("west");
        for r in doc["inputs"].as_array_mut().unwrap() {
            let data = json!({"provider":"west","catalog":"sales","binding":"ledger_view",
            "epoch":"1","snapshot":"cut42","role":"east_reader","tenant":"east",
            "view_authority":"caller","policy_version":"3","row_filter":"own_tenant",
            "grant":"allow","equality":"binary","order":"binary","precision":"exact",
            "time_zone":"UTC","columns":[
              {"name":"id","type":"bigint","nullable":false,"mask":"none","grant":"allow"},
              {"name":"units","type":"bigint","nullable":true,"mask":"regional","grant":"allow"}
            ]});
            r["source"] = data.clone();
            r["proposed"] = data;
            r["transfer"] = json!("allow");
        }
        doc
    }

    #[test]
    fn mixed_epochs_authorities_and_masks_stay_visible() {
        let e = template(REPORT, "postgres").unwrap();
        let mut d = filled(&e);
        d["inputs"][1]["source"]["provider"] = json!("east");
        let result = reconcile(&e, &d).unwrap();
        assert_eq!(result["inputs"][1]["step"], "transfer");
        assert_eq!(result["status"], "manual_review");
        assert_eq!(result["authorization"], "unknown");
        let mut mixed = d.clone();
        for side in ["source", "proposed"] {
            mixed["inputs"][1][side]["epoch"] = json!("2");
        }
        assert_eq!(
            reconcile(&e, &mixed).unwrap()["inputs"][1]["issues"][0]["reason"],
            "mixed_epochs"
        );
        for (path, replacement) in [
            ("/transfer", json!("deny")),
            ("/source/snapshot", json!("cut43")),
            ("/source/epoch", json!("2")),
            ("/source/role", json!("owner")),
            ("/source/tenant", json!("west")),
            ("/source/row_filter", Value::Null),
            ("/source/view_authority", json!("owner")),
            ("/proposed/grant", json!("deny")),
            ("/proposed/precision", json!("binary64")),
            ("/proposed/order", json!("casefold")),
            ("/proposed/time_zone", json!("America/Toronto")),
            ("/proposed/columns/1/type", json!("text")),
            ("/proposed/columns/1/mask", json!("none")),
            ("/source/columns/0/grant", json!("deny")),
            ("/source/columns/0/nullable", json!(true)),
        ] {
            let mut altered = d.clone();
            *altered["inputs"][1].pointer_mut(path).unwrap() = replacement;
            let result = reconcile(&e, &altered).unwrap();
            assert_eq!(result["status"], "hold", "{path}");
            assert_ne!(result["inputs"][1]["issues"], json!([]));
        }
        for side in ["source", "proposed"] {
            d["inputs"][1][side]["columns"]
                .as_array_mut()
                .unwrap()
                .pop();
        }
        let result = reconcile(&e, &d).unwrap();
        assert_eq!(
            result["inputs"][1]["issues"][0]["reason"],
            "missing_reference"
        );
    }

    #[test]
    fn dialect_dependent_literals_and_clock_reads_require_manual_binding() {
        for (dialect, query) in [
            ("duckdb", "SELECT qty\u{2028} FROM app.ledger"),
            ("mysql", r#"SELECT id, "amount" FROM app.ledger"#),
            ("sqlite", "SELECT id, TRUE FROM main.ledger"),
            (
                "sqlite",
                "SELECT id FROM main.ledger WHERE (false OR id = 1)",
            ),
            ("mysql", "SELECT utc_date FROM app.ledger"),
            ("mysql", "SELECT utc_time FROM app.ledger"),
            (
                "mysql",
                "SELECT id FROM app.ledger WHERE utc_timestamp IS NULL",
            ),
        ] {
            let expected = template(query, dialect).unwrap();
            assert!(expected["inputs"][0]["references"].is_null(), "{query}");
            let result = reconcile(&expected, &filled(&expected)).unwrap();
            assert_eq!(result["status"], "hold");
            assert_eq!(result["holds"], json!(["unresolved_query"]));
        }
        for (dialect, query, references) in [
            ("duckdb", "SELECT qty FROM app.ledger", json!(["qty"])),
            (
                "mysql",
                "SELECT id, 'amount' FROM app.ledger",
                json!(["id"]),
            ),
            ("sqlite", "SELECT id, 1 FROM main.ledger", json!(["id"])),
            ("mysql", "SELECT id, FALSE FROM app.ledger", json!(["id"])),
            // Behind a dot DELETE is a column, and QUICK is its label.
            (
                "mysql",
                "SELECT l.delete quick FROM app.ledger l",
                json!(["delete"]),
            ),
            (
                "mysql",
                "SELECT l.utc_date FROM app.ledger l",
                json!(["utc_date"]),
            ),
            (
                "postgres",
                "SELECT utc_time FROM app.ledger",
                json!(["utc_time"]),
            ),
        ] {
            let expected = template(query, dialect).unwrap();
            assert_eq!(expected["inputs"][0]["references"], references, "{query}");
        }
        // DuckDB filters by a column that the parser leaves in the comment.
        let hidden = "SELECT qty FROM app.ledger -- all\rWHERE secret = 1";
        let refused = template(hidden, "duckdb").unwrap_err();
        assert_eq!(refused, "sql_conditional_comment");
        let expected = template(&hidden.replace('\r', "\r\n"), "duckdb").unwrap();
        assert_eq!(
            expected["inputs"][0]["references"],
            json!(["secret", "qty"])
        );
    }

    #[test]
    fn expressions_locks_and_disagreeing_self_join_facts_stay_on_hold() {
        for word in ["current_role", "current_schema", "system_user"] {
            let query = format!("SELECT {word} FROM app.ledger");
            assert_eq!(
                template(&query, "postgres").unwrap()["inputs"][0]["references"],
                Value::Null
            );
            let explicit = format!("SELECT t.{word} FROM app.ledger t");
            assert_eq!(
                template(&explicit, "postgres").unwrap()["inputs"][0]["references"],
                json!([word])
            );
        }
        for q in [
            "SELECT a.id FROM app.ledger a WHERE EXISTS (SELECT 1 FROM vault.secret)",
            "SELECT id FROM app.ledger FOR UPDATE",
            "SELECT * FROM app.ledger",
            "SELECT id FROM app.ledger UNION SELECT id FROM app.other",
            "SELECT id FROM app.ledger LIMIT ALL",
        ] {
            let e = template(q, "postgres").unwrap();
            assert_eq!(reconcile(&e, &filled(&e)).unwrap()["status"], "hold", "{q}");
        }
        let e = template(&REPORT.replace("app.balances", "app.ledger"), "postgres").unwrap();
        let mut d = filled(&e);
        for side in ["source", "proposed"] {
            d["inputs"][1][side]["epoch"] = json!("2");
        }
        assert!(
            reconcile(&e, &d).unwrap()["inputs"][1]["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["reason"] == "inconsistent_occurrences")
        );
    }
}

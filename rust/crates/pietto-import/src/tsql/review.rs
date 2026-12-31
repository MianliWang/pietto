//! Changes refer to the original T-SQL. The target certificates start at normalized.sql.
use pyvalue::PyInt;
use pyvalue::json::{Key, Value};
use sqlparser::tokenizer::{Location, Span};

use super::Translation;
use crate::json::{get, object, string};
use crate::review::digest;

fn location(at: Location) -> Value {
    Value::Array(vec![
        Value::Int(PyInt::from(at.line)),
        Value::Int(PyInt::from(at.column)),
    ])
}

/// Wrap the local result of [crate::review::review] on normalized.sql in a distinct
/// format. The target compiler cannot verify the step from T-SQL to normalized.sql.
pub fn review(
    original: &str,
    target: &str,
    translated: &Translation,
    mut target_review: Value,
) -> Value {
    // The outline can quote predicates and would attribute them to original.sql.
    if let Value::Object(fields) = &mut target_review {
        for (key, value) in fields {
            if matches!(key, Key::Str(name) if name.as_str() == Some("outline")) {
                *value = Value::Null;
            }
        }
    }

    let changes = translated.changes.iter().map(|change| {
        let span = change.span;
        let sql = if span == Span::empty() {
            Value::Null
        } else {
            object([("start", location(span.start)), ("end", location(span.end))])
        };
        object([
            ("rule", string(change.rule)),
            ("construct", string(change.construct)),
            ("sql", sql),
        ])
    });
    let assumptions = [
        "source_server_version",
        "source_bindings",
        "source_types",
        "source_keys",
        "collation",
        "session_settings",
        "numeric_precision",
        "overflow_behavior",
    ];
    let steps = [
        "Review changes from original.sql to normalized.sql. Locations are one-based line and \
         column pairs with an exclusive end. Follow the target certificates and their premises \
         from normalized.sql to main.pietto and inspect generated.sql.",
        "Check SQL Server version, table and column bindings, types, keys, collation and session \
         settings. Test NULLs, duplicates, ties at the row limit, rounding and aggregate overflow.",
        "With separate authorization, save results for original.sql and generated.sql on the same \
         data snapshot as uncompressed Arrow IPC files.",
        "Compare unrounded results with the following command. It pairs columns by position \
         and counts duplicates. Check labels, types and row order separately.",
        "pietto import compare-results original.arrow generated.arrow",
        "Investigate every difference. Matching rows cover only the tested data. Repeat review \
         if the input, contract, target or translation changes.",
        "Keep the original report in service until its owners approve the change and verify \
         permissions, downstream consumers, refresh and rollback.",
    ];
    let unknown = |name| (name, string("unknown"));
    object([
        ("format", string("pietto.import.tsql.v1")),
        ("status", string("candidate")),
        (
            "scope",
            string(
                "Offline conversion. Compiler checks cover only the target project and emitted SQL.",
            ),
        ),
        ("source_dialect", string("tsql")),
        ("target_dialect", string(target)),
        ("original_sha256", digest(original.as_bytes())),
        ("normalized_sha256", digest(translated.sql.as_bytes())),
        (
            "pietto_sha256",
            get(&target_review, "pietto_sha256").clone(),
        ),
        (
            "generated_sha256",
            get(&target_review, "generated_sha256").clone(),
        ),
        ("change_source", string("original.sql")),
        ("changes", Value::Array(changes.collect())),
        ("certificate_source", string("normalized.sql")),
        ("target_review", target_review),
        unknown("source_execution"),
        unknown("target_execution"),
        unknown("equivalence"),
        unknown("policy"),
        ("review", string("pending")),
        (
            "assumptions",
            object(assumptions.map(|name| (name, string("unverified")))),
        ),
        (
            "next_steps",
            Value::Array(steps.into_iter().map(string).collect()),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{array, count, find, is};
    use crate::tsql::Change;

    #[test]
    fn the_target_check_does_not_approve_the_source_or_disclose_the_predicate() {
        let original = "-- 私有\r\nSELECT [k] FROM t WHERE [k] = 918247\r\nGO\r\n";
        let translated = Translation {
            sql: "SELECT k FROM t WHERE k = 918247".to_owned(),
            changes: vec![],
        };
        let certificates = Value::Array(vec![object([("rule", string("filter"))])]);
        let target = object([
            ("format", string("pietto-review-trial")),
            ("outline", object([("filter", string("k = 918247"))])),
            ("certificates", certificates.clone()),
            ("emission", string("VERIFIED")),
            ("pietto_sha256", digest(b"module")),
            ("generated_sha256", digest(b"emitted")),
        ]);
        let doc = review(original, "sqlite", &translated, target);
        assert!(is(get(&doc, "format"), "pietto.import.tsql.v1"));
        assert_eq!(get(&doc, "original_sha256"), &digest(original.as_bytes()));
        assert_eq!(
            get(&doc, "normalized_sha256"),
            &digest(translated.sql.as_bytes())
        );
        assert_eq!(get(&doc, "pietto_sha256"), &digest(b"module"));
        assert_eq!(get(&doc, "generated_sha256"), &digest(b"emitted"));
        let nested = get(&doc, "target_review");
        assert!(is(get(&doc, "certificate_source"), "normalized.sql"));
        assert_eq!(get(nested, "certificates"), &certificates);
        assert!(is(get(nested, "emission"), "VERIFIED"));
        assert!(find(&doc, "emission").is_none());
        assert!(is(get(&doc, "review"), "pending"));
        for field in [
            "source_execution",
            "target_execution",
            "equivalence",
            "policy",
        ] {
            assert!(is(get(&doc, field), "unknown"));
        }
        let bytes = pyvalue::json::dumps_canonical(&doc).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("918247") && !text.contains("私有"));
    }

    #[test]
    fn changes_keep_each_original_location_and_never_invent_one() {
        let quoted = |span| Change {
            rule: "identifier_quote",
            construct: "identifier",
            span,
        };
        let translated = Translation {
            sql: "SELECT k FROM t".to_owned(),
            changes: vec![
                quoted(Span::new(Location::new(2, 8), Location::new(2, 11))),
                quoted(Span::empty()),
            ],
        };
        let doc = review("\nSELECT [k] FROM [t]", "duckdb", &translated, object([]));
        assert!(is(get(&doc, "change_source"), "original.sql"));
        let changes = array(get(&doc, "changes")).unwrap();
        let first = get(&changes[0], "sql");
        assert_eq!(get(first, "start"), &Value::Array(vec![count(2), count(8)]));
        assert_eq!(get(first, "end"), &Value::Array(vec![count(2), count(11)]));
        assert!(is(get(&changes[1], "rule"), "identifier_quote"));
        assert_eq!(find(&changes[1], "sql"), Some(&Value::Null));
        assert_eq!(get(&doc, "generated_sha256"), &Value::Null);
    }
}

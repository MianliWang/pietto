//! Each Float is a DOUBLE in MySQL SQL.

use pietto_ir::oracle_codec::{expr, parse};
use pietto_sql::sql::mysql_expressions::{has_canonical_key, is_mysql_double};

/// `BinaryIR(left=0.5, operator="+", right=0.5)`
const OVER_A_LITERAL: &str = r#"{"$": "BinaryIR", "left": {"$": "LiteralIR", "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value": 0.5, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": null, "declared_name": "Float", "kind": "builtin", "nullability": "non_null", "symbol": null}}, "operator": "+", "right": {"$": "LiteralIR", "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value": 0.5, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": null, "declared_name": "Float", "kind": "builtin", "nullability": "non_null", "symbol": null}}, "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}, "declared_name": "Float", "kind": "builtin", "nullability": "nullable", "symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}}}"#;

/// Both servers hold a Float literal as a DOUBLE: MySQL's has an exponent, PostgreSQL's a CAST. So
/// `round` takes a computation of two, and as a key it needs one zero.
#[test]
fn a_float_literal_is_a_double() {
    for literal in ["0.5", "0.0001", "1e-05", "1e16"] {
        let value = format!("\"value\": {literal},");
        let sum = expr(&parse(&OVER_A_LITERAL.replace("\"value\": 0.5,", &value)));
        assert!(has_canonical_key(&sum), "{literal}");
        assert!(is_mysql_double(&sum));
    }
}

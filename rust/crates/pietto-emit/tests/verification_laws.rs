//! The verifier's own realization laws against the oracle: `_order_key`, `_uuid_carrier`,
//! `_float_carrier`, `_temporal_carrier`, `_mysql_guarded_argument` and `_same_realization`
//! over emit2's Realization catalog (`tools/emit3/dump_verification_laws.py`, oracle 191f0eed),
//! and the rewritten-site role's `_rewritten_form_admitted` (Phase88 88A, rows kept by hand).

use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization};
use pietto_emit::_project::project_sql_emission_verification as v;
use pietto_emit::py::BoolOrStr;
use pietto_plan::_project::project_sql_plan::ProjectSQLPlanRefKind;
use pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRule;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().unwrap().to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    &(pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .unwrap()
        .1
}

fn dict(value: &Value) -> Dict {
    let Value::Object(pairs) = value else {
        panic!("not a dict")
    };
    (pairs.iter())
        .map(|(k, v)| match k {
            Key::Str(k) => (k.as_str().unwrap().to_owned(), v.clone()),
            other => panic!("key {other:?}"),
        })
        .collect()
}

fn decode(value: &Value) -> Realization {
    let proven = match field(value, "proven") {
        Value::Null => None,
        pair => Some((int(&items(pair)[0]), int(&items(pair)[1]))),
    };
    let nullable = match field(value, "nullable") {
        Value::Bool(b) => BoolOrStr::Bool(*b),
        other => BoolOrStr::Str(text(other)),
    };
    let mut r = Realization::new(
        &text(field(value, "tag")),
        dict(field(value, "storage")),
        nullable,
        dict(field(value, "domain")),
        proven,
    );
    r.binding = matches!(field(value, "binding"), Value::Bool(true));
    r.obligation = match field(value, "obligation") {
        Value::Null => None,
        other => Some(text(other)),
    };
    r
}

#[test]
fn verification_laws_match_the_oracle() {
    let path = std::env::var("PIETTO_VERIFICATION_LAWS").unwrap_or_else(|_| {
        format!(
            "{}/tests/fixtures/verification_laws.jsonl",
            env!("CARGO_MANIFEST_DIR")
        )
    });
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut lines = data.lines();
    let parse = |line: &str| loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
    let catalog: Vec<Realization> = items(&parse(lines.next().unwrap()))
        .iter()
        .map(decode)
        .collect();
    let (mut equal, mut failures) = (0, Vec::new());
    for line in lines {
        let call = parse(line);
        let [name, args, expected] = items(&call) else {
            panic!("call")
        };
        let args = items(args);
        let r = |k: usize| &catalog[usize::try_from(int(&args[k])).unwrap()];
        let family = |k: usize| match &args[k] {
            Value::Null => None,
            other => Some(text(other)),
        };
        let found = match text(name).as_str() {
            "_order_key" => v::_order_key(r(0), &text(&args[1])),
            "_uuid_carrier" => v::_uuid_carrier(r(0), &text(&args[1])),
            "_float_carrier" => v::_float_carrier(
                r(0),
                family(1).as_deref(),
                matches!(args[2], Value::Bool(true)),
            ),
            "_temporal_carrier" => v::_temporal_carrier(r(0)),
            "_mysql_guarded_argument" => v::_mysql_guarded_argument(r(0)),
            "_same_realization" => v::_same_realization(r(0), r(1)),
            // Phase88 88A: the rewritten-site role's admitted forms (no catalog index).
            "_rewritten_form_admitted" => v::_rewritten_form_admitted(
                match text(&args[0]).as_str() {
                    "R1" => ProjectSQLRewriteRule::R1,
                    "R3" => ProjectSQLRewriteRule::R3,
                    other => panic!("rule {other}"),
                },
                *(ProjectSQLPlanRefKind::ALL.iter())
                    .find(|kind| kind.value() == text(&args[1]))
                    .expect("a plan ref kind"),
            ),
            other => panic!("{other}"),
        };
        // Changed since the oracle: a sum reads an operation over a header parameter.
        let bound = text(name).as_str() == "_mysql_guarded_argument"
            && r(0).binding
            && r(0).tag == "Int"
            && matches!(r(0).storage.get("kind"), Some(Value::Str(kind)) if kind.as_str() == Some("my_signed_int"));
        if bound {
            assert!(found);
            equal += 1;
        } else if Value::Bool(found) == *expected {
            equal += 1;
        } else if failures.len() < 20 {
            failures.push(format!("{line}: got {found}"));
        }
    }
    eprintln!(
        "verification_laws: {equal} equal, {} different",
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

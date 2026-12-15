//! `tests/test_project_numeric_carriers.py`: hand-built operand carriers given to the row
//! realizers (`resolved_binary_realization`, the builder's law) and to the independent
//! verifier's `resolved_row_realization`, which must agree and refuse the same inputs.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_rows::{
    self as rows, Dict, Problem, Realization, Resolved, SIGNED64,
};
use pietto_emit::_project::project_sql_emission_verification::resolved_row_realization;
use pietto_emit::py::BoolOrStr;
use pyvalue::json::Value;

const FAMILIES: [&str; 2] = ["postgres", "mysql"];
const NOT_NULL: BoolOrStr = BoolOrStr::Bool(false);

fn text(value: &str) -> Value {
    Value::Str(value.into())
}

fn int(value: i64) -> Value {
    Value::Int(value.into())
}

fn storage(kind: &str) -> Dict {
    Dict::from([("kind".to_owned(), text(kind))])
}

fn int_range(min: &str, max: &str) -> Dict {
    Dict::from([
        ("kind".to_owned(), text("int_range")),
        ("min".to_owned(), text(min)),
        ("max".to_owned(), text(max)),
    ])
}

fn realization(
    tag: &str,
    storage: Dict,
    domain: Dict,
    range: Option<(i64, i64)>,
) -> Arc<Realization> {
    Arc::new(Realization::new(tag, storage, NOT_NULL, domain, range))
}

/// `_decimal`
fn decimal(family: &str, precision: i64, scale: i64) -> Arc<Realization> {
    let kind = if family == "postgres" {
        "pg_numeric"
    } else {
        "my_decimal"
    };
    let mut physical = storage(kind);
    physical.insert("precision".into(), int(precision));
    physical.insert("scale".into(), int(scale));
    let domain = Dict::from([
        ("kind".to_owned(), text("decimal")),
        ("precision".to_owned(), int(precision)),
        ("scale".to_owned(), int(scale)),
    ]);
    realization("Decimal", physical, domain, None)
}

/// `_float`
fn float(family: &str) -> Arc<Realization> {
    let kind = if family == "postgres" {
        "pg_float8"
    } else {
        "my_double"
    };
    let domain = Dict::from([
        ("kind".to_owned(), text("finite_float")),
        ("format".to_owned(), text("binary64")),
    ]);
    realization("Float", storage(kind), domain, None)
}

fn int_kind(family: &str) -> &'static str {
    if family == "postgres" {
        "pg_int8"
    } else {
        "my_signed_int"
    }
}

/// `_integer`
fn integer(family: &str) -> Arc<Realization> {
    realization("Int", storage(int_kind(family)), int_range("0", "1"), None)
}

/// `_source_integer`
fn source_integer(family: &str) -> Arc<Realization> {
    rows::source_realization(&integer(family)).expect("a source carrier")
}

/// `_literal_integer`
fn literal_integer(family: &str, value: i64) -> Arc<Realization> {
    let bound = value.to_string();
    realization(
        "Int",
        storage(int_kind(family)),
        int_range(&bound, &bound),
        Some((value, value)),
    )
}

/// `_physical_integer`
fn physical_integer(kind: &str) -> Arc<Realization> {
    let (low, high) = rows::signed_range(&storage(kind)).expect("a signed carrier");
    let domain = int_range(&low.to_string(), &high.to_string());
    realization("Int", storage(kind), domain, Some((low, high)))
}

/// `_point`
fn point(kind: &str, value: i64) -> Arc<Realization> {
    let bound = value.to_string();
    realization(
        "Int",
        storage(kind),
        int_range(&bound, &bound),
        Some((value, value)),
    )
}

fn origins(names: [&str; 2]) -> Vec<Option<String>> {
    names.iter().map(|name| Some((*name).to_owned())).collect()
}

/// `rows.resolved_binary_realization(family, operator, tag, nullable, left, right, **options)`
#[derive(Default)]
struct Options<'a> {
    direct: bool,
    origins: Option<&'a [Option<String>]>,
    floats: Option<(f64, f64)>,
    rows_both_sides: Option<bool>,
}

fn binary(
    family: &str,
    operator: &str,
    tag: &str,
    nullable: bool,
    left: &Arc<Realization>,
    right: &Arc<Realization>,
    options: &Options,
) -> Resolved {
    rows::resolved_binary_realization(
        family,
        operator,
        tag,
        &BoolOrStr::Bool(nullable),
        left,
        right,
        options.direct,
        options.origins,
        options.floats.as_ref(),
        false,
        false,
        false,
        false,
    )
}

/// `verification.resolved_row_realization(family, kind, operator, tag, nullable, operands, **options)`
fn verified(
    family: &str,
    kind: &str,
    operator: Option<&str>,
    tag: &str,
    nullable: bool,
    operands: &[&Arc<Realization>],
    options: &Options,
) -> Result<Realization, &'static str> {
    let operands: Vec<&Realization> = operands.iter().map(|operand| &***operand).collect();
    resolved_row_realization(
        family,
        kind,
        operator,
        tag,
        &BoolOrStr::Bool(nullable),
        &operands,
        options.direct,
        options.origins,
        options.floats,
        options.rows_both_sides,
        None,
        false,
        false,
        false,
        false,
    )
}

/// `pytest.raises(ValueError, match=pattern)` over the verifier (its `Err` is the ValueError's text).
fn assert_refused(result: Result<Realization, &'static str>, pattern: &str) {
    match result {
        Err(message) => assert!(message.contains(pattern), "{message:?} !~ {pattern:?}"),
        Ok(realized) => panic!("not refused ({pattern}): {realized:?}"),
    }
}

fn refused(resolved: Resolved) -> Problem {
    resolved.expect_err("the builder refuses")
}

fn dict_of(pairs: &[(&str, Value)]) -> Dict {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

/// tests/test_project_numeric_carriers.py::test_int_source_arithmetic_uses_physical_proof_not_declared_json_range
#[test]
fn test_int_source_arithmetic_uses_physical_proof_not_declared_json_range() {
    for family in FAMILIES {
        let source = source_integer(family);
        let physical = rows::signed_range(&source.storage).expect("physical");
        assert_eq!(rows::int_bounds(&source), Some((0, 1)));
        assert_eq!(rows::proven_int_bounds(&source), Some(physical));
        let none = Options::default();
        let doubled = binary(family, "+", "Int", false, &source, &source, &none);
        if family == "postgres" {
            assert_eq!(rows::proven_int_bounds(&doubled.unwrap()), Some(physical));
        } else {
            assert_eq!(
                refused(doubled),
                ("PIE-B1002", "arithmetic_outside_physical_range")
            );
        }
        let zero = literal_integer(family, 0);
        let plus_zero = binary(family, "+", "Int", false, &source, &zero, &none).unwrap();
        assert_eq!(rows::proven_int_bounds(&plus_zero), Some(physical));
        let negated = verified(family, "unary", Some("-"), "Int", false, &[&source], &none);
        if family == "postgres" {
            let negated = negated.expect("negation");
            assert_eq!(
                rows::proven_int_bounds(&negated),
                Some((-physical.1, physical.1))
            );
        } else {
            assert_refused(negated, "integer result outside its physical range");
        }
    }
}

/// tests/test_project_numeric_carriers.py::test_decimal_carrier_boundaries_fail_closed
#[test]
fn test_decimal_carrier_boundaries_fail_closed() {
    let direct = Options {
        direct: true,
        ..Options::default()
    };
    for family in FAMILIES {
        let left = decimal(family, 10, 2);
        let mismatched = decimal(family, 12, 3);
        let realized = binary(family, "+", "Decimal", false, &left, &mismatched, &direct);
        assert_eq!(
            realized.expect("different scales").domain,
            dict_of(&[
                ("kind", text("decimal")),
                ("precision", int(13)),
                ("scale", int(3))
            ])
        );
        let product = |p, s, q, t| {
            binary(
                family,
                "*",
                "Decimal",
                false,
                &decimal(family, p, s),
                &decimal(family, q, t),
                &direct,
            )
        };
        let outside = ("PIE-B1002", "decimal_result_outside_physical_range");
        assert_eq!(refused(product(65, 0, 1, 0)), outside);
        let scaled = product(35, 15, 30, 16);
        if family == "postgres" {
            let want = decimal(family, 65, 31);
            assert_eq!(scaled.unwrap().domain, want.domain);
            assert_eq!(
                product(35, 35, 30, 30).unwrap().domain,
                decimal(family, 65, 65).domain
            );
        } else {
            assert_eq!(refused(scaled), outside);
        }
        assert_refused(
            verified(
                family,
                "binary",
                Some("+"),
                "Decimal",
                false,
                &[&left, &left],
                &Options::default(),
            ),
            "decimal direct source operands",
        );
        let integer = integer(family);
        assert_eq!(
            refused(binary(
                family, "+", "Decimal", false, &left, &integer, &direct
            )),
            ("PIE-B1004", "decimal_source_carrier_missing")
        );
    }
}

/// tests/test_project_numeric_carriers.py::test_same_scale_decimal_parameters_stay_refused_in_both_realizers
#[test]
fn test_same_scale_decimal_parameters_stay_refused_in_both_realizers() {
    let (left, right) = (decimal("postgres", 9, 2), decimal("postgres", 9, 2));
    let named = origins(["decimal", "decimal_parameter"]);
    let options = Options {
        origins: Some(&named),
        ..Options::default()
    };
    assert_eq!(
        refused(binary(
            "postgres", "+", "Decimal", false, &left, &right, &options
        )),
        ("PIE-B1003", "decimal_direct_source_operands_required")
    );
    assert_refused(
        verified(
            "postgres",
            "binary",
            Some("+"),
            "Decimal",
            false,
            &[&left, &right],
            &options,
        ),
        "decimal direct source operands",
    );
}

/// `(operator, left, right, origins, accepted)`
type E9Case<'a> = (&'a str, (i64, i64), (i64, i64), [&'a str; 2], bool);

/// tests/test_project_numeric_carriers.py::test_parameter_e9_matrix_has_one_live_and_independent_boundary
#[test]
fn test_parameter_e9_matrix_has_one_live_and_independent_boundary() {
    #[rustfmt::skip]
    let cases: [E9Case; 19] = [
        ("+", (9, 2), (19, 0), ["decimal_parameter", "int"], true),
        ("+", (19, 0), (9, 2), ["int", "decimal_parameter"], true),
        ("+", (9, 2), (19, 0), ["decimal", "int_parameter"], true),
        ("+", (19, 0), (9, 2), ["int_parameter", "decimal"], true),
        ("+", (9, 2), (19, 0), ["decimal_parameter", "int_parameter"], true),
        ("-", (9, 2), (19, 0), ["decimal_parameter", "int"], true),
        ("-", (19, 0), (9, 2), ["int", "decimal_parameter"], true),
        ("-", (9, 2), (19, 0), ["decimal", "int_parameter"], true),
        ("-", (19, 0), (9, 2), ["int_parameter", "decimal"], true),
        ("-", (9, 2), (19, 0), ["decimal_parameter", "int_parameter"], true),
        ("+", (9, 2), (8, 3), ["decimal_parameter", "decimal"], true),
        ("+", (8, 3), (9, 2), ["decimal", "decimal_parameter"], true),
        ("-", (9, 2), (8, 3), ["decimal_parameter", "decimal_parameter"], true),
        ("+", (9, 2), (8, 2), ["decimal_parameter", "decimal"], false),
        ("-", (9, 2), (8, 2), ["decimal", "decimal_parameter"], false),
        ("+", (9, 2), (9, 2), ["decimal_parameter", "decimal_parameter"], false),
        ("*", (9, 2), (8, 3), ["decimal_parameter", "decimal"], false),
        ("*", (9, 2), (8, 3), ["decimal", "decimal_parameter"], false),
        ("*", (9, 2), (8, 3), ["decimal_parameter", "decimal_parameter"], false),
    ];
    let operand = |(precision, scale): (i64, i64), origin: &str| {
        if origin.starts_with("decimal") {
            decimal("postgres", precision, scale)
        } else {
            physical_integer("pg_int8")
        }
    };
    for (operator, left, right, names, accepted) in cases {
        let (left, right) = (operand(left, names[0]), operand(right, names[1]));
        let named = origins(names);
        let options = Options {
            origins: Some(&named),
            ..Options::default()
        };
        let realized = binary(
            "postgres", operator, "Decimal", false, &left, &right, &options,
        );
        let checked = verified(
            "postgres",
            "binary",
            Some(operator),
            "Decimal",
            false,
            &[&left, &right],
            &options,
        );
        if !accepted {
            assert_eq!(
                refused(realized),
                ("PIE-B1003", "decimal_direct_source_operands_required"),
                "{operator} {names:?}"
            );
            assert_refused(checked, "decimal direct source operands");
            continue;
        }
        let realized = realized.expect("accepted");
        let checked = checked.expect("reconstructed");
        assert_eq!(
            (checked.storage, checked.domain),
            (realized.storage.clone(), realized.domain.clone())
        );
    }
}

/// tests/test_project_numeric_carriers.py::test_finite_float_literal_carriers_are_reconstructed_and_overflow_refused
#[test]
fn test_finite_float_literal_carriers_are_reconstructed_and_overflow_refused() {
    for family in FAMILIES {
        for operator in ["+", "-", "*"] {
            let (left, right) = (float(family), float(family));
            let literals = Options {
                floats: Some((1.5, 2.0)),
                ..Options::default()
            };
            let realized =
                binary(family, operator, "Float", false, &left, &right, &literals).unwrap();
            let checked = verified(
                family,
                "binary",
                Some(operator),
                "Float",
                false,
                &[&left, &right],
                &literals,
            );
            assert_eq!(checked.expect("reconstructed").domain, realized.domain);
            let huge = Options {
                floats: Some((1e308, 1e308)),
                ..Options::default()
            };
            assert_eq!(
                refused(binary(family, "*", "Float", false, &left, &right, &huge)),
                ("PIE-B1002", "float_result_not_finite")
            );
            let fields = verified(
                family,
                "binary",
                Some("+"),
                "Float",
                false,
                &[&left, &right],
                &Options::default(),
            );
            if family == "postgres" {
                assert_eq!(fields.expect("postgres").domain, left.domain);
            } else {
                assert_refused(fields, "float literal operands");
            }
        }
    }
}

/// tests/test_project_numeric_carriers.py::test_a_bigint_range_wholly_outside_signed_64_stays_refused
#[test]
fn test_a_bigint_range_wholly_outside_signed_64_stays_refused() {
    let (top, one) = (point("pg_int8", i64::MAX), point("pg_int8", 1));
    let none = Options::default();
    assert_eq!(
        refused(binary("postgres", "+", "Int", false, &top, &one, &none)),
        ("PIE-B1002", "arithmetic_outside_physical_range")
    );
    assert_refused(
        verified(
            "postgres",
            "binary",
            Some("+"),
            "Int",
            false,
            &[&top, &one],
            &none,
        ),
        "outside its physical range",
    );
    let bottom = point("pg_int8", i64::MIN);
    let edge = 1i128 << 63;
    assert!(rows::_unary_int("postgres", &bottom, edge, edge, &NOT_NULL, false).is_none());
}

/// tests/test_project_numeric_carriers.py::test_the_comparison_row_read_fact_is_required
///
/// The first refusal (`resolved_comparison_realization` called without `rows_both_sides`, a
/// `TypeError`) is type-enforced: the Rust parameter is a required `bool`.
#[test]
fn test_the_comparison_row_read_fact_is_required() {
    let finite = Dict::from([
        ("kind".to_owned(), text("finite_float")),
        ("format".to_owned(), text("binary64")),
    ]);
    let value = realization("Float", storage("my_double"), finite, None);
    assert_refused(
        verified(
            "mysql",
            "comparison",
            Some("=="),
            "Bool",
            false,
            &[&value, &value],
            &Options::default(),
        ),
        "comparison row reads",
    );
}

/// tests/test_project_numeric_carriers.py::test_decimal_int_product_uses_its_own_digits_bound
#[test]
fn test_decimal_int_product_uses_its_own_digits_bound() {
    for (precision, scale) in [(9, 2), (45, 30), (46, 30), (47, 30)] {
        for reverse in [false, true] {
            for (family, origin, kind, digits, storage_kind) in [
                ("postgres", "int", "pg_int8", 19, "pg_numeric"),
                ("postgres", "int_parameter", "pg_int8", 19, "pg_numeric"),
                ("mysql", "int", "my_bigint", 19, "my_decimal"),
                ("mysql", "int", "my_int", 10, "my_decimal"),
                ("mysql", "int", "my_smallint", 5, "my_decimal"),
                ("mysql", "int_parameter", "my_signed_int", 20, "my_decimal"),
            ] {
                let names = if origin == "int" {
                    ["decimal", origin]
                } else {
                    ["decimal_parameter", origin]
                };
                let (mut left, mut right) =
                    (decimal(family, precision, scale), physical_integer(kind));
                let mut names = names;
                if reverse {
                    (left, right) = (right, left);
                    names.reverse();
                }
                let named = origins(names);
                let options = Options {
                    origins: Some(&named),
                    ..Options::default()
                };
                let realized = binary(family, "*", "Decimal", true, &left, &right, &options);
                let checked = verified(
                    family,
                    "binary",
                    Some("*"),
                    "Decimal",
                    true,
                    &[&left, &right],
                    &options,
                );
                if precision + digits > 65 {
                    assert_eq!(
                        refused(realized),
                        ("PIE-B1002", "decimal_result_outside_physical_range")
                    );
                    assert_refused(checked, "outside physical range");
                    continue;
                }
                let realized = realized.expect("a product");
                assert_eq!(
                    realized.storage,
                    dict_of(&[
                        ("kind", text(storage_kind)),
                        ("precision", int(precision + digits)),
                        ("scale", int(scale)),
                    ])
                );
                assert!(realized.nullable_true());
                let checked = checked.expect("reconstructed");
                assert_eq!(checked.storage, realized.storage);
                assert_eq!(checked.domain, realized.domain);
                assert_eq!(checked.nullable, realized.nullable);
            }
        }
    }
}

/// tests/test_project_numeric_carriers.py::test_decimal_product_rejects_forged_integer_physical_bounds
///
/// The `(2**70, 2**70)` and `(-(2**70), -(2**70))` cases are type-enforced: a forged proven range
/// outside signed 64 bits has no form in `Realization.proven_int_range: Option<(i64, i64)>`.
#[test]
fn test_decimal_product_rejects_forged_integer_physical_bounds() {
    let all_bounds = [
        SIGNED64,
        (SIGNED64.0, SIGNED64.0),
        (SIGNED64.1, SIGNED64.1),
        (1, -1),
    ];
    for bounds in all_bounds {
        for origin in ["int", "int_literal", "int_parameter"] {
            let domain = int_range(&bounds.0.to_string(), &bounds.1.to_string());
            let integer = realization("Int", storage("pg_int8"), domain, Some(bounds));
            let left = decimal("postgres", 46, 30);
            let named = origins(["decimal", origin]);
            let options = Options {
                origins: Some(&named),
                ..Options::default()
            };
            let realized = binary("postgres", "*", "Decimal", false, &left, &integer, &options);
            let checked = verified(
                "postgres",
                "binary",
                Some("*"),
                "Decimal",
                false,
                &[&left, &integer],
                &options,
            );
            let accepted = SIGNED64.0 <= bounds.0
                && bounds.0 <= bounds.1
                && bounds.1 <= SIGNED64.1
                && (origin != "int_literal" || bounds.0 == bounds.1);
            if !accepted {
                assert_eq!(
                    refused(realized),
                    ("PIE-B1004", "decimal_source_carrier_missing"),
                    "{bounds:?} {origin}"
                );
                assert_refused(checked, "decimal source carrier");
            } else {
                let realized = realized.expect("accepted");
                assert_eq!(
                    realized.storage,
                    dict_of(&[
                        ("kind", text("pg_numeric")),
                        ("precision", int(65)),
                        ("scale", int(30))
                    ])
                );
                assert_eq!(checked.expect("reconstructed").storage, realized.storage);
            }
        }
    }
}

/// The plan nodes of `NUMERIC_CELLS["s01_families"]` (`s = a + b`, `neg = -a`, `ab = abs(b)`),
/// whose `original.expression.operator` / `callee_symbol.name` the target-checked laws read:
/// Python's `_operation` hands them `SimpleNamespace(operator=..., callee_symbol=...)`; a Rust
/// operation's original is a plan node, so the recorded world supplies one of each.
struct Originals {
    case: crate::forge::Case,
    plus: rows::RowOriginal,
    minus: rows::RowOriginal,
    abs: rows::RowOriginal,
}

fn originals(function: &str) -> Originals {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;

    let calls = crate::forge::cases(
        crate::forge_l5fp_emit2::FIXTURE,
        "test_project_numeric_carriers",
        function,
    );
    let case = crate::forge::build_case(&calls[0].1[0]);
    let plan = crate::forge::plan_of(&case);
    let find = |wanted: &dyn Fn(&rows::RowOriginal) -> bool| {
        (plan.expressions.iter())
            .map(|expression| rows::RowOriginal::Project(expression.clone()))
            .find(|original| wanted(original))
            .expect("a plan node")
    };
    let ast = &case.ast;
    let plus = find(&|o| matches!(&**o, E::ProjectSQLBinary(_)) && o.operator(ast) == Some("+"));
    let minus = find(&|o| matches!(&**o, E::ProjectSQLUnary(_)) && o.operator(ast) == Some("-"));
    let abs = find(&|o| o.callee_name() == Some("abs"));
    Originals {
        case,
        plus,
        minus,
        abs,
    }
}

/// `_operation(kind, operator, operands, realization)`: each operand an operation of no
/// operands carrying its realization.
fn operation(
    original: &rows::RowOriginal,
    kind: &str,
    operands: &[&Arc<Realization>],
    realization: &Arc<Realization>,
) -> rows::SQLOperation {
    let operand = |realization: &Arc<Realization>| {
        rows::RowValue::SQLOperation(Arc::new(rows::SQLOperation {
            original: original.clone(),
            kind: "arithmetic".into(),
            operands: Vec::new(),
            realization: realization.clone(),
        }))
    };
    rows::SQLOperation {
        original: original.clone(),
        kind: kind.into(),
        operands: operands.iter().map(|r| operand(r)).collect(),
        realization: realization.clone(),
    }
}

/// `_narrow(kind)`.
fn narrow(kind: &str) -> Arc<Realization> {
    rows::source_realization(&realization(
        "Int",
        storage(kind),
        int_range("0", "1"),
        None,
    ))
    .expect("a source realization")
}

/// tests/test_project_numeric_carriers.py::test_checked_sign_and_abs_and_a_fitting_bigint_result_carry_no_check
#[test]
fn test_checked_sign_and_abs_and_a_fitting_bigint_result_carry_no_check() {
    use pietto_emit::_project::project_sql_emission_verification::_target_checked;

    let originals =
        originals("test_checked_sign_and_abs_and_a_fitting_bigint_result_carry_no_check");
    let ast = &originals.case.ast;
    let wide = narrow("pg_int8");
    let top = 1i128 << 63;
    let negated =
        rows::_unary_int("postgres", &wide, -top + 1, top, &NOT_NULL, false).expect("negated");
    let magnitude =
        rows::_unary_int("postgres", &wide, 0, top, &NOT_NULL, false).expect("magnitude");
    assert_eq!(
        (negated.proven_int_range, magnitude.proven_int_range),
        (Some((i64::MIN + 1, i64::MAX)), Some((0, i64::MAX)))
    );
    let sign = operation(&originals.minus, "sign", &[&wide], &negated);
    assert!(rows::target_checked(ast, "postgres", &sign));
    let abs = operation(&originals.abs, "scalar_call", &[&wide], &magnitude);
    assert!(rows::target_checked(ast, "postgres", &abs));
    let abs = rows::RowValue::SQLOperation(Arc::new(abs));
    assert!(_target_checked(ast, "postgres", &abs));
    // A bigint result that fits needs no check, and neither does `+` on its own constant nor
    // any MySQL result.
    let zero = point("pg_int8", 0);
    let fitted = binary(
        "postgres",
        "+",
        "Int",
        false,
        &wide,
        &zero,
        &Options::default(),
    )
    .expect("fitted");
    for family in FAMILIES {
        let sum = operation(&originals.plus, "arithmetic", &[&wide, &zero], &fitted);
        assert!(!rows::target_checked(ast, family, &sum), "{family}");
        let sum = rows::RowValue::SQLOperation(Arc::new(sum));
        assert!(!_target_checked(ast, family, &sum), "{family}");
    }
    assert!(rows::_unary_int("mysql", &wide, -top + 1, top, &NOT_NULL, false).is_none());
}

/// tests/test_project_numeric_carriers.py::test_a_parameter_operand_keeps_its_binding_obligation
#[test]
fn test_a_parameter_operand_keeps_its_binding_obligation() {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;

    let originals = originals("test_a_parameter_operand_keeps_its_binding_obligation");
    let parameter =
        rows::parameter_realization("postgres", "Int", false, false, &PyValue::None, None)
            .expect("a parameter realization");
    let one = point("pg_int8", 1);
    let realized = binary(
        "postgres",
        "+",
        "Int",
        false,
        &parameter,
        &one,
        &Options::default(),
    )
    .expect("realized");
    assert_eq!(
        (realized.binding, realized.obligation.as_deref()),
        (true, Some(rows::INT_RANGE_OBLIGATION))
    );
    let sum = operation(
        &originals.plus,
        "arithmetic",
        &[&parameter, &one],
        &realized,
    );
    assert!(!rows::target_checked(&originals.case.ast, "postgres", &sum));
}

/// tests/test_project_numeric_carriers.py::test_float_equivalence_admits_postgres_keys_and_order_each_finite
///
/// The FULL JOIN equality's `SimpleNamespace(expression=SimpleNamespace(operator="=="))`
/// original and its operands' `None` ports and `"left"`/`"right"` scopes take a real `==`
/// comparison, port and two symbols of a recorded JOIN world (type-enforced: `RowOriginal`,
/// `PlanRef` and `Arc<SQLSymbol>` admit no `None` or str).
#[test]
fn test_float_equivalence_admits_postgres_keys_and_order_each_finite() {
    use pietto_ast::ast_nodes::{SetOperationKind as Kind, SetOperationQuantifier as Quantifier};
    use pietto_emit::_project::project_sql_emission_aggregation as aggregation;
    use pietto_emit::_project::project_sql_emission_ast::SQLSymbol;
    use pietto_emit::_project::project_sql_emission_joins as joins;
    use pietto_emit::_project::project_sql_emission_results as results;
    use pietto_emit::_project::project_sql_emission_sets as setting;
    use pietto_emit::_project::project_sql_emission_verification as verification;
    use pietto_emit::_project::project_sql_emission_windows as windows;
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;

    let joined = crate::forge::cases(
        crate::forge_l5fp_emit2::FIXTURE,
        "test_sql_project_scalar_expressions",
        "test_mysql_lpad_and_now_cell_laws_keep_their_own_conditions",
    );
    let (_, calls) = (joined.iter())
        .find(|(id, _)| id == "[joined_or_named_column-join_inner]")
        .expect("the JOIN world");
    let case = crate::forge::build_case(&calls[0]);
    let plan = crate::forge::plan_of(&case);
    let equality = (plan.expressions.iter())
        .map(|expression| rows::RowOriginal::Project(expression.clone()))
        .find(|original| {
            matches!(&**original, E::ProjectSQLComparison(_))
                && original.operator(&case.ast) == Some("==")
        })
        .expect("an == comparison");
    let port = rows::PlanRef::Project(plan.source_ports[0].r#ref.clone());
    let finite = dict_of(&[("kind", text("finite_float")), ("format", text("binary64"))]);
    let distribution = storage("float64");
    let carriers = [
        ("pg", "pg_float8", finite.clone()),
        ("my", "my_double", finite.clone()),
        ("pg_distribution", "pg_float8", distribution.clone()),
        ("my_distribution", "my_double", distribution),
        ("pg_unreviewed", "pg_float8", storage("float32")),
        ("my_unreviewed", "my_double", storage("float32")),
    ];
    for (name, kind, domain) in carriers {
        let value = realization("Float", storage(kind), domain, None);
        let admitted = matches!(name, "pg" | "pg_distribution");
        assert_eq!(
            aggregation::group_key_problem(&value, true, false).is_none(),
            admitted,
            "{name}"
        );
        assert_eq!(
            aggregation::group_key_problem(&value, false, false).is_none(),
            name == "pg",
            "{name}"
        );
        for family in FAMILIES {
            let keyed = admitted && family == "postgres";
            let own = if family == "postgres" { "pg" } else { "my" };
            assert_eq!(
                results::distinct_problem(family, &value).is_none(),
                keyed,
                "{name}"
            );
            assert_eq!(
                results::order_admitted(family, &value),
                name == own || keyed,
                "{name}"
            );
            assert_eq!(
                windows::partition_key_admitted(&value, family),
                keyed,
                "{name}"
            );
            assert_eq!(windows::order_key_admitted(&value, family), keyed, "{name}");
            assert_eq!(verification::_order_key(&value, family), keyed, "{name}");
            assert_eq!(
                aggregation::order_key_problem("string_agg", family, &value).is_none(),
                admitted,
                "{name}"
            );
        }
        let read = |position: i64, side: &str| {
            rows::RowValue::SQLStageReference(Arc::new(rows::SQLStageReference {
                original: equality.clone(),
                port: port.clone(),
                column: Arc::new(rows::StageColumn::new(
                    position,
                    side,
                    port.clone(),
                    value.clone(),
                )),
                realization: value.clone(),
                scope: Some(SQLSymbol::new(position, port.clone(), side)),
            }))
        };
        let full = rows::RowValue::SQLOperation(Arc::new(rows::SQLOperation {
            original: equality.clone(),
            kind: "comparison".into(),
            operands: vec![read(0, "left"), read(1, "right")],
            realization: rows::_bool("postgres", &NOT_NULL),
        }));
        let admissible = |family| joins::full_admissible(&case.ast, &[], Some(&full), family);
        assert_eq!(admissible("postgres").is_none(), admitted, "{name}");
        assert_eq!(
            admissible("mysql"),
            Some(("PIE-B1003", "mysql_full_join_approved_non_support"))
        );
        assert_eq!(
            verification::_float_carrier(&value, Some("postgres"), false),
            name == "pg"
        );
        let reads = [&*value, &*value];
        for (kind, quantifier) in [
            (Kind::Union, Quantifier::All),
            (Kind::Union, Quantifier::Distinct),
            (Kind::Intersect, Quantifier::All),
            (Kind::Except, Quantifier::Distinct),
        ] {
            let expected = admitted || (kind, quantifier) == (Kind::Union, Quantifier::All);
            let built = setting::resolved_column_realization(
                kind,
                quantifier,
                &NOT_NULL,
                &reads,
                &[None, None],
            );
            let checked = verification::resolved_set_column_realization(
                kind,
                quantifier,
                &NOT_NULL,
                &reads,
                &[None, None],
            );
            if expected {
                let realized = built.expect("a set column");
                let checked = checked.expect("an independent set column");
                assert_eq!(
                    (&checked.storage, &checked.domain),
                    (&realized.storage, &realized.domain)
                );
            } else {
                assert_eq!(
                    built.expect_err("refused"),
                    ("PIE-B1003", "set_row_equivalence_domain_unsupported")
                );
                assert_refused(checked, "set comparison domain");
            }
        }
    }
}

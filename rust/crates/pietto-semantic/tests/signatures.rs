//! `semantic.generic_compatibility` and `semantic.nullability_formulas` against the oracle:
//!
//! ```text
//! PIETTO_SIGNATURE_CASES=<dump_signatures.py OUT.txt> cargo test -p pietto-semantic --test integration signatures::
//! ```
//!
//! The case format is in `tools/semantic/dump_signatures.py`.

use crate::vectors;

use std::sync::Arc;

use pietto_semantic::semantic::generic_compatibility::{
    ConcreteTypeExpression, GenericSignature, LogicalTypeIdentity, OverloadSet, ParameterDefault,
    SignatureBindingResult, SignatureMismatch, SignatureParameter, TypeConstraint, TypeExpression,
    TypeVariable, VariableTypeExpression, bind_signature, select_overload,
};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind};
use pietto_semantic::semantic::nullability_formulas::{
    AlwaysNullableFormula, AnyNullableFormula, AnyOfFormula, NonNullFormula,
    NullabilityEvaluationContext, NullabilityEvaluationEvidence, NullabilityEvaluationResult,
    NullabilityFormula, NullableFormula, NullableIfDefaultOmittedFormula, SameAsArgumentFormula,
    SignatureResultFormula, evaluate_signature_result_nullability,
};
use pyvalue::PyError;

type R<T> = Result<T, PyError>;

fn ident(text: &str) -> R<Arc<LogicalTypeIdentity>> {
    let (name, kind) = text.split_once('@').unwrap();
    let kind = *TypeKind::ALL.iter().find(|k| k.value() == kind).unwrap();
    LogicalTypeIdentity::new(name, kind)
}

fn texpr(text: &str) -> R<TypeExpression> {
    Ok(match text.strip_prefix('=') {
        Some(concrete) => {
            TypeExpression::ConcreteTypeExpression(Arc::new(ConcreteTypeExpression {
                logical_type: ident(concrete)?,
            }))
        }
        None => {
            let expression = VariableTypeExpression {
                name: text[1..].to_owned(),
            };
            expression.__post_init__()?;
            TypeExpression::VariableTypeExpression(Arc::new(expression))
        }
    })
}

fn signature(tokens: &str) -> R<Arc<GenericSignature>> {
    let (mut variables, mut parameters, mut result) = (vec![], vec![], None);
    for token in tokens.split(';') {
        let (tag, body) = token.split_once(':').unwrap();
        match tag {
            "V" => {
                let mut parts = body.split('/');
                let name = parts.next().unwrap().to_owned();
                let constraints = parts
                    .filter(|c| !c.is_empty())
                    .map(|c| *TypeConstraint::ALL.iter().find(|k| k.value() == c).unwrap())
                    .collect();
                let variable = TypeVariable { name, constraints };
                variable.__post_init__()?;
                variables.push(Arc::new(variable));
            }
            "P" => {
                let (expr, flag) = body
                    .split_once('?')
                    .map_or((body, None), |(e, f)| (e, Some(f)));
                let parameter = SignatureParameter {
                    position: i64::try_from(parameters.len()).unwrap(),
                    type_expression: texpr(expr)?,
                    optional: flag.is_some(),
                    default: (flag == Some("o")).then_some(ParameterDefault::Omitted),
                };
                parameter.__post_init__()?;
                parameters.push(Arc::new(parameter));
            }
            _ => result = Some(texpr(body)?),
        }
    }
    GenericSignature::new(variables, parameters, result.unwrap())
}

fn args(text: &str) -> R<Vec<Option<Arc<LogicalTypeIdentity>>>> {
    text.split(',')
        .filter(|a| !a.is_empty())
        .map(|a| {
            if a == "-" {
                Ok(None)
            } else {
                ident(a).map(Some)
            }
        })
        .collect()
}

fn show_ident(t: &LogicalTypeIdentity) -> String {
    format!("{}@{}", t.name, t.kind.value())
}

fn py_bool(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

fn join<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    items.iter().map(f).collect::<Vec<_>>().join(",")
}

fn show_binding(result: &SignatureBindingResult) -> String {
    match result {
        SignatureBindingResult::SignatureMatch(m) => format!(
            "match b=[{}] r={} e=[{}] o=[{}]",
            join(&m.bindings, |x| format!(
                "{}:{}@{}",
                x.variable_name,
                show_ident(&x.logical_type),
                x.first_parameter_position
            )),
            show_ident(&m.result_type),
            join(&m.constraint_evidence, |x| format!(
                "{}:{}:{}@{}:{}",
                x.variable_name,
                show_ident(&x.logical_type),
                x.constraint.value(),
                x.parameter_position,
                py_bool(x.supported)
            )),
            join(&m.omitted_positions, i64::to_string),
        ),
        SignatureBindingResult::SignatureUnsupported(u) => match &u.mismatch {
            SignatureMismatch::ArityMismatch(m) => {
                format!("arity {} {} {}", m.minimum, m.maximum, m.actual)
            }
            SignatureMismatch::UnresolvedArgument(m) => {
                format!("unresolved {}", m.parameter_position)
            }
            SignatureMismatch::ConcreteTypeMismatch(m) => format!(
                "concrete {} {} {}",
                m.parameter_position,
                show_ident(&m.expected),
                show_ident(&m.actual)
            ),
            SignatureMismatch::RepeatedVariableMismatch(m) => format!(
                "repeated {} {} {} {}",
                m.parameter_position,
                m.variable_name,
                show_ident(&m.expected),
                show_ident(&m.actual)
            ),
            SignatureMismatch::ConstraintMismatch(m) => format!(
                "constraint {} {} {} {}",
                m.parameter_position,
                m.variable_name,
                show_ident(&m.logical_type),
                m.constraint.value()
            ),
            SignatureMismatch::UnboundResult(m) => format!("unbound {}", m.variable_name),
        },
    }
}

fn formula(text: &str) -> R<NullabilityFormula> {
    fn parse(text: &str, i: usize) -> R<(NullabilityFormula, usize)> {
        let rest = &text[i..];
        if rest.starts_with("nn") {
            return Ok((
                NullabilityFormula::NonNullFormula(Arc::new(NonNullFormula::new())),
                i + 2,
            ));
        }
        if rest.starts_with("nl") {
            return Ok((
                NullabilityFormula::NullableFormula(Arc::new(NullableFormula::new())),
                i + 2,
            ));
        }
        if rest.starts_with("al") {
            return Ok((
                NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new())),
                i + 2,
            ));
        }
        let c = rest.as_bytes()[0];
        if c == b'o' {
            let (left, i) = parse(text, i + 2)?;
            let (right, i) = parse(text, i + 1)?;
            return Ok((
                NullabilityFormula::AnyOfFormula(Arc::new(AnyOfFormula::new((left, right)))),
                i + 1,
            ));
        }
        let len = rest[1..]
            .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
            .unwrap_or(rest.len() - 1);
        let nums: Vec<i64> = rest[1..=len]
            .split('.')
            .map(|x| x.parse().unwrap())
            .collect();
        let end = i + 1 + len;
        Ok(match c {
            b's' => (
                NullabilityFormula::SameAsArgumentFormula(Arc::new(SameAsArgumentFormula::new(
                    nums[0],
                )?)),
                end,
            ),
            b'y' => (
                NullabilityFormula::AnyNullableFormula(Arc::new(AnyNullableFormula::new(nums)?)),
                end,
            ),
            _ => (
                NullabilityFormula::NullableIfDefaultOmittedFormula(Arc::new(
                    NullableIfDefaultOmittedFormula::new(nums[0])?,
                )),
                end,
            ),
        })
    }
    let (value, end) = parse(text, 0)?;
    assert_eq!(end, text.len(), "{text}");
    Ok(value)
}

fn show_evidence(e: &NullabilityEvaluationEvidence) -> String {
    format!(
        "{{{} {} a=[{}] d=[{}] c=[{}]}}",
        e.kind.value(),
        e.value.value(),
        join(&e.arguments, |x| format!(
            "{}:{}:{}:{}",
            x.parameter_position,
            py_bool(x.supplied),
            x.value.map_or("None", EffectiveNullability::value),
            x.contribution.value()
        )),
        e.default.as_ref().map_or(String::new(), |d| format!(
            "{}:{}:{}",
            d.parameter_position,
            py_bool(d.omitted),
            d.contribution.value()
        )),
        join(&e.children, |x| show_evidence(x)),
    )
}

fn run_nullability(sig: &str, f: &str, ctx: &str) -> R<String> {
    let association = SignatureResultFormula::new(signature(sig)?, formula(f)?)?;
    let (nulls, omitted) = ctx.split_once('/').unwrap();
    let nullabilities = nulls
        .chars()
        .map(|c| match c {
            'N' => EffectiveNullability::NonNull,
            'Y' => EffectiveNullability::Nullable,
            _ => EffectiveNullability::Unknown,
        })
        .collect();
    let omitted = omitted
        .split('.')
        .filter(|x| !x.is_empty())
        .map(|x| x.parse().unwrap())
        .collect();
    let context = NullabilityEvaluationContext::new(nullabilities, omitted)?;
    Ok(
        match evaluate_signature_result_nullability(&association, &context) {
            NullabilityEvaluationResult::NullabilityEvaluationMatch(m) => {
                format!("match {} {}", m.value.value(), show_evidence(&m.evidence))
            }
            NullabilityEvaluationResult::NullabilityEvaluationUnsupported(u) => format!(
                "unsupported {} {}",
                u.reason.value(),
                u.parameter_position
                    .map_or("None".to_owned(), |p| p.to_string())
            ),
        },
    )
}

fn guard(result: R<String>) -> String {
    result.unwrap_or_else(|e| format!("E:{}:{}", e.kind.name(), e.message))
}

fn actual(kind: &str, input: &str) -> String {
    let parts: Vec<&str> = input.split(" ## ").collect();
    match kind {
        "B" => guard(
            signature(parts[0])
                .and_then(|s| Ok(show_binding(&bind_signature(&s, &args(parts[1])?)))),
        ),
        "S" => guard((|| {
            let signatures = parts[0]
                .split(" || ")
                .filter(|s| !s.is_empty())
                .map(signature)
                .collect::<R<Vec<_>>>()?;
            let selection = select_overload(&OverloadSet { signatures }, &args(parts[1])?);
            let shown: Vec<String> = selection
                .evaluations
                .iter()
                .map(|e| show_binding(&e.result))
                .collect();
            Ok(format!(
                "{} | {}",
                selection.outcome.value(),
                shown.join(" | ")
            ))
        })()),
        _ => guard(run_nullability(parts[0], parts[1], parts[2])),
    }
}

#[test]
fn oracle_signature_cases() {
    let text = vectors::oracle_text("PIETTO_SIGNATURE_CASES", "signatures.txt.zst");
    let (mut total, mut failures) = (0, vec![]);
    for line in text.lines() {
        let (kind, rest) = line.split_once(' ').unwrap();
        let (input, expected) = rest.split_once(" => ").unwrap();
        total += 1;
        let got = actual(kind, input);
        if got != expected {
            failures.push(format!("{line}\n   got {got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} / {total} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    eprintln!("{total} / {total} signature cases equal");
}

/// `_require_identifier` takes `[A-Za-z_][A-Za-z0-9_]*` (lane mutgap-core3, mutsweep
/// semantic-280): the 0.2.3 oracle's `LogicalTypeIdentity(name=..., kind=TypeKind.ENUM)` accepts
/// `_x`, `_` and `x_1`, and refuses `1x` and `$x` with this ValueError.
#[test]
fn an_identifier_may_start_with_an_underscore_but_not_with_a_digit_or_a_symbol() {
    for name in ["_x", "_", "x_1"] {
        assert!(
            LogicalTypeIdentity::new(name, TypeKind::Enum).is_ok(),
            "{name}"
        );
    }
    for name in ["1x", "$x"] {
        let refused = LogicalTypeIdentity::new(name, TypeKind::Enum).expect_err(name);
        assert_eq!(
            refused.message,
            "logical type name must match [A-Za-z_][A-Za-z0-9_]*"
        );
    }
}

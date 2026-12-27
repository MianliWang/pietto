//! Mirror of `pietto.semantic.window_navigation_analysis` (`src/pietto/semantic/window_navigation_analysis.py`, 1014 lines; Pietto 191f0eed).
//!
//! Python's exact-type `TypeError` checks are Rust's types. A `ValueError` Python raises on a
//! malformed call (nobody catches it) is a panic with its text; the one Python's caller catches
//! (`resolve_window_function_modifiers`) is a `Result`.
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Expr, Id, LiteralValue, NameOrDotted, Nullability, TypeExpr, WindowExpr,
    WindowNthDirectionKind, WindowNullTreatmentKind,
};
use pietto_ast::window_identity::{WindowFunctionIdentity, WindowFunctionRole};
use pietto_diag::errors::{Diagnostic, Severity};
use pyvalue::{PyError, PyInt};

use crate::py::{
    FrameValueWindowComputationOrWindowComputationUnsupported as FrameValueOutcome,
    FrameValueWindowSemanticFactOrWindowExpressionUnsupported as FrameValueFactOutcome,
    LiteralExprOrParameterRefExpr as PositionExpr,
    NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr as BoundedExpr,
    NavigationWindowComputationOrWindowComputationUnsupported as NavigationOutcome,
    NavigationWindowSemanticFactOrWindowExpressionUnsupported as NavigationFactOutcome,
};
use crate::semantic::capability_facts::value_error;
use crate::semantic::decimal_types::{self, Digits};
use crate::semantic::expressions::{
    _builtin_value_type, _canonical_value_type, _is_canonical_builtin, _operand_digits,
    _with_digits, constants_follow, infer_row_expression,
};
use crate::semantic::generic_compatibility::{
    ConcreteTypeExpression, GenericSignature, LogicalTypeIdentity, ParameterDefault,
    SignatureBindingResult, SignatureParameter, TypeExpression, TypeVariable,
    VariableTypeExpression, bind_signature,
};
use crate::semantic::model::{
    EffectiveNullability, ResolvedType, RowSchema, TypeKind, ValueType, ValueTypeKind,
};
use crate::semantic::nullability_formulas::{
    AlwaysNullableFormula, AnyNullableFormula, AnyOfFormula, NullabilityEvaluationContext,
    NullabilityEvaluationResult, NullabilityFormula, NullableIfDefaultOmittedFormula,
    SameAsArgumentFormula, SignatureResultFormula, evaluate_signature_result_nullability,
};
use crate::semantic::window_semantics::{
    FrameValueFunctionKind, FrameValueWindowComputation, FrameValueWindowSemanticFact,
    NavigationDefaultFact, NavigationDirection, NavigationOffsetFact, NavigationWindowComputation,
    NavigationWindowSemanticFact, NthValuePositionFact, ResolvedWindowFunctionModifiers,
    WindowComputationUnsupported, WindowExpressionSemanticFact, WindowExpressionStage,
    WindowExpressionUnsupported, WindowFunctionFramePolicy, WindowFunctionFramePolicyKind,
    WindowNthDirection, WindowNullTreatment, WindowOccurrenceIdentity, WindowResultAvailability,
    WindowResultAvailabilityKind, checked,
};

type TypeExpansions = IndexMap<Id<TypeExpr>, Arc<ResolvedType>>;

/// A builtin `WindowFunctionIdentity(namespace=(), name=name, role=WINDOW_FUNCTION)`.
pub(crate) fn builtin_identity(name: &str) -> WindowFunctionIdentity {
    WindowFunctionIdentity {
        namespace: Vec::new(),
        name: name.to_owned(),
        role: WindowFunctionRole::WindowFunction,
    }
}

fn signature_parameter(
    position: i64,
    type_expression: TypeExpression,
    default: Option<ParameterDefault>,
) -> Arc<SignatureParameter> {
    let parameter = SignatureParameter {
        position,
        type_expression,
        optional: default.is_some(),
        default,
    };
    parameter
        .__post_init__()
        .expect("a module signature parameter is valid");
    Arc::new(parameter)
}

fn int_parameter(position: i64, default: Option<ParameterDefault>) -> Arc<SignatureParameter> {
    signature_parameter(
        position,
        TypeExpression::ConcreteTypeExpression(Arc::new(ConcreteTypeExpression {
            logical_type: Arc::clone(&_INT_IDENTITY),
        })),
        default,
    )
}

fn t_parameter(position: i64, default: Option<ParameterDefault>) -> Arc<SignatureParameter> {
    signature_parameter(
        position,
        TypeExpression::VariableTypeExpression(Arc::clone(&_TYPE_REFERENCE)),
        default,
    )
}

fn t_signature(parameters: Vec<Arc<SignatureParameter>>) -> Arc<GenericSignature> {
    GenericSignature::new(
        vec![Arc::clone(&_TYPE_VARIABLE)],
        parameters,
        TypeExpression::VariableTypeExpression(Arc::clone(&_TYPE_REFERENCE)),
    )
    .expect("a module signature is valid")
}

fn result_formula(
    signature: &Arc<GenericSignature>,
    nullability: NullabilityFormula,
) -> Arc<SignatureResultFormula> {
    SignatureResultFormula::new(Arc::clone(signature), nullability)
        .expect("a module result formula is valid")
}

fn always_nullable() -> NullabilityFormula {
    NullabilityFormula::AlwaysNullableFormula(Arc::new(AlwaysNullableFormula::new()))
}

/// py: `semantic/window_navigation_analysis.py:77`
pub static _INT_IDENTITY: LazyLock<Arc<LogicalTypeIdentity>> = LazyLock::new(|| {
    LogicalTypeIdentity::new("Int", TypeKind::Builtin).expect("Int is an identifier")
});

/// py: `semantic/window_navigation_analysis.py:78`
pub static _TYPE_VARIABLE: LazyLock<Arc<TypeVariable>> = LazyLock::new(|| {
    Arc::new(TypeVariable {
        name: "T".to_owned(),
        constraints: Vec::new(),
    })
});

/// py: `semantic/window_navigation_analysis.py:79`
pub static _TYPE_REFERENCE: LazyLock<Arc<VariableTypeExpression>> = LazyLock::new(|| {
    Arc::new(VariableTypeExpression {
        name: "T".to_owned(),
    })
});

/// py: `semantic/window_navigation_analysis.py:80`
pub static _NAVIGATION_SIGNATURE: LazyLock<Arc<GenericSignature>> = LazyLock::new(|| {
    t_signature(vec![
        t_parameter(0, None),
        int_parameter(1, Some(ParameterDefault::Omitted)),
        t_parameter(2, Some(ParameterDefault::Omitted)),
    ])
});

/// py: `semantic/window_navigation_analysis.py:99`
pub static _BOUNDARY_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> = LazyLock::new(|| {
    result_formula(
        &_NAVIGATION_SIGNATURE,
        NullabilityFormula::AnyOfFormula(Arc::new(AnyOfFormula::new((
            NullabilityFormula::AnyNullableFormula(Arc::new(
                AnyNullableFormula::new(vec![0, 2]).expect("two positions"),
            )),
            NullabilityFormula::NullableIfDefaultOmittedFormula(Arc::new(
                NullableIfDefaultOmittedFormula::new(2).expect("a position"),
            )),
        )))),
    )
});

/// py: `semantic/window_navigation_analysis.py:108`
pub static _ZERO_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> = LazyLock::new(|| {
    result_formula(
        &_NAVIGATION_SIGNATURE,
        NullabilityFormula::SameAsArgumentFormula(Arc::new(
            SameAsArgumentFormula::new(0).expect("a position"),
        )),
    )
});

/// py: `semantic/window_navigation_analysis.py:112`
pub static _ZERO_ALWAYS_NULL_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| result_formula(&_NAVIGATION_SIGNATURE, always_nullable()));

/// py: `semantic/window_navigation_analysis.py:116`
pub static _FRAME_VALUE_SIGNATURE: LazyLock<Arc<GenericSignature>> =
    LazyLock::new(|| t_signature(vec![t_parameter(0, None)]));

/// py: `semantic/window_navigation_analysis.py:121`
pub static _NTH_VALUE_SIGNATURE: LazyLock<Arc<GenericSignature>> =
    LazyLock::new(|| t_signature(vec![t_parameter(0, None), int_parameter(1, None)]));

/// py: `semantic/window_navigation_analysis.py:132`
pub static _FRAME_VALUE_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| result_formula(&_FRAME_VALUE_SIGNATURE, always_nullable()));

/// py: `semantic/window_navigation_analysis.py:136`
pub static _NTH_VALUE_RESULT_FORMULA: LazyLock<Arc<SignatureResultFormula>> =
    LazyLock::new(|| result_formula(&_NTH_VALUE_SIGNATURE, always_nullable()));

/// py: `semantic/window_navigation_analysis.py:141`
pub static _NAVIGATION_IDENTITIES: LazyLock<Vec<(WindowFunctionIdentity, NavigationDirection)>> =
    LazyLock::new(|| {
        vec![
            (builtin_identity("lag"), NavigationDirection::Lag),
            (builtin_identity("lead"), NavigationDirection::Lead),
        ]
    });

/// py: `semantic/window_navigation_analysis.py:159`
pub static _FRAME_VALUE_IDENTITIES: LazyLock<
    Vec<(WindowFunctionIdentity, FrameValueFunctionKind)>,
> = LazyLock::new(|| {
    vec![
        (
            builtin_identity("first_value"),
            FrameValueFunctionKind::FirstValue,
        ),
        (
            builtin_identity("last_value"),
            FrameValueFunctionKind::LastValue,
        ),
        (
            builtin_identity("nth_value"),
            FrameValueFunctionKind::NthValue,
        ),
    ]
});

/// py: `semantic/window_navigation_analysis.py:185`
pub type BoundedNavigationExpression = BoundedExpr;

/// `expression` as a `BoundedNavigationExpression`, when it is one of its four forms.
pub(crate) fn bounded(expression: Expr) -> Option<BoundedExpr> {
    Some(match expression {
        Expr::NameExpr(id) => BoundedExpr::NameExpr(id),
        Expr::DottedNameExpr(id) => BoundedExpr::DottedNameExpr(id),
        Expr::LiteralExpr(id) => BoundedExpr::LiteralExpr(id),
        Expr::ParameterRefExpr(id) => BoundedExpr::ParameterRefExpr(id),
        _ => return None,
    })
}

/// The `int` value of an `int` literal (`type(e) is LiteralExpr and type(e.value) is int`).
pub(crate) fn int_literal(ast: &Ast, expression: Expr) -> Option<PyInt> {
    let Expr::LiteralExpr(literal) = expression else {
        return None;
    };
    let LiteralValue::Int(value) = &ast.get(literal).value else {
        return None;
    };
    Some(value.clone())
}

/// py: `semantic/window_navigation_analysis.py:190`
pub fn _is_count_parameter(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::ParameterRefExpr(id)
        if ast.get(id).type_name == "Int" && ast.get(id).nullability == Nullability::NotNull)
}

/// py: `semantic/window_navigation_analysis.py:200`
pub fn navigation_window_function_frame_policy(
    identity: &WindowFunctionIdentity,
) -> Option<Arc<WindowFunctionFramePolicy>> {
    let navigation = _NAVIGATION_IDENTITIES
        .iter()
        .filter(|(registered, _)| registered == identity)
        .map(|(registered, _)| {
            (
                registered,
                WindowFunctionFramePolicyKind::FrameInsensitiveExplicitForbidden,
            )
        });
    let frame_value = _FRAME_VALUE_IDENTITIES
        .iter()
        .filter(|(registered, _)| registered == identity)
        .map(|(registered, _)| (registered, WindowFunctionFramePolicyKind::FrameSensitive));
    let matches: Vec<_> = navigation.chain(frame_value).collect();
    if matches.len() > 1 {
        panic!("ValueError: navigation frame policy identity must be unique");
    }
    matches.first().map(|(identity, kind)| {
        Arc::new(WindowFunctionFramePolicy {
            identity: Arc::new((*identity).clone()),
            kind: *kind,
        })
    })
}

/// The registered value whose identity the window has, called by its plain name.
fn registered<T: Copy>(
    ast: &Ast,
    expression: Id<WindowExpr>,
    table: &[(WindowFunctionIdentity, T)],
) -> Option<T> {
    let window = ast.get(expression);
    let NameOrDotted::NameExpr(callee) = ast.get(window.call).callee else {
        return None;
    };
    table
        .iter()
        .find(|(identity, _)| window.identity == *identity && ast.get(callee).name == identity.name)
        .map(|(_, value)| *value)
}

/// py: `semantic/window_navigation_analysis.py:227`
pub fn navigation_direction(ast: &Ast, expression: Id<WindowExpr>) -> Option<NavigationDirection> {
    registered(ast, expression, &_NAVIGATION_IDENTITIES)
}

/// py: `semantic/window_navigation_analysis.py:241`
pub fn frame_value_function(
    ast: &Ast,
    expression: Id<WindowExpr>,
) -> Option<FrameValueFunctionKind> {
    registered(ast, expression, &_FRAME_VALUE_IDENTITIES)
}

const NULL_TREATMENT_FUNCTIONS: [&str; 5] =
    ["lag", "lead", "first_value", "last_value", "nth_value"];

/// py: `semantic/window_navigation_analysis.py:255`: `Err` is the `ValueError` Python raises
/// for an inapplicable modifier (its caller turns it into a diagnostic).
pub fn resolve_window_function_modifiers(
    ast: &Ast,
    expression: Id<WindowExpr>,
) -> Result<Arc<ResolvedWindowFunctionModifiers>, PyError> {
    if let Some(error) = window_function_modifier_error(ast, expression) {
        return Err(value_error(error));
    }
    let window = ast.get(expression);
    let name = window.identity.name.as_str();
    let null_treatment = NULL_TREATMENT_FUNCTIONS.contains(&name).then(|| {
        if window
            .null_treatment
            .is_none_or(|authored| ast.get(authored).kind == WindowNullTreatmentKind::Respect)
        {
            WindowNullTreatment::RespectNulls
        } else {
            WindowNullTreatment::IgnoreNulls
        }
    });
    let nth_direction = (name == "nth_value").then(|| {
        if window
            .nth_direction
            .is_none_or(|authored| ast.get(authored).kind == WindowNthDirectionKind::First)
        {
            WindowNthDirection::FromFirst
        } else {
            WindowNthDirection::FromLast
        }
    });
    let modifiers = ResolvedWindowFunctionModifiers {
        identity: Arc::new(window.identity.clone()),
        authored_null_treatment: window.null_treatment,
        null_treatment,
        authored_nth_direction: window.nth_direction,
        nth_direction,
    };
    checked(modifiers, |modifiers| modifiers.__post_init__(ast))
}

/// py: `semantic/window_navigation_analysis.py:296`
pub fn window_function_modifier_error(ast: &Ast, expression: Id<WindowExpr>) -> Option<String> {
    let window = ast.get(expression);
    let name = window.identity.name.as_str();
    if window.null_treatment.is_some() && !NULL_TREATMENT_FUNCTIONS.contains(&name) {
        return Some(format!("{name} forbids NULL treatment"));
    }
    if window.nth_direction.is_some() && name != "nth_value" {
        return Some(format!("{name} forbids FROM direction"));
    }
    None
}

/// `infer_row_expression(expression, ..., report_unknown_name=True, ...)` as both argument
/// analyses call it.
#[allow(clippy::ptr_arg)]
fn infer(
    ast: &Ast,
    expression: Expr,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
) -> Arc<ValueType> {
    infer_row_expression(
        ast,
        expression,
        input_schema,
        value_types,
        diagnostics,
        true,
        Some(if allow_qualified_fields {
            field_qualifier
        } else {
            ""
        }),
        bare_value_types,
        None,
        None,
        None,
        None,
        None,
        &[],
    )
}

/// py: `semantic/window_navigation_analysis.py:316`
pub fn analyze_navigation_computation_arguments(
    ast: &Ast,
    expression: Id<WindowExpr>,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    modifiers: &Arc<ResolvedWindowFunctionModifiers>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
    type_expansions: Option<&TypeExpansions>,
    computed_let_names: &BTreeSet<String>,
) -> NavigationOutcome {
    let unsupported = |diagnostics: &mut Vec<Arc<Diagnostic>>, reason: &str, message: &str| {
        NavigationOutcome::WindowComputationUnsupported(_unsupported(
            ast,
            expression,
            reason,
            diagnostics,
            message,
        ))
    };
    let after_inference =
        |diagnostics: &mut Vec<Arc<Diagnostic>>, before: usize, reason: &str, message: &str| {
            NavigationOutcome::WindowComputationUnsupported(_unsupported_after_inference(
                ast,
                expression,
                reason,
                diagnostics,
                before,
                message,
            ))
        };
    let Some(direction) = navigation_direction(ast, expression) else {
        panic!("ValueError: navigation argument analysis requires lag or lead");
    };
    let window = ast.get(expression);
    let arguments = &ast.get(window.call).arguments;
    if !(1..=3).contains(&arguments.len()) {
        panic!("ValueError: navigation arity must be validated before arguments");
    }
    let name = direction.value();
    let joined = input_schema.joined;

    let value_expression = arguments[0];
    let Some(value_bounded) = bounded(value_expression).filter(|_| {
        _is_bounded_value_expression(
            ast,
            value_expression,
            field_qualifier,
            allow_qualified_fields,
            joined,
        ) && !_names_computed_let(ast, value_expression, computed_let_names)
    }) else {
        return unsupported(
            diagnostics,
            "navigation value must be a direct field or scalar literal",
            &format!(
                "Invalid arguments for function {name}: value must be a direct field or Bool, \
                 Text, Int, Float, Decimal, or NULL literal{}",
                _computed_let_suffix(ast, value_expression, computed_let_names)
            ),
        );
    };
    let value_before = diagnostics.len();
    let inferred = infer(
        ast,
        value_expression,
        input_schema,
        field_qualifier,
        value_types,
        diagnostics,
        bare_value_types,
        allow_qualified_fields,
    );
    let value_type = _canonical_value_type(ast, &inferred, type_expansions, false);
    let value_always_null = _is_null_literal(ast, value_expression);
    if !value_always_null && !_has_concrete_type(&value_type) {
        return after_inference(
            diagnostics,
            value_before,
            "navigation value type must be concrete",
            &format!("Invalid arguments for function {name}: value type must be concrete"),
        );
    }

    let call_span = ast.get(window.call).span.clone();
    let offset_fact = if arguments.len() == 1 {
        NavigationOffsetFact {
            expression: None,
            effective_value: Some(PyInt::from(1)),
            span: call_span.clone(),
        }
    } else {
        let offset_expression = arguments[1];
        if _is_count_parameter(ast, offset_expression) {
            let Expr::ParameterRefExpr(parameter) = offset_expression else {
                unreachable!("a count parameter is a ParameterRefExpr");
            };
            NavigationOffsetFact {
                expression: Some(PositionExpr::ParameterRefExpr(parameter)),
                effective_value: None,
                span: ast.get(parameter).span.clone(),
            }
        } else {
            match (offset_expression, int_literal(ast, offset_expression)) {
                (Expr::LiteralExpr(literal), Some(value)) if value >= PyInt::from(0) => {
                    NavigationOffsetFact {
                        expression: Some(PositionExpr::LiteralExpr(literal)),
                        effective_value: Some(value),
                        span: ast.get(literal).span.clone(),
                    }
                }
                _ => {
                    return unsupported(
                        diagnostics,
                        "navigation offset must be a nonnegative integer literal",
                        &format!(
                            "Invalid arguments for function {name}: offset must be a \
                             nonnegative integer literal"
                        ),
                    );
                }
            }
        }
    };
    let offset_fact = checked(offset_fact, |fact| fact.__post_init__(ast))
        .expect("a navigation offset fact retains its literal");

    let mut default_type: Option<Arc<ValueType>> = None;
    let mut default_always_null = false;
    let default_before = diagnostics.len();
    let default_fact = if arguments.len() < 3 {
        NavigationDefaultFact {
            expression: None,
            value_type: None,
            always_null: false,
            span: call_span,
        }
    } else {
        let default_expression = arguments[2];
        let Some(default_bounded) = bounded(default_expression).filter(|_| {
            _is_bounded_value_expression(
                ast,
                default_expression,
                field_qualifier,
                allow_qualified_fields,
                joined,
            ) && !_names_computed_let(ast, default_expression, computed_let_names)
        }) else {
            return unsupported(
                diagnostics,
                "navigation default must be a direct field or scalar literal",
                &format!(
                    "Invalid arguments for function {name}: default must be a direct field or \
                     Bool, Text, Int, Float, Decimal, or NULL literal{}",
                    _computed_let_suffix(ast, default_expression, computed_let_names)
                ),
            );
        };
        let inferred = infer(
            ast,
            default_expression,
            input_schema,
            field_qualifier,
            value_types,
            diagnostics,
            bare_value_types,
            allow_qualified_fields,
        );
        let mut types = [inferred, value_type.clone()];
        constants_follow(
            ast,
            &[default_expression],
            &mut types,
            value_types,
            type_expansions,
        );
        // Beside a Decimal an `Int` number is one, as in `coalesce`.
        if matches!(default_expression, Expr::LiteralExpr(_))
            && _is_canonical_builtin(ast, &types[0], "Int", type_expansions)
            && _is_canonical_builtin(ast, &types[1], "Decimal", type_expansions)
        {
            let digits = _operand_digits(ast, &types[0], type_expansions);
            let decimal = _builtin_value_type("Decimal", types[0].nullability);
            types[0] = _with_digits(decimal, Digits(digits, false));
            value_types.insert(default_expression, Arc::clone(&types[0]));
        }
        let canonical = _canonical_value_type(ast, &types[0], type_expansions, false);
        default_always_null = _is_null_literal(ast, default_expression);
        if !default_always_null && !_has_concrete_type(&canonical) {
            return after_inference(
                diagnostics,
                default_before,
                "navigation default type must be concrete",
                &format!("Invalid arguments for function {name}: default type must be concrete"),
            );
        }
        default_type = Some(Arc::clone(&canonical));
        NavigationDefaultFact {
            expression: Some(default_bounded),
            value_type: Some(canonical),
            always_null: default_always_null,
            span: crate::py::span(ast, default_expression.raw()).clone(),
        }
    };
    let default_fact = checked(default_fact, |fact| fact.__post_init__(ast))
        .expect("a navigation default fact retains its expression");

    let value_identity = (!value_always_null).then(|| _logical_type_identity(Some(&value_type)));
    let default_identity = (!(default_fact.omitted() || default_always_null))
        .then(|| _logical_type_identity(default_type.as_ref()));
    let Some(binding_identity) = value_identity.clone().or_else(|| default_identity.clone()) else {
        return unsupported(
            diagnostics,
            "navigation type variable T is unbound",
            &format!(
                "Invalid arguments for function {name}: type variable T requires a non-NULL \
                 value or default"
            ),
        );
    };

    let mut signature_arguments = vec![Some(
        value_identity.unwrap_or_else(|| Arc::clone(&binding_identity)),
    )];
    if arguments.len() >= 2 {
        signature_arguments.push(Some(Arc::clone(&_INT_IDENTITY)));
    }
    if arguments.len() == 3 {
        signature_arguments.push(Some(default_identity.unwrap_or(binding_identity)));
    }
    let SignatureBindingResult::SignatureMatch(signature_result) =
        bind_signature(&_NAVIGATION_SIGNATURE, &signature_arguments)
    else {
        return unsupported(
            diagnostics,
            "navigation value and default types must match exactly",
            &format!(
                "Invalid arguments for function {name}: value and default must have the same \
                 exact type"
            ),
        );
    };

    let mut argument_nullabilities = vec![if value_always_null {
        EffectiveNullability::Nullable
    } else {
        value_type.nullability
    }];
    if arguments.len() >= 2 {
        argument_nullabilities.push(EffectiveNullability::NonNull);
    }
    if arguments.len() == 3 {
        let default_type = default_type.as_ref().expect("a supplied default is typed");
        argument_nullabilities.push(if default_always_null {
            EffectiveNullability::Nullable
        } else {
            default_type.nullability
        });
    }
    let zero = offset_fact.effective_value == Some(PyInt::from(0));
    let formula = if zero && value_always_null {
        &*_ZERO_ALWAYS_NULL_RESULT_FORMULA
    } else if zero {
        &*_ZERO_RESULT_FORMULA
    } else {
        &*_BOUNDARY_RESULT_FORMULA
    };
    let context = NullabilityEvaluationContext::new(
        argument_nullabilities,
        signature_result.omitted_positions.clone(),
    )
    .expect("navigation nullability context is valid");
    let NullabilityEvaluationResult::NullabilityEvaluationMatch(nullability_result) =
        evaluate_signature_result_nullability(formula, &context)
    else {
        panic!("AssertionError: navigation nullability formula must evaluate");
    };

    // The type T is bound to, an enum's declaration included, as for first_value.
    let bound_type = if value_always_null {
        default_type
            .as_ref()
            .expect("a NULL value binds T by its default")
    } else {
        &value_type
    };
    let result_type = ValueType {
        resolved_type: Arc::clone(&bound_type.resolved_type),
        nullability: nullability_result.value,
        kind: ValueTypeKind::Known,
        // The value or its default.
        digits: match &default_type {
            Some(default) if !(value_always_null || default_always_null) => Digits::of(
                (value_type.digits.0)
                    .zip(default.digits.0)
                    .map(|(value, default)| decimal_types::branches(&[value, default]).digits),
                &[value_type.digits, default.digits],
                false,
            ),
            _ => bound_type.digits,
        },
    };
    let result = checked(
        WindowResultAvailability {
            kind: WindowResultAvailabilityKind::Concrete,
            value_type: Some(Arc::new(result_type)),
            reason: None,
        },
        WindowResultAvailability::__post_init__,
    )
    .expect("a navigation result is concrete");
    let computation = NavigationWindowComputation {
        expression,
        direction,
        value_expression: value_bounded,
        value_type,
        value_always_null,
        modifiers: Arc::clone(modifiers),
        offset_fact,
        default_fact,
        signature_match: signature_result,
        nullability_match: nullability_result,
        result,
    };
    NavigationOutcome::NavigationWindowComputation(
        checked(computation, |computation| computation.__post_init__(ast))
            .expect("a navigation computation retains its semantics"),
    )
}

/// The occurrence's common semantic fact for one computation's result.
fn occurrence_fact(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    expression: Id<WindowExpr>,
    result: &Arc<WindowResultAvailability>,
) -> Arc<WindowExpressionSemanticFact> {
    checked(
        WindowExpressionSemanticFact {
            occurrence: Arc::clone(occurrence),
            expression,
            identity: Arc::new(ast.get(expression).identity.clone()),
            result: Arc::clone(result),
            stage: WindowExpressionStage::Window,
        },
        |fact| fact.__post_init__(ast),
    )
    .expect("a window semantic fact retains its occurrence")
}

/// The occurrence's unsupported wrapper of a refused computation.
fn occurrence_unsupported(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    refused: &WindowComputationUnsupported,
) -> Arc<WindowExpressionUnsupported> {
    checked(
        WindowExpressionUnsupported {
            occurrence: Arc::clone(occurrence),
            expression: refused.expression,
            identity: Arc::clone(&refused.identity),
            reason: refused.reason.clone(),
        },
        |unsupported| unsupported.__post_init__(ast),
    )
    .expect("a window rejection retains its occurrence")
}

/// py: `semantic/window_navigation_analysis.py:618`
pub fn _navigation_semantic_fact_from_computation(
    ast: &Ast,
    semantic_fact: &Arc<WindowExpressionSemanticFact>,
    computation: &Arc<NavigationWindowComputation>,
) -> Arc<NavigationWindowSemanticFact> {
    if semantic_fact.expression != computation.expression
        || !Arc::ptr_eq(&semantic_fact.result, &computation.result)
    {
        panic!("ValueError: navigation occurrence wrapper requires the common core");
    }
    checked(
        NavigationWindowSemanticFact {
            semantic_fact: Arc::clone(semantic_fact),
            direction: computation.direction,
            value_expression: computation.value_expression.clone(),
            value_type: Arc::clone(&computation.value_type),
            value_always_null: computation.value_always_null,
            modifiers: Arc::clone(&computation.modifiers),
            offset_fact: Arc::clone(&computation.offset_fact),
            default_fact: Arc::clone(&computation.default_fact),
            signature_match: Arc::clone(&computation.signature_match),
            nullability_match: Arc::clone(&computation.nullability_match),
        },
        |fact| fact.__post_init__(ast),
    )
    .expect("a navigation fact retains its computation")
}

/// py: `semantic/window_navigation_analysis.py:642`
pub fn analyze_navigation_arguments(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    expression: Id<WindowExpr>,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    modifiers: &Arc<ResolvedWindowFunctionModifiers>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
) -> NavigationFactOutcome {
    match analyze_navigation_computation_arguments(
        ast,
        expression,
        input_schema,
        field_qualifier,
        value_types,
        diagnostics,
        modifiers,
        bare_value_types,
        allow_qualified_fields,
        None,
        &BTreeSet::new(),
    ) {
        NavigationOutcome::WindowComputationUnsupported(refused) => {
            NavigationFactOutcome::WindowExpressionUnsupported(occurrence_unsupported(
                ast, occurrence, &refused,
            ))
        }
        NavigationOutcome::NavigationWindowComputation(result) => {
            let semantic_fact = occurrence_fact(ast, occurrence, result.expression, &result.result);
            NavigationFactOutcome::NavigationWindowSemanticFact(
                _navigation_semantic_fact_from_computation(ast, &semantic_fact, &result),
            )
        }
    }
}

/// py: `semantic/window_navigation_analysis.py:685`
pub fn analyze_frame_value_computation_arguments(
    ast: &Ast,
    expression: Id<WindowExpr>,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    modifiers: &Arc<ResolvedWindowFunctionModifiers>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
    type_expansions: Option<&TypeExpansions>,
    computed_let_names: &BTreeSet<String>,
) -> FrameValueOutcome {
    let Some(function) = frame_value_function(ast, expression) else {
        panic!("ValueError: frame-value argument analysis requires an exact identity");
    };
    let window = ast.get(expression);
    let arguments = &ast.get(window.call).arguments;
    let expected_arity = if function == FrameValueFunctionKind::NthValue {
        2
    } else {
        1
    };
    if arguments.len() != expected_arity {
        panic!("ValueError: frame-value arity must be validated before arguments");
    }
    let name = function.value();

    let value_expression = arguments[0];
    let Some(value_bounded) = bounded(value_expression).filter(|_| {
        _is_bounded_value_expression(
            ast,
            value_expression,
            field_qualifier,
            allow_qualified_fields,
            input_schema.joined,
        ) && !_names_computed_let(ast, value_expression, computed_let_names)
    }) else {
        return FrameValueOutcome::WindowComputationUnsupported(_unsupported(
            ast,
            expression,
            "frame-value input must be a direct field or scalar literal",
            diagnostics,
            &format!(
                "Invalid arguments for function {name}: value must be a direct field or Bool, \
                 Text, Int, Float, Decimal, or NULL literal{}",
                _computed_let_suffix(ast, value_expression, computed_let_names)
            ),
        ));
    };
    let value_before = diagnostics.len();
    let inferred = infer(
        ast,
        value_expression,
        input_schema,
        field_qualifier,
        value_types,
        diagnostics,
        bare_value_types,
        allow_qualified_fields,
    );
    let value_type = _canonical_value_type(ast, &inferred, type_expansions, false);
    if _is_null_literal(ast, value_expression) || !_has_concrete_type(&value_type) {
        return FrameValueOutcome::WindowComputationUnsupported(_unsupported_after_inference(
            ast,
            expression,
            "frame-value input type must be concrete",
            diagnostics,
            value_before,
            &format!("Invalid arguments for function {name}: value type must be concrete"),
        ));
    }

    let mut position_fact: Option<Arc<NthValuePositionFact>> = None;
    let mut signature = &*_FRAME_VALUE_SIGNATURE;
    let mut signature_arguments = vec![Some(_logical_type_identity(Some(&value_type)))];
    let mut formula = &*_FRAME_VALUE_RESULT_FORMULA;
    if function == FrameValueFunctionKind::NthValue {
        let position = arguments[1];
        let position_expression = match position {
            Expr::ParameterRefExpr(parameter) if _is_count_parameter(ast, position) => {
                PositionExpr::ParameterRefExpr(parameter)
            }
            Expr::LiteralExpr(literal)
                if int_literal(ast, position).is_some_and(|value| value >= PyInt::from(1)) =>
            {
                PositionExpr::LiteralExpr(literal)
            }
            _ => {
                return FrameValueOutcome::WindowComputationUnsupported(_unsupported(
                    ast,
                    expression,
                    "nth_value position must be a positive integer literal",
                    diagnostics,
                    "Invalid arguments for function nth_value: position must be a positive \
                     integer literal",
                ));
            }
        };
        position_fact = Some(
            checked(
                NthValuePositionFact {
                    expression: position_expression,
                    effective_value: int_literal(ast, position),
                },
                |fact| fact.__post_init__(ast),
            )
            .expect("an nth_value position fact retains its literal"),
        );
        let position_type = infer(
            ast,
            position,
            input_schema,
            field_qualifier,
            value_types,
            diagnostics,
            bare_value_types,
            allow_qualified_fields,
        );
        if *_logical_type_identity(Some(&position_type)) != **_INT_IDENTITY
            || position_type.nullability != EffectiveNullability::NonNull
        {
            panic!("AssertionError: nth_value position must retain exact Int typing");
        }
        signature = &*_NTH_VALUE_SIGNATURE;
        signature_arguments.push(Some(Arc::clone(&_INT_IDENTITY)));
        formula = &*_NTH_VALUE_RESULT_FORMULA;
    }

    let SignatureBindingResult::SignatureMatch(signature_result) =
        bind_signature(signature, &signature_arguments)
    else {
        panic!("AssertionError: frame-value signature must bind");
    };
    let mut argument_nullabilities = vec![value_type.nullability];
    if position_fact.is_some() {
        argument_nullabilities.push(EffectiveNullability::NonNull);
    }
    let context = NullabilityEvaluationContext::new(argument_nullabilities, Vec::new())
        .expect("frame-value nullability context is valid");
    let NullabilityEvaluationResult::NullabilityEvaluationMatch(nullability_result) =
        evaluate_signature_result_nullability(formula, &context)
    else {
        panic!("AssertionError: frame-value nullability formula must evaluate");
    };
    let result = checked(
        WindowResultAvailability {
            kind: WindowResultAvailabilityKind::Concrete,
            value_type: Some(Arc::new(ValueType {
                resolved_type: Arc::clone(&value_type.resolved_type),
                nullability: nullability_result.value,
                kind: ValueTypeKind::Known,
                digits: value_type.digits,
            })),
            reason: None,
        },
        WindowResultAvailability::__post_init__,
    )
    .expect("a frame-value result is concrete");
    let computation = FrameValueWindowComputation {
        expression,
        function,
        value_expression: value_bounded,
        value_type,
        position_fact,
        modifiers: Arc::clone(modifiers),
        signature_match: signature_result,
        result,
    };
    FrameValueOutcome::FrameValueWindowComputation(
        checked(computation, |computation| computation.__post_init__(ast))
            .expect("a frame-value computation retains its semantics"),
    )
}

/// py: `semantic/window_navigation_analysis.py:835`
pub fn _frame_value_semantic_fact_from_computation(
    ast: &Ast,
    semantic_fact: &Arc<WindowExpressionSemanticFact>,
    computation: &Arc<FrameValueWindowComputation>,
) -> Arc<FrameValueWindowSemanticFact> {
    if semantic_fact.expression != computation.expression
        || !Arc::ptr_eq(&semantic_fact.result, &computation.result)
    {
        panic!("ValueError: frame-value occurrence wrapper requires the common core");
    }
    checked(
        FrameValueWindowSemanticFact {
            semantic_fact: Arc::clone(semantic_fact),
            function: computation.function,
            value_expression: computation.value_expression.clone(),
            value_type: Arc::clone(&computation.value_type),
            position_fact: computation.position_fact.clone(),
            modifiers: Arc::clone(&computation.modifiers),
            signature_match: Arc::clone(&computation.signature_match),
        },
        |fact| fact.__post_init__(ast),
    )
    .expect("a frame-value fact retains its computation")
}

/// py: `semantic/window_navigation_analysis.py:856`
pub fn analyze_frame_value_arguments(
    ast: &Ast,
    occurrence: &Arc<WindowOccurrenceIdentity>,
    expression: Id<WindowExpr>,
    input_schema: &Arc<RowSchema>,
    field_qualifier: &str,
    value_types: &mut IndexMap<Expr, Arc<ValueType>>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    modifiers: &Arc<ResolvedWindowFunctionModifiers>,
    bare_value_types: Option<&IndexMap<String, Arc<ValueType>>>,
    allow_qualified_fields: bool,
) -> FrameValueFactOutcome {
    match analyze_frame_value_computation_arguments(
        ast,
        expression,
        input_schema,
        field_qualifier,
        value_types,
        diagnostics,
        modifiers,
        bare_value_types,
        allow_qualified_fields,
        None,
        &BTreeSet::new(),
    ) {
        FrameValueOutcome::WindowComputationUnsupported(refused) => {
            FrameValueFactOutcome::WindowExpressionUnsupported(occurrence_unsupported(
                ast, occurrence, &refused,
            ))
        }
        FrameValueOutcome::FrameValueWindowComputation(result) => {
            let semantic_fact = occurrence_fact(ast, occurrence, result.expression, &result.result);
            FrameValueFactOutcome::FrameValueWindowSemanticFact(
                _frame_value_semantic_fact_from_computation(ast, &semantic_fact, &result),
            )
        }
    }
}

/// py: `semantic/window_navigation_analysis.py:899`
pub fn _is_bounded_value_expression(
    ast: &Ast,
    expression: Expr,
    field_qualifier: &str,
    allow_qualified_fields: bool,
    joined: bool,
) -> bool {
    match expression {
        Expr::NameExpr(_) | Expr::ParameterRefExpr(_) => true,
        // Over a joined row the first part is any binding; inference resolves it.
        Expr::DottedNameExpr(id) => {
            let parts = &ast.get(id).parts;
            parts.len() == 2 && (!allow_qualified_fields || joined || parts[0] == field_qualifier)
        }
        Expr::LiteralExpr(id) => matches!(
            ast.get(id).value,
            LiteralValue::None
                | LiteralValue::Bool(_)
                | LiteralValue::Str(_)
                | LiteralValue::Int(_)
                | LiteralValue::Float(_)
                | LiteralValue::Decimal(_)
        ),
        _ => false,
    }
}

/// py: `semantic/window_navigation_analysis.py:925`
pub fn _names_computed_let(ast: &Ast, expression: Expr, names: &BTreeSet<String>) -> bool {
    matches!(expression, Expr::NameExpr(id) if names.contains(&ast.get(id).name))
}

/// py: `semantic/window_navigation_analysis.py:929`: name the `let` an argument reads when
/// its value is no field.
pub fn _computed_let_suffix(ast: &Ast, expression: Expr, names: &BTreeSet<String>) -> String {
    match expression {
        Expr::NameExpr(id) if names.contains(&ast.get(id).name) => {
            format!(", not the `let` name {}", ast.get(id).name)
        }
        _ => String::new(),
    }
}

/// py: `semantic/window_navigation_analysis.py:939`
pub fn _is_null_literal(ast: &Ast, expression: Expr) -> bool {
    matches!(expression, Expr::LiteralExpr(id) if matches!(ast.get(id).value, LiteralValue::None))
}

/// py: `semantic/window_navigation_analysis.py:943`: whether the type is concrete; its
/// nullability may be unknown.
pub fn _has_concrete_type(value_type: &ValueType) -> bool {
    value_type.kind == ValueTypeKind::Known
        && matches!(
            value_type.resolved_type.kind,
            TypeKind::Builtin | TypeKind::Enum | TypeKind::Shape
        )
}

/// py: `semantic/window_navigation_analysis.py:953`
pub fn _logical_type_identity(value_type: Option<&Arc<ValueType>>) -> Arc<LogicalTypeIdentity> {
    let Some(value_type) = value_type.filter(|value_type| _has_concrete_type(value_type)) else {
        panic!("ValueError: logical identity requires one concrete value type");
    };
    LogicalTypeIdentity::new(
        &value_type.resolved_type.name,
        value_type.resolved_type.kind,
    )
    .expect("a concrete type name is an identifier")
}

/// py: `semantic/window_navigation_analysis.py:962`
pub fn _unsupported_after_inference(
    ast: &Ast,
    expression: Id<WindowExpr>,
    reason: &str,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    diagnostics_before: usize,
    message: &str,
) -> Arc<WindowComputationUnsupported> {
    if diagnostics.len() == diagnostics_before {
        _append_call_diagnostic(ast, diagnostics, ast.get(expression).call, message);
    }
    computation_unsupported(ast, expression, reason)
}

/// `WindowComputationUnsupported(expression=e, identity=e.identity, reason=reason)`.
pub(crate) fn computation_unsupported(
    ast: &Ast,
    expression: Id<WindowExpr>,
    reason: &str,
) -> Arc<WindowComputationUnsupported> {
    checked(
        WindowComputationUnsupported {
            expression,
            identity: Arc::new(ast.get(expression).identity.clone()),
            reason: reason.to_owned(),
        },
        |unsupported| unsupported.__post_init__(ast),
    )
    .expect("a window computation rejection has a reason")
}

/// py: `semantic/window_navigation_analysis.py:979`
pub fn _unsupported(
    ast: &Ast,
    expression: Id<WindowExpr>,
    reason: &str,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    message: &str,
) -> Arc<WindowComputationUnsupported> {
    _append_call_diagnostic(ast, diagnostics, ast.get(expression).call, message);
    computation_unsupported(ast, expression, reason)
}

/// py: `semantic/window_navigation_analysis.py:994`
pub fn _append_call_diagnostic(
    ast: &Ast,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
    call: Id<CallExpr>,
    message: &str,
) {
    diagnostics.push(Arc::new(crate::py::diagnostic(
        &ast.get(call).span,
        "PIE-S2104",
        Severity::Error,
        message,
        None,
    )));
}

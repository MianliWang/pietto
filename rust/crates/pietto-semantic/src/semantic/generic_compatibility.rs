//! Mirror of `pietto.semantic.generic_compatibility` (`src/pietto/semantic/generic_compatibility.py`, 724 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `semantic/generic_compatibility.py:13`
pub const _IDENTIFIER_PATTERN: &str = "[A-Za-z_][A-Za-z0-9_]*";

/// py: `semantic/generic_compatibility.py:14`
pub const _BUILTIN_NAMES: &[&str] = &[
    "Any",
    "Bool",
    "Bytes",
    "Date",
    "Decimal",
    "Duration",
    "Float",
    "Instant",
    "Int",
    "Json",
    "Text",
    "Timestamp",
    "UUID",
];

/// py: `semantic/generic_compatibility.py:29`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeConstraint {
    /// `SCALAR`
    Scalar,
    /// `COMPARABLE`
    Comparable,
    /// `ORDERABLE`
    Orderable,
    /// `NUMERIC`
    Numeric,
}
impl TypeConstraint {
    pub const ALL: &'static [Self] = &[
        Self::Scalar,
        Self::Comparable,
        Self::Orderable,
        Self::Numeric,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Comparable => "comparable",
            Self::Orderable => "orderable",
            Self::Numeric => "numeric",
        }
    }
}
impl PartialOrd for TypeConstraint {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TypeConstraint {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/generic_compatibility.py:38`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParameterDefault {
    /// `OMITTED`
    Omitted,
}
impl ParameterDefault {
    pub const ALL: &'static [Self] = &[Self::Omitted];
    pub fn value(self) -> &'static str {
        match self {
            Self::Omitted => "omitted",
        }
    }
}
impl PartialOrd for ParameterDefault {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ParameterDefault {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/generic_compatibility.py:44`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverloadOutcome {
    /// `MATCH`
    Match,
    /// `UNSUPPORTED`
    Unsupported,
    /// `AMBIGUOUS`
    Ambiguous,
}
impl OverloadOutcome {
    pub const ALL: &'static [Self] = &[Self::Match, Self::Unsupported, Self::Ambiguous];
    pub fn value(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Unsupported => "unsupported",
            Self::Ambiguous => "ambiguous",
        }
    }
}
impl PartialOrd for OverloadOutcome {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for OverloadOutcome {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use pyvalue::{PyError, PyErrorKind};

use crate::semantic::model::TypeKind;

pub(crate) fn value_error(message: impl Into<String>) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.into(),
    }
}

/// py: `semantic/generic_compatibility.py:52` (the exact-`str` check is the type's)
pub fn _require_identifier(value: &str, field_name: &str) -> Result<String, PyError> {
    let mut chars = value.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(value_error(format!(
            "{field_name} must match {_IDENTIFIER_PATTERN}"
        )));
    }
    Ok(value.to_owned())
}

/// py: `semantic/generic_compatibility.py:60` (the exact-`int` check is the type's)
pub fn _require_nonnegative_int(value: i64, field_name: &str) -> Result<i64, PyError> {
    if value < 0 {
        return Err(value_error(format!("{field_name} must be nonnegative")));
    }
    Ok(value)
}

/// py: `semantic/generic_compatibility.py:69`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LogicalTypeIdentity {
    pub name: String,
    pub kind: TypeKind,
}
impl LogicalTypeIdentity {
    /// The validated constructor.
    pub fn new(name: &str, kind: TypeKind) -> Result<Arc<Self>, PyError> {
        let identity = Self {
            name: name.to_owned(),
            kind,
        };
        identity.__post_init__()?;
        Ok(Arc::new(identity))
    }
    /// py: line 75
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let name = _require_identifier(&self.name, "logical type name")?;
        if !matches!(
            self.kind,
            TypeKind::Builtin | TypeKind::Enum | TypeKind::Shape
        ) {
            return Err(value_error(
                "logical type kind must be BUILTIN, ENUM, or SHAPE",
            ));
        }
        if self.kind == TypeKind::Builtin && !_BUILTIN_NAMES.contains(&name.as_str()) {
            return Err(value_error(
                "builtin logical type name is not in the exact catalog",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/generic_compatibility.py:85`
pub static _BUILTIN_CONSTRAINT_MATRIX: &[(&str, &[TypeConstraint])] = {
    use TypeConstraint::{Comparable, Numeric, Orderable, Scalar};
    &[
        ("Any", &[Scalar]),
        ("Bool", &[Scalar, Comparable]),
        ("Bytes", &[Scalar]),
        ("Date", &[Scalar, Comparable, Orderable]),
        ("Decimal", &[Scalar, Comparable, Orderable, Numeric]),
        ("Duration", &[Scalar, Comparable, Orderable]),
        ("Float", &[Scalar, Comparable, Orderable, Numeric]),
        ("Instant", &[Scalar, Comparable, Orderable]),
        ("Int", &[Scalar, Comparable, Orderable, Numeric]),
        ("Json", &[Scalar]),
        ("Text", &[Scalar, Comparable]),
        ("Timestamp", &[Scalar, Comparable, Orderable]),
        ("UUID", &[Scalar, Comparable]),
    ]
};

/// py: `semantic/generic_compatibility.py:138` — one explicit matrix result without inferred hierarchy.
pub fn supports_constraint(
    logical_type: Option<&LogicalTypeIdentity>,
    constraint: TypeConstraint,
) -> bool {
    let Some(logical_type) = logical_type.filter(|t| t.kind == TypeKind::Builtin) else {
        return false;
    };
    _BUILTIN_CONSTRAINT_MATRIX
        .iter()
        .find(|(name, _)| logical_type.name == *name)
        .is_some_and(|(_, supported)| supported.contains(&constraint))
}

/// py: `semantic/generic_compatibility.py:157`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeVariable {
    pub name: String,
    pub constraints: Vec<TypeConstraint>,
}
impl TypeVariable {
    /// py: line 163
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_identifier(&self.name, "type variable name")?;
        if self.constraints.iter().collect::<BTreeSet<_>>().len() != self.constraints.len() {
            return Err(value_error("type variable constraints must be unique"));
        }
        Ok(())
    }
}

/// py: `semantic/generic_compatibility.py:178`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConcreteTypeExpression {
    pub logical_type: Arc<LogicalTypeIdentity>,
}

/// py: `semantic/generic_compatibility.py:189`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VariableTypeExpression {
    pub name: String,
}
impl VariableTypeExpression {
    /// py: line 194
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_identifier(&self.name, "type variable reference name").map(drop)
    }
}

/// py: `semantic/generic_compatibility.py:198`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeExpression {
    ConcreteTypeExpression(Arc<ConcreteTypeExpression>),
    VariableTypeExpression(Arc<VariableTypeExpression>),
}

/// py: `semantic/generic_compatibility.py:207`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignatureParameter {
    pub position: i64,
    pub type_expression: TypeExpression,
    pub optional: bool,
    pub default: Option<ParameterDefault>,
}
impl SignatureParameter {
    /// py: line 215
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_nonnegative_int(self.position, "parameter position")?;
        if self.default.is_some() && !self.optional {
            return Err(value_error("parameter default requires optional=True"));
        }
        Ok(())
    }
}

/// py: `semantic/generic_compatibility.py:229`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GenericSignature {
    pub type_variables: Vec<Arc<TypeVariable>>,
    pub parameters: Vec<Arc<SignatureParameter>>,
    pub result: TypeExpression,
}
impl GenericSignature {
    /// The validated constructor (the members' own checks run first, as Python constructs them first).
    pub fn new(
        type_variables: Vec<Arc<TypeVariable>>,
        parameters: Vec<Arc<SignatureParameter>>,
        result: TypeExpression,
    ) -> Result<Arc<Self>, PyError> {
        let signature = Self {
            type_variables,
            parameters,
            result,
        };
        signature.__post_init__()?;
        Ok(Arc::new(signature))
    }
    /// py: line 236
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let variable_names: Vec<&str> = self
            .type_variables
            .iter()
            .map(|v| v.name.as_str())
            .collect();
        let declared_names: BTreeSet<&str> = variable_names.iter().copied().collect();
        if declared_names.len() != variable_names.len() {
            return Err(value_error("signature type variable names must be unique"));
        }
        let mut optional_started = false;
        let mut parameter_references: BTreeSet<&str> = BTreeSet::new();
        for (expected_position, parameter) in self.parameters.iter().enumerate() {
            if usize::try_from(parameter.position).ok() != Some(expected_position) {
                return Err(value_error(
                    "signature parameter positions must be continuous from zero",
                ));
            }
            if parameter.optional {
                optional_started = true;
            } else if optional_started {
                return Err(value_error(
                    "signature optional parameters must form a trailing suffix",
                ));
            }
            if let TypeExpression::VariableTypeExpression(variable) = &parameter.type_expression {
                parameter_references.insert(&variable.name);
            }
        }
        let mut references = parameter_references.clone();
        if let TypeExpression::VariableTypeExpression(variable) = &self.result {
            references.insert(&variable.name);
        }
        if !references.is_subset(&declared_names) {
            return Err(value_error(
                "signature type expressions must reference declared variables",
            ));
        }
        if parameter_references != declared_names {
            return Err(value_error(
                "each signature type variable must appear in a parameter",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/generic_compatibility.py:286`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeVariableBinding {
    pub variable_name: String,
    pub logical_type: Arc<LogicalTypeIdentity>,
    pub first_parameter_position: i64,
}

/// py: `semantic/generic_compatibility.py:304`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConstraintEvidence {
    pub variable_name: String,
    pub logical_type: Arc<LogicalTypeIdentity>,
    pub constraint: TypeConstraint,
    pub parameter_position: i64,
    pub supported: bool,
}

/// py: `semantic/generic_compatibility.py:328`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ArityMismatch {
    pub minimum: i64,
    pub maximum: i64,
    pub actual: i64,
}

/// py: `semantic/generic_compatibility.py:346`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnresolvedArgument {
    pub parameter_position: i64,
}

/// py: `semantic/generic_compatibility.py:358`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConcreteTypeMismatch {
    pub parameter_position: i64,
    pub expected: Arc<LogicalTypeIdentity>,
    pub actual: Arc<LogicalTypeIdentity>,
}

/// py: `semantic/generic_compatibility.py:379`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RepeatedVariableMismatch {
    pub parameter_position: i64,
    pub variable_name: String,
    pub expected: Arc<LogicalTypeIdentity>,
    pub actual: Arc<LogicalTypeIdentity>,
}

/// py: `semantic/generic_compatibility.py:402`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConstraintMismatch {
    pub parameter_position: i64,
    pub variable_name: String,
    pub logical_type: Arc<LogicalTypeIdentity>,
    pub constraint: TypeConstraint,
}

/// py: `semantic/generic_compatibility.py:425`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnboundResult {
    pub variable_name: String,
}

/// py: `semantic/generic_compatibility.py:434`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SignatureMismatch {
    ArityMismatch(Arc<ArityMismatch>),
    UnresolvedArgument(Arc<UnresolvedArgument>),
    ConcreteTypeMismatch(Arc<ConcreteTypeMismatch>),
    RepeatedVariableMismatch(Arc<RepeatedVariableMismatch>),
    ConstraintMismatch(Arc<ConstraintMismatch>),
    UnboundResult(Arc<UnboundResult>),
}

/// py: `semantic/generic_compatibility.py:445`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignatureMatch {
    pub bindings: Vec<Arc<TypeVariableBinding>>,
    pub result_type: Arc<LogicalTypeIdentity>,
    pub constraint_evidence: Vec<Arc<ConstraintEvidence>>,
    pub omitted_positions: Vec<i64>,
}

/// py: `semantic/generic_compatibility.py:494`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignatureUnsupported {
    pub mismatch: SignatureMismatch,
}

/// py: `semantic/generic_compatibility.py:511`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SignatureBindingResult {
    SignatureMatch(Arc<SignatureMatch>),
    SignatureUnsupported(Arc<SignatureUnsupported>),
}

/// py: `semantic/generic_compatibility.py:515`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OverloadSet {
    pub signatures: Vec<Arc<GenericSignature>>,
}

/// py: `semantic/generic_compatibility.py:532`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CandidateEvaluation {
    pub index: i64,
    pub result: SignatureBindingResult,
}

/// py: `semantic/generic_compatibility.py:545`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OverloadSelection {
    pub outcome: OverloadOutcome,
    pub evaluations: Vec<Arc<CandidateEvaluation>>,
}

fn unsupported(mismatch: SignatureMismatch) -> SignatureBindingResult {
    SignatureBindingResult::SignatureUnsupported(Arc::new(SignatureUnsupported { mismatch }))
}

/// py: `semantic/generic_compatibility.py:581` — bind exact logical identities to one signature without conversion.
pub fn bind_signature(
    signature: &GenericSignature,
    arguments: &[Option<Arc<LogicalTypeIdentity>>],
) -> SignatureBindingResult {
    let as_int = |n: usize| i64::try_from(n).expect("a signature holds under 2**63 parameters");
    let minimum = as_int(signature.parameters.iter().filter(|p| !p.optional).count());
    let maximum = as_int(signature.parameters.len());
    let actual = as_int(arguments.len());
    if actual < minimum || actual > maximum {
        return unsupported(SignatureMismatch::ArityMismatch(Arc::new(ArityMismatch {
            minimum,
            maximum,
            actual,
        })));
    }

    let mut bindings: Vec<Arc<TypeVariableBinding>> = Vec::new();
    let mut bindings_by_name: HashMap<&str, Arc<TypeVariableBinding>> = HashMap::new();
    for (parameter, argument) in signature.parameters.iter().zip(arguments) {
        let Some(argument) = argument else {
            return unsupported(SignatureMismatch::UnresolvedArgument(Arc::new(
                UnresolvedArgument {
                    parameter_position: parameter.position,
                },
            )));
        };
        match &parameter.type_expression {
            TypeExpression::ConcreteTypeExpression(expression) => {
                if **argument != *expression.logical_type {
                    return unsupported(SignatureMismatch::ConcreteTypeMismatch(Arc::new(
                        ConcreteTypeMismatch {
                            parameter_position: parameter.position,
                            expected: expression.logical_type.clone(),
                            actual: argument.clone(),
                        },
                    )));
                }
            }
            TypeExpression::VariableTypeExpression(expression) => {
                match bindings_by_name.get(expression.name.as_str()) {
                    None => {
                        let binding = Arc::new(TypeVariableBinding {
                            variable_name: expression.name.clone(),
                            logical_type: argument.clone(),
                            first_parameter_position: parameter.position,
                        });
                        bindings.push(binding.clone());
                        bindings_by_name.insert(&expression.name, binding);
                    }
                    Some(existing) if **argument != *existing.logical_type => {
                        return unsupported(SignatureMismatch::RepeatedVariableMismatch(Arc::new(
                            RepeatedVariableMismatch {
                                parameter_position: parameter.position,
                                variable_name: expression.name.clone(),
                                expected: existing.logical_type.clone(),
                                actual: argument.clone(),
                            },
                        )));
                    }
                    Some(_) => {}
                }
            }
        }
    }

    let variables_by_name: HashMap<&str, &TypeVariable> = signature
        .type_variables
        .iter()
        .map(|v| (v.name.as_str(), &**v))
        .collect();
    let mut constraint_evidence = Vec::new();
    for binding in &bindings {
        let variable = variables_by_name[binding.variable_name.as_str()];
        for &constraint in &variable.constraints {
            if !supports_constraint(Some(&binding.logical_type), constraint) {
                return unsupported(SignatureMismatch::ConstraintMismatch(Arc::new(
                    ConstraintMismatch {
                        parameter_position: binding.first_parameter_position,
                        variable_name: binding.variable_name.clone(),
                        logical_type: binding.logical_type.clone(),
                        constraint,
                    },
                )));
            }
            constraint_evidence.push(Arc::new(ConstraintEvidence {
                variable_name: binding.variable_name.clone(),
                logical_type: binding.logical_type.clone(),
                constraint,
                parameter_position: binding.first_parameter_position,
                supported: true,
            }));
        }
    }

    let omitted_positions: Vec<i64> = (actual..maximum).collect();
    let result_type = match &signature.result {
        TypeExpression::ConcreteTypeExpression(result) => result.logical_type.clone(),
        TypeExpression::VariableTypeExpression(result) => match bindings_by_name
            .get(result.name.as_str())
        {
            Some(binding) => binding.logical_type.clone(),
            None => {
                return unsupported(SignatureMismatch::UnboundResult(Arc::new(UnboundResult {
                    variable_name: result.name.clone(),
                })));
            }
        },
    };
    SignatureBindingResult::SignatureMatch(Arc::new(SignatureMatch {
        bindings,
        result_type,
        constraint_evidence,
        omitted_positions,
    }))
}

/// py: `semantic/generic_compatibility.py:691` — evaluate every overload and classify the exact ordered match count.
pub fn select_overload(
    overloads: &OverloadSet,
    arguments: &[Option<Arc<LogicalTypeIdentity>>],
) -> OverloadSelection {
    let evaluations: Vec<Arc<CandidateEvaluation>> = overloads
        .signatures
        .iter()
        .enumerate()
        .map(|(index, signature)| {
            Arc::new(CandidateEvaluation {
                index: i64::try_from(index).expect("under 2**63 overloads"),
                result: bind_signature(signature, arguments),
            })
        })
        .collect();
    let match_count = evaluations
        .iter()
        .filter(|e| matches!(e.result, SignatureBindingResult::SignatureMatch(_)))
        .count();
    let outcome = match match_count {
        0 => OverloadOutcome::Unsupported,
        1 => OverloadOutcome::Match,
        _ => OverloadOutcome::Ambiguous,
    };
    OverloadSelection {
        outcome,
        evaluations,
    }
}

//! Mirror of `pietto.semantic.nullability_formulas` (`src/pietto/semantic/nullability_formulas.py`, 606 lines; Pietto 191f0eed).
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

/// py: `semantic/nullability_formulas.py:13`
pub const _MAX_FORMULA_DEPTH: i64 = 2;

/// py: `semantic/nullability_formulas.py:14`
pub const _MAX_FORMULA_NODES: i64 = 3;

/// py: `semantic/nullability_formulas.py:15`
pub const _MAX_ARGUMENT_REFERENCE_OCCURRENCES: i64 = 2;

/// py: `semantic/nullability_formulas.py:18`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NullabilityFormulaKind {
    /// `NON_NULL`
    NonNull,
    /// `NULLABLE`
    Nullable,
    /// `SAME_AS_ARG`
    SameAsArg,
    /// `ANY_NULLABLE`
    AnyNullable,
    /// `ALWAYS_NULLABLE`
    AlwaysNullable,
    /// `NULLABLE_IF_DEFAULT_OMITTED`
    NullableIfDefaultOmitted,
    /// `ANY_OF`
    AnyOf,
}
impl NullabilityFormulaKind {
    pub const ALL: &'static [Self] = &[
        Self::NonNull,
        Self::Nullable,
        Self::SameAsArg,
        Self::AnyNullable,
        Self::AlwaysNullable,
        Self::NullableIfDefaultOmitted,
        Self::AnyOf,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::NonNull => "non_null",
            Self::Nullable => "nullable",
            Self::SameAsArg => "same_as_arg",
            Self::AnyNullable => "any_nullable",
            Self::AlwaysNullable => "always_nullable",
            Self::NullableIfDefaultOmitted => "nullable_if_default_omitted",
            Self::AnyOf => "any_of",
        }
    }
}
impl PartialOrd for NullabilityFormulaKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NullabilityFormulaKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

use std::sync::Arc;

use pyvalue::PyError;

use crate::semantic::generic_compatibility::{GenericSignature, ParameterDefault, value_error};
use crate::semantic::model::EffectiveNullability;

/// py: `semantic/nullability_formulas.py:30` (the exact-`int` check is the type's)
pub fn _require_nonnegative_int(value: i64, field_name: &str) -> Result<i64, PyError> {
    crate::semantic::generic_compatibility::_require_nonnegative_int(value, field_name)
}

macro_rules! constant_formula {
    ($name:ident, $kind:ident, $line:literal) => {
        #[doc = concat!("py: `semantic/nullability_formulas.py:", $line, "`")]
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name {
            pub kind: NullabilityFormulaKind,
        }
        impl $name {
            pub fn new() -> Self {
                Self {
                    kind: NullabilityFormulaKind::$kind,
                }
            }
        }
    };
}
constant_formula!(NonNullFormula, NonNull, 48);
constant_formula!(NullableFormula, Nullable, 58);
constant_formula!(AlwaysNullableFormula, AlwaysNullable, 101);

/// py: `semantic/nullability_formulas.py:68`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SameAsArgumentFormula {
    pub argument_index: i64,
    pub kind: NullabilityFormulaKind,
}
impl SameAsArgumentFormula {
    pub fn new(argument_index: i64) -> Result<Self, PyError> {
        _require_nonnegative_int(argument_index, "argument_index")?;
        Ok(Self {
            argument_index,
            kind: NullabilityFormulaKind::SameAsArg,
        })
    }
}

/// py: `semantic/nullability_formulas.py:82`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnyNullableFormula {
    pub argument_indices: Vec<i64>,
    pub kind: NullabilityFormulaKind,
}
impl AnyNullableFormula {
    pub fn new(argument_indices: Vec<i64>) -> Result<Self, PyError> {
        if !matches!(argument_indices.len(), 1 | 2) {
            return Err(value_error(
                "argument_indices must contain one or two positions",
            ));
        }
        for &index in &argument_indices {
            _require_nonnegative_int(index, "argument index")?;
        }
        Ok(Self {
            argument_indices,
            kind: NullabilityFormulaKind::AnyNullable,
        })
    }
}

/// py: `semantic/nullability_formulas.py:111`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullableIfDefaultOmittedFormula {
    pub parameter_index: i64,
    pub kind: NullabilityFormulaKind,
}
impl NullableIfDefaultOmittedFormula {
    pub fn new(parameter_index: i64) -> Result<Self, PyError> {
        _require_nonnegative_int(parameter_index, "parameter_index")?;
        Ok(Self {
            parameter_index,
            kind: NullabilityFormulaKind::NullableIfDefaultOmitted,
        })
    }
}

/// py: `semantic/nullability_formulas.py:125` (the pair type makes the two-children check)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnyOfFormula {
    pub children: (NullabilityFormula, NullabilityFormula),
    pub kind: NullabilityFormulaKind,
}
impl AnyOfFormula {
    pub fn new(children: (NullabilityFormula, NullabilityFormula)) -> Self {
        Self {
            children,
            kind: NullabilityFormulaKind::AnyOf,
        }
    }
}

/// py: `semantic/nullability_formulas.py:143`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NullabilityFormula {
    NonNullFormula(Arc<NonNullFormula>),
    NullableFormula(Arc<NullableFormula>),
    SameAsArgumentFormula(Arc<SameAsArgumentFormula>),
    AnyNullableFormula(Arc<AnyNullableFormula>),
    AlwaysNullableFormula(Arc<AlwaysNullableFormula>),
    NullableIfDefaultOmittedFormula(Arc<NullableIfDefaultOmittedFormula>),
    AnyOfFormula(Arc<AnyOfFormula>),
}
impl NullabilityFormula {
    /// `formula.kind`
    pub fn kind(&self) -> NullabilityFormulaKind {
        match self {
            Self::NonNullFormula(f) => f.kind,
            Self::NullableFormula(f) => f.kind,
            Self::SameAsArgumentFormula(f) => f.kind,
            Self::AnyNullableFormula(f) => f.kind,
            Self::AlwaysNullableFormula(f) => f.kind,
            Self::NullableIfDefaultOmittedFormula(f) => f.kind,
            Self::AnyOfFormula(f) => f.kind,
        }
    }
}

/// py: `semantic/nullability_formulas.py:166` — (depth, nodes, argument references)
pub fn _formula_metrics(formula: &NullabilityFormula) -> (i64, i64, i64) {
    match formula {
        NullabilityFormula::AnyOfFormula(any_of) => {
            let (a, b) = (
                _formula_metrics(&any_of.children.0),
                _formula_metrics(&any_of.children.1),
            );
            (1 + a.0.max(b.0), 1 + a.1 + b.1, a.2 + b.2)
        }
        NullabilityFormula::SameAsArgumentFormula(_) => (1, 1, 1),
        NullabilityFormula::AnyNullableFormula(f) => (
            1,
            1,
            i64::try_from(f.argument_indices.len()).expect("one or two indices"),
        ),
        _ => (1, 1, 0),
    }
}

/// py: `semantic/nullability_formulas.py:181` — the formula and its descendants, preorder.
pub fn _walk_formula(formula: &NullabilityFormula) -> Vec<NullabilityFormula> {
    let mut nodes = vec![formula.clone()];
    if let NullabilityFormula::AnyOfFormula(any_of) = formula {
        nodes.extend(_walk_formula(&any_of.children.0));
        nodes.extend(_walk_formula(&any_of.children.1));
    }
    nodes
}

/// py: `semantic/nullability_formulas.py:192`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignatureResultFormula {
    pub signature: Arc<GenericSignature>,
    pub nullability: NullabilityFormula,
}
impl SignatureResultFormula {
    pub fn new(
        signature: Arc<GenericSignature>,
        nullability: NullabilityFormula,
    ) -> Result<Arc<Self>, PyError> {
        let association = Self {
            signature,
            nullability,
        };
        association.__post_init__()?;
        Ok(Arc::new(association))
    }
    /// py: line 198
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let (depth, nodes, argument_references) = _formula_metrics(&self.nullability);
        if depth > _MAX_FORMULA_DEPTH {
            return Err(value_error("formula depth exceeds the exact maximum"));
        }
        if nodes > _MAX_FORMULA_NODES {
            return Err(value_error("formula node count exceeds the exact maximum"));
        }
        if argument_references > _MAX_ARGUMENT_REFERENCE_OCCURRENCES {
            return Err(value_error(
                "formula argument references exceed the exact maximum",
            ));
        }
        let parameters = &self.signature.parameters;
        let formula_nodes = _walk_formula(&self.nullability);
        for formula in &formula_nodes {
            let indices: Vec<i64> = match formula {
                NullabilityFormula::SameAsArgumentFormula(f) => vec![f.argument_index],
                NullabilityFormula::AnyNullableFormula(f) => f.argument_indices.clone(),
                NullabilityFormula::NullableIfDefaultOmittedFormula(f) => vec![f.parameter_index],
                _ => vec![],
            };
            if indices
                .iter()
                .any(|&index| usize::try_from(index).map_or(true, |i| i >= parameters.len()))
            {
                return Err(value_error(
                    "formula parameter index is outside the signature",
                ));
            }
        }
        let defaults: Vec<usize> = formula_nodes
            .iter()
            .filter_map(|formula| match formula {
                NullabilityFormula::NullableIfDefaultOmittedFormula(f) => {
                    usize::try_from(f.parameter_index).ok()
                }
                _ => None,
            })
            .collect();
        if defaults.iter().any(|&index| !parameters[index].optional) {
            return Err(value_error(
                "default omission reference requires optional=True",
            ));
        }
        if defaults
            .iter()
            .any(|&index| parameters[index].default != Some(ParameterDefault::Omitted))
        {
            return Err(value_error(
                "default omission reference requires ParameterDefault.OMITTED",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/nullability_formulas.py:244`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullabilityEvaluationContext {
    pub argument_nullabilities: Vec<EffectiveNullability>,
    pub omitted_positions: Vec<i64>,
}
impl NullabilityEvaluationContext {
    pub fn new(
        argument_nullabilities: Vec<EffectiveNullability>,
        omitted_positions: Vec<i64>,
    ) -> Result<Arc<Self>, PyError> {
        let context = Self {
            argument_nullabilities,
            omitted_positions,
        };
        context.__post_init__()?;
        Ok(Arc::new(context))
    }
    /// py: line 250
    pub fn __post_init__(&self) -> Result<(), PyError> {
        for &position in &self.omitted_positions {
            _require_nonnegative_int(position, "omitted position")?;
        }
        if self
            .omitted_positions
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        {
            return Err(value_error(
                "omitted_positions must be strictly ascending and unique",
            ));
        }
        Ok(())
    }
}

/// py: `semantic/nullability_formulas.py:263`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NullabilityEvaluationFailureReason {
    /// `CONTEXT_ARITY_MISMATCH`
    ContextArityMismatch,
    /// `INVALID_OMISSION_CONTEXT`
    InvalidOmissionContext,
    /// `REQUIRED_PARAMETER_OMITTED`
    RequiredParameterOmitted,
    /// `MISSING_ARGUMENT_NULLABILITY`
    MissingArgumentNullability,
    /// `OMITTED_ARGUMENT_REFERENCED`
    OmittedArgumentReferenced,
}
impl NullabilityEvaluationFailureReason {
    pub const ALL: &'static [Self] = &[
        Self::ContextArityMismatch,
        Self::InvalidOmissionContext,
        Self::RequiredParameterOmitted,
        Self::MissingArgumentNullability,
        Self::OmittedArgumentReferenced,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ContextArityMismatch => "context_arity_mismatch",
            Self::InvalidOmissionContext => "invalid_omission_context",
            Self::RequiredParameterOmitted => "required_parameter_omitted",
            Self::MissingArgumentNullability => "missing_argument_nullability",
            Self::OmittedArgumentReferenced => "omitted_argument_referenced",
        }
    }
}
impl PartialOrd for NullabilityEvaluationFailureReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NullabilityEvaluationFailureReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/nullability_formulas.py:273`
pub fn _join_nullabilities(values: &[EffectiveNullability]) -> EffectiveNullability {
    if values.contains(&EffectiveNullability::Nullable) {
        EffectiveNullability::Nullable
    } else if values.contains(&EffectiveNullability::Unknown) {
        EffectiveNullability::Unknown
    } else {
        EffectiveNullability::NonNull
    }
}

/// py: `semantic/nullability_formulas.py:284`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullabilityArgumentEvidence {
    pub parameter_position: i64,
    pub supplied: bool,
    pub value: Option<EffectiveNullability>,
    pub contribution: EffectiveNullability,
}

/// py: `semantic/nullability_formulas.py:309`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullabilityDefaultEvidence {
    pub parameter_position: i64,
    pub omitted: bool,
    pub contribution: EffectiveNullability,
}

/// py: `semantic/nullability_formulas.py:331` (built only by `_evaluate_formula`,
/// whose evidence meets every `__post_init__` check by construction)
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullabilityEvaluationEvidence {
    pub kind: NullabilityFormulaKind,
    pub value: EffectiveNullability,
    pub arguments: Vec<Arc<NullabilityArgumentEvidence>>,
    pub default: Option<Arc<NullabilityDefaultEvidence>>,
    pub children: Vec<Arc<NullabilityEvaluationEvidence>>,
}

/// py: `semantic/nullability_formulas.py:407`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullabilityEvaluationMatch {
    pub value: EffectiveNullability,
    pub evidence: Arc<NullabilityEvaluationEvidence>,
}

/// py: `semantic/nullability_formulas.py:422`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NullabilityEvaluationUnsupported {
    pub reason: NullabilityEvaluationFailureReason,
    pub parameter_position: Option<i64>,
}

impl NullabilityArgumentEvidence {
    /// py: line 292 (the exact-type checks are the field types')
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_nonnegative_int(self.parameter_position, "parameter_position")?;
        if self.supplied {
            let Some(value) = self.value else {
                return Err(PyError {
                    kind: pyvalue::PyErrorKind::TypeError,
                    message: "supplied value must be an exact EffectiveNullability".to_owned(),
                });
            };
            if value != self.contribution {
                return Err(value_error("supplied contribution must equal the value"));
            }
        } else {
            if self.value.is_some() {
                return Err(value_error(
                    "omitted argument evidence must have value=None",
                ));
            }
            if self.contribution != EffectiveNullability::NonNull {
                return Err(value_error(
                    "omitted argument contribution must be NON_NULL",
                ));
            }
        }
        Ok(())
    }
}

impl NullabilityDefaultEvidence {
    /// py: line 316
    pub fn __post_init__(&self) -> Result<(), PyError> {
        _require_nonnegative_int(self.parameter_position, "parameter_position")?;
        let expected = if self.omitted {
            EffectiveNullability::Nullable
        } else {
            EffectiveNullability::NonNull
        };
        if self.contribution != expected {
            return Err(value_error(
                "default contribution must match omission state",
            ));
        }
        Ok(())
    }
}

impl NullabilityEvaluationEvidence {
    /// py: line 340
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use NullabilityFormulaKind as K;
        let no_payload =
            self.arguments.is_empty() && self.default.is_none() && self.children.is_empty();
        match self.kind {
            K::NonNull | K::Nullable | K::AlwaysNullable => {
                if !no_payload {
                    return Err(value_error("constant evidence cannot have nested payload"));
                }
                let expected = if self.kind == K::NonNull {
                    EffectiveNullability::NonNull
                } else {
                    EffectiveNullability::Nullable
                };
                if self.value != expected {
                    return Err(value_error("constant evidence value must match its kind"));
                }
            }
            K::SameAsArg => {
                if self.arguments.len() != 1 || self.default.is_some() || !self.children.is_empty()
                {
                    return Err(value_error("SAME_AS_ARG evidence requires one argument"));
                }
                if self.value != self.arguments[0].contribution {
                    return Err(value_error(
                        "SAME_AS_ARG evidence value must match its argument",
                    ));
                }
            }
            K::AnyNullable => {
                if !matches!(self.arguments.len(), 1 | 2)
                    || self.default.is_some()
                    || !self.children.is_empty()
                {
                    return Err(value_error(
                        "ANY_NULLABLE evidence requires one or two arguments",
                    ));
                }
                let contributions: Vec<_> = self
                    .arguments
                    .iter()
                    .map(|item| item.contribution)
                    .collect();
                if self.value != _join_nullabilities(&contributions) {
                    return Err(value_error(
                        "ANY_NULLABLE evidence value must match its arguments",
                    ));
                }
            }
            K::NullableIfDefaultOmitted => {
                let Some(default) = self
                    .default
                    .as_ref()
                    .filter(|_| self.arguments.is_empty() && self.children.is_empty())
                else {
                    return Err(value_error(
                        "default formula evidence requires one default row",
                    ));
                };
                if self.value != default.contribution {
                    return Err(value_error(
                        "default evidence value must match its contribution",
                    ));
                }
            }
            K::AnyOf => {
                if !self.arguments.is_empty() || self.default.is_some() || self.children.len() != 2
                {
                    return Err(value_error("ANY_OF evidence requires exactly two children"));
                }
                let values: Vec<_> = self.children.iter().map(|child| child.value).collect();
                if self.value != _join_nullabilities(&values) {
                    return Err(value_error("ANY_OF evidence value must match its children"));
                }
            }
        }
        Ok(())
    }
}

impl NullabilityEvaluationMatch {
    /// py: line 413
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.value != self.evidence.value {
            return Err(value_error("match value must equal evidence value"));
        }
        Ok(())
    }
}

impl NullabilityEvaluationUnsupported {
    /// py: line 428
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use NullabilityEvaluationFailureReason as R;
        if let Some(position) = self.parameter_position {
            _require_nonnegative_int(position, "parameter_position")?;
        }
        let position_required = matches!(
            self.reason,
            R::InvalidOmissionContext
                | R::RequiredParameterOmitted
                | R::MissingArgumentNullability
                | R::OmittedArgumentReferenced
        );
        if position_required && self.parameter_position.is_none() {
            return Err(value_error("failure reason requires a parameter position"));
        }
        if self.reason == R::ContextArityMismatch && self.parameter_position.is_some() {
            return Err(value_error("context arity mismatch cannot have a position"));
        }
        Ok(())
    }
}

/// py: `semantic/nullability_formulas.py:448`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NullabilityEvaluationResult {
    NullabilityEvaluationMatch(Arc<NullabilityEvaluationMatch>),
    NullabilityEvaluationUnsupported(Arc<NullabilityEvaluationUnsupported>),
}

fn matched(evidence: NullabilityEvaluationEvidence) -> NullabilityEvaluationResult {
    NullabilityEvaluationResult::NullabilityEvaluationMatch(Arc::new(NullabilityEvaluationMatch {
        value: evidence.value,
        evidence: Arc::new(evidence),
    }))
}

fn refused(
    reason: NullabilityEvaluationFailureReason,
    parameter_position: Option<i64>,
) -> NullabilityEvaluationResult {
    NullabilityEvaluationResult::NullabilityEvaluationUnsupported(Arc::new(
        NullabilityEvaluationUnsupported {
            reason,
            parameter_position,
        },
    ))
}

fn leaf(
    kind: NullabilityFormulaKind,
    value: EffectiveNullability,
) -> NullabilityEvaluationEvidence {
    NullabilityEvaluationEvidence {
        kind,
        value,
        arguments: vec![],
        default: None,
        children: vec![],
    }
}

/// py: `semantic/nullability_formulas.py:453`
pub fn _argument_evidence(
    position: i64,
    context: &NullabilityEvaluationContext,
) -> Arc<NullabilityArgumentEvidence> {
    let supplied = usize::try_from(position)
        .ok()
        .and_then(|i| context.argument_nullabilities.get(i));
    Arc::new(match supplied {
        Some(&value) => NullabilityArgumentEvidence {
            parameter_position: position,
            supplied: true,
            value: Some(value),
            contribution: value,
        },
        None => NullabilityArgumentEvidence {
            parameter_position: position,
            supplied: false,
            value: None,
            contribution: EffectiveNullability::NonNull,
        },
    })
}

/// py: `semantic/nullability_formulas.py:473`
pub fn _evaluate_formula(
    formula: &NullabilityFormula,
    context: &NullabilityEvaluationContext,
) -> NullabilityEvaluationResult {
    match formula {
        NullabilityFormula::NonNullFormula(f) => {
            matched(leaf(f.kind, EffectiveNullability::NonNull))
        }
        NullabilityFormula::NullableFormula(f) => {
            matched(leaf(f.kind, EffectiveNullability::Nullable))
        }
        NullabilityFormula::AlwaysNullableFormula(f) => {
            matched(leaf(f.kind, EffectiveNullability::Nullable))
        }
        NullabilityFormula::SameAsArgumentFormula(f) => {
            if context.omitted_positions.contains(&f.argument_index) {
                return refused(
                    NullabilityEvaluationFailureReason::OmittedArgumentReferenced,
                    Some(f.argument_index),
                );
            }
            let argument = _argument_evidence(f.argument_index, context);
            let mut evidence = leaf(f.kind, argument.contribution);
            evidence.arguments.push(argument);
            matched(evidence)
        }
        NullabilityFormula::AnyNullableFormula(f) => {
            let arguments: Vec<_> = f
                .argument_indices
                .iter()
                .map(|&position| _argument_evidence(position, context))
                .collect();
            let contributions: Vec<_> = arguments.iter().map(|a| a.contribution).collect();
            let mut evidence = leaf(f.kind, _join_nullabilities(&contributions));
            evidence.arguments = arguments;
            matched(evidence)
        }
        NullabilityFormula::NullableIfDefaultOmittedFormula(f) => {
            let omitted = context.omitted_positions.contains(&f.parameter_index);
            let default = Arc::new(NullabilityDefaultEvidence {
                parameter_position: f.parameter_index,
                omitted,
                contribution: if omitted {
                    EffectiveNullability::Nullable
                } else {
                    EffectiveNullability::NonNull
                },
            });
            let mut evidence = leaf(f.kind, default.contribution);
            evidence.default = Some(default);
            matched(evidence)
        }
        NullabilityFormula::AnyOfFormula(f) => {
            let results = [
                _evaluate_formula(&f.children.0, context),
                _evaluate_formula(&f.children.1, context),
            ];
            let mut children = Vec::with_capacity(2);
            for result in results {
                match result {
                    NullabilityEvaluationResult::NullabilityEvaluationUnsupported(_) => {
                        return result;
                    }
                    NullabilityEvaluationResult::NullabilityEvaluationMatch(child) => {
                        children.push(child)
                    }
                }
            }
            let values: Vec<_> = children.iter().map(|c| c.value).collect();
            let mut evidence = leaf(f.kind, _join_nullabilities(&values));
            evidence.children = children.iter().map(|c| c.evidence.clone()).collect();
            matched(evidence)
        }
    }
}

/// py: `semantic/nullability_formulas.py:558` — evaluate one validated
/// signature-result formula over concrete facts.
pub fn evaluate_signature_result_nullability(
    association: &SignatureResultFormula,
    context: &NullabilityEvaluationContext,
) -> NullabilityEvaluationResult {
    let parameters = &association.signature.parameters;
    let as_int = |n: usize| i64::try_from(n).expect("under 2**63");
    let minimum_required = as_int(parameters.iter().filter(|p| !p.optional).count());
    let maximum = as_int(parameters.len());
    let actual = as_int(context.argument_nullabilities.len());
    if actual > maximum {
        return refused(
            NullabilityEvaluationFailureReason::ContextArityMismatch,
            None,
        );
    }
    if actual < minimum_required {
        return refused(
            NullabilityEvaluationFailureReason::RequiredParameterOmitted,
            Some(actual),
        );
    }
    let expected_omitted: Vec<i64> = (actual..maximum).collect();
    for &position in &expected_omitted {
        if !context.omitted_positions.contains(&position) {
            return refused(
                NullabilityEvaluationFailureReason::MissingArgumentNullability,
                Some(position),
            );
        }
    }
    if context.omitted_positions != expected_omitted {
        let offending = context
            .omitted_positions
            .iter()
            .copied()
            .find(|position| !expected_omitted.contains(position));
        return refused(
            NullabilityEvaluationFailureReason::InvalidOmissionContext,
            offending,
        );
    }
    _evaluate_formula(&association.nullability, context)
}

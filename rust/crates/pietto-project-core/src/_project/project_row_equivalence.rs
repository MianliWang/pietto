//! Mirror of `pietto._project.project_row_equivalence` (`src/pietto/_project/project_row_equivalence.py`, 270 lines; Pietto 191f0eed).
//!
//! Exact DISTINCT type capabilities; no value evaluator or predicate
//! equality. Constructors follow `project_unnest`'s convention.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, TypeExpr};
use pietto_semantic::semantic::decimal_types::{self, DecimalType, Digits};
use pietto_semantic::semantic::model::DecimalPrecisionScale;

use crate::_project::model::{
    ProjectModuleRowFieldIdentity, ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField,
};
use crate::_project::module_resolution::{
    ProjectModuleTypeReferenceRole, ProjectResolvedModuleTypeReference,
    ProjectTypeSourceResolutionSet,
};
use crate::_project::project_current_join_inputs::ProjectCurrentInputAuthority;
use crate::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;

/// py: `_project/project_row_equivalence.py:31`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectRowEquivalenceReason {
    /// `UNKNOWN_TYPE`
    UnknownType,
    /// `UNSUPPORTED_TYPE`
    UnsupportedType,
    /// `DECIMAL_PARAMETERS_MISSING`
    DecimalParametersMissing,
    /// `DECIMAL_PARAMETERS_INVALID`
    DecimalParametersInvalid,
    /// `TYPE_EVIDENCE_MISMATCH`
    TypeEvidenceMismatch,
}
impl ProjectRowEquivalenceReason {
    pub const ALL: &'static [Self] = &[
        Self::UnknownType,
        Self::UnsupportedType,
        Self::DecimalParametersMissing,
        Self::DecimalParametersInvalid,
        Self::TypeEvidenceMismatch,
    ];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::UnknownType => "unknown_type",
            Self::UnsupportedType => "unsupported_type",
            Self::DecimalParametersMissing => "decimal_parameters_missing_or_unpropagated",
            Self::DecimalParametersInvalid => "decimal_parameters_invalid",
            Self::TypeEvidenceMismatch => "type_evidence_mismatch",
        }
    }
}
impl PartialOrd for ProjectRowEquivalenceReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectRowEquivalenceReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// `kind in SCALAR_RESOLVED_TYPE_KINDS` (`_project/model.py:791`).
// shortcut: the 191f0eed set, copied while pcore1's SCALAR_RESOLVED_TYPE_KINDS is a placeholder; call it once it lands.
pub(crate) fn scalar_resolved_kind(kind: ProjectResolvedTypeKind) -> bool {
    matches!(
        kind,
        ProjectResolvedTypeKind::Builtin
            | ProjectResolvedTypeKind::TypeAlias
            | ProjectResolvedTypeKind::Enum
            | ProjectResolvedTypeKind::Shape
    )
}

/// py: `_project/project_row_equivalence.py:40`: a real visible input
/// field; no SELECT AST or completed SELECT fabrication.
pub struct ProjectRowEquivalenceInput {
    pub authority: ProjectCurrentInputAuthority,
    pub field_position: i64,
    pub identity: Arc<ProjectModuleRowFieldIdentity>,
    pub original: crate::py::Witness,
    pub type_sources: Vec<Arc<ProjectRowEquivalenceField>>,
    pub field: Arc<ProjectRowField>,
}
impl PartialEq for ProjectRowEquivalenceInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRowEquivalenceInput {}
impl std::hash::Hash for ProjectRowEquivalenceInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectRowEquivalenceInput {
    /// py: line 50
    ///
    /// # Panics
    /// When `field_position` is not a visible field of `authority`.
    #[must_use]
    pub fn new(authority: ProjectCurrentInputAuthority, field_position: i64) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectRowEquivalenceInput.__post_init__");
        authority.validate();
        let parts = authority.field_parts();
        let index = usize::try_from(field_position)
            .ok()
            .filter(|index| *index < parts.len())
            .expect("ValueError: Equivalence input requires exact visible-field membership.");
        let (identity, field, original) =
            parts.into_iter().nth(index).expect("a visible field part");
        let type_sources = authority.type_sources(field_position);
        Self {
            authority,
            field_position,
            identity,
            original,
            type_sources,
            field,
        }
    }
}

/// py: `_project/project_row_equivalence.py:68`: existing canonical scalar
/// identity, keeping nominal terminals distinct.
#[must_use]
pub fn same_canonical_type(left: &ProjectResolvedType, right: &ProjectResolvedType) -> bool {
    if !scalar_resolved_kind(left.kind) || right.kind != left.kind || left.name != right.name {
        return false;
    }
    match (&left.symbol, &right.symbol) {
        (Some(left), Some(right)) => left.definition == right.definition && left.path == right.path,
        (left, right) => left.is_none() && right.is_none(),
    }
}

/// Whether this field is only ever None and has no type of its own.
#[must_use]
pub fn untyped_none(field: &ProjectRowEquivalenceField) -> bool {
    selected_field(&field.selected).is_untyped_none()
}

/// The type of one column over the values of `inputs`, the type that a conditional over them has
/// (T4), or the first input that has none beside those before it. An input that is only None takes
/// the type of the others.
///
/// # Errors
/// The place of that input; the first where every one is None.
pub fn column_type(
    inputs: &[Arc<ProjectRowEquivalenceField>],
) -> Result<ProjectResolvedType, usize> {
    let builtin = |kind: &ProjectResolvedType, name: &str| {
        kind.kind == ProjectResolvedTypeKind::Builtin && kind.name == name
    };
    let typed = || (inputs.iter().enumerate()).filter(|(_, input)| !untyped_none(input));
    let mut common: Option<Arc<ProjectResolvedType>> = None;
    for (place, input) in typed() {
        let own = &selected_field(&input.selected).resolved_type;
        let nested = own.kind == ProjectResolvedTypeKind::NestedRelation;
        if !input.type_concrete() || nested {
            return Err(place);
        }
        let Some(before) = &common else {
            common = Some(Arc::clone(own));
            continue;
        };
        if same_canonical_type(before, own) || builtin(before, "Decimal") && builtin(own, "Int") {
            continue;
        }
        if !(builtin(before, "Int") && builtin(own, "Decimal")) {
            return Err(place);
        }
        common = Some(Arc::clone(own));
    }
    let mut common = (*common.ok_or(0usize)?).clone();
    if builtin(&common, "Decimal") {
        let (mut digits, mut parts) = (Vec::new(), Vec::new());
        for (place, input) in typed() {
            let kind = &selected_field(&input.selected).resolved_type;
            let int = builtin(kind, "Int");
            parts.push(kind.digits);
            let own = input.decimal.as_ref().map(|own| DecimalType {
                precision: own.precision,
                scale: own.scale,
            });
            digits.push(own.or(int.then_some(decimal_types::INT)).ok_or(place)?);
        }
        let digits = decimal_types::branches(&digits).digits;
        common.digits = Digits::of(Some(digits), &parts, false);
    }
    Ok(common)
}

/// py: `_project/project_row_equivalence.py:104`: the existing capability
/// rule after exact builtin type resolution.
#[must_use]
pub fn resolved_builtin_equivalence_reason(name: &str) -> Option<ProjectRowEquivalenceReason> {
    if matches!(
        name,
        "Bool"
            | "Int"
            | "Text"
            | "Date"
            | "Timestamp"
            | "Duration"
            | "Instant"
            | "UUID"
            | "Decimal"
            | "Float"
            // The compiled records name each `enum` so.
            | "Enum"
    ) {
        None
    } else {
        Some(ProjectRowEquivalenceReason::UnsupportedType)
    }
}

/// `selected.field`.
#[must_use]
pub fn selected_field(selected: &Selected) -> &Arc<ProjectRowField> {
    match selected {
        Selected::ProjectCompletedOutputField(item) => &item.field,
        Selected::ProjectRowEquivalenceInput(item) => &item.field,
    }
}

fn selected_type_sources(selected: &Selected) -> &[Arc<ProjectRowEquivalenceField>] {
    match selected {
        Selected::ProjectCompletedOutputField(item) => &item.type_sources,
        Selected::ProjectRowEquivalenceInput(item) => &item.type_sources,
    }
}

/// py: `_project/project_row_equivalence.py:123`: capability attached to
/// one exact visible selected field and type root.
pub struct ProjectRowEquivalenceField {
    pub selected: Selected,
    pub types: Arc<ProjectTypeSourceResolutionSet>,
    pub resolution: Option<Arc<ProjectResolvedModuleTypeReference>>,
    pub decimal_type_expr: Option<Id<TypeExpr>>,
    pub decimal: Option<Arc<DecimalPrecisionScale>>,
    pub reason: Option<ProjectRowEquivalenceReason>,
    pub parents: Vec<Arc<ProjectRowEquivalenceField>>,
}
impl PartialEq for ProjectRowEquivalenceField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRowEquivalenceField {}
impl std::hash::Hash for ProjectRowEquivalenceField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectRowEquivalenceField {
    /// py: line 136
    ///
    /// # Panics
    /// When an input's type root is not `types`, or a parent's is not
    /// (Python's `ValueError`).
    #[must_use]
    pub fn new(ast: &Ast, selected: Selected, types: Arc<ProjectTypeSourceResolutionSet>) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectRowEquivalenceField.__post_init__");
        if let Selected::ProjectRowEquivalenceInput(input) = &selected {
            let ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority) =
                &input.authority;
            assert!(
                Arc::ptr_eq(
                    &types,
                    &authority
                        .completion
                        .plan
                        .attribution
                        ._authority
                        .type_source_resolutions
                ),
                "ValueError: Input type evidence requires its exact completion type root."
            );
        }
        let resolved = Arc::clone(&selected_field(&selected).resolved_type);
        let definition = selected_field(&selected).field_def;
        let parents: Vec<Arc<ProjectRowEquivalenceField>> =
            selected_type_sources(&selected).to_vec();
        assert!(
            parents
                .iter()
                .all(|parent| Arc::ptr_eq(&parent.types, &types)),
            "ValueError: Type images require exact same-root parent evidence."
        );
        let matches: Vec<Arc<ProjectResolvedModuleTypeReference>> = match definition {
            None => Vec::new(),
            Some(definition) => {
                let type_expr = ast.get(definition).type_expr;
                types
                    .environments
                    .iter()
                    .flat_map(|environment| environment.find_type_expr(ast, type_expr))
                    .filter(|item| item.reference.type_expr == type_expr)
                    .collect()
            }
        };
        let resolution = if matches.len() == 1 {
            matches.into_iter().next()
        } else {
            None
        };
        let mut decimal_expr: Option<Id<TypeExpr>> = None;
        let mut decimal: Option<Arc<DecimalPrecisionScale>> = None;
        let mut reason: Option<ProjectRowEquivalenceReason> = None;
        let parent = (!parents.is_empty()).then(|| column_type(&parents));
        let parent_mismatch = (parent.as_ref()).is_some_and(
            |parent| !matches!(parent, Ok(own) if same_canonical_type(&resolved, own)),
        );
        if resolved.kind == ProjectResolvedTypeKind::NestedRelation && parents.is_empty() {
            // A carried nested field (D73.05) compares by its decoded child
            // values; its readers refuse every other nested comparison.
        } else if parent_mismatch {
            reason = Some(ProjectRowEquivalenceReason::TypeEvidenceMismatch);
        } else if !scalar_resolved_kind(resolved.kind) {
            reason = Some(ProjectRowEquivalenceReason::UnknownType);
        } else if definition.is_some()
            && resolution.as_ref().is_none_or(|resolution| {
                resolution.canonical_kind != resolved.kind
                    || resolution.canonical_name != resolved.name
            })
        {
            reason = Some(ProjectRowEquivalenceReason::TypeEvidenceMismatch);
        } else if resolved.kind == ProjectResolvedTypeKind::Builtin {
            reason = resolved_builtin_equivalence_reason(&resolved.name);
            if resolved.name == "Decimal" {
                if let Some(Ok(parent)) = &parent {
                    decimal = parent.digits.0.map(|DecimalType { precision, scale }| {
                        // One size stays the record of its declaration.
                        (parents.iter().filter_map(|parent| parent.decimal.as_ref()))
                            .find(|own| own.precision == precision && own.scale == scale)
                            .map_or_else(
                                || Arc::new(DecimalPrecisionScale { precision, scale }),
                                Arc::clone,
                            )
                    });
                } else if let Some(resolution) = &resolution {
                    decimal_expr = Some(resolution.reference.type_expr);
                    if let Some(terminal) = resolution.alias_chain.last() {
                        let bases: Vec<Id<TypeExpr>> = types
                            .environments
                            .iter()
                            .flat_map(|environment| environment.type_resolutions.iter())
                            .filter(|item| {
                                item.reference.owner.identity == *terminal
                                    && item.reference.role
                                        == ProjectModuleTypeReferenceRole::TypeAliasBase
                                    && item.direct_kind == ProjectResolvedTypeKind::Builtin
                            })
                            .map(|item| item.reference.type_expr)
                            .collect();
                        decimal_expr = if bases.len() == 1 {
                            Some(bases[0])
                        } else {
                            None
                        };
                    }
                }
                if decimal.is_some() {
                    // Exact compatible parents retain all parameter sources.
                } else if let Some(expr) = decimal_expr {
                    let (found, diagnostic) =
                        pietto_semantic::semantic::analyzer::_decimal_precision_scale_fact(
                            ast, expr,
                        );
                    decimal = found;
                    if diagnostic.is_some() {
                        reason = Some(ProjectRowEquivalenceReason::DecimalParametersInvalid);
                    } else if decimal.is_none() {
                        reason = Some(ProjectRowEquivalenceReason::DecimalParametersMissing);
                    }
                } else if let Some(computed) = resolved.digits.0 {
                    decimal = Some(Arc::new(DecimalPrecisionScale {
                        precision: computed.precision,
                        scale: computed.scale,
                    }));
                } else {
                    reason = Some(ProjectRowEquivalenceReason::DecimalParametersMissing);
                }
            }
        } else if resolved.kind != ProjectResolvedTypeKind::Enum {
            reason = Some(ProjectRowEquivalenceReason::UnsupportedType);
        }
        Self {
            selected,
            types,
            resolution,
            decimal_type_expr: decimal_expr,
            decimal,
            reason,
            parents,
        }
    }

    /// py: line 231
    #[must_use]
    pub fn type_concrete(&self) -> bool {
        !matches!(
            self.reason,
            Some(
                ProjectRowEquivalenceReason::UnknownType
                    | ProjectRowEquivalenceReason::TypeEvidenceMismatch
                    | ProjectRowEquivalenceReason::DecimalParametersMissing
                    | ProjectRowEquivalenceReason::DecimalParametersInvalid
            )
        )
    }
}

/// py: `_project/project_row_equivalence.py:241`: complete source-ordered
/// capability assessment, confined to visible fields.
pub struct ProjectRowEquivalence {
    pub fields: Vec<Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>,
    pub types: Arc<ProjectTypeSourceResolutionSet>,
    pub evidence: Vec<Arc<ProjectRowEquivalenceField>>,
}
impl PartialEq for ProjectRowEquivalence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectRowEquivalence {}
impl std::hash::Hash for ProjectRowEquivalence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectRowEquivalence {
    /// py: line 248
    ///
    /// # Panics
    /// When `fields` is empty or not one owner's visible fields in order.
    #[must_use]
    pub fn new(
        ast: &Ast,
        fields: Vec<Arc<crate::_project::project_final_outputs::ProjectCompletedOutputField>>,
        types: Arc<ProjectTypeSourceResolutionSet>,
    ) -> Self {
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ProjectRowEquivalence.__post_init__");
        let owner = &fields
            .first()
            .expect("ValueError: Row equivalence requires the complete visible field tuple.")
            .owner;
        assert!(
            fields.iter().enumerate().all(|(index, item)| {
                Arc::ptr_eq(&item.owner, owner)
                    && usize::try_from(item.selected_output_ordinal) == Ok(index)
            }),
            "ValueError: Row equivalence requires exact visible source order."
        );
        let evidence = fields
            .iter()
            .map(|item| {
                Arc::new(ProjectRowEquivalenceField::new(
                    ast,
                    Selected::ProjectCompletedOutputField(Arc::clone(item)),
                    Arc::clone(&types),
                ))
            })
            .collect();
        Self {
            fields,
            types,
            evidence,
        }
    }

    /// py: line 269
    #[must_use]
    pub fn supported(&self) -> bool {
        self.evidence.iter().all(|item| item.reason.is_none())
    }
}

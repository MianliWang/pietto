//! Mirror of `pietto._project.project_result_contract` (`src/pietto/_project/project_result_contract.py`, 406 lines; Pietto 191f0eed).
//!
//! Both authorities: the plan path (`ProjectSQLPlanVerification`) and the compiled path
//! (`CompiledSQLPlanVerification`: `_neutral`'s compiled branch, `_compiled_element`). Python's
//! duck typing over the two plans' ports and entries is [`Port`] and [`Roots`].
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, TypeExpr};
use pietto_emit::_project::project_scalar_meaning::{
    _compiled_output_entry, _output_entry, CompiledMeaningError, Meaning, ScalarMeaningBundle,
    ScalarMeaningError, verify_compiled_scalar_meaning, verify_scalar_meaning,
};
use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
use pietto_emit::_project::project_sql_emission_nested::CollectRef;
use pietto_emit::_project::project_sql_emission_scopes::PortOrCompiled;
use pietto_emit::ports::CompletionPortImpl;
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_plan::_project::project_sql_plan::{
    CompiledSQLPlan, CompiledSQLPort, ProjectSQLPlan, Raised, entry_active_output,
};
use pietto_plan::_project::project_sql_plan_nested::collect_of;
use pietto_plan::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_compiled_sql_plan, verify_project_sql_plan,
};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOr;
use pietto_project_base::_project::project_compiled_schema::{
    Address, SchemaError, Value as Wire, collection_source,
};
use pietto_project_core::_project::model::{
    ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
    ProjectRowFieldProvenance,
};
use pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity;
use pietto_qbir::_project::project_query_block_ir::{
    CompiledIROperator, CompiledIRProperty, CompiledIRRowOutput, ProjectIRActiveRowOutput,
    ProjectIRConcreteQueryBlockEntry, ProjectIRQueryBlockRelationOrdering,
};

/// py: `_project/project_result_contract.py:19` (a `ValueError`; `str(exc)` is the category)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultError {
    pub category: String,
    /// The label of the result column whose value was refused.
    pub column: Option<String>,
}
impl ResultError {
    /// py: line 22
    pub fn new(category: &str) -> Self {
        Self {
            category: category.to_owned(),
            column: None,
        }
    }
}
impl std::fmt::Display for ResultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.category)
    }
}

/// What a results function raises: its own `ResultError`, or an upstream exception passing
/// through unchanged (a `ScalarMeaningError`, or any other class the plan layer raises).
#[derive(Debug, Clone)]
pub enum Raise {
    Result(ResultError),
    Meaning(ScalarMeaningError),
    Other(Raised),
}
impl Raise {
    /// This refusal, of a value of the result column `label`.
    #[must_use]
    pub fn of_column(mut self, label: &str) -> Self {
        if let Self::Result(error) = &mut self {
            error.column = Some(label.to_owned());
        }
        self
    }
    /// `isinstance(exc, ValueError)`: all three of this crate's own classes are.
    pub fn is_value_error(&self) -> bool {
        match self {
            Self::Result(_) | Self::Meaning(_) => true,
            Self::Other(raised) => ["ValueError", "CompiledError"].contains(&raised.class),
        }
    }
}
impl From<SchemaError> for Raise {
    /// A `CompiledError` (a ValueError) or the Python class the compiled schema raises.
    fn from(error: SchemaError) -> Self {
        Self::Other(match error {
            SchemaError::Compiled(error) => Raised::new("CompiledError", &error.0),
            SchemaError::Python(class) => Raised::new(class, ""),
            SchemaError::Raised(class, message) => Raised::new(class, message),
        })
    }
}
impl From<CompiledMeaningError> for Raise {
    fn from(error: CompiledMeaningError) -> Self {
        match error {
            CompiledMeaningError::Meaning(error) => Self::Meaning(error),
            CompiledMeaningError::Compiled(error) => error.into(),
        }
    }
}
impl From<ResultError> for Raise {
    fn from(error: ResultError) -> Self {
        Self::Result(error)
    }
}
impl From<ScalarMeaningError> for Raise {
    fn from(error: ScalarMeaningError) -> Self {
        Self::Meaning(error)
    }
}
impl From<Raised> for Raise {
    fn from(error: Raised) -> Self {
        Self::Other(error)
    }
}

/// `raise ResultError(category)`.
pub fn fail<T>(category: &str) -> Result<T, Raise> {
    Err(Raise::Result(ResultError::new(category)))
}

/// py: `_project/project_result_contract.py:28`
#[derive(Debug)]
pub struct ScalarShape {
    /// `evidence.field_def.type_expr`, or None.
    pub declared: Option<Id<TypeExpr>>,
    pub canonical: Arc<ProjectResolvedType>,
}

/// A leaf's port: the plan's export, or the compiled plan's (compared by identity).
pub type Port = PortOrCompiled;

/// `port.field.evidence`, `port.field.effective_nullability` and `port.identity.name` of either
/// plan's port.
pub fn port_facts(port: &Port) -> (&Arc<ProjectRowField>, ProjectRowFieldNullability, &str) {
    match port {
        OrCompiled::Project(p) => (
            &p.field.evidence,
            p.field.effective_nullability,
            &p.identity.name,
        ),
        OrCompiled::Compiled(p) => (
            &p.field.evidence,
            p.field.effective_nullability(),
            &p.identity.name,
        ),
    }
}

/// The plan path's owner, active output, multiplicity and ordering, borrowed.
pub type ProjectRoots<'a> = (
    &'a Arc<ProjectDeclarationOccurrence>,
    &'a ProjectIRActiveRowOutput,
    ProjectJoinedRowMultiplicity,
    Option<&'a ProjectIRQueryBlockRelationOrdering>,
);

/// An entry's `owner`, `active_output` and `active_properties`' `multiplicity` and `ordering`
/// (a contract's: the selected owner and entry; a nested shape's: its let's), by path.
#[derive(Clone)]
pub enum Roots {
    Project {
        owner: Arc<ProjectDeclarationOccurrence>,
        output: ProjectIRActiveRowOutput,
        multiplicity: ProjectJoinedRowMultiplicity,
        ordering: Option<ProjectIRQueryBlockRelationOrdering>,
    },
    Compiled {
        owner: Arc<CompiledDeclarationOccurrence>,
        output: Arc<CompiledIRRowOutput>,
        multiplicity: Arc<CompiledIRProperty>,
        ordering: Arc<CompiledIRProperty>,
    },
}
impl Roots {
    fn project(
        owner: Arc<ProjectDeclarationOccurrence>,
        entry: &ProjectIRConcreteQueryBlockEntry,
    ) -> Self {
        let properties = entry.active_properties();
        Self::Project {
            owner,
            output: entry_active_output(entry),
            multiplicity: properties.multiplicity,
            ordering: properties.ordering.clone(),
        }
    }
    fn compiled(owner: Arc<CompiledDeclarationOccurrence>, entry: &CompiledIROperator) -> Self {
        let properties = entry.active_properties();
        Self::Compiled {
            owner,
            output: entry.active_output().clone(),
            multiplicity: properties.multiplicity.clone(),
            ordering: properties.ordering.clone(),
        }
    }
    /// The plan path's four, which the portable projection reads (a compiled contract never
    /// reaches it: `project_checked` refuses its authority first).
    pub fn project_roots(&self) -> Result<ProjectRoots<'_>, Raise> {
        match self {
            Self::Project {
                owner,
                output,
                multiplicity,
                ordering,
            } => Ok((owner, output, *multiplicity, ordering.as_ref())),
            Self::Compiled { .. } => foreign_port(),
        }
    }
    /// Python `is` on each of the four (an enum member's `is` is equality).
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Project {
                    owner: a,
                    output: b,
                    multiplicity: c,
                    ordering: d,
                },
                Self::Project {
                    owner: e,
                    output: f,
                    multiplicity: g,
                    ordering: h,
                },
            ) => Arc::ptr_eq(a, e) && same_output(b, f) && c == g && same_ordering(d, h),
            (
                Self::Compiled {
                    owner: a,
                    output: b,
                    multiplicity: c,
                    ordering: d,
                },
                Self::Compiled {
                    owner: e,
                    output: f,
                    multiplicity: g,
                    ordering: h,
                },
            ) => Arc::ptr_eq(a, e) && Arc::ptr_eq(b, f) && Arc::ptr_eq(c, g) && Arc::ptr_eq(d, h),
            _ => false,
        }
    }
}

/// py: `_project/project_result_contract.py:34` (`owner`, `output`, `multiplicity`, `ordering`
/// are `roots`)
///
/// Python's `eq=False` frozen dataclass compares by identity and refuses assignment; this type
/// has no `PartialEq`, and a contract holds it behind an `Arc` (no field is assignable through it):
///
/// ```compile_fail
/// use pietto_results::_project::project_result_contract::NestedShape;
/// fn same(a: &NestedShape, b: &NestedShape) -> bool {
///     a == b
/// }
/// ```
pub struct NestedShape {
    pub collect: CollectRef,
    pub roots: Roots,
    pub fields: Vec<Arc<ResultField>>,
}

/// `ScalarShape | NestedShape`.
#[derive(Clone)]
pub enum Shape {
    Scalar(Arc<ScalarShape>),
    Nested(Arc<NestedShape>),
}

/// py: `_project/project_result_contract.py:46` (the `TYPE_CHECKING` subclass `ScalarField` is
/// this type with a `Shape::Scalar`).
pub struct ResultField {
    pub ordinal: i64,
    pub label: String,
    pub port: Port,
    pub shape: Shape,
    pub nullability: ProjectRowFieldNullability,
    pub provenance: Option<Arc<ProjectRowFieldProvenance>>,
    pub meaning: Option<Meaning>,
}
impl ResultField {
    /// `field.shape.canonical` of a scalar leaf (`None` for a nested one).
    pub fn canonical(&self) -> Option<&Arc<ProjectResolvedType>> {
        match &self.shape {
            Shape::Scalar(shape) => Some(&shape.canonical),
            Shape::Nested(_) => None,
        }
    }
}
impl std::fmt::Debug for ResultField {
    /// The dataclass repr: `port`, `nullability`, `provenance`, `meaning` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultField")
            .field("ordinal", &self.ordinal)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// `TYPE_CHECKING` only: a verified leaf whose shape is scalar.
pub type ScalarField = ResultField;

/// py: `_project/project_result_contract.py:57`
pub struct ResultShape {
    pub fields: Vec<Arc<ResultField>>,
}

/// py: `_project/project_result_contract.py:64` (`owner`, `output`, `multiplicity`, `ordering`
/// are `roots`)
pub struct PiettoResultContract {
    pub authority: Verification,
    pub roots: Roots,
    pub shape: Arc<ResultShape>,
    pub scalar_meaning: Option<Arc<ScalarMeaningBundle>>,
}

/// py: `_project/project_result_contract.py:84` (an allowlist: a new resolved kind is never a
/// scalar leaf by default)
pub const _SCALAR_KINDS: &[ProjectResolvedTypeKind] = &[
    ProjectResolvedTypeKind::Builtin,
    ProjectResolvedTypeKind::TypeAlias,
    ProjectResolvedTypeKind::Enum,
];

/// Python `a is b` on two active outputs.
pub fn same_output(a: &ProjectIRActiveRowOutput, b: &ProjectIRActiveRowOutput) -> bool {
    use ProjectIRActiveRowOutput as O;
    match (a, b) {
        (O::ProjectIRRelationRowOutput(a), O::ProjectIRRelationRowOutput(b)) => Arc::ptr_eq(a, b),
        (O::ProjectIRQueryBlockRowOutput(a), O::ProjectIRQueryBlockRowOutput(b)) => {
            Arc::ptr_eq(a, b)
        }
        _ => false,
    }
}

/// Python `a is b` on two optional orderings.
pub fn same_ordering(
    a: &Option<ProjectIRQueryBlockRelationOrdering>,
    b: &Option<ProjectIRQueryBlockRelationOrdering>,
) -> bool {
    use ProjectIRQueryBlockRelationOrdering as O;
    match (a, b) {
        (None, None) => true,
        (
            Some(O::ProjectIRProvidedRelationOrdering(a)),
            Some(O::ProjectIRProvidedRelationOrdering(b)),
        ) => Arc::ptr_eq(a, b),
        (Some(O::ProjectRelationOrdering(a)), Some(O::ProjectRelationOrdering(b))) => {
            Arc::ptr_eq(a, b)
        }
        _ => false,
    }
}

/// Python `a is b` on two optional meanings.
fn same_meaning(a: &Option<Meaning>, b: &Option<Meaning>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same(b),
        _ => false,
    }
}

fn same_option<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_result_contract.py:93`
/// The verified fields of a reader that is not open to nested shapes yet.
pub fn scalar_fields(contract: &PiettoResultContract) -> Result<Vec<Arc<ScalarField>>, Raise> {
    let fields = &contract.shape.fields;
    if fields
        .iter()
        .any(|leaf| matches!(leaf.shape, Shape::Nested(_)))
    {
        return fail("NESTED_UNAVAILABLE");
    }
    Ok(fields.clone())
}

/// The plan of a plan-path verification (`checked.plan`, a `ProjectSQLPlan`).
pub(crate) fn plan_of(checked: &ProjectSQLPlanVerification) -> Result<&Arc<ProjectSQLPlan>, Raise> {
    match &checked.plan {
        PlanOr::ProjectSQLPlan(plan) => Ok(plan),
        PlanOr::ProjectSQLPlanUnavailable(_) => fail("ROOT"),
    }
}

/// The plan-path verification of `checked`; the compiled one has no analysis bundle.
/// shortcut: the AttributeError's text is not Python's (the portable projection reads the bundle
/// at its first plan read); upgrade if a compiled contract's export reaches a corpus cell.
pub fn project_checked(checked: &Verification) -> Result<&Arc<ProjectSQLPlanVerification>, Raise> {
    match checked {
        Verification::ProjectSQLPlanVerification(checked) => Ok(checked),
        Verification::CompiledSQLPlanVerification(_) => Err(Raise::Other(Raised::new(
            "AttributeError",
            "'CompiledSQLPlanVerification' object has no attribute 'analysis_bundle'",
        ))),
    }
}

/// A leaf port of the other plan where this one's is read (never built by this module).
fn foreign_port<T>() -> Result<T, Raise> {
    Err(Raise::Other(Raised::new(
        "AttributeError",
        "a port of the other plan",
    )))
}

/// py: `_project/project_result_contract.py:101`
/// The selected entry's roots, the owner being `checked.selected_owner`.
pub fn _neutral(ast: &Ast, checked: &Verification) -> Result<Roots, Raise> {
    let checked = match checked {
        Verification::CompiledSQLPlanVerification(checked) => {
            let plan = &checked.plan;
            verify_compiled_sql_plan(&CompletionPortImpl, plan)?;
            if !Arc::ptr_eq(&checked.completed, &plan.ir.completed)
                || !Arc::ptr_eq(&checked.selected_owner, &plan.ir.selected.owner)
            {
                return fail("ROOT");
            }
            return Ok(Roots::compiled(
                checked.selected_owner.clone(),
                &plan.ir.selected,
            ));
        }
        Verification::ProjectSQLPlanVerification(checked) => checked,
    };
    plan_of(checked)?;
    if !verify_project_sql_plan(
        ast,
        &checked.plan,
        &checked.completed,
        &checked.analysis_bundle,
        &checked.selected_owner,
        checked.literal_policy,
        checked.envelope.as_ref(),
    )?
    .verified()
    {
        return fail("ROOT");
    }
    let entries = checked
        .analysis_bundle
        .root()
        .find_owner(&checked.selected_owner);
    match entries.as_slice() {
        [entry] => match entry.concrete() {
            Some(entry) => Ok(Roots::project(checked.selected_owner.clone(), &entry)),
            None => fail("ROOT"),
        },
        _ => fail("ROOT"),
    }
}

/// `verify_scalar_meaning(bundle, checked)`, its ScalarMeaningError as the ResultError of the
/// same category.
fn verify_meaning(
    ast: &Ast,
    bundle: &Arc<ScalarMeaningBundle>,
    checked: &Verification,
) -> Result<(), Raise> {
    let category = match checked {
        Verification::ProjectSQLPlanVerification(checked) => {
            match verify_scalar_meaning(ast, bundle, checked) {
                Ok(()) => return Ok(()),
                Err(exc) => exc.category,
            }
        }
        Verification::CompiledSQLPlanVerification(checked) => {
            match verify_compiled_scalar_meaning(bundle, checked) {
                Ok(()) => return Ok(()),
                Err(CompiledMeaningError::Meaning(exc)) => exc.category,
                Err(CompiledMeaningError::Compiled(exc)) => return Err(exc.into()),
            }
        }
    };
    fail(&category)
}

/// `checked.plan.exports`.
fn exports(checked: &Verification) -> Result<Vec<Port>, Raise> {
    Ok(match checked {
        Verification::ProjectSQLPlanVerification(checked) => plan_of(checked)?
            .exports
            .iter()
            .cloned()
            .map(Port::Project)
            .collect(),
        Verification::CompiledSQLPlanVerification(checked) => checked
            .plan
            .exports
            .iter()
            .cloned()
            .map(Port::Compiled)
            .collect(),
    })
}

/// py: `_project/project_result_contract.py:135`
pub fn build_result_contract(
    ast: &Ast,
    checked: &Verification,
    scalar_meaning: Option<&Arc<ScalarMeaningBundle>>,
) -> Result<Arc<PiettoResultContract>, Raise> {
    let roots = _neutral(ast, checked)?;
    if let Some(bundle) = scalar_meaning {
        verify_meaning(ast, bundle, checked)?;
    }
    let mut leaves = Vec::new();
    for (ordinal, port) in exports(checked)?.iter().enumerate() {
        let kind = port_facts(port).0.resolved_type.kind;
        if _SCALAR_KINDS.contains(&kind) {
            leaves.push(_scalar_leaf(
                ast,
                checked,
                ordinal as i64,
                port,
                scalar_meaning,
            )?);
        } else if kind == ProjectResolvedTypeKind::NestedRelation {
            leaves.push(_nested_leaf(
                ast,
                checked,
                ordinal as i64,
                port,
                scalar_meaning,
            )?);
        } else {
            return fail("SCALAR_UNAVAILABLE");
        }
    }
    let contract = Arc::new(PiettoResultContract {
        authority: checked.clone(),
        roots,
        shape: Arc::new(ResultShape { fields: leaves }),
        scalar_meaning: scalar_meaning.cloned(),
    });
    verify_result_contract(ast, &contract, checked)?;
    Ok(contract)
}

/// Python `a is b` on two verification roots.
pub fn same_verification(a: &Verification, b: &Verification) -> bool {
    match (a, b) {
        (
            Verification::ProjectSQLPlanVerification(a),
            Verification::ProjectSQLPlanVerification(b),
        ) => Arc::ptr_eq(a, b),
        (
            Verification::CompiledSQLPlanVerification(a),
            Verification::CompiledSQLPlanVerification(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_result_contract.py:172`
/// Compare every retained occurrence to upstream; never rebuild a contract.
pub fn verify_result_contract(
    ast: &Ast,
    contract: &PiettoResultContract,
    checked: &Verification,
) -> Result<(), Raise> {
    let roots = _neutral(ast, checked)?;
    if !same_verification(&contract.authority, checked) || !contract.roots.same(&roots) {
        return fail("ROOT");
    }
    if let Some(bundle) = &contract.scalar_meaning {
        verify_meaning(ast, bundle, checked)?;
    }
    let ports = exports(checked)?;
    if contract.shape.fields.len() != ports.len() {
        return fail("FIELD");
    }
    let bundle = contract.scalar_meaning.as_deref();
    for (ordinal, (leaf, port)) in contract.shape.fields.iter().zip(&ports).enumerate() {
        if !_same_leaf(ast, checked, leaf, ordinal as i64, port, bundle)? {
            return fail("FIELD");
        }
        if matches!(leaf.shape, Shape::Nested(_)) {
            _verify_nested(ast, checked, leaf, port, bundle)?;
        }
    }
    Ok(())
}

/// `evidence.field_def.type_expr if evidence.field_def is not None else None` (a compiled
/// port's evidence has no field definition).
fn declared_of(ast: &Ast, evidence: &ProjectRowField) -> Option<Id<TypeExpr>> {
    evidence.field_def.map(|field| ast.get(field).type_expr)
}

/// `_output_entry(checked, bundle, port)` of either authority.
fn output_entry(
    ast: &Ast,
    checked: &Verification,
    bundle: Option<&ScalarMeaningBundle>,
    port: &Port,
) -> Result<Option<Meaning>, Raise> {
    match (checked, port) {
        (Verification::ProjectSQLPlanVerification(checked), Port::Project(port)) => {
            Ok(_output_entry(ast, plan_of(checked)?, bundle, port)?)
        }
        (Verification::CompiledSQLPlanVerification(checked), Port::Compiled(port)) => {
            Ok(_compiled_output_entry(checked, bundle, port)?)
        }
        _ => foreign_port(),
    }
}

/// py: `_project/project_result_contract.py:211`
pub fn _scalar_leaf(
    ast: &Ast,
    checked: &Verification,
    ordinal: i64,
    port: &Port,
    scalar_meaning: Option<&Arc<ScalarMeaningBundle>>,
) -> Result<Arc<ResultField>, Raise> {
    let (evidence, nullability, name) = port_facts(port);
    let meaning = output_entry(ast, checked, scalar_meaning.map(|b| &**b), port)?;
    Ok(Arc::new(ResultField {
        ordinal,
        label: name.to_owned(),
        port: port.clone(),
        shape: Shape::Scalar(Arc::new(ScalarShape {
            declared: declared_of(ast, evidence),
            canonical: evidence.resolved_type.clone(),
        })),
        nullability,
        provenance: evidence.provenance.clone(),
        meaning,
    }))
}

/// py: `_project/project_result_contract.py:227`
/// One leaf's own facts against its port: a scalar leaf, or a container.
pub fn _same_leaf(
    ast: &Ast,
    checked: &Verification,
    leaf: &ResultField,
    ordinal: i64,
    port: &Port,
    scalar_meaning: Option<&ScalarMeaningBundle>,
) -> Result<bool, Raise> {
    let (evidence, nullability, name) = port_facts(port);
    if leaf.ordinal != ordinal
        || leaf.label != name
        || leaf.port != *port
        || leaf.nullability != nullability
        || !same_option(&leaf.provenance, &evidence.provenance)
    {
        return Ok(false);
    }
    let shape = match &leaf.shape {
        Shape::Nested(_) => {
            return Ok(
                evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation
                    && leaf.meaning.is_none(),
            );
        }
        Shape::Scalar(shape) => shape,
    };
    Ok(shape.declared == declared_of(ast, evidence)
        && Arc::ptr_eq(&shape.canonical, &evidence.resolved_type)
        && _SCALAR_KINDS.contains(&evidence.resolved_type.kind)
        && same_meaning(
            &leaf.meaning,
            &output_entry(ast, checked, scalar_meaning, port)?,
        ))
}

/// The one Collect read a nested export carries, its let's roots and exports.
pub type Element = (CollectRef, Roots, Vec<Port>);

/// Python truthiness of a compiled record value.
fn truthy(value: &Wire) -> bool {
    match value {
        Wire::None => false,
        Wire::Bool(value) => *value,
        Wire::Int(value) => *value != 0,
        Wire::Str(value) => !value.is_empty(),
        Wire::Path(value) => !value.is_empty(),
        Wire::Tuple(items) => !items.is_empty(),
        Wire::Address(_) | Wire::Scalar(_) => true,
    }
}

/// py: `_project/project_result_contract.py:257`
/// The compiled authority's counterpart of `_element` (Phase71 S09): the Collect a nested export
/// carries (through the parent's result unit), its let's terminal result unit and that unit's
/// ports, which the rebuilt S04 descriptor must name in order.
pub fn _compiled_element(plan: &CompiledSQLPlan, port: &CompiledSQLPort) -> Result<Element, Raise> {
    let operation = collection_source(
        &plan.ir.completed.root.records,
        &Wire::Address(Address::new(&port.r#ref.kind, port.r#ref.position)),
    )?;
    let mut collects = Vec::new();
    for collect in &plan.collects {
        let Some(operation) = operation else { break };
        let Some(reference) = plan.references.get(&operation.address) else {
            return Err(Raise::Other(Raised::new("KeyError", "")));
        };
        if Arc::ptr_eq(&collect.r#ref, reference) {
            collects.push(collect.clone());
        }
    }
    let definitions: Vec<_> = match collects.as_slice() {
        [collect] => plan
            .definitions
            .iter()
            .filter(|d| Arc::ptr_eq(&d.r#ref, &collect.producer))
            .collect(),
        _ => Vec::new(),
    };
    let ([collect], [definition]) = (collects.as_slice(), definitions.as_slice()) else {
        return fail("NESTED_ELEMENT");
    };
    let (entry, children) = (&definition.entry, &definition.exports);
    let nested = port
        .field
        .evidence
        .resolved_type
        .nested
        .as_ref()
        .expect("a NESTED_RELATION resolved type carries its descriptor");
    let properties = entry.active_properties();
    let bag = Wire::Tuple(vec![Wire::Str("bag".to_owned())]);
    if collect.children.len() != children.len()
        || collect
            .children
            .iter()
            .zip(children)
            .any(|(a, b)| !Arc::ptr_eq(a, &b.r#ref))
        || entry.kind != "result"
        || nested.element_fields.len() != children.len()
        || children
            .iter()
            .zip(&nested.element_fields)
            .any(|(child, item)| {
                child.identity.name != item.identity.name
                    || child.field.effective_nullability() != item.effective_nullability
                    || !_SCALAR_KINDS.contains(&child.field.evidence.resolved_type.kind)
            })
        || entry.owner.let_position.is_none()
        || nested.element_relation.let_position != entry.owner.let_position
        || properties.multiplicity.value != bag
    {
        return fail("NESTED_ELEMENT");
    }
    if !truthy(&properties.ordering.value) {
        return fail("NESTED_ORDER");
    }
    Ok((
        CollectRef::Compiled(collect.clone()),
        Roots::compiled(entry.owner.clone(), entry),
        children.iter().cloned().map(Port::Compiled).collect(),
    ))
}

/// py: `_project/project_result_contract.py:301`
/// The one Collect read a nested export carries, its producer's entry and exports; the S04
/// descriptor must name exactly those children.
pub fn _element(checked: &Verification, port: &Port) -> Result<Element, Raise> {
    let (checked, port) = match (checked, port) {
        (Verification::CompiledSQLPlanVerification(checked), Port::Compiled(port)) => {
            return _compiled_element(&checked.plan, port);
        }
        (Verification::ProjectSQLPlanVerification(checked), Port::Project(port)) => (checked, port),
        _ => return foreign_port(),
    };
    let plan = plan_of(checked)?;
    let collect = match collect_of(plan, &port.r#ref) {
        Ok(collect) => collect,
        Err(exc) if exc.class == "ValueError" => return fail("NESTED_ELEMENT"),
        Err(exc) => return Err(exc.into()),
    };
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| Arc::ptr_eq(&d.r#ref, &collect.producer))
        .collect();
    let [definition] = definitions.as_slice() else {
        return fail("NESTED_ELEMENT");
    };
    let (entry, children) = (&definition.entry, &definition.exports);
    let nested = port
        .field
        .evidence
        .resolved_type
        .nested
        .as_ref()
        .expect("a NESTED_RELATION resolved type carries its descriptor");
    let owner = entry.owner();
    let active = entry_active_output(entry).relational();
    let properties = entry.active_properties();
    if collect.children.len() != children.len()
        || collect
            .children
            .iter()
            .zip(children)
            .any(|(a, b)| !Arc::ptr_eq(a, &b.r#ref))
        || nested.element_fields.len() != children.len()
        || children
            .iter()
            .zip(&nested.element_fields)
            .any(|(child, item)| {
                *child.identity != *item.identity
                    || child.field.effective_nullability != item.effective_nullability
                    || !child.field.output.is(&active)
            })
        || owner.let_position.is_none()
        || owner.table_function.is_some()
        || owner.unnest_position.is_some()
        || properties.multiplicity != ProjectJoinedRowMultiplicity::Bag
    {
        return fail("NESTED_ELEMENT");
    }
    // Every collected let orders its rows (D71.03); a missing order is a broken invariant,
    // never a new refusal.
    if properties.ordering.is_none() {
        return fail("NESTED_ORDER");
    }
    Ok((
        CollectRef::Project(collect),
        Roots::project(owner, entry),
        children.iter().cloned().map(Port::Project).collect(),
    ))
}

/// py: `_project/project_result_contract.py:347`
pub fn _nested_leaf(
    ast: &Ast,
    checked: &Verification,
    ordinal: i64,
    port: &Port,
    scalar_meaning: Option<&Arc<ScalarMeaningBundle>>,
) -> Result<Arc<ResultField>, Raise> {
    let (collect, roots, children) = _element(checked, port)?;
    let mut fields = Vec::new();
    for (position, child) in children.iter().enumerate() {
        let kind = port_facts(child).0.resolved_type.kind;
        if kind == ProjectResolvedTypeKind::NestedRelation {
            return fail("NESTED_DEPTH");
        }
        if !_SCALAR_KINDS.contains(&kind) {
            return fail("SCALAR_UNAVAILABLE");
        }
        match _scalar_leaf(ast, checked, position as i64, child, scalar_meaning) {
            Ok(leaf) => fields.push(leaf),
            // Never a child Timestamp or UUID without its meaning.
            Err(Raise::Meaning(_)) => return fail("MEANING_UNAVAILABLE"),
            Err(exc) => return Err(exc),
        }
    }
    let (evidence, nullability, name) = port_facts(port);
    Ok(Arc::new(ResultField {
        ordinal,
        label: name.to_owned(),
        port: port.clone(),
        shape: Shape::Nested(Arc::new(NestedShape {
            collect,
            roots,
            fields,
        })),
        nullability,
        provenance: evidence.provenance.clone(),
        meaning: None,
    }))
}

/// py: `_project/project_result_contract.py:382`
pub fn _verify_nested(
    ast: &Ast,
    checked: &Verification,
    leaf: &ResultField,
    port: &Port,
    scalar_meaning: Option<&ScalarMeaningBundle>,
) -> Result<(), Raise> {
    let Shape::Nested(shape) = &leaf.shape else {
        unreachable!("the caller passes a nested leaf");
    };
    let same = (|| -> Result<bool, Raise> {
        let (collect, roots, children) = _element(checked, port)?;
        if !(shape.collect == collect
            && shape.roots.same(&roots)
            && shape.fields.len() == children.len())
        {
            return Ok(false);
        }
        for (position, (field, child)) in shape.fields.iter().zip(&children).enumerate() {
            if !(_same_leaf(ast, checked, field, position as i64, child, scalar_meaning)?
                && matches!(field.shape, Shape::Scalar(_)))
            {
                return Ok(false);
            }
        }
        Ok(true)
    })();
    match same {
        Ok(true) => Ok(()),
        Ok(false) => fail("FIELD"),
        // ResultError and ScalarMeaningError: a child is judged as its container.
        Err(exc) if exc.is_value_error() => fail("FIELD"),
        Err(exc) => Err(exc),
    }
}

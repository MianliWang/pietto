//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    CompiledEmissionArtifactBase, EmissionArtifact, EmissionArtifactBase,
};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_rendering::RenderedSQL;
use pietto_plan::_project::project_sql_emission_parameters::NativeUse;
use pietto_project_base::_project::project_compiled_schema::Value;

use crate::_project::project_guard_preparation::{CompiledGuardedArtifact, GuardedArtifact};

/// An artifact root (`ExecutionRequest.artifact`, a template's or binding's `artifact`): an
/// exact `EmissionArtifact` (emit's outcome artifact, whose `base()` is Some), the private
/// `GuardedArtifact`, an exact `CompiledEmissionArtifact` or the private `CompiledGuardedArtifact`.
/// A guarded artifact always travels in its own variant.
#[derive(Clone)]
pub enum EmissionArtifactOrCompiledEmissionArtifact {
    EmissionArtifact(Arc<dyn EmissionArtifact>),
    GuardedArtifact(Arc<GuardedArtifact>),
    CompiledEmissionArtifact(Arc<CompiledEmissionArtifactBase>),
    CompiledGuardedArtifact(Arc<CompiledGuardedArtifact>),
}

/// The fields every artifact has (a subclass's included), by request kind.
#[derive(Clone, Copy)]
pub enum ArtifactFields<'a> {
    Project(&'a EmissionArtifactBase),
    Compiled(&'a CompiledEmissionArtifactBase),
}

impl EmissionArtifactOrCompiledEmissionArtifact {
    /// `artifact.request`, `.ast`, ... of any of the four classes.
    pub fn fields(&self) -> ArtifactFields<'_> {
        match self {
            Self::EmissionArtifact(a) => ArtifactFields::Project(
                a.base()
                    .expect("AttributeError: a guarded artifact travels in its own variant"),
            ),
            Self::GuardedArtifact(a) => ArtifactFields::Project(&a.base),
            Self::CompiledEmissionArtifact(a) => ArtifactFields::Compiled(a),
            Self::CompiledGuardedArtifact(a) => ArtifactFields::Compiled(&a.base),
        }
    }

    /// The artifact as pietto-results holds it (a guarded one as its base class; a compiled
    /// guarded one as its shared base, which `ports::is_artifact` matches by identity).
    pub fn held(
        &self,
    ) -> pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact {
        use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact as A;
        match self {
            Self::EmissionArtifact(a) => A::Project(a.clone()),
            Self::GuardedArtifact(a) => A::Project(a.clone()),
            Self::CompiledEmissionArtifact(a) => A::Compiled(a.clone()),
            Self::CompiledGuardedArtifact(a) => A::Compiled(a.base.clone()),
        }
    }

    /// `artifact.request`.
    pub fn request(&self) -> PreparedEmissionOrCompiledPreparedEmission {
        match self.fields() {
            ArtifactFields::Project(a) => {
                PreparedEmissionOrCompiledPreparedEmission::PreparedEmission(a.request.clone())
            }
            ArtifactFields::Compiled(a) => {
                PreparedEmissionOrCompiledPreparedEmission::CompiledPreparedEmission(
                    a.request.clone(),
                )
            }
        }
    }

    /// Python `is`.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::EmissionArtifact(a), Self::EmissionArtifact(b)) => Arc::ptr_eq(a, b),
            (Self::GuardedArtifact(a), Self::GuardedArtifact(b)) => Arc::ptr_eq(a, b),
            (Self::CompiledEmissionArtifact(a), Self::CompiledEmissionArtifact(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::CompiledGuardedArtifact(a), Self::CompiledGuardedArtifact(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}

impl<'a> ArtifactFields<'a> {
    /// `artifact.request.sources`.
    pub fn sources(self) -> &'a [Arc<BoundSource>] {
        match self {
            Self::Project(a) => &a.request.sources,
            Self::Compiled(a) => &a.request.sources,
        }
    }

    /// How the statement's operations can fail on the target: the kind and the evidence of every
    /// generated requirement, and `time_zone` with the name of each zone that it converts in.
    pub fn evidence(self) -> Vec<(&'a str, &'a str)> {
        match self {
            Self::Project(a) => (a.generated_requirements.iter())
                .flat_map(|item| (item.evidence.iter()).map(|way| (&*item.kind, &**way)))
                .collect(),
            Self::Compiled(a) => {
                let records = &a.request.verification.completed.root.records;
                let zones = (records.of("time_zone")).filter_map(|r| match r.get("name") {
                    Ok(Value::Str(zone)) => Some(("time_zone", &**zone)),
                    _ => None,
                });
                (a.generated_requirements.iter())
                    .flat_map(|item| (item.evidence.iter()).map(|way| (&*item.kind, &**way)))
                    .chain(zones)
                    .collect()
            }
        }
    }

    /// `len(artifact.fixed_values)`.
    pub fn fixed_values_len(self) -> usize {
        match self {
            Self::Project(a) => a.fixed_values.len(),
            Self::Compiled(a) => a.fixed_values.len(),
        }
    }

    /// `artifact.request.family`.
    pub fn family(self) -> &'a str {
        match self {
            Self::Project(a) => &a.request.family,
            Self::Compiled(a) => &a.request.family,
        }
    }

    /// `artifact.parameter_uses`.
    pub fn parameter_uses(self) -> &'a [Arc<NativeUse>] {
        match self {
            Self::Project(a) => &a.parameter_uses,
            Self::Compiled(a) => &a.parameter_uses,
        }
    }

    /// `artifact.rendered`.
    pub fn rendered(self) -> &'a Arc<RenderedSQL> {
        match self {
            Self::Project(a) => &a.rendered,
            Self::Compiled(a) => &a.rendered,
        }
    }

    /// `artifact.ast`.
    pub fn ast(self) -> pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery {
        match self {
            Self::Project(a) => a.ast.clone(),
            Self::Compiled(a) => {
                pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::CompiledSQLQuery(
                    a.ast.clone(),
                )
            }
        }
    }

    /// `resource_limits(artifact.request)`.
    pub fn limits(self) -> pietto_emit::_project::project_sql_emission_ast::ResourceLimits {
        use pietto_emit::_project::project_sql_emission_ast::resource_limits_of;
        match self {
            Self::Project(a) => resource_limits_of(&a.request.family, &a.request.premises),
            Self::Compiled(a) => resource_limits_of(&a.request.family, &a.request.premises),
        }
    }
}

/// `int | Expr` (`Select.limit`, `Select.offset`).
#[derive(Debug, Clone, PartialEq)]
pub enum IntOrExpr {
    Int(i64),
    Expr(std::sync::Arc<crate::_project::project_refinement_rendering::Expr>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum PendingGuardScopeOrCompiledPendingGuardScope {
    PendingGuardScope(
        std::sync::Arc<crate::_project::project_guard_preparation::PendingGuardScope>,
    ),
    CompiledPendingGuardScope(
        std::sync::Arc<crate::_project::project_guard_preparation::CompiledPendingGuardScope>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PostgresAccessOrMySQLAccess {
    PostgresAccess(std::sync::Arc<crate::_project::project_execution::PostgresAccess>),
    MySQLAccess(std::sync::Arc<crate::_project::project_execution::MySQLAccess>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum PreparedEmissionOrCompiledPreparedEmission {
    PreparedEmission(
        std::sync::Arc<pietto_emit::_project::project_sql_emission_contract::PreparedEmission>,
    ),
    CompiledPreparedEmission(
        std::sync::Arc<
            pietto_emit::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum SQLSelectOrSQLRowQueryOrSQLJoinQuery {
    SQLSelect(std::sync::Arc<pietto_emit::_project::project_sql_emission_ast::SQLSelect>),
    SQLRowQuery(std::sync::Arc<pietto_emit::_project::project_sql_emission_ast::SQLRowQuery>),
    SQLJoinQuery(std::sync::Arc<pietto_emit::_project::project_sql_emission_ast::SQLJoinQuery>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SelectOrSetQuery {
    Select(std::sync::Arc<crate::_project::project_refinement_rendering::Select>),
    SetQuery(std::sync::Arc<crate::_project::project_refinement_rendering::SetQuery>),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `Artifact`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Artifact;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// `raise ValueError(code)`: the value-free category the refinement, guard and binding checks raise.
/// A `UnicodeEncodeError` (a `ValueError` subclass) carries the class name as its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError(pub String);
impl ValueError {
    pub fn new(code: &str) -> Self {
        Self(code.to_owned())
    }
}
impl std::fmt::Display for ValueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ValueError {}

//! Mirror of `pietto._project.extension_catalog_availability` (`src/pietto/_project/extension_catalog_availability.py`, 288 lines; Pietto 191f0eed).
//!
//! Private extension-catalog availability and exact target selection: the records `pietto-plan`
//! encodes, and the only builder of its two selection records, [`select_extension_catalog`],
//! which no production code calls since the package explain document retired (PC2.09); plan's
//! target request tests build their catalog context with it. The constructors return the
//! `ValueError` text of `__post_init__`; the exact-type and iterable checks and the `__new__`
//! refusals are the Rust types.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::model::ProjectRoot;
use pietto_semantic::semantic::extension_catalog::{
    ConstructedExtensionCatalog, ExtensionCatalogReference, ExtensionCatalogTarget,
};
use pyvalue::PyError;

use crate::_project::capability_availability::value_error;

/// py: `_project/extension_catalog_availability.py:19`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogAvailabilityOwner {
    /// `COMPILER`
    Compiler,
    /// `PROJECT`
    Project,
}
impl ExtensionCatalogAvailabilityOwner {
    pub const ALL: &'static [Self] = &[Self::Compiler, Self::Project];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Compiler => "compiler",
            Self::Project => "project",
        }
    }
}
impl PartialOrd for ExtensionCatalogAvailabilityOwner {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogAvailabilityOwner {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/extension_catalog_availability.py:24`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogAvailabilityDeclaration {
    pub owner: ExtensionCatalogAvailabilityOwner,
    pub position: i64,
    pub catalog: Arc<ConstructedExtensionCatalog>,
    pub project: Option<Arc<ProjectRoot>>,
}
impl ExtensionCatalogAvailabilityDeclaration {
    /// py: line 30
    pub fn new(
        owner: ExtensionCatalogAvailabilityOwner,
        position: i64,
        catalog: Arc<ConstructedExtensionCatalog>,
        project: Option<Arc<ProjectRoot>>,
    ) -> Result<Self, PyError> {
        if position < 0 {
            return Err(value_error(
                "catalog availability requires a non-negative position",
            ));
        }
        match (owner, &project) {
            (ExtensionCatalogAvailabilityOwner::Compiler, Some(_)) => {
                return Err(value_error(
                    "compiler catalog availability forbids a project root",
                ));
            }
            (ExtensionCatalogAvailabilityOwner::Project, None) => {
                return Err(value_error(
                    "project catalog availability requires an exact project root",
                ));
            }
            _ => {}
        }
        Ok(Self {
            owner,
            position,
            catalog,
            project,
        })
    }
    /// py: line 50
    #[must_use]
    pub fn target(&self) -> &Arc<ExtensionCatalogTarget> {
        &self.catalog.metadata.target
    }
}

/// py: `_project/extension_catalog_availability.py:59` (the iterable and exact-type checks are
/// the Rust types)
pub fn _freeze_declarations(
    declarations: &[Arc<ExtensionCatalogAvailabilityDeclaration>],
) -> Result<(), PyError> {
    if declarations
        .iter()
        .enumerate()
        .any(|(position, declaration)| declaration.position != position as i64)
    {
        return Err(value_error(
            "catalog availability positions must be dense and ordered",
        ));
    }
    Ok(())
}

/// py: `_project/extension_catalog_availability.py:80`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeclaredExtensionCatalogAvailability {
    pub declarations: Vec<Arc<ExtensionCatalogAvailabilityDeclaration>>,
}
impl DeclaredExtensionCatalogAvailability {
    /// py: line 84
    pub fn new(
        declarations: Vec<Arc<ExtensionCatalogAvailabilityDeclaration>>,
    ) -> Result<Self, PyError> {
        _freeze_declarations(&declarations)?;
        Ok(Self { declarations })
    }
}

/// py: `_project/extension_catalog_availability.py:92`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExtensionCatalogSelectionCandidateIdentity {
    pub reference: Arc<ExtensionCatalogReference>,
    pub target: Arc<ExtensionCatalogTarget>,
    pub content_sha256: String,
}
impl ExtensionCatalogSelectionCandidateIdentity {
    /// py: line 97
    pub fn new(
        reference: Arc<ExtensionCatalogReference>,
        target: Arc<ExtensionCatalogTarget>,
        content_sha256: &str,
    ) -> Result<Self, PyError> {
        if content_sha256.len() != 64
            || !content_sha256
                .chars()
                .all(|character| "0123456789abcdef".contains(character))
        {
            return Err(value_error(
                "catalog candidate identity requires exact SHA-256 text",
            ));
        }
        Ok(Self {
            reference,
            target,
            content_sha256: content_sha256.to_owned(),
        })
    }
}

/// py: `_project/extension_catalog_availability.py:113`
pub fn _candidate_identity(
    catalog: &ConstructedExtensionCatalog,
) -> Result<ExtensionCatalogSelectionCandidateIdentity, PyError> {
    ExtensionCatalogSelectionCandidateIdentity::new(
        Arc::clone(&catalog.metadata.catalog),
        Arc::clone(&catalog.metadata.target),
        &catalog.content_sha256,
    )
}

/// py: `_project/extension_catalog_availability.py:123`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub struct ExtensionCatalogSelectionCandidate {
    pub identity: Arc<ExtensionCatalogSelectionCandidateIdentity>,
    pub catalog: Arc<ConstructedExtensionCatalog>,
    pub declarations: Vec<Arc<ExtensionCatalogAvailabilityDeclaration>>,
}

/// py: `_project/extension_catalog_availability.py:133`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionCatalogSelectionOutcome {
    /// `UNDECLARED`
    Undeclared,
    /// `SELECTED`
    Selected,
    /// `AMBIGUOUS`
    Ambiguous,
    /// `CONFLICT`
    Conflict,
}
impl ExtensionCatalogSelectionOutcome {
    pub const ALL: &'static [Self] = &[
        Self::Undeclared,
        Self::Selected,
        Self::Ambiguous,
        Self::Conflict,
    ];
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Undeclared => "undeclared",
            Self::Selected => "selected",
            Self::Ambiguous => "ambiguous",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ExtensionCatalogSelectionOutcome {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ExtensionCatalogSelectionOutcome {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/extension_catalog_availability.py:140`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub struct ExtensionCatalogSelectionResult {
    pub outcome: ExtensionCatalogSelectionOutcome,
    pub requested_target: Arc<ExtensionCatalogTarget>,
    pub active_project: Option<Arc<ProjectRoot>>,
    pub availability: Arc<DeclaredExtensionCatalogAvailability>,
    pub applicable_declarations: Vec<Arc<ExtensionCatalogAvailabilityDeclaration>>,
    pub excluded_project_declarations: Vec<Arc<ExtensionCatalogAvailabilityDeclaration>>,
    pub target_declarations: Vec<Arc<ExtensionCatalogAvailabilityDeclaration>>,
    pub candidates: Vec<Arc<ExtensionCatalogSelectionCandidate>>,
    pub selected_catalog: Option<Arc<ConstructedExtensionCatalog>>,
}

/// py: `_project/extension_catalog_availability.py:156`
#[must_use]
pub fn _candidate_sort_key(identity: &ExtensionCatalogSelectionCandidateIdentity) -> [&str; 8] {
    let (reference, target) = (&identity.reference, &identity.target);
    [
        &reference.identity.namespace,
        &reference.identity.name,
        &reference.release,
        &target.database_family,
        &target.database_release,
        &target.extension_identity,
        &target.extension_release,
        &identity.content_sha256,
    ]
}

/// py: `_project/extension_catalog_availability.py:233`
pub fn select_extension_catalog(
    availability: &Arc<DeclaredExtensionCatalogAvailability>,
    requested_target: &Arc<ExtensionCatalogTarget>,
    active_project: Option<&Arc<ProjectRoot>>,
) -> Result<Arc<ExtensionCatalogSelectionResult>, PyError> {
    let (mut applicable, mut excluded) = (Vec::new(), Vec::new());
    for declaration in &availability.declarations {
        let applies = declaration.owner == ExtensionCatalogAvailabilityOwner::Compiler
            || active_project
                .is_some_and(|active| declaration.project.as_deref() == Some(&**active));
        if applies {
            &mut applicable
        } else {
            &mut excluded
        }
        .push(Arc::clone(declaration));
    }

    let target_declarations: Vec<_> = applicable
        .iter()
        .filter(|declaration| **declaration.target() == **requested_target)
        .cloned()
        .collect();
    let mut declarations_by_identity: IndexMap<_, Vec<_>> = IndexMap::new();
    for declaration in &target_declarations {
        declarations_by_identity
            .entry(_candidate_identity(&declaration.catalog)?)
            .or_default()
            .push(Arc::clone(declaration));
    }
    let mut groups: Vec<_> = declarations_by_identity.into_iter().collect();
    groups.sort_by(|(left, _), (right, _)| {
        _candidate_sort_key(left).cmp(&_candidate_sort_key(right))
    });
    let candidates: Vec<_> = groups
        .into_iter()
        .map(|(identity, declarations)| {
            Arc::new(ExtensionCatalogSelectionCandidate {
                identity: Arc::new(identity),
                catalog: Arc::clone(&declarations[0].catalog),
                declarations,
            })
        })
        .collect();

    let mut digests_by_coordinate: HashMap<_, HashSet<&str>> = HashMap::new();
    for candidate in &candidates {
        let identity = &candidate.identity;
        digests_by_coordinate
            .entry((&identity.reference, &identity.target))
            .or_default()
            .insert(&identity.content_sha256);
    }
    let outcome = if candidates.is_empty() {
        ExtensionCatalogSelectionOutcome::Undeclared
    } else if digests_by_coordinate
        .values()
        .any(|digests| digests.len() > 1)
    {
        ExtensionCatalogSelectionOutcome::Conflict
    } else if candidates.len() > 1 {
        ExtensionCatalogSelectionOutcome::Ambiguous
    } else {
        ExtensionCatalogSelectionOutcome::Selected
    };
    let selected_catalog = (outcome == ExtensionCatalogSelectionOutcome::Selected)
        .then(|| Arc::clone(&candidates[0].catalog));
    Ok(Arc::new(ExtensionCatalogSelectionResult {
        outcome,
        requested_target: Arc::clone(requested_target),
        active_project: active_project.cloned(),
        availability: Arc::clone(availability),
        applicable_declarations: applicable,
        excluded_project_declarations: excluded,
        target_declarations,
        candidates,
        selected_catalog,
    }))
}

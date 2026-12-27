//! `tests/test_project_module_attribution_dependency_origin_provenance_lineage.py`: the private
//! attribution sidecar (`module_attribution`): its carriers, its fact set's integrity checks
//! (`ProjectModuleAttributionFactSet::__post_init__`, run by `replace!`) and the builder's root
//! checks. Rows of this lane only.

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectModuleRowFieldKind, ProjectParseCheckResult, ProjectRelationRowSchemaReason,
    ProjectRelationRowSchemaStatus, ProjectSemanticResult, ProjectSymbolKind,
    build_empty_project_semantic_result,
};
use pietto_project_core::_project::module_attribution::{
    _ProjectModuleAttributionAuthority, _build_project_module_attribution_fact_set,
    _derive_project_module_attribution_fact_collections, _import_identity,
    _validate_resolution_identity_closure, ProjectModuleAttributionFactSet,
    ProjectModuleDeclarationAttribution, ProjectModuleDependencyKind, ProjectModuleProjectionKind,
    ProjectModuleReferenceRole, ProjectModuleRelationLineage,
};
use pietto_project_core::_project::module_carrier::{ProjectCompilationMode, ProjectLogicalModule};
use pietto_project_core::_project::module_graph::ProjectModuleDiagnosticSet;
use pietto_project_core::_project::module_relation_resolution::{
    ProjectModuleRelationResolutionIssue, ProjectModuleRelationResolutionIssueStatus,
    ProjectModuleRelationResolutionSet, ProjectModuleRelationRowFact,
};
use pietto_project_core::_project::module_resolution::ProjectTypeSourceResolutionSet;
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleSemanticFactSet;
use pietto_project_core::_project::selected_input_index::ProjectSelectedInputIndex;
use pietto_project_core::_project::trusted_source::ProjectSource;
use pyvalue::PyStr;

use crate::forge::{Project, Stages, reversed, semantic_result};

/// `_semantic_project(root, sources)`: the parse (asserted ok) and its empty semantic result.
pub(super) fn semantic_project(
    name: &str,
    files: &[(&str, &str)],
) -> (Stages, Arc<ProjectSemanticResult>) {
    Project::new(name, files).semantic()
}

/// `_facts(semantic)`.
pub(super) fn facts(semantic: &ProjectSemanticResult) -> Arc<ProjectModuleAttributionFactSet> {
    semantic
        .module_attribution_facts
        .clone()
        .expect("attribution facts")
}

/// `_declaration(facts, module_path, name)`.
fn declaration(
    facts: &ProjectModuleAttributionFactSet,
    module_path: &str,
    name: &str,
) -> Arc<ProjectModuleDeclarationAttribution> {
    let matches: Vec<_> = (facts.declarations.iter())
        .filter(|item| {
            item.identity.identity.module_path == module_path
                && item.identity.identity.declared_name == name
        })
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// `_lineage(facts, module_path, owner_name)`.
fn lineage(
    facts: &ProjectModuleAttributionFactSet,
    module_path: &str,
    owner_name: &str,
) -> Arc<ProjectModuleRelationLineage> {
    let owner = declaration(facts, module_path, owner_name).identity.clone();
    let matches = facts.find_row_lineage(&owner);
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// Every element of `values` is the same allocation as the one at its position in `authority`
/// (Python's `values is authority` on the retained tuples).
fn same<T>(values: &[Arc<T>], authority: &[Arc<T>]) -> bool {
    values.len() == authority.len() && values.iter().zip(authority).all(|(a, b)| Arc::ptr_eq(a, b))
}

const IMPORTER: &str = "from \"z.pietto\" import (\n    type Base as First,\n    type Base as Second)\nshape Uses:\n    first: First\n    second: Second\n";

/// tests/test_project_module_attribution_dependency_origin_provenance_lineage.py::test_private_carriers_are_frozen_slotted_with_exact_enums_and_sidecar
///
/// Type-enforced: `__all__ == ()` (the module has no Python export list), frozen/keyword-only/
/// `__slots__` without `__dict__` on every carrier (fixed-field structs shared behind `Arc`), the
/// authority's field lists and the `init=False` products (`_ProjectModuleAttributionAuthority`
/// holds the twelve roots and one derived `collections` field; no token or seal field), and no
/// `parse_result` field on `ProjectSemanticResult` (`forge::semantic_result` names every field).
/// The enum orders and the `compare=False` fields are checked here.
#[test]
fn test_private_carriers_are_frozen_slotted_with_exact_enums_and_sidecar() {
    use ProjectModuleDependencyKind as D;
    use ProjectModuleReferenceRole as R;
    assert_eq!(
        R::ALL,
        [
            R::TypeAliasBase,
            R::ShapeFieldType,
            R::SourceShape,
            R::RelationFrom,
            R::RowField
        ]
    );
    assert_eq!(
        D::ALL,
        [
            D::TypeReference,
            D::SourceShapeReference,
            D::RelationReference,
            D::RowFieldReference
        ]
    );
    assert_eq!(
        ProjectModuleRowFieldKind::ALL,
        [
            ProjectModuleRowFieldKind::ShapeField,
            ProjectModuleRowFieldKind::SourceField,
            ProjectModuleRowFieldKind::RelationOutput,
        ]
    );
    assert_eq!(
        ProjectModuleProjectionKind::ALL,
        [
            ProjectModuleProjectionKind::Direct,
            ProjectModuleProjectionKind::Renamed
        ]
    );
    // `binding_authority` (compare=False) and every authority field (compare=False) take no part
    // in equality: a fact set over another project's equal roots is equal.
    let files = [
        ("a.pietto", IMPORTER),
        ("z.pietto", "type Base = Text\nexport (\n    type Base)\n"),
    ];
    let (_stages, first) = semantic_project("carriers_a", &files);
    let (_foreign, second) = semantic_project("carriers_b", &files);
    let (first, second) = (facts(&first), facts(&second));
    assert!(!Arc::ptr_eq(
        &first.binding_authority,
        &second.binding_authority
    ));
    assert!(*first._authority == *second._authority);
    let mut rebound = (*first).clone();
    rebound.binding_authority = second.binding_authority.clone();
    assert!(rebound == *first);
    // Check the typed error directly. The forge replacement helper also catches panics.
    assert_py_err!(
        rebound.__post_init__(),
        ValueError,
        "retain exact binding authority"
    );
}

#[test]
fn shape_field_positions_skip_constraints_and_retain_exact_type_sites() {
    let (stages, semantic) = semantic_project(
        "shape_field_sites",
        &[(
            "main.pietto",
            "shape First:
    id: Int
    by_id = unique(id)
    amount: Int
    positive = check(amount >= 0)
    other: Int
shape Second:
    id: Int
",
        )],
    );
    let facts = facts(&semantic);
    let types = semantic.module_type_source_resolutions.as_ref().unwrap();
    let resolutions = &types.environments[0].type_resolutions;
    let expected = [
        ("First", 0, 2),
        ("First", 1, 4),
        ("First", 2, 6),
        ("Second", 0, 8),
    ];
    assert_eq!(facts.references.len(), expected.len());
    assert_eq!(resolutions.len(), expected.len());
    for (index, (name, position, line)) in expected.into_iter().enumerate() {
        let reference = &resolutions[index].reference;
        let attribution = &facts.references[index];
        assert_eq!(reference.owner.identity.declared_name, name);
        assert_eq!(reference.member_position, position);
        assert_eq!(stages.ast.get(reference.type_expr).span.line, line);
        assert!(Arc::ptr_eq(&attribution.owner_occurrence, &reference.owner));
        assert_eq!(
            attribution.identity.role,
            ProjectModuleReferenceRole::ShapeFieldType
        );
        assert_eq!(attribution.identity.member_position, position);
        assert_eq!(attribution.site.raw(), reference.type_expr.raw());
    }

    // Same spelling, different AST sites within one shape and across shapes.
    for index in [1, 3] {
        let mut reference = (*resolutions[index].reference).clone();
        reference.type_expr = resolutions[0].reference.type_expr;
        assert_py_err!(
            reference.__post_init__(&stages.ast),
            ValueError,
            "retained AST site"
        );
        let mut attribution = (*facts.references[index]).clone();
        attribution.site = facts.references[0].site;
        assert_py_err!(
            attribution.__post_init__(&stages.ast),
            ValueError,
            "retained site"
        );
    }
}

/// tests/test_project_module_attribution_dependency_origin_provenance_lineage.py::test_module_import_dependencies_retain_every_graph_evidence_occurrence
#[test]
fn test_module_import_dependencies_retain_every_graph_evidence_occurrence()
-> Result<(), pyvalue::PyError> {
    let (_stages, semantic) = semantic_project(
        "import_deps",
        &[
            ("a.pietto", IMPORTER),
            ("z.pietto", "type Base = Text\nexport (\n    type Base)\n"),
        ],
    );
    let facts = facts(&semantic);
    let graph = semantic.module_graph.clone().expect("a graph");
    assert_eq!(facts.imports.len(), 2);
    assert_eq!(facts.module_dependencies.len(), 2);
    let retained: Vec<_> = (facts.module_dependencies.iter())
        .map(|item| {
            (
                item.import_occurrence.clone(),
                item.origin.clone(),
                item.target.clone(),
            )
        })
        .collect();
    let evidence: Vec<_> = (graph.evidence_edges.iter())
        .map(|edge| {
            Ok((
                _import_identity(&edge.request)?,
                edge.origin.identity.clone(),
                edge.target.identity.clone(),
            ))
        })
        .collect::<Result<_, pyvalue::PyError>>()?;
    assert_eq!(retained, evidence);
    let names: Vec<_> = (facts.module_dependencies.iter())
        .map(|item| {
            item.import_occurrence
                .binding_identity
                .local_binding_name
                .as_str()
        })
        .collect();
    assert_eq!(names, ["First", "Second"]);
    for item in &facts.module_dependencies {
        assert_eq!(
            (&item.origin.path, &item.target.path),
            (&"a.pietto".into(), &"z.pietto".into())
        );
    }

    let (_unresolved_stages, unresolved) = semantic_project(
        "import_deps_unresolved",
        &[(
            "main.pietto",
            "from \"missing.pietto\" import (\n    shape Missing)\n",
        )],
    );
    let unresolved = self::facts(&unresolved);
    assert_eq!(unresolved.imports.len(), 1);
    assert!(unresolved.module_dependencies.is_empty());
    assert_py_err!(
        replace!(&*unresolved; imports = Vec::new()),
        ValueError,
        "ordered binding authority requests"
    );

    let (_empty_stages, empty_target) = semantic_project(
        "import_deps_empty_target",
        &[
            (
                "main.pietto",
                "from \"empty.pietto\" import (\n    shape Missing)\n",
            ),
            ("empty.pietto", ""),
        ],
    );
    let empty_target = self::facts(&empty_target);
    assert_eq!(empty_target.imports.len(), 1);
    assert_eq!(empty_target.module_dependencies.len(), 1);
    assert!(empty_target.declarations.is_empty());
    Ok(())
}

/// tests/test_project_module_attribution_dependency_origin_provenance_lineage.py::test_fact_set_lookups_are_complete_tuple_backed_immutable_and_no_winner
///
/// Type-enforced: the lookups' `MappingProxyType` and tuple results, item assignment on them and
/// frozen assignment of `origins` (the indexes and collections are fields of a fact set shared
/// behind `Arc`, never handed out mutably), and `replace(facts._authority, <product>=())`'s
/// `init=False` refusal (dataclass machinery: `_ProjectModuleAttributionAuthority` has one
/// derived `collections` field and no validator of its own).
#[test]
fn test_fact_set_lookups_are_complete_tuple_backed_immutable_and_no_winner()
-> Result<(), pyvalue::PyError> {
    const LIBRARY: &str =
        "type Base = Text\ntype Other = Int\nexport (\n    type Base,\n    type Other)\n";
    let (stages, semantic) =
        semantic_project("lookups", &[("a.pietto", IMPORTER), ("z.pietto", LIBRARY)]);
    let facts = facts(&semantic);
    let target = declaration(&facts, "z.pietto", "Base")
        .identity
        .identity
        .clone();
    let origins = facts.find_origin_target(&target);
    let names: Vec<_> = origins
        .iter()
        .map(|item| item.local_name.as_str())
        .collect();
    assert_eq!(names, ["Base", "First", "Second"]);
    assert_py_err!(
        replace!(&*facts; origins = vec![origins[0].clone(), origins[0].clone()]),
        ValueError,
        "must not repeat exact facts"
    );

    let imported_origin = origins
        .iter()
        .find(|item| item.local_name == "First")
        .expect("First");
    let other = declaration(&facts, "z.pietto", "Other").identity.clone();
    let forged_hop =
        replace!(&*imported_origin.hops[0]; target_identity = other.identity.clone()).unwrap();
    let forged_origin = replace!(
        &**imported_origin;
        target_occurrence = other.clone(),
        hops = vec![Arc::new(forged_hop)],
    )
    .unwrap();
    assert_py_err!(
        replace!(&*facts; origins = vec![Arc::new(forged_origin)]),
        ValueError,
        "retained facade attribution"
    );
    assert_py_err!(
        replace!(&*facts; dependencies = Vec::new()),
        ValueError,
        "exactly match retained paths"
    );
    assert_py_err!(
        replace!(&*facts; module_dependencies = Vec::new()),
        ValueError,
        "Module dependencies must exactly match"
    );
    assert_py_err!(
        replace!(
            &*facts;
            imports = reversed(&facts.imports),
            module_dependencies = reversed(&facts.module_dependencies),
        ),
        ValueError,
        "ordered binding authority requests"
    );
    macro_rules! each_canonical_field {
        ($mac:ident) => {
            $mac!(declarations);
            $mac!(imports);
            $mac!(facades);
            $mac!(references);
            $mac!(origins);
            $mac!(reference_provenance);
            $mac!(module_dependencies);
            $mac!(dependencies);
            $mac!(source_field_origins);
            $mac!(relation_output_fields);
            $mac!(row_lineages);
        };
    }
    macro_rules! reversed_is_refused {
        ($field:ident) => {
            if facts.$field.len() > 1 {
                assert_py_err!(replace!(&*facts; $field = reversed(&facts.$field)), ValueError);
            }
        };
    }
    each_canonical_field!(reversed_is_refused);
    assert_py_err!(
        replace!(
            &*facts;
            declarations = Vec::new(),
            facades = Vec::new(),
            references = Vec::new(),
            origins = Vec::new(),
            reference_provenance = Vec::new(),
            dependencies = Vec::new(),
            source_field_origins = Vec::new(),
            row_lineages = Vec::new(),
        ),
        ValueError,
        "canonical authority facts"
    );
    let mut declarations = facts.declarations.clone();
    declarations[0] = Arc::new((*declarations[0]).clone());
    assert_py_err!(
        replace!(&*facts; declarations = declarations),
        ValueError,
        "canonical authority facts"
    );
    let mut imports = facts.imports.clone();
    imports[0] = Arc::new((*imports[0]).clone());
    assert_py_err!(
        replace!(&*facts; imports = imports),
        ValueError,
        "canonical authority facts"
    );
    let mut module_dependencies = facts.module_dependencies.clone();
    module_dependencies[0] = Arc::new(replace!(&*module_dependencies[0];).unwrap());
    assert_py_err!(
        replace!(&*facts; module_dependencies = module_dependencies),
        ValueError,
        "canonical authority facts"
    );

    let (_foreign_stages, foreign_semantic) = semantic_project(
        "lookups_foreign",
        &[("a.pietto", IMPORTER), ("z.pietto", LIBRARY)],
    );
    let foreign_bindings = foreign_semantic.module_bindings.clone().expect("bindings");
    assert_py_err!(
        replace!(&*facts; binding_authority = foreign_bindings),
        ValueError,
        "exact binding authority"
    );
    let foreign_facts = self::facts(&foreign_semantic);
    assert_py_err!(
        replace!(
            &*facts;
            binding_authority = foreign_facts.binding_authority.clone(),
            _authority = foreign_facts._authority.clone(),
            imports = foreign_facts.imports.clone(),
            module_dependencies = foreign_facts.module_dependencies.clone(),
        ),
        ValueError,
        "canonical authority facts"
    );

    let authority = &facts._authority;
    let derive = |graph| {
        _derive_project_module_attribution_fact_collections(
            &stages.ast,
            &authority.catalogs,
            &authority.exports,
            &authority.binding_authority,
            graph,
            &authority.type_source_resolutions,
            &authority.relation_resolutions,
            &authority.semantic_facts,
        )
    };
    // An invalid occurrence in a later edge must fail the entire derivation.
    let mut invalid = authority.graph.clone();
    let edge = Arc::make_mut(&mut Arc::make_mut(&mut invalid).evidence_edges[1]);
    Arc::make_mut(&mut edge.request).item_position = -1;
    assert_py_err!(
        derive(&invalid),
        ValueError,
        "import item position must be a non-negative integer"
    );

    // `replace(facts._authority)`: the same roots, every product derived again.
    let rebuilt_authority = Arc::new(_ProjectModuleAttributionAuthority {
        collections: derive(&authority.graph)?,
        ..(**authority).clone()
    });
    assert!(!Arc::ptr_eq(&rebuilt_authority, authority));
    assert!(rebuilt_authority.collections == authority.collections);
    let rebuilt = &rebuilt_authority.collections;
    let rebuilt_facts = replace!(
        &*facts;
        _authority = rebuilt_authority.clone(),
        declarations = rebuilt.0.clone(),
        imports = rebuilt.1.clone(),
        facades = rebuilt.2.clone(),
        references = rebuilt.3.clone(),
        origins = rebuilt.4.clone(),
        reference_provenance = rebuilt.5.clone(),
        module_dependencies = rebuilt.6.clone(),
        dependencies = rebuilt.7.clone(),
        source_field_origins = rebuilt.8.clone(),
        relation_output_fields = rebuilt.9.clone(),
        row_lineages = rebuilt.10.clone(),
    )
    .unwrap();
    assert!(Arc::ptr_eq(&rebuilt_facts._authority, &rebuilt_authority));
    assert!(
        same(&rebuilt_facts.declarations, &rebuilt.0) && same(&rebuilt_facts.imports, &rebuilt.1)
    );
    assert!(
        same(&rebuilt_facts.facades, &rebuilt.2) && same(&rebuilt_facts.references, &rebuilt.3)
    );
    assert!(same(&rebuilt_facts.origins, &rebuilt.4));
    assert!(same(&rebuilt_facts.reference_provenance, &rebuilt.5));
    assert!(same(&rebuilt_facts.module_dependencies, &rebuilt.6));
    assert!(same(&rebuilt_facts.dependencies, &rebuilt.7));
    assert!(same(&rebuilt_facts.source_field_origins, &rebuilt.8));
    assert!(same(&rebuilt_facts.relation_output_fields, &rebuilt.9));
    assert!(same(&rebuilt_facts.row_lineages, &rebuilt.10));
    assert_py_err!(
        replace!(&*facts; _authority = rebuilt_authority.clone()),
        ValueError,
        "canonical authority facts"
    );
    assert_py_err!(
        replace!(&*facts; origins = rebuilt.4.clone()),
        ValueError,
        "canonical authority facts"
    );

    let (_row_stages, row_semantic) = semantic_project(
        "lookups_rows",
        &[(
            "main.pietto",
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable projected:\n    from rows\n    select:\n        id\nquery reported:\n    from projected\n    select:\n        id\n",
        )],
    );
    let row_facts = self::facts(&row_semantic);
    let mut invalid_origin = (*row_facts.source_field_origins[0]).clone();
    invalid_origin.source_field = invalid_origin.shape_field.clone();
    assert_py_err!(
        invalid_origin.__post_init__(),
        TypeError,
        "requires a source-row field"
    );
    assert_py_err!(
        replace!(&*row_facts; reference_provenance = Vec::new()),
        ValueError,
        "provenance must be retained"
    );
    assert_py_err!(
        replace!(&*row_facts; source_field_origins = Vec::new()),
        ValueError,
        "root requires a source-field origin"
    );
    let non_row_dependencies: Vec<_> = (row_facts.dependencies.iter())
        .filter(|item| item.target_row_field.is_none())
        .cloned()
        .collect();
    assert_py_err!(
        replace!(
            &*row_facts;
            source_field_origins = Vec::new(),
            row_lineages = Vec::new(),
            dependencies = non_row_dependencies.clone(),
        ),
        ValueError,
        "canonical authority facts"
    );
    let source_owner = row_facts.source_field_origins[0].source_field.owner.clone();
    let without_source_lineage: Vec<_> = (row_facts.row_lineages.iter())
        .filter(|item| item.owner != source_owner)
        .cloned()
        .collect();
    assert_py_err!(
        replace!(&*row_facts; dependencies = Vec::new(), row_lineages = without_source_lineage),
        ValueError,
        "requires its retained row field"
    );

    let row_dependency = (row_facts.dependencies.iter())
        .find(|item| item.target_row_field.is_some())
        .expect("a row dependency")
        .clone();
    let target_row_field = row_dependency.target_row_field.as_ref().unwrap();
    let forged_target = replace!(&**target_row_field; name = "forged_missing".to_owned()).unwrap();
    let forged_dependency = Arc::new(
        replace!(&*row_dependency; target_row_field = Some(Arc::new(forged_target))).unwrap(),
    );
    let forged_dependencies: Vec<_> = (row_facts.dependencies.iter())
        .map(|item| {
            if **item == *row_dependency {
                forged_dependency.clone()
            } else {
                item.clone()
            }
        })
        .collect();
    assert_py_err!(
        replace!(&*row_facts; dependencies = forged_dependencies),
        ValueError,
        "target must be a retained row field"
    );
    assert_py_err!(
        replace!(&*row_facts; dependencies = non_row_dependencies),
        ValueError,
        "exactly match retained paths"
    );

    let reported = lineage(&row_facts, "main.pietto", "reported");
    let reported_field = &reported.fields[0];
    let reported_path = &reported_field.paths[0];
    assert_eq!(reported_path.hops.len(), 2);
    let forged_middle = Arc::new(
        replace!(&*reported_path.hops[0].upstream_field; name = "forged_middle".to_owned())
            .unwrap(),
    );
    let forged_path = replace!(
        &**reported_path;
        hops = vec![
            Arc::new(replace!(&*reported_path.hops[0]; upstream_field = forged_middle.clone()).unwrap()),
            Arc::new(replace!(&*reported_path.hops[1]; output_field = forged_middle.clone()).unwrap()),
        ],
    )
    .unwrap();
    let forged_field = replace!(&**reported_field; paths = vec![Arc::new(forged_path)]).unwrap();
    let forged_reported =
        Arc::new(replace!(&*reported; fields = vec![Arc::new(forged_field)]).unwrap());
    let forged_lineages: Vec<_> = (row_facts.row_lineages.iter())
        .map(|item| {
            if item.owner == reported.owner {
                forged_reported.clone()
            } else {
                item.clone()
            }
        })
        .collect();
    assert_py_err!(
        replace!(&*row_facts; row_lineages = forged_lineages),
        ValueError,
        "fields must be retained"
    );

    let (_alias_stages, alias_semantic) = semantic_project(
        "lookups_alias_route",
        &[
            (
                "a.pietto",
                "from \"z.pietto\" import (\n    source rows as First,\n    source rows as Second)\ntable result:\n    from First\n    select:\n        id\n",
            ),
            (
                "z.pietto",
                "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nexport (\n    source rows)\n",
            ),
        ],
    );
    let alias_facts = self::facts(&alias_semantic);
    let alias_lineage = lineage(&alias_facts, "a.pietto", "result");
    let alias_field = &alias_lineage.fields[0];
    let alias_path = &alias_field.paths[0];
    assert_eq!(alias_path.hops.len(), 1);
    let original_hop = &alias_path.hops[0];
    let second_origin = (alias_facts.origins.iter())
        .find(|item| item.owning_module_path == "a.pietto" && item.local_name == "Second")
        .expect("Second")
        .clone();
    let swapped_hop = replace!(&**original_hop; relation_origin = second_origin.clone()).unwrap();
    let swapped_path = replace!(&**alias_path; hops = vec![Arc::new(swapped_hop)]).unwrap();
    let swapped_field = replace!(&**alias_field; paths = vec![Arc::new(swapped_path)]).unwrap();
    let swapped_lineage =
        Arc::new(replace!(&*alias_lineage; fields = vec![Arc::new(swapped_field)]).unwrap());
    let swapped_lineages: Vec<_> = (alias_facts.row_lineages.iter())
        .map(|item| {
            if item.owner == alias_lineage.owner {
                swapped_lineage.clone()
            } else {
                item.clone()
            }
        })
        .collect();
    let original_dependency = (alias_facts.dependencies.iter())
        .find(|item| {
            item.reference == original_hop.reference
                && item.target_row_field.as_ref() == Some(&original_hop.upstream_field)
        })
        .expect("the hop's dependency")
        .clone();
    let swapped_dependency =
        Arc::new(replace!(&*original_dependency; origin_path = Some(second_origin)).unwrap());
    let swapped_dependencies: Vec<_> = (alias_facts.dependencies.iter())
        .map(|item| {
            if **item == *original_dependency {
                swapped_dependency.clone()
            } else {
                item.clone()
            }
        })
        .collect();
    assert_py_err!(
        replace!(
            &*alias_facts;
            row_lineages = swapped_lineages,
            dependencies = swapped_dependencies,
        ),
        ValueError,
        "retained relation provenance"
    );
    Ok(())
}

/// `_build_project_module_attribution_fact_set(parse_result, modules, index, snapshots,
/// <semantic's catalogs .. diagnostics>, type_set, relation_set, semantic_facts)` as Python's
/// `build(...)`, a raise caught as `Err`.
#[allow(clippy::too_many_arguments)]
fn build(
    ast: &pietto_ast::ast_nodes::Ast,
    semantic: &ProjectSemanticResult,
    parse_result: &Arc<ProjectParseCheckResult>,
    modules: &[Arc<ProjectLogicalModule>],
    index: &Arc<ProjectSelectedInputIndex>,
    snapshots: &[ProjectSource],
    type_set: &Arc<ProjectTypeSourceResolutionSet>,
    relation_set: &Arc<ProjectModuleRelationResolutionSet>,
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
) -> Result<Arc<ProjectModuleAttributionFactSet>, pyvalue::PyError> {
    _build_project_module_attribution_fact_set(
        ast,
        parse_result,
        modules,
        index,
        snapshots,
        semantic.module_catalogs.as_ref().unwrap(),
        semantic.module_exports.as_ref().unwrap(),
        semantic.module_bindings.as_ref().unwrap(),
        semantic.module_graph.as_ref().unwrap(),
        semantic.module_diagnostic_facts.as_ref().unwrap(),
        type_set,
        relation_set,
        semantic_facts,
    )
}

/// `replace(parse_result, ...)`: `ProjectParseCheckResult` has no validator, so a copy with the
/// fields set.
fn parse_with(
    parse_result: &ProjectParseCheckResult,
    set: impl FnOnce(&mut ProjectParseCheckResult),
) -> ProjectParseCheckResult {
    let mut forged = parse_result.clone();
    set(&mut forged);
    forged
}

/// `module_attribution._validate_resolution_identity_closure(...)` over `semantic`'s roots with
/// the diagnostic set and the relation set given.
fn closure(
    ast: &pietto_ast::ast_nodes::Ast,
    semantic: &ProjectSemanticResult,
    module_diagnostic_facts: &Arc<ProjectModuleDiagnosticSet>,
    relation_set: &Arc<ProjectModuleRelationResolutionSet>,
) -> Result<(), pyvalue::PyError> {
    _validate_resolution_identity_closure(
        ast,
        &semantic.modules,
        semantic.module_catalogs.as_ref().unwrap(),
        semantic.module_exports.as_ref().unwrap(),
        semantic.module_bindings.as_ref().unwrap(),
        semantic.module_graph.as_ref().unwrap(),
        module_diagnostic_facts,
        semantic.module_type_source_resolutions.as_ref().unwrap(),
        relation_set,
    )
}

/// tests/test_project_module_attribution_dependency_origin_provenance_lineage.py::test_unknown_ambiguous_and_blocked_references_have_raw_attribution_but_no_provenance
#[test]
fn test_unknown_ambiguous_and_blocked_references_have_raw_attribution_but_no_provenance() {
    use ProjectModuleReferenceRole as Role;
    let cases: [(&str, &[(&str, &str)]); 3] = [
        (
            "unknown",
            &[("main.pietto", "shape Uses:\n    value: Missing\n")],
        ),
        (
            "ambiguous",
            &[(
                "main.pietto",
                "type Shared = Int\nenum Shared:\n    active\nshape Uses:\n    value: Shared\n",
            )],
        ),
        (
            "blocked",
            &[
                (
                    "a.pietto",
                    "from \"b.pietto\" import (\n    shape B)\nshape A:\n    value: B\nexport (\n    shape A)\n",
                ),
                (
                    "b.pietto",
                    "from \"a.pietto\" import (\n    shape A)\nshape B:\n    value: A\nexport (\n    shape B)\n",
                ),
            ],
        ),
    ];
    for (name, sources) in cases {
        let (_stages, semantic) = semantic_project(name, sources);
        let facts = facts(&semantic);
        assert!(!facts.references.is_empty());
        let blocked: Vec<_> = (facts.references.iter())
            .filter(|item| {
                name == "blocked" || item.identity.owner.identity.declared_name == "Uses"
            })
            .map(|item| item.identity.clone())
            .collect();
        assert!(!blocked.is_empty());
        for reference in &blocked {
            assert!(facts.find_reference_provenance(reference).is_empty());
            assert!(facts.find_reference_dependencies(reference).is_empty());
        }
    }

    let (causal_stages, causal_semantic) = semantic_project(
        "causal_root",
        &[
            (
                "a.pietto",
                "from \"b.pietto\" import (\n    source Shared as Remote)\nquery Uses:\n    from Remote\n    select:\n        id\n",
            ),
            (
                "b.pietto",
                "shape Row:\n    id: Int\nsource Shared: Row = postgres.table(\"shared\")\nsource Rows: Row = postgres.table(\"rows\")\ntable Shared:\n    from Rows\n    select:\n        id\ntable Other:\n    from Rows\n    select:\n        Shared\nexport (\n    source Shared)\n",
            ),
        ],
    );
    let causal_facts = facts(&causal_semantic);
    let remote_import = (causal_facts.imports.iter())
        .find(|item| {
            let binding = &item.identity.binding_identity;
            binding.owning_module_path == "a.pietto" && binding.local_binding_name == "Remote"
        })
        .expect("Remote");
    assert!(Arc::ptr_eq(
        &remote_import.request.identity,
        &remote_import.identity.binding_identity
    ));
    let relation_reference = (causal_facts.references.iter())
        .find(|item| {
            let owner = &item.identity.owner.identity;
            owner.module_path == "a.pietto"
                && owner.declared_name == "Uses"
                && item.identity.role == Role::RelationFrom
                && item.identity.member_position == 0
        })
        .expect("the relation reference")
        .identity
        .clone();
    assert!(
        causal_facts
            .find_reference_provenance(&relation_reference)
            .is_empty()
    );
    assert!(
        causal_facts
            .find_reference_dependencies(&relation_reference)
            .is_empty()
    );
    let remote_origins: Vec<_> = (causal_facts.origins.iter())
        .filter(|origin| origin.owning_module_path == "a.pietto" && origin.local_name == "Remote")
        .collect();
    assert_eq!(remote_origins.len(), 1);
    assert_eq!(
        remote_origins[0].import_occurrence.as_ref(),
        Some(&remote_import.identity)
    );
    let root_identity = remote_origins[0].target_occurrence.identity.clone();
    assert!(root_identity.module_path == "b.pietto" && root_identity.declared_name == "Shared");
    assert_eq!(root_identity.declaration_kind, ProjectSymbolKind::Source);
    let blocked_lineage = lineage(&causal_facts, "a.pietto", "Uses");
    assert_eq!(
        blocked_lineage.status,
        ProjectRelationRowSchemaStatus::Blocked
    );
    assert_eq!(
        blocked_lineage.reason,
        ProjectRelationRowSchemaReason::UnresolvedRelationBlocked
    );
    assert!(blocked_lineage.fields.is_empty());

    let relation_set = causal_semantic.module_relation_resolutions.clone().unwrap();
    let environment = |path: &str| {
        (relation_set.environments.iter())
            .find(|environment| environment.module.path == path)
            .expect("an environment")
            .clone()
    };
    let (target_environment, importer_environment) =
        (environment("b.pietto"), environment("a.pietto"));
    let coded = |code: &str| {
        (target_environment.issues.iter())
            .find(|issue| issue.diagnostic.as_ref().is_some_and(|d| d.code == code))
            .expect("a coded issue")
            .clone()
    };
    let (ambiguity, unrelated) = (coded("PIE-S2001"), coded("PIE-S2102"));
    let importer_blocker = (importer_environment.issues.iter())
        .find(|issue| {
            issue.status == ProjectModuleRelationResolutionIssueStatus::ModuleDiagnosticBlocked
                && issue.local_name.as_deref() == Some("Remote")
        })
        .expect("the importer blocker")
        .clone();
    let root = ambiguity.diagnostic.clone().unwrap();
    assert!(
        relation_set
            .diagnostics
            .iter()
            .any(|item| Arc::ptr_eq(item, &root))
    );
    assert_eq!(importer_blocker.occurrences.len(), 1);
    assert!(Arc::ptr_eq(
        &importer_blocker.occurrences[0].identity,
        &root_identity
    ));
    assert!(same(
        &importer_blocker.suppressing_diagnostics,
        std::slice::from_ref(&root)
    ));
    let unrelated_root = unrelated.diagnostic.clone().unwrap();
    assert!(!Arc::ptr_eq(&unrelated_root, &root));
    assert!(
        !(importer_blocker.suppressing_diagnostics.iter())
            .any(|item| Arc::ptr_eq(item, &unrelated_root))
    );

    let (_equal_stages, equal_semantic) = semantic_project(
        "equal_distinct_imported_type_roots",
        &[
            (
                "a.pietto",
                "from \"b.pietto\" import (\n    shape Shared as Alpha,\n    shape Shared as Beta)\nshape Input:\n    first: Alpha\n    second: Beta\nsource rows: Input = postgres.table(\"rows\")\n",
            ),
            (
                "b.pietto",
                "shape Physical:\n    id: Int\nsource Shared: Physical = postgres.table(\"shared\")\nexport (\n    source Shared)\n",
            ),
        ],
    );
    let equal_facts = facts(&equal_semantic);
    let names: Vec<_> = (equal_facts.imports.iter())
        .filter(|item| item.identity.binding_identity.owning_module_path == "a.pietto")
        .map(|item| item.identity.binding_identity.local_binding_name.as_str())
        .collect();
    assert_eq!(names, ["Alpha", "Beta"]);
    let blocked_type_references: Vec<_> = (equal_facts.references.iter())
        .filter(|item| {
            let owner = &item.identity.owner.identity;
            owner.module_path == "a.pietto"
                && owner.declared_name == "Input"
                && item.identity.role == Role::ShapeFieldType
        })
        .map(|item| item.identity.clone())
        .collect();
    assert_eq!(blocked_type_references.len(), 2);
    for reference in &blocked_type_references {
        assert!(equal_facts.find_reference_provenance(reference).is_empty());
        assert!(
            equal_facts
                .find_reference_dependencies(reference)
                .is_empty()
        );
    }
    let diagnostic_facts: Vec<_> = (equal_semantic
        .module_diagnostic_facts
        .as_ref()
        .unwrap()
        .facts
        .iter())
    .filter(|fact| fact.diagnostic.code == "PIE-S2705")
    .cloned()
    .collect();
    assert_eq!(diagnostic_facts.len(), 2);
    for (fact, line) in diagnostic_facts.iter().zip([2, 3]) {
        let diagnostic = &fact.diagnostic;
        assert!(
            diagnostic.message
                == "Imported declaration has another kind: shape Shared from \"b.pietto\" is a source; write source Shared"
        );
        assert_eq!(
            (diagnostic.location.line, diagnostic.location.column),
            (line, 11)
        );
    }
    assert!(!Arc::ptr_eq(
        &diagnostic_facts[0].diagnostic,
        &diagnostic_facts[1].diagnostic
    ));
    let root_of = |local_name: &str| {
        (diagnostic_facts.iter())
            .find(|fact| fact.binding_issues[0].request.identity.local_binding_name == local_name)
            .expect("a root")
            .diagnostic
            .clone()
    };
    let equal_environment = (equal_semantic
        .module_relation_resolutions
        .as_ref()
        .unwrap()
        .environments
        .iter())
    .find(|environment| environment.module.path == "a.pietto")
    .expect("a.pietto")
    .clone();
    let blockers: Vec<_> = (equal_environment.issues.iter())
        .filter(|issue| {
            issue.status == ProjectModuleRelationResolutionIssueStatus::TypeSourceDiagnosticBlocked
                && issue.local_name.as_deref() == Some("rows")
        })
        .collect();
    let blocker_names: Vec<Vec<_>> = (blockers.iter())
        .map(|blocker| {
            blocker
                .type_source_issues
                .iter()
                .map(|issue| issue.local_name.clone())
                .collect()
        })
        .collect();
    assert_eq!(
        blocker_names,
        [[Some("Alpha".to_owned())], [Some("Beta".to_owned())]]
    );
    for (blocker, local_name) in blockers.iter().zip(["Alpha", "Beta"]) {
        assert_eq!(blocker.suppressing_diagnostics.len(), 1);
        assert!(Arc::ptr_eq(
            &blocker.suppressing_diagnostics[0],
            &root_of(local_name)
        ));
    }

    // `replace(root)`: an equal diagnostic that is not the retained root.
    let foreign_root = Arc::new((*root).clone());
    assert!(*foreign_root == *root && !Arc::ptr_eq(&foreign_root, &root));
    let foreign_blocker = Arc::new(
        replace!(&*importer_blocker; suppressing_diagnostics = vec![foreign_root]).unwrap(),
    );
    let swap = |issues: &[Arc<ProjectModuleRelationResolutionIssue>]| -> Vec<_> {
        (issues.iter())
            .map(|issue| {
                if Arc::ptr_eq(issue, &importer_blocker) {
                    foreign_blocker.clone()
                } else {
                    issue.clone()
                }
            })
            .collect()
    };
    let foreign_importer_environment = Arc::new(
        replace!(&*importer_environment; issues = swap(&importer_environment.issues)).unwrap(),
    );
    let foreign_relation_set = Arc::new(
        replace!(
            &*relation_set;
            environments = (relation_set.environments.iter())
                .map(|environment| {
                    if Arc::ptr_eq(environment, &importer_environment) {
                        foreign_importer_environment.clone()
                    } else {
                        environment.clone()
                    }
                })
                .collect(),
            issues = swap(&relation_set.issues),
        )
        .unwrap(),
    );
    assert!(*foreign_relation_set == *relation_set);
    assert!(same(
        &foreign_relation_set.diagnostics,
        &relation_set.diagnostics
    ));
    let parsed = &causal_stages.parsed;
    assert_py_err!(
        build(
            &causal_stages.ast,
            &causal_semantic,
            parsed,
            &parsed.modules,
            causal_semantic.selected_input_index.as_ref().unwrap(),
            &causal_semantic.trusted_source_snapshots,
            causal_semantic
                .module_type_source_resolutions
                .as_ref()
                .unwrap(),
            &foreign_relation_set,
            causal_semantic.module_semantic_facts.as_ref().unwrap(),
        ),
        ValueError,
        "exact current roots"
    );
}

/// tests/test_project_module_attribution_dependency_origin_provenance_lineage.py::test_builder_rejects_incomplete_or_misaligned_retained_inputs
///
/// Type-enforced: the `TypeError` rows (`SimpleNamespace` as the attribution fact set:
/// `Option<Arc<ProjectModuleAttributionFactSet>>`; `compilation_mode="invalid"`:
/// `ProjectCompilationMode`). Foreign projects of the same text are parsed into their own arenas
/// (equal by value, as Python's other parses), except the hybrid relation set's: Python's
/// foreign AST leaf compares equal by value, so its hybrid set equals the current one and the
/// exact-AST closure refuses it ("exact current roots"); Rust's AST equality is arena identity, so
/// the leaf of another parse in the same arena makes the hybrid set unequal and the same
/// validator refuses it at its canonical-outcome comparison, one check earlier.
#[test]
fn test_builder_rejects_incomplete_or_misaligned_retained_inputs() {
    use ProjectCompilationMode as Mode;
    const SOURCES: [(&str, &str); 2] = [
        ("a.pietto", "type A = Int\n"),
        (
            "z.pietto",
            "enum E:\n    A\nshape Z:\n    id: E\nsource rows: Z = postgres.table(\"rows\")\n",
        ),
    ];
    let (mut stages, semantic) = semantic_project("builder_roots", &SOURCES);
    let (_foreign_stages, foreign_semantic) = semantic_project("builder_roots_foreign", &SOURCES);
    let parse_result = stages.parsed.clone();
    let relation_set = semantic.module_relation_resolutions.clone().unwrap();
    assert_py_err!(
        closure(
            &stages.ast,
            &semantic,
            foreign_semantic.module_diagnostic_facts.as_ref().unwrap(),
            &relation_set,
        ),
        ValueError,
        "exact canonical authority roots"
    );

    let hybrid_parsed = Project::new("builder_roots_hybrid", &SOURCES).parse_into(&mut stages.ast);
    let hybrid_semantic =
        build_empty_project_semantic_result(&mut stages.ast, &hybrid_parsed).unwrap();
    let has_symbol = |fact: &ProjectModuleRelationRowFact| {
        (fact.state.schema.as_ref()).is_some_and(|schema| {
            schema
                .fields
                .values()
                .any(|field| field.resolved_type.symbol.is_some())
        })
    };
    let local_environment = (relation_set.environments.iter())
        .find(|environment| environment.row_facts.iter().any(|fact| has_symbol(fact)))
        .unwrap()
        .clone();
    let foreign_environment = (hybrid_semantic
        .module_relation_resolutions
        .as_ref()
        .unwrap()
        .environments)
        .iter()
        .find(|environment| environment.module.path == local_environment.module.path)
        .unwrap()
        .clone();
    let local_fact = local_environment
        .row_facts
        .iter()
        .find(|fact| has_symbol(fact))
        .unwrap()
        .clone();
    let foreign_fact = (foreign_environment.row_facts.iter())
        .find(|fact| fact.owner.identity == local_fact.owner.identity)
        .unwrap()
        .clone();
    let local_schema = local_fact.state.schema.clone().unwrap();
    let foreign_schema = foreign_fact.state.schema.clone().unwrap();
    let field_name = (local_schema.fields.iter())
        .find(|(_, field)| field.resolved_type.symbol.is_some())
        .unwrap()
        .0
        .clone();
    let local_field = &local_schema.fields[&field_name];
    let foreign_field = &foreign_schema.fields[&field_name];
    assert!(
        local_field
            .resolved_type
            .symbol
            .as_ref()
            .unwrap()
            .definition
            != foreign_field
                .resolved_type
                .symbol
                .as_ref()
                .unwrap()
                .definition
    );
    let mut hybrid_field = (**local_field).clone();
    hybrid_field.resolved_type = foreign_field.resolved_type.clone();
    let mut hybrid_fields = local_schema.fields.clone();
    hybrid_fields.insert(field_name.clone(), Arc::new(hybrid_field));
    let hybrid_schema = replace!(&*local_schema; fields = hybrid_fields).unwrap();
    let hybrid_state =
        replace!(&*local_fact.state; schema = Some(Arc::new(hybrid_schema))).unwrap();
    let hybrid_fact = Arc::new(replace!(&*local_fact; state = Arc::new(hybrid_state)).unwrap());
    let hybrid_environment = Arc::new(
        replace!(
            &*local_environment;
            row_facts = (local_environment.row_facts.iter())
                .map(|fact| if Arc::ptr_eq(fact, &local_fact) { hybrid_fact.clone() } else { fact.clone() })
                .collect(),
        )
        .unwrap(),
    );
    let hybrid_relation_set = Arc::new(
        replace!(
            &*relation_set;
            environments = (relation_set.environments.iter())
                .map(|environment| {
                    if Arc::ptr_eq(environment, &local_environment) {
                        hybrid_environment.clone()
                    } else {
                        environment.clone()
                    }
                })
                .collect(),
        )
        .unwrap(),
    );
    assert!(*hybrid_relation_set != *relation_set);
    assert_py_err!(
        closure(
            &stages.ast,
            &semantic,
            semantic.module_diagnostic_facts.as_ref().unwrap(),
            &hybrid_relation_set,
        ),
        ValueError,
        "canonical current resolution outcomes"
    );

    let no_index = Arc::new(parse_with(&parse_result, |parse| {
        parse.selected_input_index = None
    }));
    assert_py_err!(
        build_empty_project_semantic_result(&mut stages.ast, &no_index),
        ValueError,
        "requires a selected-input index"
    );
    let ast = &stages.ast;
    let index = semantic.selected_input_index.clone().unwrap();
    let snapshots = &semantic.trusted_source_snapshots;
    let type_set = semantic.module_type_source_resolutions.clone().unwrap();
    let semantic_facts = semantic.module_semantic_facts.clone().unwrap();
    let modules = &parse_result.modules;
    let run = |parse: &Arc<ProjectParseCheckResult>,
               modules: &[Arc<ProjectLogicalModule>],
               index: &Arc<ProjectSelectedInputIndex>,
               snapshots: &[ProjectSource],
               type_set: &Arc<ProjectTypeSourceResolutionSet>,
               relation_set: &Arc<ProjectModuleRelationResolutionSet>,
               semantic_facts: &Arc<ProjectModuleSemanticFactSet>| {
        build(
            ast,
            &semantic,
            parse,
            modules,
            index,
            snapshots,
            type_set,
            relation_set,
            semantic_facts,
        )
    };
    let roots = "exact parse result roots";
    assert_py_err!(
        run(
            &parse_result,
            &modules[..1],
            &index,
            snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        roots
    );
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            &reversed(snapshots),
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        roots
    );
    let rootless = Arc::new(parse_with(&parse_result, |parse| parse.root = None));
    assert_py_err!(
        run(
            &rootless,
            modules,
            &index,
            snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        roots
    );
    let legacy = Arc::new(parse_with(&parse_result, |parse| {
        parse.compilation_mode = Mode::LegacyFlat
    }));
    assert_py_err!(
        run(
            &legacy,
            modules,
            &index,
            snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        roots
    );
    let mut inputs = parse_result.inputs.clone();
    inputs[0] = Arc::new((*inputs[0]).clone());
    let misbound_input_parse = Arc::new(parse_with(&parse_result, |parse| parse.inputs = inputs));
    assert_py_err!(
        run(
            &misbound_input_parse,
            modules,
            &index,
            snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        "ordered selected input authority"
    );
    let mut parsed_inputs = parse_result.parsed_inputs.clone();
    parsed_inputs[0] = Arc::new(replace!(&*parsed_inputs[0] => ast;).unwrap());
    let misbound_parsed_input_parse = Arc::new(parse_with(&parse_result, |parse| {
        parse.parsed_inputs = parsed_inputs
    }));
    assert_py_err!(
        run(
            &misbound_parsed_input_parse,
            modules,
            &index,
            snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        "ordered selected input authority"
    );

    let (foreign_input_stages, _foreign_input_semantic) = semantic_project(
        "builder_foreign_input_authority",
        &[
            ("a.pietto", "type A = Text\n"),
            (
                "z.pietto",
                "enum E:\n    B\nshape Z:\n    id: E\nsource rows: Z = postgres.table(\"other_rows\")\n",
            ),
        ],
    );
    let foreign_input_parse = foreign_input_stages.parsed.clone();
    let paths = |parse: &ProjectParseCheckResult| -> Vec<PyStr> {
        parse
            .modules
            .iter()
            .map(|module| module.path.clone())
            .collect()
    };
    assert_eq!(paths(&foreign_input_parse), paths(&parse_result));
    assert!(foreign_input_parse.trusted_source_snapshots != parse_result.trusted_source_snapshots);
    let foreign_index = foreign_input_parse.selected_input_index.clone().unwrap();
    let foreign_snapshots = &foreign_input_parse.trusted_source_snapshots;
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &foreign_index,
            foreign_snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        roots
    );
    assert_py_err!(
        run(
            &foreign_input_parse,
            modules,
            &foreign_index,
            foreign_snapshots,
            &type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        roots
    );

    let reversed_type = Arc::new(
        replace!(
            &*type_set;
            dependency_order = reversed(&type_set.dependency_order),
            environments = reversed(&type_set.environments),
        )
        .unwrap(),
    );
    let reversed_relation = Arc::new(
        replace!(
            &*relation_set;
            dependency_order = reversed(&relation_set.dependency_order),
            environments = reversed(&relation_set.environments),
        )
        .unwrap(),
    );
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            snapshots,
            &reversed_type,
            &reversed_relation,
            &semantic_facts
        ),
        ValueError,
        "exact graph dependency order"
    );
    let mut invalid = type_set.clone();
    let first = Arc::make_mut(&mut Arc::make_mut(&mut invalid).environments[0]);
    let resolution = Arc::make_mut(&mut first.type_resolutions[0]);
    Arc::make_mut(&mut resolution.reference).member_position = -1;
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            snapshots,
            &invalid,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        "cover exact catalog references"
    );
    let incomplete_environment =
        Arc::new(replace!(&*type_set.environments[0]; type_resolutions = Vec::new()).unwrap());
    let incomplete_type_set = Arc::new(
        replace!(
            &*type_set;
            environments = [vec![incomplete_environment], type_set.environments[1..].to_vec()].concat(),
        )
        .unwrap(),
    );
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            snapshots,
            &incomplete_type_set,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        "cover exact catalog references"
    );

    let (_diagnostic_stages, diagnostic_semantic) = semantic_project(
        "builder_diagnostic_root",
        &[(
            "main.pietto",
            "from \"missing.pietto\" import (\n    shape Missing)\n",
        )],
    );
    let diagnostic_facts = diagnostic_semantic.module_diagnostic_facts.clone().unwrap();
    assert!(!diagnostic_facts.facts.is_empty());
    assert_py_err!(
        replace!(&*diagnostic_facts; facts = Vec::new(), diagnostics = Vec::new()),
        ValueError,
        "canonical authority objects"
    );
    assert_py_err!(
        replace!(&*diagnostic_semantic; diagnostics = Vec::new()),
        ValueError,
        "exact ordered root projection"
    );

    let facts = self::facts(&semantic);
    assert!(
        replace!(&*semantic; module_attribution_facts = Some(facts.clone())).unwrap() == *semantic
    );
    macro_rules! sidecar_is_required {
        ($($field:ident),*) => {
            $(assert_py_err!(
                replace!(&*semantic; $field = None),
                ValueError,
                "require all module sidecars"
            );)*
        };
    }
    sidecar_is_required!(
        module_catalogs,
        module_exports,
        module_bindings,
        module_graph,
        module_diagnostic_facts,
        module_type_source_resolutions,
        module_relation_resolutions,
        module_attribution_facts,
        nested_relation_facts
    );
    let mut preliminary = semantic_result(
        parse_result.root.clone(),
        parse_result.config_path.clone(),
        Mode::ExplicitModules,
    );
    preliminary.modules = parse_result.modules.clone();
    preliminary.pinned_root = parse_result.pinned_root.clone();
    preliminary.selected_input_index = parse_result.selected_input_index.clone();
    preliminary.trusted_source_snapshots = parse_result.trusted_source_snapshots.clone();
    preliminary.__post_init__().unwrap();
    assert!(preliminary.module_attribution_facts.is_none());
    assert_py_err!(
        replace!(&preliminary; module_catalogs = semantic.module_catalogs.clone()),
        ValueError,
        "require all module sidecars"
    );
    assert_py_err!(
        replace!(
            &preliminary;
            compilation_mode = Mode::LegacyFlat,
            module_catalogs = semantic.module_catalogs.clone(),
        ),
        ValueError,
        "forbid module sidecars"
    );
    assert!(
        semantic_result(None, None, Mode::ExplicitModules)
            .module_attribution_facts
            .is_none()
    );

    let foreign_facts = self::facts(&foreign_semantic);
    assert!(*foreign_facts == *facts && !Arc::ptr_eq(&foreign_facts, &facts));
    assert!(!Arc::ptr_eq(
        &foreign_facts.binding_authority,
        &facts.binding_authority
    ));
    assert_py_err!(
        replace!(&*semantic; module_attribution_facts = Some(foreign_facts.clone())),
        ValueError,
        roots
    );
    assert_py_err!(
        replace!(&*semantic; selected_input_index = foreign_semantic.selected_input_index.clone()),
        ValueError,
        roots
    );
    assert_py_err!(
        replace!(&*semantic; trusted_source_snapshots = foreign_semantic.trusted_source_snapshots.clone()),
        ValueError,
        roots
    );
    assert_py_err!(
        replace!(&*semantic; pinned_root = foreign_semantic.pinned_root.clone()),
        ValueError,
        roots
    );
    assert_py_err!(
        replace!(&*semantic; module_diagnostic_facts = foreign_semantic.module_diagnostic_facts.clone()),
        ValueError,
        "exact diagnostic authority"
    );
    assert_py_err!(
        replace!(
            &*semantic;
            module_catalogs = foreign_semantic.module_catalogs.clone(),
            module_exports = foreign_semantic.module_exports.clone(),
            module_bindings = foreign_semantic.module_bindings.clone(),
            module_graph = foreign_semantic.module_graph.clone(),
            module_diagnostic_facts = foreign_semantic.module_diagnostic_facts.clone(),
            module_type_source_resolutions = foreign_semantic.module_type_source_resolutions.clone(),
            module_relation_resolutions = foreign_semantic.module_relation_resolutions.clone(),
            module_attribution_facts = foreign_semantic.module_attribution_facts.clone(),
        ),
        ValueError,
        roots
    );
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            snapshots,
            foreign_semantic
                .module_type_source_resolutions
                .as_ref()
                .unwrap(),
            foreign_semantic
                .module_relation_resolutions
                .as_ref()
                .unwrap(),
            foreign_semantic.module_semantic_facts.as_ref().unwrap(),
        ),
        ValueError,
        "exact current roots"
    );
    let module_by_path = |path: &PyStr| {
        (parse_result.modules.iter())
            .find(|module| &module.path == path)
            .unwrap()
            .clone()
    };
    let current_occurrences: Vec<_> = (semantic.module_catalogs.as_ref().unwrap().catalogs.iter())
        .flat_map(|catalog| catalog.occurrences.iter().cloned())
        .collect();
    let foreign_type_environment = foreign_semantic
        .module_type_source_resolutions
        .as_ref()
        .unwrap()
        .environments[0]
        .clone();
    let rebound_type_environment = Arc::new(
        replace!(
            &*foreign_type_environment;
            module = module_by_path(&foreign_type_environment.module.path),
        )
        .unwrap(),
    );
    assert!(!rebound_type_environment.type_resolutions.is_empty());
    let owner = &rebound_type_environment.type_resolutions[0].reference.owner;
    assert!(
        current_occurrences
            .iter()
            .all(|item| !Arc::ptr_eq(owner, item))
    );
    let partial_type = Arc::new(
        replace!(
            &*type_set;
            environments = (type_set.environments.iter())
                .map(|environment| {
                    if environment.module.path == rebound_type_environment.module.path {
                        rebound_type_environment.clone()
                    } else {
                        environment.clone()
                    }
                })
                .collect(),
        )
        .unwrap(),
    );
    let foreign_relation_environment = (foreign_semantic
        .module_relation_resolutions
        .as_ref()
        .unwrap()
        .environments)
        .iter()
        .find(|environment| !environment.row_facts.is_empty())
        .unwrap()
        .clone();
    let rebound_relation_environment = Arc::new(
        replace!(
            &*foreign_relation_environment;
            module = module_by_path(&foreign_relation_environment.module.path),
        )
        .unwrap(),
    );
    let owner = &rebound_relation_environment.row_facts[0].owner;
    assert!(
        current_occurrences
            .iter()
            .all(|item| !Arc::ptr_eq(owner, item))
    );
    let partial_relation = Arc::new(
        replace!(
            &*relation_set;
            environments = (relation_set.environments.iter())
                .map(|environment| {
                    if environment.module.path == rebound_relation_environment.module.path {
                        rebound_relation_environment.clone()
                    } else {
                        environment.clone()
                    }
                })
                .collect(),
        )
        .unwrap(),
    );
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            snapshots,
            &partial_type,
            &relation_set,
            &semantic_facts
        ),
        ValueError,
        "exact current roots"
    );
    assert_py_err!(
        run(
            &parse_result,
            modules,
            &index,
            snapshots,
            &type_set,
            &partial_relation,
            &semantic_facts
        ),
        ValueError,
        "exact current roots"
    );
    macro_rules! foreign_root_is_refused {
        ($($field:ident),*) => {
            $(assert_py_err!(
                replace!(&*semantic; $field = foreign_semantic.$field.clone()),
                ValueError,
                r"exact (?:parse result|project semantic|canonical authority) roots"
            );)*
        };
    }
    foreign_root_is_refused!(
        modules,
        module_catalogs,
        module_exports,
        module_graph,
        module_type_source_resolutions,
        module_relation_resolutions
    );
    assert_py_err!(
        replace!(&*semantic; module_bindings = foreign_semantic.module_bindings.clone()),
        ValueError,
        "exact project binding authority"
    );
    let (_legacy_stages, legacy_semantic) = semantic_project(
        "builder_legacy_model",
        &[
            (
                "pietto.toml",
                "schema_version = 1\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            SOURCES[0],
            SOURCES[1],
        ],
    );
    assert!(legacy_semantic.model.is_some());
    assert_py_err!(
        replace!(&*semantic; model = legacy_semantic.model.clone()),
        ValueError,
        "forbid a legacy model"
    );
    assert_py_err!(
        replace!(&*semantic; compilation_mode = Mode::LegacyFlat),
        ValueError,
        "forbid module sidecars"
    );
}

//! The single-match helpers (`_pietto_project_join`, `_pietto_project_single_match`,
//! `_pietto_project_join_full`, `_pietto_project_join_output`, `_pietto_plan_joins`): sources,
//! completed results of one or several projects in one arena, and requests.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition};
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, ProjectConcreteCompletedSemanticResult,
    with_project_single_match_requests,
};
use pietto_project_core::_project::project_join_conditions::ProjectJoinCondition;
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchAssessment, ProjectSingleMatchRequest, ProjectSingleMatchScope,
    ProjectSingleMatchUnit,
};
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef,
    ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions,
};

use crate::forge::Project;

pub type Completed = Arc<ProjectConcreteCompletedSemanticResult>;
pub type Request = Arc<ProjectSingleMatchRequest>;

pub const BASE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\n";

/// `_source(predicate, kind=kind)`.
pub fn source(predicate: Option<&str>, kind: &str) -> String {
    let on = predicate.map_or(String::new(), |p| format!(" on {p}"));
    format!(
        "{BASE}query result:\n    from lhs\n    let r = rhs\n    {kind} join r{on}\n    select:\n        id = lhs.id\n"
    )
}

/// `_unique_source(kind, predicate)`.
pub fn unique_source(kind: &str, predicate: Option<&str>) -> String {
    source(predicate, kind).replace(
        "    allow_any: Bool | None\n",
        "    allow_any: Bool | None\n    row_key = unique(id)\n",
    )
}

fn head(source: &str) -> &str {
    source.split("query result:").next().expect("a head")
}

/// `_limited_source(right_limit=..., post_limit=..., where=...)`.
pub fn limited_source(right_limit: Option<i64>, post_limit: bool, where_: bool) -> String {
    let mut text = head(&source(Some("True"), "inner")).to_owned();
    text += "table right_named:\n    from rhs\n    select:\n        id\n";
    if let Some(limit) = right_limit {
        text += &format!("    order by id\n    limit {limit}\n");
    }
    text += "query result:\n    from lhs\n    let r = right_named\n    inner join r on True\n";
    if where_ {
        text += "    where lhs.id == 1\n";
    }
    text += "    select:\n        id = lhs.id\n";
    if post_limit {
        text += "    order by lhs.id\n    limit 1\n";
    }
    text
}

/// `_asymmetric_source(target_unique=..., source_unique=...)`.
pub fn asymmetric_source(target_unique: bool, source_unique: bool) -> String {
    let key = |unique: bool| if unique { "    key = unique(id)\n" } else { "" };
    format!(
        "shape LeftRow:\n    id: Int\n{}shape RightRow:\n    id: Int\n{}source lhs: LeftRow = postgres.table(\"lhs\")\nsource rhs: RightRow = postgres.table(\"rhs\")\nrelationship Link(l: LeftRow, r: RightRow):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    inner join r on Link(lhs, r)\n    select:\n        id = lhs.id\n",
        key(source_unique),
        key(target_unique),
    )
}

/// `_pietto_plan_joins._path_source(all_unique=...)`.
pub fn path_source(all_unique: bool) -> String {
    asymmetric_source(true, all_unique).replace(
        "    let r = rhs\n    inner join r on Link(lhs, r)\n",
        "    let mid = rhs\n    inner join mid on Link(lhs, mid)\n    let r = lhs\n    inner join r on Link(r, mid)\n",
    )
}

/// `_two_current_globals_full(result_select)`.
pub fn two_current_globals_full(result_select: &str) -> String {
    format!(
        "{}query left_global:\n    from lhs\n    let left_input = rhs\n    inner join left_input on True\n    select:\n        total = count()\nquery right_global:\n    from rhs\n    let right_input = lhs\n    inner join right_input on True\n    select:\n        total = count()\nquery result:\n    from left_global\n    let r = right_global\n    full join r on False\n    select:\n{result_select}",
        head(&source(Some("lhs.id == r.id"), "inner")),
    )
}

/// `_pietto_project_join_output._tail_source(tail)`: `(source, field_name)`.
pub fn tail_source(tail: &str) -> (String, &'static str) {
    let mut text =
        source(Some("lhs.id == r.id"), "inner").replace("query result:", "table upstream:");
    let mut field = "id";
    match tail {
        "row" => {
            text = text.replace(
                "    select:\n",
                "    let adjusted = lhs.id + 1\n    where adjusted > 0\n    select:\n",
            );
            text += "        adjusted_value = adjusted\n    order by:\n        lhs.id desc\n    limit 2\n";
            field = "adjusted_value";
        }
        "grouped" => {
            text = text.replace(
                "    select:\n",
                "    group by:\n        lhs.id\n    select:\n",
            );
            text += "        total = count()\n    having:\n        total > 0\n";
            field = "total";
        }
        "global" => {
            text = text.replace("id = lhs.id", "total = count()");
            field = "total";
        }
        "selected_window" => {
            text += "        rn = row_number() window(order by lhs.id)\n    qualify:\n        rn <= 2\n";
            field = "rn";
        }
        "hidden_window" => {
            text += "    qualify:\n        row_number() window(order by lhs.id) <= 2\n";
        }
        other => panic!("{other}"),
    }
    (text, field)
}

/// `_completed(root, source)` of `main.pietto` (plus `extra` files), parsed into `ast`.
pub fn completed_in(
    ast: &mut Ast,
    name: &str,
    main: &str,
    extra: &[(&str, &str)],
) -> (Project, Completed) {
    let mut files = vec![("main.pietto", main)];
    files.extend_from_slice(extra);
    let project = Project::new(name, &files);
    let parsed = project.parse_into(ast);
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        pietto_project_core::_project::project_completed_semantics::build_project_completed_semantic_result(ast, &semantic).expect("complete project")
    else {
        panic!("not concrete")
    };
    (project, completed)
}

/// One project's arena and completed result.
pub struct One {
    pub ast: Ast,
    pub completed: Completed,
    pub project: Project,
}

pub fn completed(name: &str, main: &str) -> One {
    let mut ast = Ast::new();
    let (project, completed) = completed_in(&mut ast, name, main, &[]);
    One {
        ast,
        completed,
        project,
    }
}

pub fn conditions(
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Vec<Arc<ProjectJoinCondition>> {
    match &completed.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries.clone(),
    }
}

/// `_request(completed, position)` (a negative position counts from the end).
pub fn request(completed: &ProjectConcreteCompletedSemanticResult, position: isize) -> Request {
    let entries = conditions(completed);
    let index = if position < 0 {
        entries.len() - position.unsigned_abs()
    } else {
        position.unsigned_abs()
    };
    let condition = &entries[index];
    Arc::new(ProjectSingleMatchRequest {
        owner: condition.r#use.owner.clone(),
        r#use: condition.r#use.clone(),
        scope: ProjectSingleMatchScope::DirectBinary,
        unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
        condition: None,
        input_pairs: None,
    })
}

/// `replace(request, ...)`: a distinct request object with the changes applied.
pub fn forged(request: &Request, change: impl FnOnce(&mut ProjectSingleMatchRequest)) -> Request {
    let mut forged = ProjectSingleMatchRequest {
        owner: request.owner.clone(),
        r#use: request.r#use.clone(),
        scope: request.scope,
        unit: request.unit,
        condition: request.condition.clone(),
        input_pairs: request.input_pairs.clone(),
    };
    change(&mut forged);
    Arc::new(forged)
}

pub fn with(ast: &Ast, completed: &Completed, requests: &[Request]) -> Completed {
    with_project_single_match_requests(ast, completed, requests)
}

/// `with_project_single_match_requests(completed, (request,)).single_matches.entries[0]`.
pub fn first_entry(
    ast: &Ast,
    completed: &Completed,
    request: &Request,
) -> Arc<ProjectSingleMatchAssessment> {
    with(ast, completed, std::slice::from_ref(request))
        .single_matches
        .entries[0]
        .clone()
}

/// `occurrence.definition.name` of a table, query, source, set or VALUES owner.
pub fn owner_name(ast: &Ast, owner: &ProjectDeclarationOccurrence) -> String {
    match &owner.definition {
        OccDef::Definition(Definition::TableDef(id)) => ast.get(*id).name.clone(),
        OccDef::Definition(Definition::QueryDef(id)) => ast.get(*id).name.clone(),
        OccDef::Definition(Definition::SourceDef(id)) => ast.get(*id).name.clone(),
        OccDef::Definition(Definition::SetRelationDef(id)) => ast.get(*id).name.clone(),
        OccDef::ValuesRelationDef(id) => ast.get(*id).name.clone(),
        other => panic!("not a named relation owner: {other:?}"),
    }
}

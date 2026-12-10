//! A project written under the test target's temporary dir, parsed and given its empty
//! semantic result, as the Python `pietto._project` tests built theirs.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_diag::errors::Severity;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectRowField, ProjectSemanticModel, ProjectSemanticResult,
    build_empty_project_semantic_result,
};
use pietto_project_core::py::TableDefOrQueryDef;

pub struct Project {
    pub ast: Ast,
    pub result: Arc<ProjectSemanticResult>,
}

impl Project {
    /// `<tmp>/<name>` with `pietto.toml` at `schema_version` including `*.pietto`, and `files`.
    pub fn new(name: &str, schema_version: u32, files: &[(&str, &str)]) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&root).expect("project root");
        std::fs::write(
            root.join("pietto.toml"),
            format!("schema_version = {schema_version}\n\n[sources]\ninclude = [\"*.pietto\"]\n"),
        )
        .expect("pietto.toml");
        for (path, text) in files {
            std::fs::write(root.join(path), text).expect("a module");
        }
        let mut ast = Ast::new();
        let parsed =
            check_project_parse_only(&mut ast, &StrOrPath::Path(root), None, &BTreeSet::new());
        assert!(parsed.ok());
        let result = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
        Self { ast, result }
    }

    /// No error diagnostic.
    pub fn ok(&self) -> bool {
        !self
            .result
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    pub fn model(&self) -> &ProjectSemanticModel {
        self.result.model.as_deref().expect("a model")
    }

    pub fn relation(&self, name: &str) -> TableDefOrQueryDef {
        self.model()
            .relation_row_schemas
            .keys()
            .find(|d| match d {
                TableDefOrQueryDef::TableDef(id) => self.ast.get(*id).name == name,
                TableDefOrQueryDef::QueryDef(id) => self.ast.get(*id).name == name,
            })
            .cloned()
            .expect(name)
    }

    pub fn field(&self, relation: &str, name: &str) -> Arc<ProjectRowField> {
        self.model().relation_row_schemas[&self.relation(relation)].fields[name].clone()
    }

    pub fn diagnostics(&self) -> Vec<(String, String)> {
        self.result
            .diagnostics
            .iter()
            .map(|d| {
                (
                    d.code.clone(),
                    d.message.as_str().expect("utf-8").to_owned(),
                )
            })
            .collect()
    }
}

/// The `users` module of the flat-project tests, followed by `relations`.
pub fn users_module(relations: &str) -> String {
    format!(
        "shape User:\n    id: Int\n    email: Text\n    score: Int\n    bonus: Int | None\n\
         source users: User = postgres.table(\"users\")\n{relations}"
    )
}

//! Successful, file-local syntax for one explicit project session. Everything that
//! sees another module runs again in the new project arena, starting with admission.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::{HashMap, HashSet};

use pietto_diag::errors::StrOrPath;
use pietto_syntax::parser_api::{ParseResult, parse_project_source};
use pyvalue::PyStr;

use super::{_has_errors, ProjectPinnedRoot, ProjectSelectedInputIndex};

#[derive(Default)]
pub struct ModuleParses {
    root: Option<ProjectPinnedRoot>,
    modules: HashMap<PyStr, Parsed>,
}

struct Parsed {
    text: String,
    syntax: ParseResult,
    chains: usize,
}

impl ModuleParses {
    pub(super) fn select(&mut self, root: &ProjectPinnedRoot, index: &ProjectSelectedInputIndex) {
        if self.root.as_ref() != Some(root) {
            self.modules.clear();
            self.root = Some(root.clone());
        } else {
            let selected: HashSet<_> = index.entries.iter().map(|e| &e.identity.path).collect();
            self.modules.retain(|path, _| selected.contains(path));
        }
    }

    pub(super) fn parse(&mut self, path: &PyStr, text: &str, left: &mut usize) -> ParseResult {
        // A hit consumes the same project-wide budget. If it no longer fits, the
        // parser must report the exact offending expression in this selection.
        if let Some(old) = self.modules.get(path)
            && old.text == text
            && let Some(remaining) = left.checked_sub(old.chains)
        {
            *left = remaining;
            return old.syntax.clone();
        }
        self.modules.remove(path);
        let before = *left;
        let syntax = parse_project_source(text, Some(StrOrPath::Str(path)), left);
        if syntax.ast.is_some() && !_has_errors(&syntax.diagnostics) {
            self.modules.insert(
                path.clone(),
                Parsed {
                    text: text.to_owned(),
                    syntax: syntax.clone(),
                    chains: before - *left,
                },
            );
        }
        syntax
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_module_still_spends_the_nested_comparison_budget() {
        let mut session = ModuleParses::default();
        let path = PyStr::from("b.pietto");
        let text = "type T = Int ensure 0 < (1 if 0 < value < 9 else 2) < 9\n";
        let mut left = 2;
        let first = session.parse(&path, text, &mut left);
        assert!(first.ast.is_some());
        assert_eq!(left, 1);
        let cached = session.parse(&path, text, &mut left);
        assert_eq!(left, 0);
        assert_eq!(cached.ast, first.ast);
        assert!(std::ptr::eq(
            cached.nodes.get(cached.ast.unwrap()),
            first.nodes.get(first.ast.unwrap()),
        ));
        let failed = session.parse(&path, text, &mut left);
        let fresh = parse_project_source(text, Some(StrOrPath::Str(&path)), &mut 0);
        assert!(_has_errors(&failed.diagnostics));
        assert_eq!(failed.diagnostics, fresh.diagnostics);
        assert!(session.modules.is_empty());
    }
}

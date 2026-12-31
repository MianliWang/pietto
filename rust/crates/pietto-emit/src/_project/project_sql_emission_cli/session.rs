//! One explicit session owns its project arenas and verified plans.
//! A fresh read must earn every hit. Neither SQL nor an execution result lives here.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use pietto_plan::_project::project_sql_plan::MAX_EXPRESSIONS;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan;
use pietto_project::_project::check::{ModuleParses, NamedSelection};
use pietto_syntax::parser_api::_MAX_SOURCE_UTF8_BYTES;
use pyvalue::json::{Key, Value};

use super::{
    _EmissionContext, ConstantSetting, ProjectAdmission, ProjectDeclarationOccurrence,
    ProjectSQLLiteralPolicy, ProjectSQLPlanVerification, ProjectSource, REQUEST_MODULE, Request,
};
use crate::_project::project_sql_emission::source_record;
use crate::_project::project_sql_emission_contract::{canonical, retained_json};

/// As for a generated request module, present the verified statement with
/// the sources of this invocation. Require the exact receipt from the old
/// arena at each changed position and preserve the verified byte budget.
pub(super) fn with_current_sources(data: &[u8], named: &NamedSelection) -> Option<Vec<u8>> {
    fn member<'a>(value: &'a mut Value, name: &str) -> Option<&'a mut Value> {
        let Value::Object(items) = value else {
            return None;
        };
        items
            .iter_mut()
            .find_map(|(key, value)| matches!(key, Key::Str(k) if *k == name).then_some(value))
    }
    let mut document = retained_json(data)?;
    let request = member(&mut document, "request")?;
    let Value::Array(sources) = member(request, "sources")? else {
        return None;
    };
    for (position, old, current) in named.changes() {
        let receipt = sources.get_mut(*position)?;
        if canonical(receipt).ok()? != canonical(&source_record(old)?).ok()? {
            return None;
        }
        *receipt = source_record(current)?;
    }
    let mut fresh = canonical(&document).ok()?;
    fresh.push(b'\n');
    (fresh.len() == data.len()).then_some(fresh)
}

#[derive(Default)]
pub struct ProjectSession {
    pub(super) syntax: ModuleParses,
    previous: Option<(Mode, Arc<_EmissionContext>)>,
    alternate: Option<Arc<_EmissionContext>>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Mode {
    pub settings: Vec<ConstantSetting>,
    pub frames: u32,
    pub admission: ProjectAdmission,
    pub dialect: Option<String>,
    pub original: bool,
    pub request: bool,
}

impl ProjectSession {
    /// Take both entries until preparation succeeds. The generated module
    /// only selects a candidate for SQLPrior's full check of the new read.
    pub(super) fn begin(
        &mut self,
        mode: &Mode,
        request: Option<&Request>,
    ) -> [Option<Arc<_EmissionContext>>; 2] {
        let alternate = self.alternate.take();
        let Some((_, recent)) = self.previous.take().filter(|(saved, _)| saved == mode) else {
            return [None, None];
        };
        if let Some(request) = request {
            let matches = |saved: &Arc<_EmissionContext>| {
                saved
                    .request_parts()
                    .is_some_and(|(text, _)| text == request.text)
            };
            if !matches(&recent) {
                return [alternate.filter(matches), Some(recent)];
            }
        }
        [Some(recent), alternate]
    }

    pub(super) fn retain(
        &mut self,
        mode: Mode,
        context: &mut Arc<_EmissionContext>,
        alternate: Option<Arc<_EmissionContext>>,
    ) {
        let prepared = Arc::make_mut(context);
        // On a hit the two entries already share a bounded plan shelf.
        self.alternate =
            alternate.filter(|other| prepared.plans.is_some() || prepared.pair_requests(other));
        prepared.plans.get_or_insert_with(Arc::default);
        // Keep the immutable arena and plan shelf. File protections, contract
        // data and mutable rule-search state live only for this invocation.
        let saved = _EmissionContext {
            contract_bytes: Arc::default(),
            protected: Vec::new(),
            declarations: Arc::default(),
            lineage: Arc::default(),
            ..prepared.clone()
        };
        self.previous = Some((mode, Arc::new(saved)));
    }
}

// A wide batch must not retain a quadratic number of overlapping plans.
// Bound both the count and the combined expression count by one plan's budget.
pub(super) const MAX_PLANS: usize = 8;

#[derive(Default)]
pub(super) struct Plans(Mutex<VecDeque<(i64, Arc<ProjectSQLPlanVerification>)>>);

impl _EmissionContext {
    // with_module appends the synthetic, trusted snapshot after the real files.
    fn request_parts(&self) -> Option<(&str, &[ProjectSource])> {
        let (ProjectSource::ProjectTrustedSourceSnapshot(last), sources) =
            self.parsed.trusted_source_snapshots.split_last()?
        else {
            return None;
        };
        (last.selected_input.identity.path == REQUEST_MODULE)
            .then_some((&last.source_text, sources))
    }

    fn pair_requests(&mut self, other: &Self) -> bool {
        // Limit both expanded trees and source bytes. A comment-heavy project
        // can have few nodes and still retain substantial text in each arena.
        if self.ast.len().saturating_add(other.ast.len()) > MAX_EXPRESSIONS
            || self.parsed.root != other.parsed.root
            || self.parsed.pinned_root != other.parsed.pinned_root
            || self.parsed.config_path != other.parsed.config_path
            || self.package_compilation != other.package_compilation
        {
            return false;
        }
        let (Some((_, current)), Some((_, earlier))) =
            (self.request_parts(), other.request_parts())
        else {
            return false;
        };
        let remaining = self
            .parsed
            .trusted_source_snapshots
            .iter()
            .chain(&other.parsed.trusted_source_snapshots)
            .try_fold(_MAX_SOURCE_UTF8_BYTES, |left, source| match source {
                ProjectSource::ProjectTrustedSourceSnapshot(file) => {
                    left.checked_sub(file.source_text.len())
                }
                ProjectSource::ProjectOverlaySource(_) => None,
            });
        if remaining.is_none() || current != earlier {
            return false;
        }
        let Some(plans) = &other.plans else {
            return false;
        };
        let Ok(mut kept) = plans.0.try_lock() else {
            return false;
        };
        // A verified plan itself owns its analysis. Drop every plan of the
        // evicted request before the new pair takes ownership of the shelf.
        kept.retain(|(_, plan)| Arc::ptr_eq(&plan.completed, &other.completed));
        self.plans = Some(Arc::clone(plans));
        true
    }

    pub(super) fn saved_plan(
        &self,
        frames: i64,
        owner: &Arc<ProjectDeclarationOccurrence>,
        policy: ProjectSQLLiteralPolicy,
    ) -> Option<Arc<ProjectSQLPlanVerification>> {
        let mut plans = self.plans.as_ref()?.0.try_lock().ok()?;
        let position = plans.iter().position(|(at, checked)| {
            *at == frames
                && checked.literal_policy == policy
                && Arc::ptr_eq(&checked.selected_owner, owner)
                && Arc::ptr_eq(&checked.completed, &self.completed)
                && Arc::ptr_eq(&checked.analysis_bundle, &self.bundle)
        })?;
        let (_, checked) = plans.remove(position)?;
        plans.push_front((frames, Arc::clone(&checked)));
        Some(checked)
    }

    pub(super) fn save_plan(&self, frames: i64, checked: &Arc<ProjectSQLPlanVerification>) {
        let Some(plans) = &self.plans else { return };
        let ProjectSQLPlan(next) = &checked.plan else {
            return;
        };
        if !checked.verified()
            || !checked
                .envelope
                .as_ref()
                .is_some_and(|fixed| Arc::ptr_eq(fixed, &next.fixed_envelope))
            || next.expressions.len() > MAX_EXPRESSIONS
        {
            return;
        }
        if let Ok(mut plans) = plans.0.try_lock() {
            let mut left = MAX_EXPRESSIONS - next.expressions.len();
            plans.retain(|(_, kept)| {
                let ProjectSQLPlan(plan) = &kept.plan else {
                    return false;
                };
                let Some(rest) = left.checked_sub(plan.expressions.len()) else {
                    return false;
                };
                left = rest;
                true
            });
            plans.truncate(MAX_PLANS - 1);
            plans.push_front((frames, Arc::clone(checked)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use super::super::{
        _emit_owner, _prepare_emission_context_at, EMIT_OWNER_FRAMES, ProjectSQLLiteralPolicy,
        ProjectSession, Version, entry,
        forge_l5fp_emit1_cli::{project, scratch},
        run_project_emit_sql_reading, status,
    };

    type PreparedPlan = (
        Arc<super::super::ProjectEmitResult>,
        Arc<super::_EmissionContext>,
        Arc<super::ProjectSQLPlanVerification>,
    );

    fn result_plan(root: &std::path::Path, session: &mut ProjectSession) -> PreparedPlan {
        named_plan(root, session, "table", "result")
    }

    fn named_plan(
        root: &std::path::Path,
        session: &mut ProjectSession,
        kind: &str,
        name: &str,
    ) -> PreparedPlan {
        prepared_plan(
            root,
            session,
            &["--module", "main.pietto", "--kind", kind, "--name", name],
            None,
        )
    }

    fn prepared_plan(
        root: &std::path::Path,
        session: &mut ProjectSession,
        selection: &[&str],
        request: Option<&str>,
    ) -> PreparedPlan {
        let mut args = vec!["--project", root.to_str().unwrap()];
        args.extend_from_slice(selection);
        args.extend([
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
            "--rewrite-rules",
            "off",
        ]);
        let args: Vec<_> = args.into_iter().map(pyvalue::PyStr::from).collect();
        let run = |parses| {
            run_project_emit_sql_reading(&args, 80, Version::ANCHOR, parses, None, &mut || {
                request.map(|text| text.as_bytes().to_vec())
            })
            .expect("emission")
        };
        let fresh = run(None);
        let actual = run(Some(session));
        assert_eq!(actual, fresh);
        assert_eq!(
            actual.exit_code,
            0,
            "{}",
            String::from_utf8_lossy(&actual.stdout)
        );
        let (_, context) = session.previous.as_ref().expect("retained");
        let plans = context.plans.as_ref().unwrap().0.lock().unwrap();
        let plan = &plans.front().expect("selected plan").1;
        assert!(Arc::ptr_eq(&context.completed, &plan.completed));
        assert!(Arc::ptr_eq(&context.bundle, &plan.analysis_bundle));
        (actual, Arc::clone(context), Arc::clone(plan))
    }

    #[test]
    fn a_private_label_can_change_without_replacing_the_selected_plan() {
        let dir = scratch("session_labels");
        let root = project(&dir, "example", "\nexport table result\n");
        let side = root.join("a.pietto");
        let body = "from \"main.pietto\" import table result\n\nquery ids:\n    from result\n    select raw_id = record_id\n";
        fs::write(&side, body).expect("private query");
        let mut session = ProjectSession::default();
        let (original, first, kept) = result_plan(&root, &mut session);
        for edit in [
            body.replace("raw_id", "new_id"),
            format!("{body}\n"),
            format!("\n{body}"),
            body.replace("raw_id = ", ""),
        ] {
            fs::write(&side, edit).expect("rename or newline");
            let (current, after, hit) = result_plan(&root, &mut session);
            assert_ne!(current.stdout, original.stdout);
            assert!(Arc::ptr_eq(&first.completed, &after.completed));
            assert!(Arc::ptr_eq(&first.bundle, &after.bundle));
            assert!(Arc::ptr_eq(&kept, &hit));
        }
        // A replacement at the same logical path is a new physical source.
        let replacement = root.join("replacement");
        fs::write(&replacement, body).unwrap();
        fs::rename(replacement, &side).unwrap();
        let (same, replaced, _) = result_plan(&root, &mut session);
        assert_eq!(same, original);
        assert!(!Arc::ptr_eq(&first.completed, &replaced.completed));
        // A change of the receipt's own byte budget needs full verification.
        let longer = body.replace("raw_id", "published_id");
        fs::write(&side, &longer).unwrap();
        let (_, enlarged, _) = result_plan(&root, &mut session);
        assert!(!Arc::ptr_eq(&replaced.completed, &enlarged.completed));
        // With the same budget, changing the input type still invalidates analysis.
        fs::write(&side, longer.replace("record_id", "display_text")).unwrap();
        let (_, fresh, other) = result_plan(&root, &mut session);
        assert!(!Arc::ptr_eq(&enlarged.completed, &fresh.completed));
        assert!(!Arc::ptr_eq(&kept, &other));
        fs::remove_dir_all(dir).expect("remove project");
    }

    #[test]
    fn independent_declarations_in_the_selected_module_and_its_import_preserve_the_plan() {
        let dir = scratch("session_declarations");
        let root = project(&dir, "example", "");
        let dependency = root.join("pairs.pietto");
        let pairs = r#"shape Pair:
    first: Int
    second: Int
source pairs: Pair = postgres.table("pairs")
table spare:
    from pairs
    where first > 1
    select first_col = first
export source pairs
"#;
        fs::write(&dependency, pairs).unwrap();
        let path = root.join("main.pietto");
        let result = fs::read_to_string(&path).unwrap();
        let main = format!(
            "from \"pairs.pietto\" import source pairs\nquery spare:\n    from pairs\n    select mark = pairs.first\n\n{result}"
        );
        fs::write(&path, &main).unwrap();
        let mut session = ProjectSession::default();
        let (initial, first, kept) = result_plan(&root, &mut session);
        // Two different private declarations with the same name. Neither
        // belongs to the selected table's reads.
        let changed = main.replace("mark = pairs.first", "other_mark = pairs.second");
        fs::write(&path, &changed).unwrap();
        fs::write(
            &dependency,
            pairs.replace("first_col = first", "other = second"),
        )
        .unwrap();
        let (current, after, hit) = result_plan(&root, &mut session);
        assert_ne!(initial.stdout, current.stdout);
        assert!(Arc::ptr_eq(&first.completed, &after.completed));
        assert!(Arc::ptr_eq(&first.bundle, &after.bundle));
        assert!(Arc::ptr_eq(&kept, &hit));

        fs::write(&dependency, pairs.replace("first > 1", "first > 20")).unwrap();
        let (_, filtered, plan) = result_plan(&root, &mut session);
        assert!(Arc::ptr_eq(&first.completed, &filtered.completed));
        assert!(Arc::ptr_eq(&kept, &plan));

        // Moving the untouched table changes its source locations.
        fs::write(&path, format!("\n{changed}")).unwrap();
        let (_, moved, _) = result_plan(&root, &mut session);
        assert!(!Arc::ptr_eq(&first.completed, &moved.completed));

        // Changing the source of a field observed by a reader invalidates
        // the analysis even if the field keeps its type and label.
        let read = format!("{main}\nquery follow:\n    from spare\n    select mark\n");
        fs::write(&path, &read).unwrap();
        let (_, base, _) = result_plan(&root, &mut session);
        fs::write(&path, read.replace("pairs.first", "pairs.second")).unwrap();
        let (_, fresh, _) = result_plan(&root, &mut session);
        assert!(!Arc::ptr_eq(&base.completed, &fresh.completed));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_discarded_session_frees_the_analysis_of_each_form_of_query() {
        let dir = scratch("session_freed");
        // A projection of a source, a chain of them, a chain with a column that nothing reads, and
        // a filter: the first two write their statement as it is.
        let root = project(
            &dir,
            "example",
            "\ntable both:\n    from rows\n    select a = id, b = id\n\
             query one:\n    from rows\n    select id\n\
             query chain:\n    from both\n    select a, b\n\
             query part:\n    from both\n    select a\n\
             query few:\n    from rows\n    where id > 1\n    select id\n",
        );
        set_identifier_case(&root);
        for name in ["one", "chain", "part", "few"] {
            let mut session = ProjectSession::default();
            let prepared = named_plan(&root, &mut session, "query", name);
            let analysis = Arc::downgrade(&prepared.1.completed);
            drop((prepared, session));
            assert!(analysis.upgrade().is_none(), "{name} keeps its analysis");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    fn set_identifier_case(root: &std::path::Path) {
        let contract = root.join("contract.json");
        let draft = fs::read_to_string(&contract).unwrap().replacen(
            r#""environment":["#,
            r#""environment":[{"key":"identifier_case","scope":"statement","value":"quoted_exact"},"#,
            1,
        );
        fs::write(contract, draft).unwrap();
    }

    #[test]
    fn sibling_queries_share_analysis_across_edits_to_a_private_projection_chain() {
        let dir = scratch("session_branches");
        let root = project(
            &dir,
            "example",
            r#"
query summary:
    from result
    select record_id
query details:
    from result
    select display_text
table filtered:
    from rows
    where id > 1
    select saved = id
table relay:
    from filtered
    select saved
query tail:
    from relay
    select saved
"#,
        );
        set_identifier_case(&root);
        let path = root.join("main.pietto");
        let text = fs::read_to_string(&path).unwrap();
        let mut session = ProjectSession::default();
        let mut compile = |name: &str| named_plan(&root, &mut session, "query", name);
        let (_, base, summary) = compile("summary");
        let (_, other, details) = compile("details");
        assert!(Arc::ptr_eq(&base.completed, &other.completed));
        assert!(Arc::ptr_eq(&base.bundle, &other.bundle));
        assert!(!Arc::ptr_eq(&summary, &details));

        // filtered -> relay -> tail has no path to summary or details.
        let edited = text.replace("id > 1", "id > 40");
        fs::write(&path, &edited).unwrap();
        assert!(Arc::ptr_eq(&summary, &compile("summary").2));
        let moved = edited.replace("query tail:", "\n\nquery tail:").replace(
            "from relay\n    select saved",
            "from relay\n    select:\n        saved",
        );
        fs::write(&path, &moved).unwrap();
        assert!(Arc::ptr_eq(&details, &compile("details").2));

        let (_, selected, _) = compile("tail");
        assert!(!Arc::ptr_eq(&base.completed, &selected.completed));
        fs::write(&path, moved.replace("id > 40", "id > 41")).unwrap();
        let (_, changed, _) = compile("tail");
        assert!(!Arc::ptr_eq(&selected.completed, &changed.completed));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn alternating_requests_reuse_only_the_two_recent_analyses_and_their_plans() {
        let dir = scratch("session_requests");
        let root = project(
            &dir,
            "example",
            "\nmodel rows:\n    n = count()\n\nexport model rows\n",
        );
        set_identifier_case(&root);
        let compile = |session: &mut ProjectSession, limit: usize| {
            let data = format!(
                r#"{{"format":"pietto.request.v1","module":"main.pietto","model":"rows",
                    "dimensions":["id"],"measures":["n"],"order_by":["id"],"limit":{limit}}}"#
            );
            prepared_plan(&root, session, &["--request", "-"], Some(&data)).2
        };

        let mut session = ProjectSession::default();
        let first = compile(&mut session, 1);
        let second = compile(&mut session, 2);
        assert!(!Arc::ptr_eq(&first.completed, &second.completed));
        let evicted = Arc::downgrade(&second.completed);
        drop(second);
        assert!(Arc::ptr_eq(&first, &compile(&mut session, 1)));
        assert!(evicted.upgrade().is_some());
        let third = compile(&mut session, 3);
        assert!(evicted.upgrade().is_none());
        assert!(Arc::ptr_eq(&first, &compile(&mut session, 1)));
        assert!(Arc::ptr_eq(&third, &compile(&mut session, 3)));
        assert!(!Arc::ptr_eq(
            &first,
            &compile(&mut ProjectSession::default(), 1)
        ));

        let source = root.join("main.pietto");
        let edited = fs::read_to_string(&source)
            .unwrap()
            .replace("count()", "count(id)");
        fs::write(&source, &edited).unwrap();
        let changed = compile(&mut session, 1);
        assert!(!Arc::ptr_eq(&first.completed, &changed.completed));
        assert!(session.alternate.is_none());
        assert!(!Arc::ptr_eq(&third, &compile(&mut session, 3)));

        // Two copies no longer fit, even though the syntax tree stays small.
        let comment = "x".repeat(super::_MAX_SOURCE_UTF8_BYTES / 2);
        fs::write(source, format!("{edited}#{comment}\n")).unwrap();
        let large = compile(&mut session, 1);
        assert!(Arc::ptr_eq(&large, &compile(&mut session, 1)));
        compile(&mut session, 2);
        assert!(session.alternate.is_none());
        assert!(!Arc::ptr_eq(&large, &compile(&mut session, 1)));
        fs::remove_dir_all(dir).expect("remove project");
    }

    #[test]
    fn unchanged_inputs_reuse_one_arena_and_bounded_verified_plans() {
        // Arc identity is intentionally invisible on the Python and CLI surfaces.
        let dir = scratch("session");
        let root = project(&dir, "example", "");
        let mut session = ProjectSession::default();
        let prepare = |session: &mut ProjectSession, frames| {
            _prepare_emission_context_at(
                &root,
                &"contract.json".into(),
                &[],
                frames,
                "postgres",
                Some(session),
            )
            .ok()
            .expect("prepare project")
        };
        let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
        let at = EMIT_OWNER_FRAMES;
        let first = prepare(&mut session, 993);
        let owner = &first.owners[0];
        let outcome = entry(|| _emit_owner(&first, owner, "postgres", policy, false));
        assert_eq!(status(&outcome), "VERIFIED");
        let plan = first
            .saved_plan(at, owner, policy)
            .expect("kept verified plan");
        let again = prepare(&mut session, 993);
        assert!(Arc::ptr_eq(&first.ast, &again.ast));
        assert!(Arc::ptr_eq(&first.completed, &again.completed));
        assert!(Arc::ptr_eq(&first.bundle, &again.bundle));
        assert!(Arc::ptr_eq(
            &plan,
            &again.saved_plan(at, &again.owners[0], policy).expect("hit")
        ));
        assert!(again.saved_plan(at + 1, owner, policy).is_none());
        assert!(
            again
                .saved_plan(at, owner, ProjectSQLLiteralPolicy::BindSafeLiterals)
                .is_none()
        );
        let limited = prepare(&mut session, 992);
        assert!(!Arc::ptr_eq(&limited.completed, &first.completed));

        let source = root.join("main.pietto");
        let mut text = fs::read_to_string(&source).expect("read source");
        for i in 0..super::MAX_PLANS {
            text.push_str(&format!(
                "\nquery also{i}:\n    from rows\n    select:\n        selected_id = id\n"
            ));
        }
        fs::write(&source, text).expect("edit");
        let changed = prepare(&mut session, 992);
        assert!(!Arc::ptr_eq(&changed.completed, &limited.completed));
        assert!(changed.saved_plan(at, owner, policy).is_none());
        assert_eq!(changed.owners.len(), super::MAX_PLANS + 1);
        for next in &changed.owners {
            assert_eq!(
                entry(
                    || status(&_emit_owner(&changed, next, "postgres", policy, false)).to_owned()
                ),
                "VERIFIED"
            );
        }
        assert!(changed.saved_plan(at, &changed.owners[0], policy).is_none());
        assert!(changed.saved_plan(at, &changed.owners[1], policy).is_some());
        fs::remove_dir_all(dir).expect("remove project");
    }

    #[test]
    fn wide_batches_reuse_verified_plans_and_change_with_the_selector_or_source() {
        let dir = scratch("session_batch");
        let extra: String = (0..super::MAX_PLANS)
            .map(|i| format!("\nquery also{i}:\n    from rows\n    select selected_id = id\n"))
            .collect();
        let root = project(&dir, "example", &extra);
        let mut session = ProjectSession::default();
        let compile = |session: &mut ProjectSession, policy, kind| {
            let batch = super::super::PreparedBatch::open(
                &root,
                "contract.json",
                &[],
                "postgres",
                Some(session),
            );
            let outcome = batch.json(None, kind, None, policy, "off").expect("batch");
            assert_eq!(outcome.exit_code, 0);
            let (_, context) = session.previous.as_ref().expect("analysis");
            // Observe without doing a lookup that could reorder the cache.
            let plans = context
                .plans
                .as_ref()
                .expect("session")
                .0
                .lock()
                .expect("plans")
                .clone();
            assert_eq!(plans.len(), super::MAX_PLANS);
            (outcome, Arc::clone(context), plans)
        };
        let policy = ProjectSQLLiteralPolicy::PreserveLiterals;
        let (cold, first, plans) = compile(&mut session, policy, None);
        assert_eq!(first.owners.len(), super::MAX_PLANS + 1);
        let (warm, second, again) = compile(&mut session, policy, None);
        assert_eq!(cold, warm);
        assert!(Arc::ptr_eq(&first.completed, &second.completed));
        assert!(Arc::ptr_eq(&first.bundle, &second.bundle));
        assert!(
            plans
                .iter()
                .all(|(_, plan)| again.iter().any(|(_, hit)| Arc::ptr_eq(hit, plan)))
        );
        // A narrower selection can admit the excluded tail. Its output is
        // still the full fresh result of the same, ordered selection.
        let (subset, _, selected) = compile(&mut session, policy, Some("query"));
        let fresh =
            super::super::PreparedBatch::open(&root, "contract.json", &[], "postgres", None)
                .json(None, Some("query"), None, policy, "off")
                .expect("fresh");
        assert_eq!(subset, fresh);
        assert!(selected.iter().any(|(_, checked)| Arc::ptr_eq(
            &checked.selected_owner,
            first.owners.last().expect("tail")
        )));
        let (_, bound, other) = compile(
            &mut session,
            ProjectSQLLiteralPolicy::BindSafeLiterals,
            None,
        );
        assert!(Arc::ptr_eq(&first.completed, &bound.completed));
        assert!(other.iter().all(
            |(_, checked)| checked.literal_policy == ProjectSQLLiteralPolicy::BindSafeLiterals
        ));
        let path = root.join("main.pietto");
        fs::write(
            &path,
            format!("\n{}", fs::read_to_string(&path).expect("source")),
        )
        .expect("edit");
        let (changed, after, next) = compile(&mut session, policy, None);
        assert_ne!(cold, changed);
        assert!(!Arc::ptr_eq(&first.completed, &after.completed));
        assert!(
            next.iter()
                .all(|(_, checked)| Arc::ptr_eq(&checked.completed, &after.completed))
        );
        fs::remove_dir_all(dir).expect("remove project");
    }
}

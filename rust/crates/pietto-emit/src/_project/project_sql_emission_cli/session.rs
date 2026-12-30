//! One explicit session owns a single project arena and its verified plans.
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
use pyvalue::json::{Key, Value};

use super::{
    _EmissionContext, ConstantSetting, ProjectAdmission, ProjectDeclarationOccurrence,
    ProjectSQLLiteralPolicy, ProjectSQLPlanVerification,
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
}

#[derive(PartialEq, Eq)]
pub(super) struct Mode {
    pub settings: Vec<ConstantSetting>,
    pub frames: u32,
    pub admission: ProjectAdmission,
    pub dialect: Option<String>,
    pub original: bool,
}

impl ProjectSession {
    /// An attempted read consumes the previous analysis. Only a successful
    /// preparation can put it back. Failure never publishes a partial arena.
    pub(super) fn begin(&mut self, mode: &Mode) -> Option<Arc<_EmissionContext>> {
        let (saved, context) = self.previous.take()?;
        (saved == *mode).then_some(context)
    }

    pub(super) fn retain(&mut self, mode: Mode, context: &mut Arc<_EmissionContext>) {
        let prepared = Arc::make_mut(context);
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

    #[test]
    fn a_private_label_can_change_without_replacing_the_selected_plan() {
        let dir = scratch("session_labels");
        let root = project(&dir, "example", "\nexport table result\n");
        let side = root.join("a.pietto");
        let body = "from \"main.pietto\" import table result\n\nquery ids:\n    from result\n    select raw_id = record_id\n";
        fs::write(&side, body).expect("private query");
        let args: Vec<_> = [
            "--project",
            root.to_str().unwrap(),
            "--module",
            "main.pietto",
            "--kind",
            "table",
            "--name",
            "result",
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
            "--rewrite-rules",
            "off",
        ]
        .into_iter()
        .map(pyvalue::PyStr::from)
        .collect();
        let mut session = ProjectSession::default();
        let compile = |session: &mut ProjectSession| {
            let run = |parses| {
                run_project_emit_sql_reading(&args, 80, Version::ANCHOR, parses, None, &mut || None)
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
            (
                actual,
                Arc::clone(context),
                Arc::clone(&plans.front().expect("selected plan").1),
            )
        };
        let (original, first, kept) = compile(&mut session);
        for edit in [
            body.replace("raw_id", "new_id"),
            format!("{body}\n"),
            format!("\n{body}"),
            body.replace("raw_id = ", ""),
        ] {
            fs::write(&side, edit).expect("rename or newline");
            let (current, after, hit) = compile(&mut session);
            assert_ne!(current.stdout, original.stdout);
            assert!(Arc::ptr_eq(&first.completed, &after.completed));
            assert!(Arc::ptr_eq(&first.bundle, &after.bundle));
            assert!(Arc::ptr_eq(&kept, &hit));
        }
        // A replacement at the same logical path is a new physical source.
        let replacement = root.join("replacement");
        fs::write(&replacement, body).unwrap();
        fs::rename(replacement, &side).unwrap();
        let (same, replaced, _) = compile(&mut session);
        assert_eq!(same, original);
        assert!(!Arc::ptr_eq(&first.completed, &replaced.completed));
        // A change of the receipt's own byte budget needs full verification.
        let longer = body.replace("raw_id", "published_id");
        fs::write(&side, &longer).unwrap();
        let (_, enlarged, _) = compile(&mut session);
        assert!(!Arc::ptr_eq(&replaced.completed, &enlarged.completed));
        // With the same budget, changing the input field still invalidates analysis.
        fs::write(&side, longer.replace("record_id", "display_text")).unwrap();
        let (_, fresh, other) = compile(&mut session);
        assert!(!Arc::ptr_eq(&enlarged.completed, &fresh.completed));
        assert!(!Arc::ptr_eq(&kept, &other));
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

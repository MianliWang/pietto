//! `model.CompiledProjectInput` (py `_project/model.py:4227-4289`): the description's check, the
//! `COMPILED_INPUT_CHANGED` re-check and the call-scoped `once` memo of `verify()`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, Description, Record, SchemaError, Value,
};
use pietto_project_base::_project::project_verification_scope::entry;
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::ports::DescriptionCheck;

/// Counts `verify_description` calls; refuses when `refuse` is set.
struct Check {
    calls: AtomicUsize,
    refuse: bool,
}
impl DescriptionCheck for Check {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.refuse {
            return Err(CompiledError::new("COMPILED_QUERY").into());
        }
        Ok(())
    }
}

fn check(refuse: bool) -> Arc<Check> {
    Arc::new(Check {
        calls: AtomicUsize::new(0),
        refuse,
    })
}

fn description() -> Arc<Description> {
    Arc::new(Description {
        compatibility: vec![Value::Str("v1".to_owned())],
        query: Address::new("query", 0),
        members: vec![(
            "queries".to_owned(),
            vec![Arc::new(Record {
                address: Address::new("query", 0),
                values: vec![Value::Int(1)],
            })],
        )],
    })
}

fn category(result: Result<impl std::fmt::Debug, SchemaError>) -> String {
    match result {
        Err(SchemaError::Compiled(CompiledError(category))) => category,
        other => panic!("not a CompiledError: {other:?}"),
    }
}

#[test]
fn a_root_is_checked_once_and_notices_changed_records() {
    let counting = check(false);
    let root = CompiledProjectInput::new(description(), counting.clone()).expect("accepted");
    assert_eq!(root.records.len(), 1);
    assert_eq!(counting.calls.load(Ordering::SeqCst), 1);
    // The root keeps the mark of its complete check; a copy starts without it.
    root.verify().expect("verifies");
    entry(|| root.verify().expect("verifies"));
    assert_eq!(counting.calls.load(Ordering::SeqCst), 1);
    let copy = CompiledProjectInput {
        proven: Default::default(),
        description: root.description.clone(),
        bundle: root.bundle.clone(),
        changed: Default::default(),
        texts: Default::default(),
        check: counting.clone(),
        records: root.records.clone(),
    };
    Arc::new(copy).verify().expect("verifies");
    assert_eq!(counting.calls.load(Ordering::SeqCst), 2);

    assert_eq!(
        category(CompiledProjectInput::new(description(), check(true))),
        "COMPILED_QUERY"
    );

    let changed = Arc::new(CompiledProjectInput {
        proven: Default::default(),
        description: root.description.clone(),
        bundle: root.bundle.clone(),
        changed: Default::default(),
        texts: Default::default(),
        check: counting.clone(),
        records: Default::default(),
    });
    assert_eq!(category(changed.verify()), "COMPILED_INPUT_CHANGED");
}

//! `model.CompiledProjectInput` (py `_project/model.py:4227-4289`): the handoff checks, the
//! `COMPILED_INPUT_CHANGED` re-check and the call-scoped `once` memo of `verify()`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, Description, Record, SchemaError, Value, content_pin, encode,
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
        producer: "producer".to_owned(),
        query: Address::new("query", 0),
        members: vec![(
            "queries".to_owned(),
            vec![Record {
                address: Address::new("query", 0),
                values: vec![Value::Int(1)],
            }],
        )],
    })
}

fn pin(description: &Description) -> String {
    content_pin(&encode(description).expect("encodes")).expect("pins")
}

fn load(
    producer: &str,
    expected_pin: String,
    check: Arc<Check>,
) -> Result<Arc<CompiledProjectInput>, SchemaError> {
    CompiledProjectInput::new(
        description(),
        expected_pin,
        producer.to_owned(),
        vec![Value::Str("v1".to_owned())],
        check,
    )
}

fn category(result: Result<impl std::fmt::Debug, SchemaError>) -> String {
    match result {
        Err(SchemaError::Compiled(CompiledError(category))) => category,
        other => panic!("not a CompiledError: {other:?}"),
    }
}

#[test]
fn handoff_and_memo() {
    let counting = check(false);
    let root = load("producer", pin(&description()), counting.clone()).expect("accepted");
    assert_eq!(root.records.len(), 1);
    assert_eq!(counting.calls.load(Ordering::SeqCst), 1);
    // Outside a scope every `verify()` runs the complete check; inside one, once per root.
    root.verify().expect("verifies");
    root.verify().expect("verifies");
    assert_eq!(counting.calls.load(Ordering::SeqCst), 3);
    entry(|| {
        root.verify().expect("verifies");
        root.verify().expect("verifies");
    });
    assert_eq!(counting.calls.load(Ordering::SeqCst), 4);

    assert_eq!(
        category(load("other", pin(&description()), check(false))),
        "COMPILED_HANDOFF"
    );
    assert_eq!(
        category(load("producer", "0".repeat(64), check(false))),
        "COMPILED_HANDOFF"
    );
    assert_eq!(
        category(load("producer", pin(&description()), check(true))),
        "COMPILED_QUERY"
    );

    let changed = Arc::new(CompiledProjectInput {
        description: root.description.clone(),
        expected_pin: root.expected_pin.clone(),
        accepted_producer: root.accepted_producer.clone(),
        accepted_compatibility: root.accepted_compatibility.clone(),
        check: counting.clone(),
        records: Default::default(),
    });
    assert_eq!(category(changed.verify()), "COMPILED_INPUT_CHANGED");
}

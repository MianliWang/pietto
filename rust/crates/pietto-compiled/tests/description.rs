//! Differential test of `verify_description` against the oracle dump
//! (`tools/compiled/dump_description.py`): golden bundle payloads and seeded record mutants. The
//! oracle's recorded calls into the laws of crates other lanes port (emission, plan
//! requirements, execution sources) are replayed in their place, and each call's arguments must
//! be the recorded ones; each call also runs the ported law (`Laws`) on the same arguments, whose
//! result must be the recorded one. `PIETTO_COMPILED_DESCRIPTION_VECTORS=<file>` runs a fuller
//! dump.

use std::cell::Cell;

use crate::common;
use common::Exec;

use pietto_compiled::_project::project_compiled_verification::{
    CompiledPremise, DescriptionLaws, Laws, verify_description, verify_description_with,
};
use pietto_project_base::_project::project_compiled_schema::{
    self as wire, Address, Description, Records, ScalarValue, SchemaError, Value,
};
use pietto_project_base::_project::recorded_payload::decode;
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use pyvalue::{PyInt, PyStr};

type R<T> = Result<T, SchemaError>;

fn text(s: &str) -> Json {
    Json::Str(PyStr::from(s))
}

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        return None;
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn as_text(json: &Json) -> &str {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8"),
        other => panic!("not text: {other:?}"),
    }
}

fn as_int(json: &Json) -> i64 {
    match json {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not int: {other:?}"),
    }
}

fn dumps(json: &Json) -> String {
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: true,
        allow_nan: true,
        compact: true,
    };
    pyvalue::json::dumps(json, &options)
        .expect("dumps")
        .as_str()
        .expect("utf-8")
        .to_owned()
}

fn wired(value: &Value) -> Json {
    wire::_wire(value).expect("wire")
}

fn premises(items: &[CompiledPremise]) -> Json {
    Json::Array(
        items
            .iter()
            .map(|p| {
                Json::Array(vec![
                    Json::Int(PyInt::from(p.position)),
                    text(&p.key),
                    wired(&p.scope),
                    text(std::str::from_utf8(&p.value).expect("utf-8")),
                ])
            })
            .collect(),
    )
}

/// What Python raised: a `CompiledError` category or an exception class.
fn raised(outcome: &Json) -> SchemaError {
    match as_text(get(outcome, "error").expect("error")) {
        "CompiledError" => SchemaError::Compiled(wire::CompiledError::new(as_text(
            get(outcome, "category").expect("category"),
        ))),
        name => SchemaError::Python(Box::leak(name.to_owned().into_boxed_str())),
    }
}

/// The recorded law calls of one cell, replayed in order.
struct Replay<'a> {
    calls: &'a [Json],
    next: Cell<usize>,
    diverged: std::cell::RefCell<Option<String>>,
    ported: Laws<'static, Exec>,
}

impl Replay<'_> {
    /// Records a divergence when the ported law's result is not the recorded one.
    fn cross<T: std::fmt::Debug>(&self, name: &str, ported: &R<T>, recorded: &R<T>) {
        let (ported, recorded) = (format!("{ported:?}"), format!("{recorded:?}"));
        if ported != recorded && self.diverged.borrow().is_none() {
            *self.diverged.borrow_mut() =
                Some(format!("{name}: ported {ported} recorded {recorded}"));
        }
    }

    /// The recorded result of the next call, when it is `name` with these arguments.
    fn call(&self, name: &str, arguments: Json) -> R<&Json> {
        let i = self.next.get();
        let actual = dumps(&arguments);
        let Some(Json::Array(entry)) = self.calls.get(i) else {
            *self.diverged.borrow_mut() = Some(format!("extra call {name} {actual}"));
            return Err(SchemaError::Python("ReplayDiverged"));
        };
        let (recorded, expected, result) = (as_text(&entry[0]), as_text(&entry[1]), &entry[2]);
        if recorded != name || expected != actual {
            *self.diverged.borrow_mut() = Some(format!(
                "call {i}: expected {recorded} {expected}, got {name} {actual}"
            ));
            return Err(SchemaError::Python("ReplayDiverged"));
        }
        self.next.set(i + 1);
        match get(result, "ok") {
            Some(ok) => Ok(ok),
            None => Err(raised(result)),
        }
    }
}

impl DescriptionLaws for Replay<'_> {
    fn resolved_representation_problem(
        &self,
        tag: &str,
        nullability: &Json,
        physical: &Json,
        family: &str,
        decimal: &Value,
    ) -> R<Option<(String, String)>> {
        let arguments = Json::Array(vec![
            text(tag),
            nullability.clone(),
            physical.clone(),
            text(family),
            wired(decimal),
        ]);
        let recorded = self
            .call("resolved_representation_problem", arguments)
            .map(|result| match result {
                Json::Null => None,
                Json::Array(parts) => Some((as_text(&parts[0]).into(), as_text(&parts[1]).into())),
                other => panic!("problem {other:?}"),
            });
        let ported = (self.ported).resolved_representation_problem(
            tag,
            nullability,
            physical,
            family,
            decimal,
        );
        self.cross("resolved_representation_problem", &ported, &recorded);
        recorded
    }

    fn values_column_physical(
        &self,
        tag: &str,
        decimal: Option<(i64, i64)>,
        nullable: bool,
        cells: &[Option<ScalarValue>],
        family: &str,
    ) -> R<String> {
        let ported = self
            .ported
            .values_column_physical(tag, decimal, nullable, cells, family);
        let cells = cells
            .iter()
            .map(|cell| match cell {
                None => Json::Null,
                Some(ScalarValue::Bool(b)) => Json::Bool(*b),
                Some(ScalarValue::Int(i)) => Json::Int(PyInt::from(*i)),
                Some(ScalarValue::Str(s)) => text(s),
                Some(ScalarValue::Float(f)) => Json::Object(vec![(
                    Key::Str(PyStr::from("float")),
                    text(&pyvalue::float::hex(*f)),
                )]),
                Some(ScalarValue::Decimal(_)) => {
                    unreachable!("the recorded columns have no Decimal")
                }
            })
            .collect();
        let arguments = Json::Array(vec![
            text(tag),
            Json::Bool(nullable),
            Json::Array(cells),
            text(family),
        ]);
        let recorded = (self.call("_values_column_realization", arguments))
            .map(|result| as_text(result).to_owned());
        self.cross("_values_column_realization", &ported, &recorded);
        recorded
    }

    fn resolved_arguments(
        &self,
        function: &Value,
        arguments: &Value,
        records: &Records,
        family: &str,
    ) -> R<()> {
        let ported = (self.ported).resolved_arguments(function, arguments, records, family);
        let arguments = Json::Array(vec![wired(function), wired(arguments), text(family)]);
        let recorded = self.call("resolved_arguments", arguments).map(|_| ());
        self.cross("resolved_arguments", &ported, &recorded);
        recorded
    }

    fn verify_compiled_requirement_inputs(&self, records: &Records) -> R<()> {
        let recorded = self
            .call(
                "verify_compiled_requirement_inputs",
                Json::Array(Vec::new()),
            )
            .map(|_| ());
        // The plan lane's port must reach the recorded outcome on the same records.
        let ported =
            pietto_plan::_project::project_sql_plan_requirements::verify_compiled_requirement_inputs(
                records,
            );
        if rendered(&ported) != rendered(&recorded) && self.diverged.borrow().is_none() {
            *self.diverged.borrow_mut() = Some(format!(
                "verify_compiled_requirement_inputs: ported {} recorded {}",
                rendered(&ported),
                rendered(&recorded)
            ));
        }
        recorded
    }

    fn identifier(&self, label: &str, family: &Value) -> R<()> {
        let recorded =
            (self.call("identifier", Json::Array(vec![text(label), wired(family)]))).map(|_| ());
        self.cross(
            "identifier",
            &self.ported.identifier(label, family),
            &recorded,
        );
        recorded
    }

    fn operator_premise_problems(
        &self,
        items: &[CompiledPremise],
        family: &str,
        slots: bool,
    ) -> R<bool> {
        let arguments = Json::Array(vec![premises(items), text(family), Json::Bool(slots)]);
        let recorded = (self.call("operator_premise_problems", arguments))
            .map(|r| matches!(r, Json::Bool(true)));
        self.cross(
            "operator_premise_problems",
            &self.ported.operator_premise_problems(items, family, slots),
            &recorded,
        );
        recorded
    }

    fn naming_premise_problems(&self, items: &[CompiledPremise], family: &str) -> R<bool> {
        let arguments = Json::Array(vec![premises(items), text(family)]);
        let recorded = (self.call("naming_premise_problems", arguments))
            .map(|r| matches!(r, Json::Bool(true)));
        self.cross(
            "naming_premise_problems",
            &self.ported.naming_premise_problems(items, family),
            &recorded,
        );
        recorded
    }

    fn source_premise_problems(&self, items: &[CompiledPremise], family: &str) -> R<bool> {
        let arguments = Json::Array(vec![premises(items), text(family)]);
        let recorded = (self.call("source_premise_problems", arguments))
            .map(|r| matches!(r, Json::Bool(true)));
        self.cross(
            "source_premise_problems",
            &self.ported.source_premise_problems(items, family),
            &recorded,
        );
        recorded
    }

    fn field_premise_problems(&self, items: &[CompiledPremise], representation: &[u8]) -> R<bool> {
        let arguments = Json::Array(vec![
            premises(items),
            text(std::str::from_utf8(representation).expect("utf-8")),
        ]);
        let recorded =
            (self.call("field_premise_problems", arguments)).map(|r| matches!(r, Json::Bool(true)));
        let ported = self.ported.field_premise_problems(items, representation);
        self.cross("field_premise_problems", &ported, &recorded);
        recorded
    }
}

fn read(json: &Json) -> Value {
    wire::_read(json).expect("patch value")
}

/// The cell's description: the payload's, with its patch applied.
fn patched(base: &Description, patch: &Json) -> Description {
    let mut description = base.clone();
    if matches!(patch, Json::Null) {
        return description;
    }
    if let Some(compatibility) = get(patch, "compatibility") {
        let Value::Tuple(items) = read(compatibility) else {
            panic!("compatibility patch");
        };
        description.compatibility = items;
    } else if let Some(Json::Array(query)) = get(patch, "query") {
        description.query = Address::new(as_text(&query[0]), as_int(&query[1]));
    } else {
        let m = as_int(get(patch, "member").expect("member")) as usize;
        let i = as_int(get(patch, "record").expect("record")) as usize;
        let f = as_int(get(patch, "field").expect("field")) as usize;
        std::sync::Arc::make_mut(&mut description.members[m].1[i]).values[f] =
            read(get(patch, "value").expect("value"));
    }
    description
}

fn rendered(result: &R<()>) -> String {
    match result {
        Ok(()) => "ok".into(),
        Err(SchemaError::Compiled(e)) => format!("CompiledError:{}", e.0),
        Err(SchemaError::Python(name) | SchemaError::Raised(name, _)) => (*name).to_owned(),
    }
}

fn expected(outcome: &Json) -> String {
    if get(outcome, "ok").is_some() {
        return "ok".into();
    }
    match raised(outcome) {
        SchemaError::Compiled(e) => format!("CompiledError:{}", e.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => name.to_owned(),
    }
}

#[test]
fn verify_description_matches_the_oracle() {
    let path = std::env::var("PIETTO_COMPILED_DESCRIPTION_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/description.vectors"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(&path).expect("vectors");
    let mut payloads: Vec<Description> = Vec::new();
    let (mut cells, mut equal, mut failures) = (0, 0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .expect("line");
        if let Some(raw) = get(&line, "raw") {
            let raw = crate::recorded_orders::placed(as_text(raw));
            let (payload, _) = decode(raw.as_bytes()).expect("payload decodes");
            payloads.push(crate::common::recorded_reliances::relied(payload));
            continue;
        }
        let base = &payloads[as_int(get(&line, "cell").expect("cell")) as usize];
        let patch = get(&line, "patch").expect("patch");
        let description = patched(base, patch);
        let Some(Json::Array(calls)) = get(&line, "trace") else {
            panic!("trace");
        };
        let replay = Replay {
            calls,
            next: Cell::new(0),
            diverged: Default::default(),
            ported: Laws(&Exec),
        };
        let result = verify_description_with(&description, &replay);
        let (want, got) = (
            expected(get(&line, "outcome").expect("outcome")),
            rendered(&result),
        );
        cells += 1;
        let diverged = replay.diverged.borrow().clone().or_else(|| {
            (replay.next.get() != calls.len())
                .then(|| format!("{} of {} calls made", replay.next.get(), calls.len()))
        });
        if want == got && diverged.is_none() {
            equal += 1;
        } else {
            failures.push(format!(
                "line {}: patch {} expected {want} got {got} {}",
                number + 1,
                dumps(patch),
                diverged.unwrap_or_default()
            ));
        }
    }
    eprintln!("verify_description: {equal} / {cells} cells equal");
    for failure in failures.iter().take(40) {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} cells differ", failures.len());
}

/// 0.2.3 recorded an order without the place of None, which today's reader does not guess.
#[test]
fn an_order_without_the_place_of_none_is_refused() {
    let data = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/description.vectors"
    ))
    .expect("vectors");
    let mut refusals = std::collections::BTreeSet::new();
    for line in data.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .expect("line");
        let Some(raw) = get(&line, "raw").map(as_text) else {
            continue;
        };
        if !raw.contains("\"asc\"") && !raw.contains("\"desc\"") {
            continue;
        }
        let (description, _) = decode(raw.as_bytes()).expect("payload decodes");
        refusals.insert(rendered(&verify_description(&description, &Exec)));
    }
    assert_eq!(
        refusals.into_iter().collect::<Vec<_>>(),
        [
            "CompiledError:COMPILED_RESULT_ORDER",
            "CompiledError:COMPILED_WINDOW_ORDER_ITEM"
        ]
    );
}

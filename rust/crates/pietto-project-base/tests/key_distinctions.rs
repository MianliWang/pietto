//! Pietto `87ec5f80`'s `test_a_replayed_on_equality_matches_a_key_only_where_it_keeps_distinctions`,
//! its `predicate_equalities` part: a compiled JOIN's `on` equality, its operands' ports retagged,
//! stays a match equality only where the two types keep a key's distinctions (PL.134).
//! `fixtures/grouped_unique.payload` is the oracle's compiled payload of the test's
//! `grouped_unique` program (`tools/rrepair4/derived_blobs.py`, oracle `venv-3f7b3235`).

use pietto_project_base::_project::project_compiled_schema::{
    Records, Value, at, predicate_equalities,
};
use pietto_project_base::_project::recorded_payload::decode;

#[test]
fn an_on_equality_matches_a_key_only_where_it_keeps_distinctions() {
    let (description, _) =
        decode(include_bytes!("fixtures/grouped_unique.payload")).expect("payload decodes");
    let records: Records = description
        .records()
        .map(|record| (record.address.clone(), record.clone()))
        .collect();
    let joins: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "join")
        .collect();
    let [join] = joins[..] else {
        panic!("one join")
    };
    let equalities = predicate_equalities(&records, join).expect("equalities");
    assert_eq!(equalities.len(), 1);
    let operands = equalities[0]
        .get("operands")
        .unwrap()
        .tuple()
        .unwrap()
        .to_vec();
    // `FIELDS["port"].index("logical")`.
    let logical = 4;
    for (tags, matched) in [
        (["Int", "Int"], true),
        (["Decimal", "Int"], true),
        (["Float", "Int"], false),
        (["Int", "Float"], false),
        (["Float", "Decimal"], false),
        (["Any", "Any"], false),
    ] {
        let mut retagged = records.clone();
        for (read, tag) in operands.iter().zip(tags) {
            let port = at(&records, read).unwrap().get("port").unwrap().clone();
            let record = retagged.get_mut(port.address().unwrap()).unwrap();
            let record = std::sync::Arc::make_mut(record);
            let Value::Tuple(old) = &record.values[logical] else {
                panic!("logical")
            };
            record.values[logical] = Value::Tuple(vec![Value::str(tag), old[1].clone()]);
        }
        let found = predicate_equalities(&retagged, join).expect("equalities");
        assert_eq!(found.len(), usize::from(matched), "{tags:?}");
    }
}

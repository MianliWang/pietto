//! What 0.2.3 recorded, with the `reliance` records of today: it had none.
#![allow(dead_code)] // each test binary uses its own part

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_verification::{
    MEMBER_KINDS, read_collations, read_fields,
};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, Records, Value,
};

/// `description` with one record for each non-null field that its statement reads and each Text
/// field that it compares, sorts or groups, in place of any that it has. A key that a proof used
/// has none: no payload says which. Records that are no description have none either.
pub fn relied(mut description: Description) -> Description {
    let records: Records = (description.records())
        .map(|record| (record.address.clone(), record.clone()))
        .collect();
    let entry = records.get(&description.query);
    let read = entry.and_then(|entry| read_fields(&records, entry).ok());
    let read = read.unwrap_or_default();
    let collated = entry.and_then(|entry| read_collations(&records, entry).ok());
    let collated = collated.unwrap_or_default();
    let fields: Vec<&Arc<Record>> = (records.values())
        .filter(|record| record.address.kind == "field")
        .collect();
    let mut added: Vec<Vec<Value>> = Vec::new();
    for source in records.values().filter(|r| r.address.kind == "source") {
        let source = Value::Address(source.address.clone());
        let own = (fields.iter())
            .filter(|field| field.get("source").is_ok_and(|of| *of == source))
            .map(|field| Value::Address(field.address.clone()));
        let own: Vec<Value> = own.collect();
        let mut push = |kind, subject: &Value, roles: Vec<Value>| {
            if !roles.is_empty() {
                let roles = Value::Tuple(roles);
                added.push(vec![
                    Value::str(kind),
                    source.clone(),
                    subject.clone(),
                    roles,
                ]);
            }
        };
        for subject in own.iter().filter(|subject| read.contains(subject)) {
            push("non_null", subject, vec![Value::str("read")]);
        }
        for subject in &own {
            let roles = ["compare", "order", "group"].map(Value::str);
            let of = |role: &Value| collated.contains(&(subject.clone(), role.clone()));
            push("collation", subject, roles.into_iter().filter(of).collect());
        }
    }
    let added = (added.into_iter().zip(0..)).map(|(values, position)| {
        Arc::new(Record {
            address: Address::new("reliance", position),
            values,
        })
    });
    description = unrelied(description);
    member(&mut description).extend(added);
    description
}

/// `description` as 0.2.3 would have written it.
pub fn unrelied(mut description: Description) -> Description {
    member(&mut description).retain(|record| record.address.kind != "reliance");
    description
}

fn member(description: &mut Description) -> &mut Vec<Arc<Record>> {
    let (_, structure) = (description.members.iter_mut())
        .find(|(name, _)| MEMBER_KINDS[name.as_str()].contains("reliance"))
        .expect("their member");
    structure
}

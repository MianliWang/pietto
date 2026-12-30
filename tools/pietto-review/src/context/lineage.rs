//! Project only logical field dependencies of the selected query. Never
//! forward a sibling, a hop into another query, or a physical binding.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use serde_json::{Value, json};

pub(super) fn project(doc: &Value, module: &str, query: &str) -> Option<Value> {
    let mut matches = doc["relations"]
        .as_array()?
        .iter()
        .filter(|r| r["module"] == module && r["kind"] == "query" && r["name"] == query);
    let relation = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let mut unknown = Vec::new();
    for read in relation["reads"].as_array()? {
        let target = &read["target"];
        if target["kind"].as_str()? == "unknown" {
            unknown.push(target["reason"].as_str()?);
        }
    }
    let mut outputs = Vec::new();
    for (position, output) in relation["outputs"].as_array()?.iter().enumerate() {
        if output["position"] != position {
            return None;
        }
        let mut values = Vec::new();
        for value in output["values"].as_array()? {
            let field = value.get("leaf")?;
            let source = if field.is_null() {
                Value::Null
            } else {
                leaf(field)?
            };
            values.push(json!({
                "leaf":source, "transform":value["transform"].as_str()?,
                "function":nullable_text(value.get("function")?)?
            }));
        }
        outputs.push(json!({
            "position":position, "name":nullable_text(output.get("name")?)?,
            "values":values, "rows":rows(&output["rows"])?
        }));
    }
    if outputs.is_empty() {
        return None;
    }
    Some(json!({"outputs":outputs,"rows":rows(&relation["rows"])?,"direct_unknown_reads":unknown}))
}

fn nullable_text(value: &Value) -> Option<&Value> {
    (value.is_null() || value.is_string()).then_some(value)
}

fn leaf(field: &Value) -> Option<Value> {
    let package = match field.get("package")? {
        Value::Null => Value::Null,
        p => json!({
            "namespace":p["namespace"].as_str()?,
            "name":p["name"].as_str()?, "version":p["version"].as_str()?
        }),
    };
    Some(json!({
        "module":field["module"].as_str()?, "package":package,
        "source":field["source"].as_str()?, "field":field["field"].as_str()?
    }))
}

fn rows(items: &Value) -> Option<Vec<Value>> {
    let mut rows = Vec::new();
    for item in items.as_array()? {
        let role = item["role"].as_str()?;
        let mut row = json!({"role":role,"leaf":leaf(&item["leaf"])?});
        if role == "join" {
            row["join_kind"] = json!(item["join_kind"].as_str()?);
        }
        rows.push(row);
    }
    Some(rows)
}

#[test]
fn selection_needs_one_owner_and_complete_ordered_fields() {
    let package = json!({"namespace":"store","name":"items","version":"1.0.0"});
    let field = json!({"source":"stock","field":"id","module":"data.pietto","package":package});
    let mut bound = field.clone();
    bound["physical"] = json!({"relation":"private_table"});
    let relation = json!({
        "module":"main.pietto","kind":"query","name":"q",
        "reads":[{"target":{"kind":"unknown","reason":"collection_field_unrepresentable"}}],
        "rows":[{"role":"join","join_kind":"left","leaf":bound}],
        "outputs":[{"position":0,"name":null,"rows":[],"values":[]}]
    });
    let select = |doc: &Value| project(doc, "main.pietto", "q");
    let mut doc = json!({"relations":[relation]});
    assert_eq!(
        select(&doc),
        Some(json!({
            "direct_unknown_reads":["collection_field_unrepresentable"],
            "rows":[{"role":"join","join_kind":"left","leaf":field}],
            "outputs":[{"position":0,"name":null,"rows":[],"values":[]}]
        }))
    );
    assert!(select(&json!({"relations":[relation,relation]})).is_none());
    for (key, other) in [
        ("module", "other.pietto"),
        ("kind", "table"),
        ("name", "other"),
    ] {
        let mut wrong = doc.clone();
        wrong["relations"][0][key] = json!(other);
        assert!(select(&wrong).is_none());
    }
    doc["relations"][0]["outputs"][0]["position"] = json!(1);
    assert!(select(&doc).is_none());
    doc["relations"][0]["outputs"][0]["position"] = json!(0);
    doc["relations"][0]["rows"][0]["leaf"]["package"]["version"] = Value::Null;
    assert!(select(&doc).is_none());
}

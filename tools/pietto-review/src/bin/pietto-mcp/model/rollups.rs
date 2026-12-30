//! Only granted output names and proven group keys leave the process.
//! Join components back to their reads before resolving a multi-branch scope.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{Field, Value, json};
use std::collections::BTreeSet;

pub(super) fn public(
    fields: &[&Field],
    columns: &[Value],
    measures: &Value,
    outputs: &mut [Value],
) -> Option<Vec<Value>> {
    let plans = measures["rollups"].as_array()?;
    if plans.len() != fields.len() || columns.len() != fields.len() {
        return None;
    }
    let mut used = vec![None::<BTreeSet<&str>>; outputs.len()];
    let mut result = Vec::new();
    for ((plan, field), column) in plans.iter().zip(fields).zip(columns) {
        if plan["output"] != field.label || column["logical_type"]["kind"] != "builtin" {
            return None;
        }
        let mut components = Vec::new();
        for part in plan["components"].as_array()? {
            let index = usize::try_from(part["contribution"].as_u64()?).ok()?;
            let row = outputs.get_mut(index)?;
            let role = part["role"].as_str()?;
            let aggregate = part["aggregate"].as_str()?;
            let scope = part["scope"].as_str()?;
            let keys = part["overlap_keys"].as_array()?;
            let authored = measures["outputs"][index].get("aggregate")?;
            let declared = match authored.as_str() {
                Some("sum") => "sum",
                Some("count") => "count",
                Some(_) => "other",
                None if authored.is_null() => aggregate,
                None => return None,
            };
            let mut allowed = row["overlap_keys"].as_array()?.iter();
            if row["output"] != field.label
                || !matches!(role, "value" | "input" | "numerator" | "denominator")
                || !matches!(aggregate, "sum" | "count" | "other")
                || aggregate != declared
                || !matches!(scope, "group" | "global_total")
                || (scope == "global_total" && !keys.is_empty())
                || keys.iter().any(|key| !allowed.any(|k| k == key))
            {
                return None;
            }
            if row["scope"] == "unknown" {
                // A null branch means the read spans several computing
                // branches. A spine only holds the groups.
                let possible = measures["branches"]
                    .as_array()?
                    .iter()
                    .filter(|b| {
                        matches!(
                            b["strategy"].as_str(),
                            Some("direct" | "distinct_keys" | "grain")
                        ) && b.get("total_by").is_some() == (scope == "global_total")
                    })
                    .take(2)
                    .count();
                if possible < 2 || role == "value" {
                    return None;
                }
                row["scope"] = json!(scope);
            }
            if row["scope"] != scope {
                return None;
            }
            let union = used.get_mut(index)?.get_or_insert_with(BTreeSet::new);
            for key in keys {
                union.insert(key.as_str()?);
            }
            components.push(json!({
                "contribution":index, "role":role, "aggregate":aggregate,
                "scope":scope, "overlap_keys":keys
            }));
        }
        let reason = match components.as_slice() {
            [] => return None,
            [p] if p["role"] == "value" => {
                if p["scope"] == "global_total" {
                    "global_total"
                } else if p["aggregate"] == "other" {
                    "aggregate"
                } else if !p["overlap_keys"].as_array()?.is_empty() {
                    "overlap"
                } else if p["aggregate"] == "sum"
                    && !matches!(
                        column["logical_type"]["name"].as_str()?,
                        "Int" | "Decimal" | "Duration"
                    )
                {
                    "precision"
                } else {
                    "disjoint"
                }
            }
            _ if components
                .iter()
                .all(|p| p["role"] == "numerator" || p["role"] == "denominator") =>
            {
                "ratio"
            }
            _ if components.iter().all(|p| p["role"] == "input") => "expression",
            _ => return None,
        };
        let rollup = if reason == "disjoint" {
            "sum"
        } else {
            "recompute"
        };
        if plan["reason"] != reason || plan["rollup"] != rollup {
            return None;
        }
        result.push(json!({
            "output":field.label, "rollup":rollup, "reason":reason, "components":components
        }));
    }
    for (entry, output) in used.into_iter().zip(outputs) {
        if entry?.len() != output["overlap_keys"].as_array()?.len() {
            return None;
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disjoint_float_sums_still_need_recomputation() {
        let field = Field {
            label: "balance".to_owned(),
            path: "private".to_owned(),
        };
        let columns = [json!({"logical_type":{"name":"Float","kind":"builtin"}})];
        let mut rows = [json!({"output":"balance","scope":"group","overlap_keys":[]})];
        let mut plan = json!({
            "outputs":[{"aggregate":"sum"}],
            "rollups":[{"output":"balance","reason":"precision","rollup":"recompute","components":[
                {"contribution":0,"role":"value","scope":"group","aggregate":"sum","overlap_keys":[]}
            ]}]
        });
        assert!(public(&[&field], &columns, &plan, &mut rows).is_some());
        plan["rollups"][0]["reason"] = json!("disjoint");
        plan["rollups"][0]["rollup"] = json!("sum");
        assert!(public(&[&field], &columns, &plan, &mut rows).is_none());
    }

    #[test]
    fn every_component_needs_the_selected_output_scope_and_exact_overlap()
    -> Result<(), &'static str> {
        let field = Field {
            label: "unit".to_owned(),
            path: "private".to_owned(),
        };
        let project = |plan: &Value| {
            let mut rows = vec![json!({"output":"unit","scope":"unknown","overlap_keys":["mode"]})];
            let columns = [json!({"logical_type":{"name":"Decimal","kind":"builtin"}})];
            let report = public(&[&field], &columns, plan, &mut rows)?;
            Some(json!({"rollups":report,"outputs":rows}))
        };
        let plan = json!({
            "branches":[{"branch":0,"strategy":"direct"},{"branch":1,"strategy":"grain"}],
            "outputs":[{"aggregate":null}],
            "rollups":[{"output":"unit","reason":"ratio","rollup":"recompute","components":[
                {"contribution":0,"role":"numerator","scope":"group","aggregate":"sum","overlap_keys":[],"member":"private"},
                {"contribution":0,"role":"denominator","scope":"group","aggregate":"count","overlap_keys":["mode"]}
            ]}]
        });
        let projected = project(&plan).ok_or("valid ratio")?;
        assert_eq!(projected["outputs"][0]["scope"], "group");
        assert!(!projected.to_string().contains("private"));
        for (path, value) in [
            ("/rollups/0/output", json!("private")),
            ("/rollups/0/rollup", json!("sum")),
            ("/rollups/0/reason", json!("disjoint")),
            ("/rollups/0/components/0/aggregate", json!("private")),
            ("/rollups/0/components/0/role", json!("private")),
            ("/rollups/0/components/0/scope", json!("global_total")),
            ("/rollups/0/components/1/contribution", json!(1)),
            ("/rollups/0/components/1/overlap_keys", json!([])),
            ("/rollups/0/components/1/overlap_keys", json!(["private"])),
            (
                "/rollups/0/components/1/overlap_keys",
                json!(["mode", "mode"]),
            ),
            ("/outputs/0/aggregate", json!("sum")),
            ("/branches/0/strategy", json!("spine")),
        ] {
            let mut changed = plan.clone();
            *changed.pointer_mut(path).ok_or(path)? = value;
            assert!(project(&changed).is_none(), "{path}");
        }
        Ok(())
    }
}

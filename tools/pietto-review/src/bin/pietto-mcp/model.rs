//! A client selects public labels. Only the launcher supplies the corresponding
//! model paths. Neither the request language nor CLI options cross the transport.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{Invalid, Target, context, schema};
use pietto_diag::generated::pietto_parser as grammar;
use pietto_project_core::_project::row_expression_type_facts::_PROJECT_BUILTIN_TYPE_NAMES;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[path = "clauses.rs"]
mod clauses;
#[path = "model/rollups.rs"]
mod rollups;
use clauses::Clauses;

const MAX_FIELDS: usize = 64;

struct Field {
    label: String,
    path: String,
}

fn identifier(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
        // Boolean tokens have two spellings and no single entry in LITERAL_NAMES.
        && !matches!(name, "True" | "False" | "true" | "false" | "self")
        && grammar::LITERAL_NAMES
            .iter()
            .position(|literal| literal.trim_matches('\'') == name)
            .is_none_or(|token| grammar::RULE_FIRST[grammar::RULE_namePart].contains(&(token as i32)))
}

impl Field {
    /// The path as the request reads it. A bare name could mean a selected label.
    fn reference(&self, model: &str) -> String {
        if self.path.contains('.') {
            self.path.clone()
        } else {
            format!("{model}.{}", self.path)
        }
    }

    fn item(&self, model: &str) -> String {
        let path = self.reference(model);
        if self.path.rsplit('.').next() == Some(&self.label) {
            path
        } else {
            format!("{} = {path}", self.label)
        }
    }
}

#[derive(Default)]
pub(super) struct Grants {
    dimensions: Vec<Field>,
    measures: Vec<Field>,
}

impl Grants {
    pub(super) fn is_empty(&self) -> bool {
        self.dimensions.is_empty() && self.measures.is_empty()
    }

    pub(super) fn has_measure(&self) -> bool {
        !self.measures.is_empty()
    }

    pub(super) fn add(&mut self, measure: bool, value: &str) -> Option<()> {
        let (label, path) = match value.split_once('=') {
            Some(pair) => pair,
            None => (value.rsplit('.').next()?, value),
        };
        if self.dimensions.len() + self.measures.len() >= MAX_FIELDS
            || !identifier(label)
            || path.split('.').count() > 8
            || !path.split('.').all(identifier)
            || self
                .dimensions
                .iter()
                .chain(&self.measures)
                .any(|f| f.label == label || f.path == path)
        {
            return None;
        }
        let list = if measure {
            &mut self.measures
        } else {
            &mut self.dimensions
        };
        list.push(Field {
            label: label.into(),
            path: path.into(),
        });
        Some(())
    }

    pub(super) fn tools(&self, details: bool) -> Value {
        let schema = |fields: &[Field], min: usize| {
            let mut selection = json!({
                "type":"array", "minItems":min, "maxItems":fields.len(), "uniqueItems":true,
                "items":{"type":"string"}
            });
            if !fields.is_empty() {
                let labels: Vec<_> = fields.iter().map(|f| &f.label).collect();
                selection["items"] = json!({"type":"string","enum":labels});
            }
            selection
        };
        let disclosure = if details {
            "Includes SQL on success."
        } else {
            "Omits SQL."
        };
        let mut properties = clauses::properties(&self.dimensions, &self.measures);
        properties["dimensions"] = schema(&self.dimensions, 0);
        properties["measures"] = schema(&self.measures, 1);
        let describe = schema::tool(
            "describe",
            "Check model selection",
            "Check granted labels and report their output types and nullability without SQL. Omitted lists select all grants of that role. Never executes SQL.",
            json!({"type":"object","properties":{
                "dimensions":properties["dimensions"],"measures":properties["measures"]
            },"additionalProperties":false}),
            false,
        );
        let compile = schema::tool(
            "compile_request",
            "Compile model request",
            &format!(
                "Compile selected measures with optional dimensions, filters, ordering and keyset pagination. Use measures.rollups for each whole output. Sum only disjoint counts and exact sums over all groups. Recompute ratios and totals. Keep every contribution in measures.outputs, including repeated labels. {disclosure} Never executes SQL."
            ),
            clauses::input_schema(properties),
            details,
        );
        json!({"tools":[describe,compile]})
    }

    pub(super) fn select(
        &self,
        name: &str,
        args: &Map<String, Value>,
        model: &str,
    ) -> Result<Selection<'_>, Invalid> {
        let describe = match name {
            "describe" => true,
            "compile_request" => false,
            _ => return Err(Invalid::Arguments),
        };
        if args.keys().any(|k| match k.as_str() {
            "dimensions" | "measures" => false,
            "where" | "having" | "order_by" | "limit" | "after" => describe,
            _ => true,
        }) {
            return Err(Invalid::Arguments);
        }
        let dimensions = match args.get("dimensions") {
            Some(items) => choose(&self.dimensions, items).ok_or(Invalid::Dimensions)?,
            None if describe => self.dimensions.iter().collect(),
            None => vec![],
        };
        let measures = match args.get("measures") {
            Some(items) => choose(&self.measures, items).ok_or(Invalid::Measures)?,
            None if describe => self.measures.iter().collect(),
            None => return Err(Invalid::Measures),
        };
        if measures.is_empty() {
            return Err(Invalid::Measures);
        }
        let clauses = if describe {
            Clauses::default()
        } else {
            Clauses::parse(args, model, &self.dimensions, &dimensions, &measures)?
        };
        Ok(Selection {
            dimensions,
            measures,
            clauses,
        })
    }
}

fn choose<'a>(fields: &'a [Field], items: &Value) -> Option<Vec<&'a Field>> {
    let items = items.as_array()?;
    if items.len() > fields.len() {
        return None;
    }
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(|item| {
            let label = item.as_str()?;
            seen.insert(label).then_some(())?;
            fields.iter().find(|f| f.label == label)
        })
        .collect()
}

pub(super) struct Selection<'a> {
    dimensions: Vec<&'a Field>,
    measures: Vec<&'a Field>,
    clauses: Clauses<'a>,
}

impl Selection<'_> {
    pub(super) fn report(&self, target: &Target, name: &str) -> Value {
        self.checked(target, name)
            .unwrap_or_else(|| {
                json!({"status":"UNKNOWN",
                    "hint":"Select fewer fields or check the request with the local CLI. Its JSON result must fit within 1 MiB."})
            })
    }

    fn checked(&self, target: &Target, name: &str) -> Option<Value> {
        let items = |fields: &[&Field]| {
            let item = |f: &&Field| f.item(&target.model);
            fields.iter().map(item).collect::<Vec<_>>()
        };
        let mut request = json!({
            "format":"pietto.request.v1", "module":target.module, "model":target.model,
            "dimensions":items(&self.dimensions), "measures":items(&self.measures),
        });
        request
            .as_object_mut()?
            .extend(self.clauses.request.clone());
        let (mut summary, doc) = context::compile_request(
            &target.project,
            &target.dialect,
            &target.contract,
            serde_json::to_vec(&request).ok()?,
        )?;
        if summary["status"] != "VERIFIED" {
            return Some(summary);
        }
        let owner = &doc["request"]["owner"];
        if owner["request"] != "-"
            || owner["model"]["module"] != target.module
            || owner["model"]["name"] != target.model
            || doc["target"]["family"] != target.dialect
        {
            return None;
        }
        let labels = |fields: &[&Field]| fields.iter().map(|f| json!(f.label)).collect::<Vec<_>>();
        let columns = doc["columns"].as_array()?;
        let fields = self.dimensions.iter().chain(&self.measures);
        if columns.len() != self.dimensions.len() + self.measures.len()
            || fields
                .zip(columns)
                .enumerate()
                .any(|(i, (field, col))| col["ordinal"] != i || col["label"] != field.label)
        {
            return None;
        }
        let mut outputs = self.outputs(&doc["measures"], &target.model)?;
        let rollups = rollups::public(
            &self.measures,
            &columns[self.dimensions.len()..],
            &doc["measures"],
            &mut outputs,
        )?;
        if !self.clauses.accepts_cursor(columns) {
            return Some(Invalid::After.report());
        }
        summary["model"] = json!(target.model);
        summary["dimensions"] = json!(labels(&self.dimensions));
        if name == "describe" {
            summary["status"] = json!("CHECKED");
            summary["measures"] = json!(labels(&self.measures));
            summary["columns"] =
                Value::Array(columns.iter().map(public_column).collect::<Option<_>>()?);
        } else {
            summary["measures"] = json!({"outputs":outputs,"rollups":rollups});
            if target.details {
                summary["sql"] = json!(doc["sql"].as_str()?);
            }
        }
        Some(summary)
    }

    fn outputs(&self, measures: &Value, model: &str) -> Option<Vec<Value>> {
        let groups = measures["group_keys"].as_array()?;
        if groups.iter().ne(self.dimensions.iter().map(|f| &f.label)) {
            return None;
        }
        let scopes = branch_scopes(measures)?;
        let mut covered = BTreeSet::new();
        let mut outputs = Vec::new();
        // A derived measure can have more than one contributing branch. Retain
        // each entry in compiler order, even when the output name repeats.
        for row in measures["outputs"].as_array()? {
            let field = self
                .measures
                .iter()
                .find(|f| row["output"] == f.label && row["read"] == f.reference(model))?;
            let keys = row["overlap_keys"].as_array()?;
            let additive = row["additive"].as_bool()?;
            let scope = match row.get("branch")? {
                Value::Null => "unknown",
                id => *scopes.get(&id.as_u64()?)?,
            };
            // Overlap keys preserve the grouping order and occur at most once.
            let mut remaining = groups.iter();
            if additive != keys.is_empty()
                || (scope == "global_total" && !keys.is_empty())
                || keys.iter().any(|key| !remaining.any(|group| group == key))
            {
                return None;
            }
            covered.insert(&field.label);
            outputs.push(json!({
                "output":field.label, "scope":scope, "additive":additive, "overlap_keys":keys
            }));
        }
        (covered.len() == self.measures.len()).then_some(outputs)
    }
}

// Only scalar type facts can leave the verified request. A column can also
// carry physical names, representation details and source correspondence.
fn public_column(column: &Value) -> Option<Value> {
    let logical = &column["logical_type"];
    let name = logical["name"].as_str()?;
    let nullable = column.get("nullable")?;
    if logical["kind"] != "builtin"
        || !_PROJECT_BUILTIN_TYPE_NAMES.contains(&name)
        || !(nullable.is_boolean() || nullable == "unknown")
    {
        return None;
    }
    let parameters = logical.get("parameters")?;
    let parameters = if name == "Decimal" {
        let precision = parameters["precision"].as_u64()?;
        let scale = parameters["scale"].as_u64()?;
        if !(1..=65).contains(&precision) || scale > precision {
            return None;
        }
        json!({"precision":precision,"scale":scale})
    } else {
        parameters.is_null().then_some(Value::Null)?
    };
    Some(json!({
        "label":column["label"],
        "logical_type":{"kind":"builtin","name":name,"parameters":parameters},
        "nullable":nullable
    }))
}

// A model can request only a global total. Its branch numbers identify
// the actual joins, which can be ordered differently from the outputs.
fn branch_scopes(measures: &Value) -> Option<BTreeMap<u64, &'static str>> {
    let mut total_ids = BTreeSet::new();
    match measures["totals"].as_array()?.as_slice() {
        [] => {}
        [total] if total["by"].as_array()?.is_empty() && total["join"] == "cross" => {
            for id in total["branches"].as_array()? {
                if !total_ids.insert(id.as_u64()?) {
                    return None;
                }
            }
            if total_ids.is_empty() {
                return None;
            }
        }
        _ => return None,
    }
    let mut scopes = BTreeMap::new();
    for branch in measures["branches"].as_array()? {
        let id = branch["branch"].as_u64()?;
        let scope = match (branch.get("total_by"), total_ids.remove(&id)) {
            (None, false) => "group",
            (Some(Value::Array(by)), true) if by.is_empty() => "global_total",
            _ => return None,
        };
        if scopes.insert(id, scope).is_some() {
            return None;
        }
    }
    (!scopes.is_empty() && total_ids.is_empty()).then_some(scopes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_projection_keeps_unknown_nullability_and_only_public_type_facts() {
        let mut column = json!({
            "label":"amount", "nullable":"unknown", "representation":"private",
            "logical_type":{"kind":"builtin","name":"Decimal","extra":"private",
                "parameters":{"precision":65,"scale":0,"extra":"private"}}
        });
        assert_eq!(
            public_column(&column),
            Some(json!({
                "label":"amount", "nullable":"unknown",
                "logical_type":{"kind":"builtin","name":"Decimal","parameters":{"precision":65,"scale":0}}
            }))
        );
        for parameters in [
            json!(null),
            json!({"precision":0,"scale":0}),
            json!({"precision":66,"scale":0}),
            json!({"precision":2,"scale":3}),
            json!({"precision":5,"scale":-1}),
        ] {
            column["logical_type"]["parameters"] = parameters;
            assert!(public_column(&column).is_none());
        }
        column["logical_type"] = json!({"kind":"builtin","name":"private","parameters":null});
        assert!(public_column(&column).is_none());
        column["logical_type"]["name"] = json!("Text");
        column["nullable"] = json!("private");
        assert!(public_column(&column).is_none());
    }

    #[test]
    fn contribution_scope_requires_matching_evidence_for_the_named_branch()
    -> Result<(), &'static str> {
        fn outputs(measures: &Value) -> Option<Vec<Value>> {
            let mut grants = Grants::default();
            grants.add(false, "mode=lines.l_shipmode")?;
            grants.add(false, "number=lines.l_linenumber")?;
            grants.add(true, "share=order_share")?;
            grants
                .select("describe", &Map::new(), "orders")
                .ok()?
                .outputs(measures, "orders")
        }
        let read = |id| {
            json!({
                "output":"share","read":"orders.order_share","branch":id,"additive":true,"overlap_keys":[]
            })
        };
        let plan = json!({
            "group_keys":["mode","number"],
            "branches":[{"branch":0},{"branch":1,"total_by":[]}],
            "totals":[{"branches":[1],"by":[],"join":"cross"}],
            "outputs":[read(json!(1)),read(Value::Null),read(json!(0))]
        });
        let projected = outputs(&plan).map(Value::Array);
        assert_eq!(
            projected,
            Some(json!([
                {"output":"share","scope":"global_total","additive":true,"overlap_keys":[]},
                {"output":"share","scope":"unknown","additive":true,"overlap_keys":[]},
                {"output":"share","scope":"group","additive":true,"overlap_keys":[]}
            ]))
        );
        for (path, value) in [
            ("/group_keys", json!(["number", "mode"])),
            ("/group_keys/1", json!("private")),
            ("/branches/0/branch", json!(1)),
            ("/branches/1/total_by", json!(["private"])),
            ("/totals", json!([])),
            ("/totals/0/branches", json!([1, 1])),
            ("/totals/0/branches", json!([1, 2])),
            ("/totals/0/by", json!(["private"])),
            ("/totals/0/join", json!("keys")),
            ("/outputs/1/branch", json!(2)),
            ("/outputs/1/read", json!("private")),
            ("/outputs/1/additive", json!(false)),
        ] {
            let mut changed = plan.clone();
            *changed.pointer_mut(path).ok_or(path)? = value;
            assert!(outputs(&changed).is_none(), "{path}");
        }
        for (branch, keys) in [
            (1, json!(["mode"])),
            (0, json!(["mode", "mode"])),
            (0, json!(["number", "mode"])),
            (0, json!(["private"])),
        ] {
            let mut changed = plan.clone();
            changed["outputs"][0]["branch"] = json!(branch);
            changed["outputs"][0]["additive"] = json!(false);
            changed["outputs"][0]["overlap_keys"] = keys;
            assert!(outputs(&changed).is_none());
        }
        Ok(())
    }
}

//! A client selects public labels. Only the launcher supplies the corresponding
//! model paths. Neither the request language nor CLI options cross the transport.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{Target, context};
use pietto_diag::generated::pietto_parser as grammar;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

#[path = "clauses.rs"]
mod clauses;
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
    fn item(&self) -> String {
        if self.path.rsplit('.').next() == Some(&self.label) {
            self.path.clone()
        } else {
            format!("{} = {}", self.label, self.path)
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
                "type":"array", "minItems":min, "maxItems":fields.len(), "uniqueItems":true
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
        json!({"tools":[
            {"name":"describe",
             "description":"Check granted labels without SQL. Omitted lists select all grants of that role. Never executes SQL.",
             "inputSchema":{"type":"object","properties":{
                 "dimensions":properties["dimensions"],"measures":properties["measures"]
             },"additionalProperties":false},
             "annotations":{"readOnlyHint":true,"openWorldHint":false}},
            {"name":"compile_request",
             "description":format!("Compile selected model fields with optional filters, ordering and keyset pagination. Return per-request additivity. {disclosure} Never executes SQL."),
             "inputSchema":{"type":"object","properties":properties,
                 "required":["measures"],"additionalProperties":false},
             "annotations":{"readOnlyHint":true,"openWorldHint":false}}
        ]})
    }

    pub(super) fn select(
        &self,
        name: &str,
        args: &Map<String, Value>,
        model: &str,
    ) -> Option<Selection<'_>> {
        let describe = match name {
            "describe" => true,
            "compile_request" => false,
            _ => return None,
        };
        if args.keys().any(|k| match k.as_str() {
            "dimensions" | "measures" => false,
            "where" | "having" | "order_by" | "limit" | "after" => describe,
            _ => true,
        }) {
            return None;
        }
        let dimensions = match args.get("dimensions") {
            Some(items) => choose(&self.dimensions, items)?,
            None if describe => self.dimensions.iter().collect(),
            None => vec![],
        };
        let measures = match args.get("measures") {
            Some(items) => choose(&self.measures, items)?,
            None if describe => self.measures.iter().collect(),
            None => return None,
        };
        if measures.is_empty() {
            return None;
        }
        let clauses = if describe {
            Clauses::default()
        } else {
            Clauses::parse(args, model, &self.dimensions, &dimensions, &measures)?
        };
        Some(Selection {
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
            .unwrap_or_else(|| json!({"status":"UNKNOWN"}))
    }

    fn checked(&self, target: &Target, name: &str) -> Option<Value> {
        let items = |fields: &[&Field]| fields.iter().map(|f| f.item()).collect::<Vec<_>>();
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
        let outputs = self.outputs(&doc["measures"]["outputs"])?;
        if !self.clauses.accepts_cursor(columns) {
            return Some(json!({"status":"INVALID_ARGUMENTS"}));
        }
        summary["model"] = json!(target.model);
        summary["dimensions"] = json!(labels(&self.dimensions));
        if name == "describe" {
            summary["status"] = json!("CHECKED");
            summary["measures"] = json!(labels(&self.measures));
        } else {
            summary["measures"] = json!({"outputs":outputs});
            if target.details {
                summary["sql"] = json!(doc["sql"].as_str()?);
            }
        }
        Some(summary)
    }

    fn outputs(&self, value: &Value) -> Option<Vec<Value>> {
        let mut covered = BTreeSet::new();
        let mut outputs = Vec::new();
        // A derived measure can have more than one contributing branch. Retain
        // each entry in compiler order, even when the output name repeats.
        for row in value.as_array()? {
            let field = self
                .measures
                .iter()
                .find(|f| row["output"] == f.label && row["read"] == f.path)?;
            let keys = row["overlap_keys"].as_array()?;
            let additive = row["additive"].as_bool()?;
            if additive != keys.is_empty()
                || keys
                    .iter()
                    .any(|key| !self.dimensions.iter().any(|f| *key == f.label))
            {
                return None;
            }
            covered.insert(&field.label);
            outputs.push(json!({"output":field.label, "additive":additive, "overlap_keys":keys}));
        }
        (covered.len() == self.measures.len()).then_some(outputs)
    }
}

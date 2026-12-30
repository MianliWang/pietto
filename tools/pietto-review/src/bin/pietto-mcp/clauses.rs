//! Only launcher-owned paths and labels become names in request.v1.
//! The compiler owns expression typing, order proofs, planning and SQL.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{Field, Invalid};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

const MAX_FILTERS: usize = 32;
const MAX_TEXT: usize = 1024;
const MAX_CURSOR_KEYS: usize = 8;
const COMPARISONS: [(&str, &str); 6] = [
    ("eq", "=="),
    ("ne", "!="),
    ("lt", "<"),
    ("le", "<="),
    ("gt", ">"),
    ("ge", ">="),
];

pub(super) fn properties(dimensions: &[Field], measures: &[Field]) -> Value {
    fn labels(fields: &[Field]) -> Vec<&str> {
        fields.iter().map(|f| f.label.as_str()).collect()
    }
    let dimensions = labels(dimensions);
    let measures = labels(measures);
    let mut selected = dimensions.clone();
    selected.extend(&measures);
    let literal = json!({"oneOf":[
        {"type":"integer","minimum":i64::MIN,"maximum":i64::MAX},
        {"type":"boolean"},
        {"type":"string","maxLength":MAX_TEXT,"pattern":r"^[^\u0000-\u001f\u007f-\u009f\u2028\u2029]*$"},
        {"type":"object","properties":{"decimal":{"type":"string","maxLength":67,
            "description":"An exact decimal with at most 65 digits. No exponent.",
            "pattern":r"^-?[0-9]+(\.[0-9]+)?$"}},"required":["decimal"],"additionalProperties":false}
    ]});
    let filters = |fields: &[&str], description: &str| {
        if dimensions.is_empty() {
            return json!({"type":"array","maxItems":0,"items":{"type":"object"}});
        }
        let field = json!({"type":"string","enum":fields});
        json!({"type":"array","description":description,"maxItems":MAX_FILTERS,"items":{"oneOf":[
            {"type":"object","properties":{"field":field,
                "op":{"type":"string","enum":COMPARISONS.map(|(name,_)| name)},"value":literal},
             "required":["field","op","value"],"additionalProperties":false},
            {"type":"object","properties":{"field":field,
                "op":{"type":"string","enum":["is_null","is_not_null"]}},
             "required":["field","op"],"additionalProperties":false}
        ]}})
    };
    let mut properties = json!({
        "where":filters(&dimensions, "Filter rows on granted dimensions. All tests must hold."),
        "having":filters(&measures, "Filter groups on selected measures. Requires a dimension. All tests must hold."),
        "order_by":{"type":"array","description":"Selected output labels, each at most once.","uniqueItems":true,
            "maxItems":selected.len(),"items":{"type":"object","properties":{
                "field":{"type":"string","enum":selected},
                "direction":{"type":"string","enum":["asc","desc"],"default":"asc"},
                "nulls":{"type":"string","enum":["first","last"],"default":"last"}
            },"required":["field"],"additionalProperties":false}},
        "limit":{"type":"integer","minimum":0,"maximum":i64::MAX}
    });
    if !dimensions.is_empty() {
        properties["after"] = json!({
            "type":"object","description":"Last row values for all order_by labels. Requires a positive limit and an order covering every selected dimension.",
            "minProperties":1,"maxProperties":MAX_CURSOR_KEYS.min(selected.len()),
            "propertyNames":{"enum":selected},"additionalProperties":{"oneOf":[literal,{"type":"null"}]}
        });
    }
    properties
}

pub(super) fn input_schema(properties: Value) -> Value {
    let mut input = json!({"type":"object","properties":properties,
        "required":["measures"],"additionalProperties":false});
    if properties.get("after").is_some() {
        // Value-dependent checks (selected labels, total order and cursor types)
        // still belong to the request parser and compiler.
        input["allOf"] = json!([
            {"if":{"required":["after"]},"then":{
                "required":["dimensions","order_by","limit"],
                "properties":{"dimensions":{"minItems":1,"maxItems":MAX_CURSOR_KEYS},
                    "order_by":{"minItems":1,"maxItems":MAX_CURSOR_KEYS},"limit":{"minimum":1}}
            }},
            {"if":{"required":["having"],"properties":{"having":{"minItems":1}}},
             "then":{"required":["dimensions"],"properties":{"dimensions":{"minItems":1}}}}
        ]);
    }
    input
}

// JSON's quoting of printable text uses exactly the quote and backslash
// escapes understood by Pietto. Other JSON escapes do not all exist there.
fn literal(value: &Value) -> Option<String> {
    match value {
        Value::String(s)
            if s.chars().count() <= MAX_TEXT
                && !s
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) =>
        {
            serde_json::to_string(s).ok()
        }
        Value::Bool(b) => Some(if *b { "True" } else { "False" }.into()),
        Value::Number(n) => Some(n.as_i64()?.to_string()),
        Value::Object(object) if object.len() == 1 => {
            let text = object.get("decimal")?.as_str()?;
            let digits = text.strip_prefix('-').unwrap_or(text);
            let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
            if whole.is_empty()
                || digits.ends_with('.')
                || whole.len() + fraction.len() > 65
                || !whole
                    .bytes()
                    .chain(fraction.bytes())
                    .all(|b| b.is_ascii_digit())
            {
                return None;
            }
            Some(format!("Decimal(\"{text}\")"))
        }
        _ => None,
    }
}

fn list<'a>(args: &'a Map<String, Value>, key: &str, max: usize) -> Option<&'a [Value]> {
    let Some(value) = args.get(key) else {
        return Some(&[]);
    };
    let items = value.as_array()?;
    (items.len() <= max).then_some(items)
}

fn predicates<'a>(
    items: &[Value],
    fields: impl Iterator<Item = &'a Field> + Clone,
    reference: impl Fn(&Field) -> String,
) -> Option<Vec<String>> {
    items
        .iter()
        .map(|item| {
            let map = item.as_object()?;
            let label = map.get("field")?.as_str()?;
            let field = fields.clone().find(|f| f.label == label)?;
            let name = reference(field);
            let op = map.get("op")?.as_str()?;
            match (op, map.len()) {
                ("is_null", 2) => Some(format!("{name} is None")),
                ("is_not_null", 2) => Some(format!("{name} is not None")),
                (_, 3) => {
                    let (_, token) = COMPARISONS.iter().find(|(key, _)| *key == op)?;
                    Some(format!("{name} {token} {}", literal(map.get("value")?)?))
                }
                _ => None,
            }
        })
        .collect()
}

struct Order<'a> {
    label: &'a str,
    descending: bool,
    first: bool,
}

impl Order<'_> {
    fn item(&self) -> String {
        let direction = if self.descending { "desc" } else { "asc" };
        let nulls = if self.first { "first" } else { "last" };
        format!("{} {direction} nulls {nulls}", self.label)
    }

    // The first unequal sort key decides. Only equal keys consult the suffix.
    // NULL's placement is independent of direction on every Pietto target.
    fn seek(&self, value: &Value, suffix: Option<String>) -> Option<String> {
        let name = self.label;
        let (later, equal) = if value.is_null() {
            let later = if self.first {
                format!("{name} is not None")
            } else {
                "False".into()
            };
            (later, format!("{name} is None"))
        } else {
            let text = literal(value)?;
            let op = if self.descending { "<" } else { ">" };
            let mut later = format!("{name} {op} {text}");
            if !self.first {
                later.push_str(&format!(" or {name} is None"));
            }
            (later, format!("{name} == {text}"))
        };
        Some(match suffix {
            None => later,
            Some(next) => format!("{later} or ({equal} and ({next}))"),
        })
    }
}

#[derive(Default)]
pub(super) struct Clauses<'a> {
    pub(super) request: Map<String, Value>,
    cursor: Vec<(&'a str, Value)>,
}

impl<'a> Clauses<'a> {
    pub(super) fn parse(
        args: &Map<String, Value>,
        model: &str,
        granted: &[Field],
        dimensions: &[&'a Field],
        measures: &[&'a Field],
    ) -> Result<Self, Invalid> {
        let mut clauses = Self::default();
        // A selected dimension can bind a let with the name of a different
        // model member. A bare WHERE name could then test the wrong value.
        let rows = predicates(
            list(args, "where", MAX_FILTERS).ok_or(Invalid::Where)?,
            granted.iter(),
            |f| {
                if f.path.contains('.') {
                    f.path.clone()
                } else {
                    format!("{model}.{}", f.path)
                }
            },
        )
        .ok_or(Invalid::Where)?;
        // HAVING reads the selected output. Repeating a measure path there
        // would introduce an additional, unnamed measure read.
        let mut groups = predicates(
            list(args, "having", MAX_FILTERS).ok_or(Invalid::Having)?,
            measures.iter().copied(),
            |f| f.label.clone(),
        )
        .ok_or(Invalid::Having)?;
        if !groups.is_empty() && dimensions.is_empty() {
            return Err(Invalid::Having);
        }
        let mut order = vec![];
        let mut seen = BTreeSet::new();
        for item in
            list(args, "order_by", dimensions.len() + measures.len()).ok_or(Invalid::OrderBy)?
        {
            let item = item.as_object().ok_or(Invalid::OrderBy)?;
            if item
                .keys()
                .any(|k| !matches!(k.as_str(), "field" | "direction" | "nulls"))
            {
                return Err(Invalid::OrderBy);
            }
            let label = item
                .get("field")
                .and_then(Value::as_str)
                .ok_or(Invalid::OrderBy)?;
            let field = dimensions
                .iter()
                .chain(measures)
                .find(|f| f.label == label)
                .ok_or(Invalid::OrderBy)?;
            if !seen.insert(label) {
                return Err(Invalid::OrderBy);
            }
            let descending = match item.get("direction") {
                None => false,
                Some(d) if d == "asc" => false,
                Some(d) if d == "desc" => true,
                _ => return Err(Invalid::OrderBy),
            };
            let first = match item.get("nulls") {
                None => false,
                Some(n) if n == "last" => false,
                Some(n) if n == "first" => true,
                _ => return Err(Invalid::OrderBy),
            };
            order.push(Order {
                label: &field.label,
                descending,
                first,
            });
        }
        if let Some(limit) = args.get("limit") {
            let limit = limit.as_i64().filter(|n| *n >= 0).ok_or(Invalid::Limit)?;
            clauses.request.insert("limit".into(), json!(limit));
        }
        if let Some(after) = args.get("after") {
            let values = after.as_object().ok_or(Invalid::After)?;
            if dimensions.is_empty()
                || dimensions.iter().any(|f| !seen.contains(f.label.as_str()))
                || order.len() > MAX_CURSOR_KEYS
                || values.len() != order.len()
                || args
                    .get("limit")
                    .and_then(Value::as_i64)
                    .is_none_or(|n| n <= 0)
            {
                return Err(Invalid::After);
            }
            // Seek on the grouped outputs, never on the input rows. In
            // particular total(m) still sees every row that passed WHERE.
            let mut suffix = None;
            for key in order.iter().rev() {
                let value = values.get(key.label).ok_or(Invalid::After)?;
                suffix = Some(key.seek(value, suffix).ok_or(Invalid::After)?);
                clauses.cursor.push((key.label, value.clone()));
            }
            groups.push(suffix.ok_or(Invalid::After)?);
        }
        for (key, items) in [
            ("where", rows),
            ("having", groups),
            ("order_by", order.iter().map(Order::item).collect()),
        ] {
            if !items.is_empty() {
                clauses.request.insert(key.into(), json!(items));
            }
        }
        Ok(clauses)
    }

    pub(super) fn accepts_cursor(&self, columns: &[Value]) -> bool {
        // The compiler checked comparisons. Require exact, scalar output
        // keys as well: a floating aggregate may vary between executions.
        self.cursor.iter().all(|(label, value)| {
            columns.iter().any(|column| {
                if column["label"] != *label || column["logical_type"]["kind"] != "builtin" {
                    return false;
                }
                let matches_type = match column["logical_type"]["name"].as_str() {
                    Some("Int") => value.is_i64(),
                    Some("Decimal") => value.is_i64() || value.is_object(),
                    Some("Bool") => value.is_boolean(),
                    Some("Text" | "Date" | "Timestamp" | "UUID") => value.is_string(),
                    _ => return false,
                };
                matches_type || (value.is_null() && column["nullable"] == true)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_are_single_bounded_pietto_values() {
        assert_eq!(literal(&json!(false)).as_deref(), Some("False"));
        assert_eq!(literal(&json!(i64::MIN)), Some(i64::MIN.to_string()));
        assert_eq!(
            literal(&json!({"decimal":"-1.00"})).as_deref(),
            Some(r#"Decimal("-1.00")"#)
        );
        assert!(literal(&json!({"decimal":"9".repeat(65)})).is_some());
        assert!(literal(&json!("新".repeat(1024))).is_some());
        for value in [
            json!("新".repeat(1025)),
            json!("before\u{2028}after"),
            json!("\0"),
            json!(u64::MAX),
            json!({"decimal":"9".repeat(66)}),
            json!({"decimal":"-.1"}),
            json!({"decimal":"1."}),
            json!({"decimal":"2e3"}),
            json!({"decimal":" 3"}),
        ] {
            assert_eq!(literal(&value), None);
        }
    }

    #[test]
    fn cursor_values_must_match_exact_sort_keys_even_when_a_comparison_is_legal() {
        let accepts = |value, name, nullable| {
            Clauses {
            cursor: vec![("key",value)],
            ..Default::default()
        }.accepts_cursor(&[json!({"label":"key","logical_type":{"kind":"builtin","name":name},"nullable":nullable})])
        };
        assert!(accepts(json!({"decimal":"2.50"}), "Decimal", false));
        assert!(!accepts(json!({"decimal":"2.50"}), "Int", false));
        assert!(!accepts(json!(2), "Float", false));
        assert!(accepts(json!(null), "Text", true));
        assert!(!accepts(json!(null), "Text", false));
        assert!(!accepts(json!(null), "Float", true));
    }
}

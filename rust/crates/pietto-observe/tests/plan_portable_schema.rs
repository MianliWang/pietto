//! The `project_sql_plan_portable_schema` tables against their dump: the
//! oracle's (`tools/observe3/dump_plan_schema.py`) until its removal, kept by
//! hand since with `rules.rs` (Phase88 appended its rewrite records).

use std::collections::HashMap;
use std::fmt::Write as _;

use pietto_observe::_project::project_sql_plan_portable_schema as schema;
use schema::{Shape, Tag};

#[derive(Default)]
struct Render {
    out: String,
    shapes: HashMap<&'static Shape, usize>,
    lists: HashMap<&'static [&'static str], usize>,
}

impl Render {
    fn strings(&mut self, items: &'static [&'static str]) -> usize {
        if let Some(&id) = self.lists.get(items) {
            return id;
        }
        let id = self.lists.len();
        self.lists.insert(items, id);
        let _ = writeln!(self.out, "L\t{id}\t{}", items.join(","));
        id
    }

    fn shape(&mut self, shape: &'static Shape) -> usize {
        if let Some(&id) = self.shapes.get(shape) {
            return id;
        }
        let items = shape.items.map_or("-".to_owned(), |s| self.shape(s).to_string());
        let keys = shape.keys.map_or("-".to_owned(), |s| self.shape(s).to_string());
        let (domains, enums) = (self.strings(shape.domains), self.strings(shape.enums));
        let id = self.shapes.len();
        self.shapes.insert(shape, id);
        let tags: Vec<&str> = shape.tags.iter().map(|t| t.value()).collect();
        let _ = writeln!(self.out, "S\t{id}\t{}\t{domains}\t{enums}\t{items}\t{keys}", tags.join(","));
        id
    }
}

#[test]
fn plan_schema_tables_match_the_oracle() {
    let mut r = Render::default();
    for (name, value) in [
        ("FORMAT", schema::FORMAT.to_owned()),
        ("MAX_BYTES", schema::MAX_BYTES.to_string()),
        ("MAX_RECORDS", schema::MAX_RECORDS.to_string()),
        ("MAX_EDGES", schema::MAX_EDGES.to_string()),
        ("MAX_DEPTH", schema::MAX_DEPTH.to_string()),
        ("MAX_TEXT", schema::MAX_TEXT.to_string()),
        ("MAX_DIGITS", schema::MAX_DIGITS.to_string()),
    ] {
        let _ = writeln!(r.out, "C\t{name}\t{value}");
    }
    let tags: Vec<&str> = Tag::ALL.iter().map(|t| t.value()).collect();
    let _ = writeln!(r.out, "C\tTAGS\t{}", tags.join(","));
    for (variant, base) in schema::PREDICATE_VARIANT_BASES {
        let _ = writeln!(r.out, "V\t{variant}\t{base}");
    }
    for (kind, rule) in schema::RECORD_RULES {
        let _ = writeln!(r.out, "K\t{kind}\t{}", rule.domain);
        for field in rule.fields {
            let id = r.shape(field.shape);
            let _ = writeln!(r.out, "F\t{}\t{id}", field.name);
        }
    }
    let expected = include_str!("fixtures/plan_schema.dump");
    let first = r.out.lines().zip(expected.lines()).position(|(a, b)| a != b);
    assert!(first.is_none() && r.out.len() == expected.len(), "first divergent line: {first:?}");
}

#[test]
fn lookups_follow_the_python_mappings() {
    let kind = pyvalue::PyStr::from("observation");
    assert_eq!(schema::record_rule(&kind).map(|r| r.domain), Some("observation"));
    assert!(schema::record_rule(&pyvalue::PyStr::from("nope")).is_none());
    assert_eq!(schema::predicate_variant_base("bound_from_clause"), Some("from_clause"));
    assert_eq!(schema::predicate_variant_base("from_clause"), None);
    assert_eq!(Tag::from_value(&pyvalue::PyStr::from("float_hex")), Some(Tag::Float));
    assert_eq!(Tag::from_value(&pyvalue::PyStr::from("float")), None);
}

//! The `pietto.lineage.v1` document of either mode: canonical JSON, text and the OpenLineage
//! column lineage facet, and the readers of one source field (`--uses`).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;

use pietto_ast::ast_nodes::NodeId;
use pietto_cli_text::cli_json::_location_to_json_dict;
use pietto_diag::errors::SourceLocation;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value, dumps, dumps_canonical};

use crate::_metadata::lineage::{
    FORMAT, Hop, Incomplete, KeySets, Leaf, Output, Place, Read, Relation, Role, Row, Target,
    Transform,
};
use crate::_metadata::lineage_premises::Premise;

/// One output or relation-level role that reaches a field (`--uses`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reader {
    pub place: Place,
    pub kind: String,
    pub name: String,
    pub output: Option<String>,
    /// A value's transform, or a row's role.
    pub how: Result<Transform, Role>,
    pub location: Arc<SourceLocation>,
}

/// What a lineage command reports: the relations, or the readers of one field.
#[derive(Clone, Debug)]
pub enum Body {
    Relations(Vec<Arc<Relation>>),
    Uses(Arc<Leaf>, Vec<Reader>),
    /// The check failed, or the input was refused.
    Failed,
}

/// The physical columns an emission contract maps source fields to.
#[derive(Clone, Debug)]
pub struct Physical {
    /// The contract's target family.
    pub family: String,
    /// The namespace, relation and column of each mapped field, by module, source and field.
    pub columns: HashMap<(PyStr, String, String), (String, String, String)>,
}

impl Physical {
    fn of(&self, leaf: &Leaf) -> Option<&(String, String, String)> {
        let module = leaf.place.module.clone()?;
        self.columns
            .get(&(module, leaf.source.clone(), leaf.field.clone()))
    }
}

/// The member `measures` of the emission document of each table and query that reads a measure of a
/// model, by its module and name.
pub type Measures = HashMap<(Option<PyStr>, String), Value>;

/// One `pietto.lineage.v1` document.
#[derive(Clone, Debug)]
pub struct LineageDocument {
    /// `file` or `project`.
    pub mode: &'static str,
    /// File mode: the path as given.
    pub path: Option<PyStr>,
    /// The check's diagnostics and CLI errors in their existing object shapes.
    pub diagnostics: Vec<Value>,
    pub cli_errors: Vec<Value>,
    pub body: Body,
    /// Each read's id within its relation.
    pub ids: HashMap<NodeId, i64>,
    /// With `--emission-contract`: the physical columns of the source fields.
    pub physical: Option<Physical>,
    pub measures: Measures,
}

impl LineageDocument {
    pub fn ok(&self) -> bool {
        self.cli_errors.is_empty() && !matches!(self.body, Body::Failed)
    }
}

/// A CLI error of the document: a refused command line (`usage`), an emission contract that
/// cannot be read or bound, or a builder defect (`internal_lineage_incomplete`).
pub fn cli_error(kind: &str, message: &PyStr, path: Option<&PyStr>) -> Value {
    object(vec![
        ("kind", text(kind)),
        ("message", Value::Str(message.clone())),
        ("path", optional(path)),
    ])
}

/// The message of `internal_lineage_incomplete`.
pub fn incomplete_message(incomplete: &Incomplete) -> String {
    format!(
        "Column lineage could not place every read, a defect in Pietto; please report it: {}",
        incomplete.0
    )
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn optional(value: Option<&PyStr>) -> Value {
    value.map_or(Value::Null, |value| Value::Str(value.clone()))
}

fn location(location: &SourceLocation) -> Value {
    _location_to_json_dict(Some(location), None)
}

fn package(place: &Place) -> Value {
    place.package.as_ref().map_or(Value::Null, |package| {
        object(vec![
            ("namespace", text(&package.namespace)),
            ("name", text(&package.name)),
            ("version", text(&package.version)),
        ])
    })
}

/// The JSON object of a source field.
pub fn leaf(leaf: &Leaf, physical: Option<&Physical>) -> Value {
    let column = physical.and_then(|physical| physical.of(leaf));
    object(vec![
        ("module", optional(leaf.place.module.as_ref())),
        ("package", package(&leaf.place)),
        ("source", text(&leaf.source)),
        ("field", text(&leaf.field)),
        (
            "physical",
            column.map_or(Value::Null, |(namespace, relation, column)| {
                object(vec![
                    ("namespace", text(namespace)),
                    ("relation", text(relation)),
                    ("column", text(column)),
                ])
            }),
        ),
    ])
}

fn hops(hops: &[Hop], ids: &HashMap<NodeId, i64>) -> Value {
    Value::Array(
        hops.iter()
            .map(|hop| {
                object(vec![
                    ("hop", text(hop.kind.value())),
                    ("name", text(&hop.name)),
                    ("module", optional(hop.place.module.as_ref())),
                    ("package", package(&hop.place)),
                    ("location", location(&hop.location)),
                    (
                        "read",
                        hop.read
                            .and_then(|node| ids.get(&node))
                            .map_or(Value::Null, |id| Value::Int((*id).into())),
                    ),
                    ("output", hop.output.as_deref().map_or(Value::Null, text)),
                ])
            })
            .collect(),
    )
}

fn row(row: &Row, document: &LineageDocument) -> Value {
    let mut pairs = vec![
        ("role", text(row.role.value())),
        ("leaf", leaf(&row.leaf, document.physical.as_ref())),
        ("hops", hops(&row.hops, &document.ids)),
        ("location", location(&row.location)),
    ];
    if let Some((kind, relationship)) = &row.join {
        pairs.push(("join_kind", text(kind)));
        pairs.push((
            "relationship",
            relationship.as_ref().map_or(Value::Null, |relationship| {
                object(vec![
                    ("module", optional(relationship.place.module.as_ref())),
                    ("name", text(&relationship.name)),
                ])
            }),
        ));
        let preserved = row.preserved.as_ref().map(|kept| {
            let checks = kept.checks.iter().map(|check| {
                object(vec![
                    ("module", optional(check.rule.place.module.as_ref())),
                    ("name", text(&check.rule.name)),
                ])
            });
            object(vec![
                ("input", text(&kept.input)),
                ("checks", Value::Array(checks.collect())),
            ])
        });
        pairs.push(("row_preservation", preserved.unwrap_or(Value::Null)));
    }
    object(pairs)
}

fn premise(premise: &Premise) -> Value {
    let rule = &premise.rule;
    let texts = |found: &mut dyn Iterator<Item = &str>| Value::Array(found.map(text).collect());
    object(vec![
        ("kind", text(rule.kind.value())),
        ("rule", text(&rule.name)),
        ("module", optional(rule.place.module.as_ref())),
        ("package", package(&rule.place)),
        ("subject", text(&rule.subject)),
        ("fields", texts(&mut rule.fields.iter().map(String::as_str))),
        ("proofs", texts(&mut premise.proofs().into_iter())),
    ])
}

fn target(target: &Target) -> Value {
    match target {
        Target::Source(found) => object(vec![
            ("kind", text("source")),
            ("module", optional(found.place.module.as_ref())),
            ("package", package(&found.place)),
            ("source", text(&found.source)),
            ("field", text(&found.field)),
        ]),
        Target::Relation {
            place,
            relation,
            output,
        } => object(vec![
            ("kind", text("relation")),
            ("module", optional(place.module.as_ref())),
            ("package", package(place)),
            ("relation", text(relation)),
            ("output", text(output)),
        ]),
        Target::Let(name) => object(vec![("kind", text("let")), ("name", text(name))]),
        Target::Parameter(name) => object(vec![("kind", text("parameter")), ("name", text(name))]),
        Target::Unknown(reason) => {
            object(vec![("kind", text("unknown")), ("reason", text(reason))])
        }
    }
}

fn read(id: usize, read: &Read) -> Value {
    object(vec![
        ("id", Value::Int((id as i64).into())),
        ("location", location(&read.location)),
        ("target", target(&read.target)),
    ])
}

/// Only the grouping lists repeat a whole clause per row. Encode the ordinary
/// fields once, recording where each list belongs in the sorted object.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineageJson {
    bytes: Vec<u8>,
    lists: Vec<(usize, Arc<KeySets>, bool)>,
    // Each clause stays alive through the list entries. Keying by its address
    // avoids hashing every name on every row.
    clauses: HashMap<usize, Vec<PyStr>>,
}

impl LineageJson {
    fn value(&mut self, value: &Value) -> io::Result<()> {
        let encoded = encode(value)?;
        self.bytes
            .extend_from_slice(encoded.as_surrogatepass_bytes());
        Ok(())
    }

    fn rows(&mut self, rows: &[Row], document: &LineageDocument) -> io::Result<()> {
        self.bytes.push(b'[');
        for (i, item) in rows.iter().enumerate() {
            if i != 0 {
                self.bytes.push(b',');
            }
            let fields = encode(&row(item, document))?;
            let fields = fields.as_surrogatepass_bytes();
            if let Some(own) = &item.sets {
                let clause = Arc::as_ptr(&own.sets).addr();
                if let std::collections::hash_map::Entry::Vacant(slot) = self.clauses.entry(clause)
                {
                    let sets = own.sets.iter().map(|set| {
                        encode(&Value::Array(set.iter().map(|name| text(name)).collect()))
                    });
                    slot.insert(sets.collect::<io::Result<Vec<_>>>()?);
                }
                // grouping_sets sorts before every other row field.
                self.bytes
                    .extend_from_slice(br#"{"grouping_sets":{"groups":["#);
                self.lists.push((self.bytes.len(), Arc::clone(own), true));
                self.bytes.extend_from_slice(br#"],"key":"#);
                self.value(&text(&own.key))?;
                self.bytes.extend_from_slice(br#","totals":["#);
                self.lists.push((self.bytes.len(), Arc::clone(own), false));
                self.bytes.extend_from_slice(b"]},");
                self.bytes.extend_from_slice(&fields[1..]);
            } else {
                self.bytes.extend_from_slice(fields);
            }
        }
        self.bytes.push(b']');
        Ok(())
    }

    fn relation(&mut self, relation: &Relation, document: &LineageDocument) -> io::Result<()> {
        let physical = document.physical.as_ref();
        self.bytes.extend_from_slice(br#"{"kind":"#);
        self.value(&text(&relation.kind))?;
        self.bytes.extend_from_slice(br#","location":"#);
        self.value(&location(&relation.location))?;
        if let Some(measures) = measures_of(relation, &document.measures) {
            self.bytes.extend_from_slice(br#","measures":"#);
            self.value(measures)?;
        }
        self.bytes.extend_from_slice(br#","module":"#);
        self.value(&optional(relation.place.module.as_ref()))?;
        self.bytes.extend_from_slice(br#","name":"#);
        self.value(&text(&relation.name))?;
        self.bytes.extend_from_slice(br#","outputs":["#);
        for (position, output) in relation.outputs.iter().enumerate() {
            if position != 0 {
                self.bytes.push(b',');
            }
            self.bytes.extend_from_slice(br#"{"location":"#);
            self.value(&location(&output.location))?;
            self.bytes.extend_from_slice(br#","name":"#);
            self.value(&output.name.as_deref().map_or(Value::Null, text))?;
            self.bytes.extend_from_slice(br#","position":"#);
            self.value(&Value::Int((position as i64).into()))?;
            self.bytes.extend_from_slice(br#","rows":"#);
            self.rows(&output.rows, document)?;
            self.bytes.extend_from_slice(br#","values":"#);
            self.value(&Value::Array(
                output
                    .values
                    .iter()
                    .map(|value| {
                        object(vec![
                            (
                                "leaf",
                                value
                                    .leaf
                                    .as_deref()
                                    .map_or(Value::Null, |found| leaf(found, physical)),
                            ),
                            ("transform", text(value.transform.value())),
                            (
                                "function",
                                value.function.as_deref().map_or(Value::Null, text),
                            ),
                            ("hops", hops(&value.hops, &document.ids)),
                            ("location", location(&value.location)),
                        ])
                    })
                    .collect(),
            ))?;
            self.bytes.push(b'}');
        }
        self.bytes.extend_from_slice(br#"],"package":"#);
        self.value(&package(&relation.place))?;
        self.bytes.extend_from_slice(br#","premises":"#);
        self.value(&Value::Array(
            relation.premises.iter().map(premise).collect(),
        ))?;
        self.bytes.extend_from_slice(br#","reads":"#);
        self.value(&Value::Array(
            relation
                .reads
                .iter()
                .enumerate()
                .map(|(id, item)| read(id, item))
                .collect(),
        ))?;
        self.bytes.extend_from_slice(br#","rows":"#);
        self.rows(&relation.rows, document)?;
        self.bytes.push(b'}');
        Ok(())
    }

    // Count and write exactly the same pieces, without building any expanded strings.
    fn visit(&self, mut emit: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        let mut start = 0;
        for &(end, ref own, included) in &self.lists {
            emit(&self.bytes[start..end])?;
            start = end;
            let bytes = &self.clauses[&Arc::as_ptr(&own.sets).addr()];
            let mut first = true;
            for (set, json) in own.sets.iter().zip(bytes) {
                if set.contains(&own.key) == included {
                    if !first {
                        emit(b",")?;
                    }
                    first = false;
                    emit(json.as_surrogatepass_bytes())?;
                }
            }
        }
        emit(&self.bytes[start..])
    }

    /// Exact final size, before asking the output owner for a buffer.
    pub fn byte_len(&self) -> io::Result<usize> {
        let mut size = 0usize;
        self.visit(|part| {
            size = size
                .checked_add(part.len())
                .filter(|&n| n <= isize::MAX as usize)
                .ok_or(io::ErrorKind::OutOfMemory)?;
            Ok(())
        })?;
        Ok(size)
    }

    /// Write into the output owner's buffer. A short buffer is an error.
    pub fn write_to(&self, mut out: impl io::Write) -> io::Result<()> {
        self.visit(|part| out.write_all(part))
    }

    /// A Rust caller can own the bytes directly.
    pub fn into_bytes(self) -> io::Result<Vec<u8>> {
        if self.lists.is_empty() {
            return Ok(self.bytes);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(self.byte_len()?)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        self.write_to(&mut bytes)?;
        Ok(bytes)
    }
}

fn measures_of<'m>(relation: &Relation, measures: &'m Measures) -> Option<&'m Value> {
    measures.get(&(relation.place.module.clone(), relation.name.clone()))
}

/// The JSON object of a reader.
pub fn reader(reader: &Reader) -> Value {
    let (key, how) = match reader.how {
        Ok(transform) => ("transform", transform.value()),
        Err(role) => ("role", role.value()),
    };
    object(vec![
        ("module", optional(reader.place.module.as_ref())),
        ("package", package(&reader.place)),
        ("kind", text(&reader.kind)),
        ("name", text(&reader.name)),
        ("output", reader.output.as_deref().map_or(Value::Null, text)),
        (key, text(how)),
        ("location", location(&reader.location)),
    ])
}

/// The canonical bytes of a document: sorted keys, no spaces, ASCII, one final newline.
pub fn lineage_json(document: &LineageDocument) -> io::Result<LineageJson> {
    let mut pairs = vec![
        ("format", text(FORMAT)),
        ("ok", Value::Bool(document.ok())),
        ("mode", text(document.mode)),
        ("diagnostics", Value::Array(document.diagnostics.clone())),
        ("cli_errors", Value::Array(document.cli_errors.clone())),
    ];
    if document.mode == "file" {
        pairs.push(("path", optional(document.path.as_ref())));
    }
    match &document.body {
        Body::Relations(relations) => {
            let mut out = LineageJson::default();
            out.value(&object(pairs))?;
            // relations sorts last in either mode.
            out.bytes.pop();
            out.bytes.extend_from_slice(br#","relations":["#);
            for (i, relation) in relations.iter().enumerate() {
                if i != 0 {
                    out.bytes.push(b',');
                }
                out.relation(relation, document)?;
            }
            out.bytes.extend_from_slice(b"]}\n");
            return Ok(out);
        }
        Body::Uses(field, readers) => {
            pairs.push(("uses", self::leaf(field, document.physical.as_ref())));
            pairs.push((
                "readers",
                Value::Array(readers.iter().map(reader).collect()),
            ));
        }
        Body::Failed => pairs.push(("relations", Value::Null)),
    }
    let mut bytes = encode(&object(pairs))?.as_surrogatepass_bytes().to_vec();
    bytes.push(b'\n');
    Ok(LineageJson {
        bytes,
        ..LineageJson::default()
    })
}

fn encode(document: &Value) -> io::Result<PyStr> {
    let options = DumpsOptions {
        ensure_ascii: true,
        sort_keys: true,
        allow_nan: false,
        compact: true,
    };
    dumps(document, &options).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn canonical(document: &Value) -> Vec<u8> {
    // A document holds only str, int, bool and null values, which always serialize.
    let text = encode(document)
        .ok()
        .and_then(|text| text.as_str().map(str::to_owned))
        .unwrap_or_default();
    let mut bytes = text.into_bytes();
    bytes.push(b'\n');
    bytes
}

/// Where a row role sits in its relation's text: where it is authored, or, for a role an input
/// carries in, the clause that introduces the input.
fn at(row: &Row) -> &Arc<SourceLocation> {
    match row.hops.first() {
        Some(hop) if hop.read.is_none() => &hop.location,
        _ => &row.location,
    }
}

/// One read of a source field: the output whose value or rows it reaches (`None` for the
/// relation's own rows), how, the field and where.
pub type FieldRead<'r> = (
    Option<&'r Output>,
    Result<Transform, Role>,
    &'r Arc<Leaf>,
    &'r Arc<SourceLocation>,
);

/// Every read of a source field among a relation's values and row roles.
pub fn field_reads(relation: &Relation) -> impl Iterator<Item = FieldRead<'_>> {
    fn row<'r>(output: Option<&'r Output>, row: &'r Row) -> FieldRead<'r> {
        (output, Err(row.role), &row.leaf, at(row))
    }
    let outputs = relation.outputs.iter().flat_map(|output| {
        let values = output.values.iter().filter_map(move |value| {
            let leaf = value.leaf.as_ref()?;
            Some((Some(output), Ok(value.transform), leaf, &value.location))
        });
        values.chain(output.rows.iter().map(move |item| row(Some(output), item)))
    });
    outputs.chain(relation.rows.iter().map(|item| row(None, item)))
}

/// Every reader of `field` among `relations`, in their order and then in source order.
pub fn readers(relations: &[Arc<Relation>], field: &Leaf) -> Vec<Reader> {
    let mut readers = Vec::new();
    for relation in relations {
        let mut found: Vec<Reader> = field_reads(relation)
            .filter(|(_, _, leaf, _)| ***leaf == *field)
            .map(|(output, how, _, location)| Reader {
                place: relation.place.clone(),
                kind: relation.kind.clone(),
                name: relation.name.clone(),
                output: output.and_then(|output| output.name.clone()),
                how,
                location: Arc::clone(location),
            })
            .collect();
        found.sort_by_key(|item| (item.location.line, item.location.column));
        readers.extend(found);
    }
    readers
}

fn lossy(text: &PyStr) -> String {
    String::from_utf8_lossy(text.as_surrogatepass_bytes()).into_owned()
}

/// `name`, with its module, that of `declared`, before it where `place` is another.
fn placed(name: String, declared: &Place, place: &Place) -> String {
    match &declared.module {
        Some(module) if declared.module != place.module => format!("{}/{name}", lossy(module)),
        _ => name,
    }
}

/// `SOURCE.FIELD`, with its module before it where `place` is another.
pub fn leaf_text(leaf: &Leaf, place: &Place, physical: Option<&Physical>) -> String {
    let field = placed(
        format!("{}.{}", leaf.source, leaf.field),
        &leaf.place,
        place,
    );
    match physical.and_then(|physical| physical.of(leaf)) {
        Some((namespace, relation, column)) => {
            format!("{field} [{namespace}.{relation}.{column}]")
        }
        None => field,
    }
}

/// The premises of a relation: `RULE (PROOF, ...); ...`, or `none`.
pub fn premises_text(relation: &Relation) -> String {
    let premises: Vec<String> = (relation.premises.iter())
        .map(|premise| {
            let rule = placed(
                premise.rule.name.clone(),
                &premise.rule.place,
                &relation.place,
            );
            format!("{rule} ({})", premise.proofs().join(", "))
        })
        .collect();
    listed(&premises)
}

/// Entries joined by `; `, or `none`.
fn listed(entries: &[String]) -> String {
    if entries.is_empty() {
        return "none".to_owned();
    }
    entries.join("; ")
}

/// The hops of an entry. The text names no hop's output, so hops that differ only there are one.
fn via(hops: &[Hop]) -> String {
    if hops.is_empty() {
        return String::new();
    }
    let mut seen = HashSet::new();
    let parts: Vec<String> = hops
        .iter()
        .filter(|hop| {
            seen.insert(Hop {
                output: None,
                ..(*hop).clone()
            })
        })
        .map(|hop| format!("{} {}", hop.kind.value(), hop.name))
        .collect();
    format!(" via {}", parts.join(", "))
}

fn row_text(row: &Row, place: &Place, physical: Option<&Physical>) -> String {
    let mut role = match &row.join {
        Some((kind, Some(relationship))) => format!("join {kind} {}", relationship.name),
        Some((kind, None)) => format!("join {kind}"),
        None => row.role.value().to_owned(),
    };
    if let Some(kept) = &row.preserved {
        let checks = (kept.checks.iter())
            .map(|Premise { rule, .. }| placed(rule.name.clone(), &rule.place, place));
        let checks = checks.collect::<Vec<_>>().join(", ");
        role = format!("{role} (keeps {} by {checks})", kept.input);
    }
    if let Some(own) = &row.sets {
        let has = own.sets.iter().filter(|set| set.contains(&own.key));
        let (count, all) = (has.count(), own.sets.len());
        role = format!("{role} {} in {count} of {all} sets", own.key);
    }
    format!(
        "{role}: {}{}",
        leaf_text(&row.leaf, place, physical),
        via(&row.hops)
    )
}

/// The lines of the text form: one block per relation, one line per output, one `rows:` line, one
/// `premises:` line and, where it reads a measure, the `measures:` line of the emission's text form.
/// A name may hold a line break, which the command escapes in its line.
pub fn lineage_text(
    relations: &[Arc<Relation>],
    physical: Option<&Physical>,
    measures: &Measures,
) -> Vec<String> {
    let mut out = Vec::new();
    for relation in relations {
        out.push(match &relation.place.module {
            Some(module) => format!("{} {} {}", lossy(module), relation.kind, relation.name),
            None => format!("{} {}", relation.kind, relation.name),
        });
        for (position, output) in relation.outputs.iter().enumerate() {
            let values: Vec<String> = output
                .values
                .iter()
                .map(|value| {
                    let how = match &value.function {
                        Some(function) => format!("{}({function})", value.transform.value()),
                        None => value.transform.value().to_owned(),
                    };
                    match &value.leaf {
                        Some(leaf) => format!(
                            "{how}: {}{}",
                            leaf_text(leaf, &relation.place, physical),
                            via(&value.hops)
                        ),
                        None => format!("{how}{}", via(&value.hops)),
                    }
                })
                .chain(
                    output
                        .rows
                        .iter()
                        .map(|row| row_text(row, &relation.place, physical)),
                )
                .collect();
            let name = output
                .name
                .clone()
                .unwrap_or_else(|| format!("#{position}"));
            out.push(format!("  {name} <- {}", listed(&values)));
        }
        let rows: Vec<String> = relation
            .rows
            .iter()
            .map(|row| row_text(row, &relation.place, physical))
            .collect();
        out.push(format!("  rows: {}", listed(&rows)));
        out.push(format!("  premises: {}", premises_text(relation)));
        // The file name of a module may not be UTF-8: then all of it is escaped, as in JSON.
        let found = measures_of(relation, measures)
            .map(|found| dumps_canonical(found).unwrap_or_else(|_| canonical(found)));
        if let Some(found) = found {
            let found = String::from_utf8_lossy(&found);
            out.push(format!("  measures: {}", found.trim_end()));
        }
    }
    out
}

/// The lines of the text form of `--uses`: the field, then one line per reader.
pub fn lineage_readers_text(
    field: &Leaf,
    readers: &[Reader],
    physical: Option<&Physical>,
) -> Vec<String> {
    let mut out = vec![format!(
        "uses {}",
        leaf_text(field, &Place::default(), physical)
    )];
    for reader in readers {
        let how = match reader.how {
            Ok(transform) => transform.value(),
            Err(role) => role.value(),
        };
        let owner = match &reader.place.module {
            Some(module) => format!("{} {} {}", lossy(module), reader.kind, reader.name),
            None => format!("{} {}", reader.kind, reader.name),
        };
        let output = reader
            .output
            .as_deref()
            .map_or_else(String::new, |output| format!(".{output}"));
        let at = &reader.location;
        // What a model of another module reads stands in the text of that module.
        let path = match (&at.path, &reader.place.module) {
            (Some(path), Some(module)) if path != module => format!("{}:", lossy(path)),
            _ => String::new(),
        };
        out.push(format!(
            "{owner}{output} {how} {path}{}:{}",
            at.line, at.column
        ));
    }
    out
}

fn openlineage_kind(how: Result<Transform, Role>) -> (&'static str, &'static str) {
    match how {
        Ok(Transform::Identity | Transform::Rename) | Err(Role::SetBranch) => {
            ("DIRECT", "IDENTITY")
        }
        Ok(Transform::Computed | Transform::Literal | Transform::Window) => {
            ("DIRECT", "TRANSFORMATION")
        }
        Ok(Transform::Aggregate) => ("DIRECT", "AGGREGATION"),
        Ok(Transform::Conditional) => ("INDIRECT", "CONDITIONAL"),
        Err(Role::Join) => ("INDIRECT", "JOIN"),
        Err(Role::Filter | Role::Having | Role::Qualify | Role::Exists | Role::In) => {
            ("INDIRECT", "FILTER")
        }
        Err(Role::Group | Role::Distinct) => ("INDIRECT", "GROUP_BY"),
        Err(Role::Order | Role::LimitOrder) => ("INDIRECT", "SORT"),
        Err(Role::WindowPartition | Role::WindowOrder) => ("INDIRECT", "WINDOW"),
    }
}

/// The input fields of one output or of the dataset: one per leaf, in first-read order, each
/// with its distinct transformations in first-use order. A leaf the contract maps is its physical
/// column, in the namespace of the target family.
fn input_fields(
    entries: Vec<(&Leaf, Result<Transform, Role>)>,
    physical: Option<&Physical>,
) -> Value {
    let mut fields: Vec<(&Leaf, Vec<(&'static str, &'static str)>)> = Vec::new();
    for (leaf, how) in entries {
        let kind = openlineage_kind(how);
        match fields.iter_mut().find(|(seen, _)| *seen == leaf) {
            Some((_, kinds)) => {
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
            None => fields.push((leaf, vec![kind])),
        }
    }
    Value::Array(
        fields
            .into_iter()
            .map(|(leaf, kinds)| {
                let column = physical.and_then(|found| Some((&found.family, found.of(leaf)?)));
                let (namespace, name, field) = match (column, &leaf.place.module) {
                    (Some((family, (namespace, relation, column))), _) => {
                        (family.as_str(), format!("{namespace}.{relation}"), column)
                    }
                    (None, Some(module)) => (
                        "pietto",
                        format!("{}/{}", lossy(module), leaf.source),
                        &leaf.field,
                    ),
                    (None, None) => ("pietto", leaf.source.clone(), &leaf.field),
                };
                object(vec![
                    ("namespace", text(namespace)),
                    ("name", text(&name)),
                    ("field", text(field)),
                    (
                        "transformations",
                        Value::Array(
                            kinds
                                .into_iter()
                                .map(|(kind, subtype)| {
                                    object(vec![("type", text(kind)), ("subtype", text(subtype))])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect(),
    )
}

/// The OpenLineage column lineage dataset facet of each relation, as one JSON array.
pub fn lineage_openlineage(
    relations: &[Arc<Relation>],
    version: &str,
    physical: Option<&Physical>,
) -> Vec<u8> {
    let facets = relations
        .iter()
        .map(|relation| {
            let name = match &relation.place.module {
                Some(module) => format!(
                    "{}/{}/{}",
                    lossy(module),
                    relation.kind,
                    relation.name
                ),
                None => format!("{}/{}", relation.kind, relation.name),
            };
            let fields = Value::Object(
                relation
                    .outputs
                    .iter()
                    .filter_map(|output| Some((output.name.as_deref()?, output)))
                    .map(|(name, output)| {
                        let entries = output
                            .values
                            .iter()
                            .filter_map(|value| {
                                value.leaf.as_deref().map(|leaf| (leaf, Ok(value.transform)))
                            })
                            .chain(output.rows.iter().map(|row| (&*row.leaf, Err(row.role))))
                            .collect();
                        (
                            Key::Str(PyStr::from(name)),
                            object(vec![("inputFields", input_fields(entries, physical))]),
                        )
                    })
                    .collect(),
            );
            let dataset = input_fields(
                relation
                    .rows
                    .iter()
                    .map(|row| (&*row.leaf, Err(row.role)))
                    .collect(),
                physical,
            );
            object(vec![
                (
                    "dataset",
                    object(vec![("namespace", text("pietto")), ("name", text(&name))]),
                ),
                (
                    "facets",
                    object(vec![(
                        "columnLineage",
                        object(vec![
                            (
                                "_producer",
                                text(&format!(
                                    "https://github.com/MianliWang/pietto/tree/v{version}"
                                )),
                            ),
                            (
                                "_schemaURL",
                                text(
                                    "https://openlineage.io/spec/facets/1-2-0/ColumnLineageDatasetFacet.json#/$defs/ColumnLineageDatasetFacet",
                                ),
                            ),
                            ("fields", fields),
                            ("dataset", dataset),
                        ]),
                    )]),
                ),
            ])
        })
        .collect();
    canonical(&Value::Array(facets))
}

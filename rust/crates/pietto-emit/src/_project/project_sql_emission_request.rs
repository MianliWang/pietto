//! Native only (Q15): `emit-sql --request`, a query over one model as a `pietto.request.v1`
//! document (docs/spec/request-v1.md). Its items become the text of a query in a module that no
//! file holds, the project is compiled with that module, and what the emission says about the
//! module is said about the document.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, SelectItem};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_core::_project::model::ProjectParseCheckResult;
use pietto_project_core::_project::module_graph::REQUEST_MODULE;
use pietto_semantic::semantic::inline_functions::_tree_nodes;
use pietto_semantic::semantic::window_stages::has_aggregate;
use pietto_syntax::parser_api::{
    _MAX_NON_EOF_TOKENS, _MAX_SOURCE_UTF8_BYTES, on_parse_stack, parse_source,
};
use pyvalue::hashlib::sha256_hexdigest;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::Hooks;
use pyvalue::{PyInt, PyStr};

use crate::_project::project_sql_emission::{EmissionOutcome, object};
use crate::_project::project_sql_emission_cli::{_EmissionContext, _Protected};
use crate::_project::project_sql_emission_contract::{
    InputError, MAX_INPUT_BYTES, canonical_bytes, read_json,
};

/// The `--request` that reads standard input.
pub(super) const STANDARD_INPUT: &str = "-";
const FORMAT: &str = "pietto.request.v1";
const NAMES: [&str; 3] = ["format", "module", "model"];
const LISTS: [&str; 5] = ["dimensions", "measures", "where", "having", "order_by"];
const LIMIT: &str = "limit";
/// What stands before an item of a block of the query.
const ITEM: &str = "        ";
/// The errors of malformed items after which no further item is read.
const MOST_ERRORS: usize = 100;

/// A request whose items are all well formed, and the query that it asks for.
pub struct Request {
    /// `--request`, as given.
    path: String,
    pub(super) module: String,
    pub(super) model: String,
    pub(super) dimension_count: usize,
    /// For directory publication, the opened request file (none for stdin) replaces
    /// the synthetic query in the list of files that must retain their identity.
    pub(super) directory_inputs: Option<_Protected>,
    byte_count: usize,
    pub(super) sha256: String,
    /// The module that holds the query.
    pub(super) text: String,
    /// The name of the query, which no item reads.
    pub(super) name: String,
    /// Where each line of `text` stands in the document.
    lines: Vec<Line>,
    document: Document,
    /// Whether it has `measures`, and where the first of them stands, or else of `dimensions`.
    has_measures: bool,
    first: usize,
}

/// The characters of the document; a place is the position of one.
struct Document {
    characters: Vec<char>,
    /// Where each line starts.
    starts: Vec<usize>,
}

/// A text of the document: its characters, where each stands and where the text ends.
struct Text {
    value: String,
    places: Vec<usize>,
}

/// Where a line of the query stands in the document: its `parts`, each from its first column, have
/// a place for every character, and what is written around them stands for all of `within`.
struct Line {
    within: (usize, usize),
    parts: Vec<(usize, Vec<usize>)>,
}

/// The members of a document, as written.
#[derive(Default)]
struct Members {
    texts: HashMap<String, Text>,
    lists: HashMap<String, (Vec<Text>, (usize, usize))>,
    limit: Option<Text>,
}

impl Request {
    /// The request that `data` holds, given as `path`.
    ///
    /// # Errors
    /// The outcome of an emission whose request is no such document or has a malformed item.
    pub(super) fn read(path: &str, data: &[u8]) -> Result<Self, Arc<EmissionOutcome>> {
        if data.len() as i64 > MAX_INPUT_BYTES {
            let message =
                format!("Request exceeds the maximum supported size of {MAX_INPUT_BYTES} bytes.");
            return Err(refused(path, message));
        }
        // What has a place in the document is refused there: a repeated member, a number that is none.
        let pairs = |items: Vec<(PyStr, Value)>| {
            let pairs = items.into_iter().map(|(key, value)| (Key::Str(key), value));
            Ok(Value::Object(pairs.collect()))
        };
        let mut hooks = Hooks {
            object_pairs_hook: Some(Box::new(pairs)),
            ..Hooks::default()
        };
        let value = read_json(data, "Request", "JSON request", &mut hooks)
            .map_err(|why| refused(path, why))?;
        let document = Document::new(&String::from_utf8_lossy(data));
        let members = document
            .members(&value)
            .map_err(|(why, place)| refused(path, document.message(&why, place)))?;
        on_parse_stack(|| Self::written(path, data, document, members))
    }

    fn written(
        path: &str,
        data: &[u8],
        document: Document,
        mut members: Members,
    ) -> Result<Self, Arc<EmissionOutcome>> {
        let whole = (0, document.characters.len());
        let refuse = |why: &str, text: &Text| {
            let place = text.places.first().copied().unwrap_or_default();
            refused(path, document.message(why, place))
        };
        let mut named = |name: &str| {
            (members.texts.remove(name))
                .ok_or_else(|| refused(path, format!("Request needs the member `{name}`.")))
        };
        let (format, module, model) = (named("format")?, named("module")?, named("model")?);
        if format.value != FORMAT {
            let why = format!("Request member `format` must be \"{FORMAT}\"");
            return Err(refuse(&why, &format));
        }
        if module.value.is_empty() || module.value.contains(['"', '\\', '\n', '\r']) {
            let why = "Request member `module` must be a module path, as an import writes it";
            return Err(refuse(why, &module));
        }
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if !model
            .value
            .starts_with(|c: char| word(c) && !c.is_ascii_digit())
            || !model.value.chars().all(word)
        {
            return Err(refuse("Request member `model` must be one name", &model));
        }
        let mut list = |name: &str| (members.lists.remove(name)).unwrap_or_default();
        let (dimensions, _) = list("dimensions");
        let (measures, _) = list("measures");
        if dimensions.is_empty() && measures.is_empty() {
            let why = "Request needs an item in `dimensions` or in `measures`.";
            return Err(refused(path, why.to_owned()));
        }
        let conditions = [("where", list("where")), ("having", list("having"))];
        let order_by = list("order_by");
        if let Some(test) = conditions[1].1.0.first()
            && (dimensions.is_empty() || measures.is_empty())
        {
            let why = "Request member `having` tests groups, which need an item in `dimensions` and \
                       one in `measures`";
            return Err(refuse(why, test));
        }
        let first = measures.first().or(dimensions.first());
        let first = first.map_or(0, |text| text.within().0);
        // Each item stands on a line of its own, which has one token at least and its end.
        let every = || {
            (dimensions.iter().chain(&measures).chain(&order_by.0))
                .chain(conditions.iter().flat_map(|(_, (items, _))| items))
        };
        let bytes: usize = every().map(|text| ITEM.len() + text.value.len() + 1).sum();
        let too_long = || {
            let why = format!(
                "Request asks for a query of more than {_MAX_SOURCE_UTF8_BYTES} bytes or \
                 {_MAX_NON_EOF_TOKENS} tokens."
            );
            Err(refused(path, why))
        };
        if bytes > _MAX_SOURCE_UTF8_BYTES || every().count() * 2 > _MAX_NON_EOF_TOKENS {
            return too_long();
        }

        let mut items = Items {
            path,
            document: &document,
            errors: Vec::new(),
        };
        let mut keys = Vec::with_capacity(dimensions.len());
        for (position, text) in dimensions.iter().enumerate() {
            let Some(item) = items.read(("dimensions", position), "select", text)? else {
                continue;
            };
            if item.name.is_none() && !item.reads_a_name {
                let why = format!(
                    "Request item `dimensions[{position}]` computes a value; name it, as in \
                     `name = year(o_orderdate)`"
                );
                return Err(refuse(&why, text));
            }
            keys.push(item.name);
        }
        let others = [("measures", "select", &measures)]
            .into_iter()
            .chain((conditions.iter()).map(|(clause, (texts, _))| (*clause, *clause, texts)))
            .chain([("order_by", "order by", &order_by.0)]);
        for (member, clause, texts) in others {
            for (position, text) in texts.iter().enumerate() {
                items.read((member, position), clause, text)?;
            }
        }
        if !items.errors.is_empty() {
            return Err(items.malformed());
        }

        let name = unread_name(every().chain([&model]).map(|text| text.value.as_str()));
        let mut query = Query::default();
        query.import(&module, &model);
        query.line(&format!("query {name}:"), whole);
        query.item("    from ", &model);
        for (text, _) in (dimensions.iter().zip(&keys)).filter(|(_, name)| name.is_some()) {
            query.item("    let ", text);
        }
        let dimensions: Vec<Text> = (dimensions.into_iter().zip(keys))
            .map(|(text, name)| match name {
                Some(end) => text.part(0, end),
                None => text,
            })
            .collect();
        let [conditions, groups] = conditions;
        query.block(conditions.0, &conditions.1.0, conditions.1.1);
        // A group without an aggregate is refused in a query: each row of values stands once.
        if measures.is_empty() {
            query.line("    select distinct:", whole);
        } else {
            query.block("group by", &dimensions, whole);
            query.line("    select:", whole);
        }
        for text in dimensions.iter().chain(&measures) {
            query.item(ITEM, text);
        }
        query.block(groups.0, &groups.1.0, groups.1.1);
        query.block("order by", &order_by.0, order_by.1);
        if let Some(limit) = &members.limit {
            query.item("    limit ", limit);
        }
        if query.text.len() > _MAX_SOURCE_UTF8_BYTES {
            return too_long();
        }
        Ok(Self {
            path: path.to_owned(),
            module: module.value,
            model: model.value,
            dimension_count: dimensions.len(),
            directory_inputs: None,
            byte_count: data.len(),
            sha256: sha256_hexdigest(data),
            text: query.text,
            name,
            lines: query.lines,
            has_measures: !measures.is_empty(),
            first,
            document,
        })
    }

    /// `context`, the project with the query, unless `measures` aggregates nothing, which gives a row for
    /// each row of the relation and with a GROUP BY is an error of the language, or `dimensions` alone
    /// aggregates.
    ///
    /// # Errors
    /// The refusal of the request, or that of the project.
    pub(super) fn aggregated(
        &self,
        context: Result<Arc<_EmissionContext>, Arc<EmissionOutcome>>,
    ) -> Result<Arc<_EmissionContext>, Arc<EmissionOutcome>> {
        let aggregates = match &context {
            Ok(context) => holds_an_aggregate(&context.ast, &context.parsed),
            Err(outcome) if groups_alone(outcome) => false,
            Err(_) => return context,
        };
        let why = match (self.has_measures, aggregates) {
            (true, false) => {
                "Request member `measures` holds no measure and no aggregate; what each row stands \
                 for is an item of `dimensions`"
            }
            (false, true) => {
                "Request member `dimensions` holds a measure or an aggregate, which is an item of \
                 `measures`"
            }
            _ => return context,
        };
        Err(refused(&self.path, self.document.message(why, self.first)))
    }

    /// Makes the emission document of the query one about the request (its owner, its own source
    /// record and each location), and gives its bytes.
    pub(super) fn document(&self, document: &mut Value) -> Vec<u8> {
        self.describe(document);
        let mut data = canonical_bytes(document);
        data.push(b'\n');
        data
    }

    pub(super) fn describe(&self, document: &mut Value) {
        let string = |text: &str| Value::Str(PyStr::from(text));
        for (key, value) in members_of(document) {
            // A project error keeps its own path.
            if !named(key, "cli_errors") {
                self.show(value);
            }
            // A dimension stands in several clauses, where one error is found each time.
            if named(key, "diagnostics")
                && let Value::Array(found) = value
            {
                let mut seen = HashSet::new();
                found.retain(|item| seen.insert(canonical_bytes(item)));
            }
            if !named(key, "request") {
                continue;
            }
            for (key, value) in members_of(value) {
                if named(key, "owner") {
                    let model = object(vec![
                        ("module", string(&self.module)),
                        ("name", string(&self.model)),
                    ]);
                    *value = object(vec![("request", string(&self.path)), ("model", model)]);
                } else if named(key, "sources")
                    && let Value::Array(sources) = value
                {
                    let own = |source: &&mut Value| holds(source, "module", REQUEST_MODULE);
                    for source in sources.iter_mut().filter(own) {
                        *source = object(vec![
                            ("request", string(&self.path)),
                            ("sha256", string(&self.sha256)),
                            ("byte_count", integer(self.byte_count)),
                        ]);
                    }
                }
            }
        }
    }

    /// Every path of the module in `value` as the request's, and each location with it.
    fn show(&self, value: &mut Value) {
        if let Value::Array(items) = value {
            items.iter_mut().for_each(|item| self.show(item));
            return;
        }
        let ours = holds(value, "path", REQUEST_MODULE);
        let members = members_of(value);
        if ours {
            let at = |name: &str| {
                (members.iter()).find(|(key, _)| named(key, name)).and_then(
                    |(_, value)| match value {
                        Value::Int(number) => number.repr().ok()?.parse::<usize>().ok(),
                        _ => None,
                    },
                )
            };
            let place = at("line").zip(at("column"));
            let place = place.map(|from| self.place(from, at("end_line").zip(at("end_column"))));
            for (key, value) in members.iter_mut() {
                let shown = match (place, key) {
                    (_, key) if named(key, "path") => Value::Str(PyStr::from(&self.path)),
                    (Some((from, _)), key) if named(key, "line") => integer(from.0),
                    (Some((from, _)), key) if named(key, "column") => integer(from.1),
                    (Some((_, Some(to))), key) if named(key, "end_line") => integer(to.0),
                    (Some((_, Some(to))), key) if named(key, "end_column") => integer(to.1),
                    _ => continue,
                };
                *value = shown;
            }
        }
        members.iter_mut().for_each(|(_, value)| self.show(value));
    }

    /// The line and column in the document of a range of the query. A range of several lines is
    /// all that they stand for: the members of a document have no fixed order.
    fn place(
        &self,
        (line, column): (usize, usize),
        end: Option<(usize, usize)>,
    ) -> ((usize, usize), Option<(usize, usize)>) {
        let last = end.map_or(line, |(line, _)| line);
        let lines = self
            .lines
            .get(line.saturating_sub(1)..last)
            .unwrap_or_default();
        let (from, to) = match lines {
            [line] => (
                line.place(column).unwrap_or(line.within.0),
                end.map(|(_, column)| line.place(column).unwrap_or(line.within.1)),
            ),
            lines => (
                lines.iter().map(|line| line.within.0).min().unwrap_or(0),
                lines.iter().map(|line| line.within.1).max(),
            ),
        };
        let to = to.map(|to| self.document.position(to.max(from)));
        (self.document.position(from), to)
    }
}

impl Document {
    fn new(text: &str) -> Self {
        let characters: Vec<char> = text.chars().collect();
        let after = |(at, c): (usize, &char)| (*c == '\n').then_some(at + 1);
        let starts = std::iter::once(0)
            .chain(characters.iter().enumerate().filter_map(after))
            .collect();
        Self { characters, starts }
    }

    /// The line and the column of a place, from 1.
    fn position(&self, place: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|start| *start <= place);
        let start = (line.checked_sub(1)).and_then(|line| self.starts.get(line));
        (line, place - start.copied().unwrap_or(0) + 1)
    }

    fn message(&self, why: &str, place: usize) -> String {
        let (line, column) = self.position(place);
        format!("{why} (line {line}, column {column}).")
    }

    /// The members of the document, whose value is `value`; what it may not hold, and where.
    fn members(&self, value: &Value) -> Result<Members, (String, usize)> {
        let mut members = Members::default();
        let mut seen = HashSet::new();
        let mut tokens = self.tokens().into_iter();
        let mut next = || tokens.next().unwrap_or_default();
        let start = next().0;
        let Value::Object(items) = value else {
            return Err(("Request must be a JSON object".to_owned(), start));
        };
        for (key, value) in items {
            let written = next();
            let Key::Str(key) = key else { continue };
            let key = key.as_str().unwrap_or_default();
            let wrong = |what: &str| (format!("Request member `{key}` must be {what}"), written.0);
            let text = |value: &PyStr, token: (usize, usize)| {
                let lone = format!(
                    "Request member `{key}` must not hold a lone surrogate escape (\\uD800-\\uDFFF)"
                );
                self.text(value, token).ok_or((lone, token.0))
            };
            if !seen.insert(key) {
                return Err((format!("Request repeats the member `{key}`"), written.0));
            }
            if NAMES.contains(&key) {
                let Value::Str(value) = value else {
                    return Err(wrong("a string"));
                };
                members.texts.insert(key.to_owned(), text(value, next())?);
            } else if LISTS.contains(&key) {
                let wrong = || wrong("a list of strings");
                let Value::Array(items) = value else {
                    return Err(wrong());
                };
                let (open, _) = next();
                let mut texts = Vec::with_capacity(items.len());
                for item in items {
                    let Value::Str(item) = item else {
                        return Err(wrong());
                    };
                    // A blank before an item is no indentation of the block that it stands in.
                    let item = text(item, next())?;
                    let blanks = item.value.chars().take_while(|c| *c == ' ').count();
                    let end = item.value.chars().count();
                    texts.push(item.part(blanks, end));
                }
                let (_, close) = next();
                members.lists.insert(key.to_owned(), (texts, (open, close)));
            } else if key == LIMIT {
                let (from, to) = next();
                match value {
                    Value::Null => {}
                    Value::Int(_) => {
                        members.limit = Some(Text {
                            value: self.characters[from..to].iter().collect(),
                            places: (from..=to).collect(),
                        });
                    }
                    _ => return Err(wrong("an integer or null")),
                }
            } else {
                let known: Vec<_> = NAMES
                    .iter()
                    .chain(&LISTS)
                    .chain([&LIMIT])
                    .copied()
                    .collect();
                let why = format!(
                    "Request has no member {}; its members are {}",
                    self.characters[written.0..written.1]
                        .iter()
                        .collect::<String>(),
                    known.join(", ")
                );
                return Err((why, written.0));
            }
        }
        Ok(members)
    }

    /// The strings, numbers, words and brackets of the document, which is valid JSON, each from
    /// its first character to past its last.
    fn tokens(&self) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(first) = self.characters.get(at) {
            let start = at;
            at += 1;
            match first {
                '"' => {
                    while let Some(c) = self.characters.get(at) {
                        at += if *c == '\\' { 2 } else { 1 };
                        if *c == '"' {
                            break;
                        }
                    }
                }
                '[' | ']' | '{' | '}' => {}
                ' ' | '\t' | '\n' | '\r' | ',' | ':' => continue,
                _ => {
                    let ends = |c: &char| " \t\n\r,:]}".contains(*c);
                    while self.characters.get(at).is_some_and(|c| !ends(c)) {
                        at += 1;
                    }
                }
            }
            found.push((start, at));
        }
        found
    }

    /// The string `value` that the token `start..end` writes; None where it is no text.
    fn text(&self, value: &PyStr, (start, end): (usize, usize)) -> Option<Text> {
        let value = value.as_str()?.to_owned();
        let mut places = Vec::new();
        let mut at = start + 1;
        // The last place is that of the closing quote.
        while at < end {
            places.push(at);
            at += match self.characters.get(at..).unwrap_or_default() {
                // The two escapes of a surrogate pair are one character.
                ['\\', 'u', 'd' | 'D', '8' | '9' | 'a' | 'b' | 'A' | 'B', ..] => 12,
                ['\\', 'u', ..] => 6,
                ['\\', ..] => 2,
                _ => 1,
            };
        }
        Some(Text { value, places })
    }
}

impl Text {
    /// The characters `start..end` of the text.
    fn part(self, start: usize, end: usize) -> Self {
        Self {
            value: self.value.chars().take(end).skip(start).collect(),
            places: self.places.get(start..=end).unwrap_or_default().to_vec(),
        }
    }

    fn within(&self) -> (usize, usize) {
        let ends = self.places.first().zip(self.places.last());
        ends.map_or((0, 0), |(first, last)| (*first, *last))
    }
}

impl Line {
    fn item(lead: &str, text: &Text) -> Self {
        Self {
            within: text.within(),
            parts: vec![(lead.len() + 1, text.places.clone())],
        }
    }

    /// The place of what stands at `column`, or just before it; None beside every part.
    fn place(&self, column: usize) -> Option<usize> {
        (self.parts.iter())
            .find_map(|(first, places)| places.get(column.checked_sub(*first)?))
            .copied()
    }
}

/// The text of the query, line by line.
#[derive(Default)]
struct Query {
    text: String,
    lines: Vec<Line>,
}

impl Query {
    /// A line that the document does not write; it stands for `within`.
    fn line(&mut self, text: &str, within: (usize, usize)) {
        let parts = Vec::new();
        self.push(text, Line { within, parts });
    }

    fn item(&mut self, lead: &str, text: &Text) {
        self.push(&format!("{lead}{}", text.value), Line::item(lead, text));
    }

    fn push(&mut self, text: &str, line: Line) {
        self.text += text;
        self.text.push('\n');
        self.lines.push(line);
    }

    fn block(&mut self, clause: &str, items: &[Text], within: (usize, usize)) {
        if !items.is_empty() {
            self.line(&format!("    {clause}:"), within);
        }
        for text in items {
            self.item(ITEM, text);
        }
    }

    fn import(&mut self, module: &Text, model: &Text) {
        let (start, end) = module.within();
        // The string with its quotes, which both write.
        let quoted = (std::iter::once(start.saturating_sub(1))
            .chain(module.places.iter().copied()))
        .chain([end + 1])
        .collect();
        let lead = "from ".len();
        let text = format!("from \"{}\" import model {}", module.value, model.value);
        let line = Line {
            within: model.within(),
            parts: vec![
                (lead + 1, quoted),
                (
                    text.chars().count() - model.value.len() + 1,
                    model.places.clone(),
                ),
            ],
        };
        self.push(&text, line);
    }
}

/// What one item writes.
struct Item {
    /// How many characters the `name` of `name = value` has, with which the item starts.
    name: Option<usize>,
    /// Whether the item is one name, with or without dots.
    reads_a_name: bool,
}

/// The items of a request, each read alone, so that none can end another one or go on in it.
struct Items<'a> {
    path: &'a str,
    document: &'a Document,
    /// The errors of their syntax, at their places in the document.
    errors: Vec<Arc<Diagnostic>>,
}

impl Items<'_> {
    /// The one item of `clause` that `text`, the member `label` of the request, writes; None where
    /// its syntax has errors.
    fn read(
        &mut self,
        (member, position): (&str, usize),
        clause: &str,
        text: &Text,
    ) -> Result<Option<Item>, Arc<EmissionOutcome>> {
        let refuse = |why: &str| {
            let why = format!("Request item `{member}[{position}]` {why}");
            refused(self.path, self.document.message(&why, text.within().0))
        };
        if text.value.trim().is_empty() {
            return Err(refuse("is empty"));
        }
        if text.value.contains(['\n', '\r']) {
            return Err(refuse("must be written on one line"));
        }
        let (before, after) = match clause {
            "select" => ("    select:\n", ""),
            "where" => ("    where:\n", "    select:\n        q\n"),
            "having" => ("    select:\n        q\n    having:\n", ""),
            _ => ("    select:\n        q\n    order by:\n", ""),
        };
        let before = format!("query q:\n    from q\n{before}");
        let result = parse_source(&format!("{before}{ITEM}{}\n{after}", text.value), None);
        let own = before.lines().count() + 1;
        let line = Line::item(ITEM, text);
        let known = self.errors.len();
        let errors = (result.diagnostics.iter()).filter(|error| error.severity == Severity::Error);
        self.errors.extend(errors.map(|error| {
            // An error behind the item, such as an end that it lacks, stands at its end.
            let place = |row: i64, column: i64| {
                (usize::try_from(row) == Ok(own))
                    .then(|| line.place(usize::try_from(column).ok()?))
                    .flatten()
                    .unwrap_or(line.within.1)
            };
            let number = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
            let location = &error.location;
            let from = place(location.line, location.column);
            let end = (location.end_line.zip(location.end_column))
                .map(|(row, column)| self.document.position(place(row, column).max(from)));
            let (row, column) = self.document.position(from);
            Arc::new(Diagnostic {
                location: Arc::new(SourceLocation {
                    path: Some(PyStr::from(self.path)),
                    line: number(row),
                    column: number(column),
                    end_line: end.map(|(row, _)| number(row)),
                    end_column: end.map(|(_, column)| number(column)),
                }),
                ..(**error).clone()
            })
        }));
        if self.errors.len() >= MOST_ERRORS {
            return Err(self.malformed());
        }
        if self.errors.len() > known {
            return Ok(None);
        }
        let nodes = &result.nodes;
        let query = result
            .ast
            .and_then(|script| match nodes.get(script).definitions[..] {
                [Definition::QueryDef(query)] => Some(nodes.get(query)),
                _ => None,
            });
        let ordered = query.and_then(|query| query.order_by_clause);
        let ordered = ordered.map_or(1, |clause| nodes.get(clause).items.len());
        let selected = query.map_or(&[][..], |query| &query.select_items);
        let ([item], 1) = (selected, ordered) else {
            return Err(refuse(
                "must be one item; write each as a string of its own",
            ));
        };
        let item = nodes.get(*item);
        Ok(Some(Item {
            name: item.alias.as_ref().map(|name| name.chars().count()),
            reads_a_name: matches!(item.expression, Expr::NameExpr(_) | Expr::DottedNameExpr(_)),
        }))
    }

    /// The refusal of the malformed items.
    fn malformed(&self) -> Arc<EmissionOutcome> {
        let errors = self.errors.clone();
        Arc::new(EmissionOutcome::failure(
            "BLOCKED",
            errors,
            vec![],
            vec![],
            None,
        ))
    }
}

/// Whether the project is refused only for the groups of the request, which have no aggregate.
fn groups_alone(outcome: &EmissionOutcome) -> bool {
    let mut errors = (outcome.diagnostics.iter())
        .filter(|item| item.severity == Severity::Error)
        .peekable();
    errors.peek().is_some()
        && errors.all(|error| {
            error.code == "PIE-S2320"
                && (error.location.path.as_ref()).is_some_and(|path| *path == REQUEST_MODULE)
        })
}

/// Whether the query of the request in `parsed`, or one that the compiler wrote for it, aggregates.
fn holds_an_aggregate(ast: &Ast, parsed: &ProjectParseCheckResult) -> bool {
    (parsed.parsed_inputs.iter())
        .filter(|input| input.path == REQUEST_MODULE)
        .flat_map(|input| _tree_nodes(ast, input.script.raw()))
        .any(|node| ast.cast::<SelectItem>(node).is_some() && has_aggregate(ast, node))
}

/// A name for the query that none of `texts` holds.
fn unread_name<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    const NAME: &str = "request";
    let tail = |text: &str, at: usize| {
        let after = text.get(at + NAME.len()..).unwrap_or_default();
        after.chars().take_while(|c| *c == '_').count() + 1
    };
    let longest = texts
        .flat_map(|text| text.match_indices(NAME).map(move |(at, _)| tail(text, at)))
        .max();
    format!("{NAME}{}", "_".repeat(longest.unwrap_or(0)))
}

/// The refusal of the request `path`.
pub(super) fn refused(path: &str, message: String) -> Arc<EmissionOutcome> {
    let error = InputError {
        kind: "request_input".to_owned(),
        message: PyStr::from(message),
        path: Some(PyStr::from(path)),
    };
    let errors = vec![Arc::new(error)];
    Arc::new(EmissionOutcome::failure(
        "INPUT_REJECTED",
        vec![],
        vec![],
        errors,
        None,
    ))
}

fn members_of(value: &mut Value) -> &mut [(Key, Value)] {
    match value {
        Value::Object(members) => members,
        _ => &mut [],
    }
}

fn named(key: &Key, name: &str) -> bool {
    matches!(key, Key::Str(key) if *key == name)
}

/// Whether the member `name` of `value` is the string `text`.
fn holds(value: &Value, name: &str, text: &str) -> bool {
    let is = |value: &Value| matches!(value, Value::Str(value) if *value == text);
    matches!(value, Value::Object(members)
        if members.iter().any(|(key, value)| named(key, name) && is(value)))
}

fn integer(value: usize) -> Value {
    Value::Int(PyInt::from(i64::try_from(value).unwrap_or(i64::MAX)))
}

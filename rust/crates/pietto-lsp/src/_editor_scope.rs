//! The names that a place of an open buffer can read, for completion. The buffer is read as words
//! and indentation, since the statement that is being typed does not parse; what each name is, and
//! the columns behind it, are those of the last analysis that succeeded ([`EditorScope`]).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_project::_editor_models::{EditorMember, EditorMemberKind};
use pietto_project::_editor_names::{
    CLASS, CONSTANT, ENUM, EditorName, EditorRelation, EditorScope, FIELD, FUNCTION, STRUCT, VARIABLE,
};
use pietto_semantic::semantic::aggregates::{GROUP_TEST_AGGREGATE_NAMES, SEMANTIC_AGGREGATE_NAMES};
use pietto_semantic::semantic::function_table::FUNCTIONS;
use pietto_semantic::semantic::model::EffectiveNullability;

use crate::_editor_completion::_token_at;

pub mod behind;
pub(crate) mod signature;

const ENUM_MEMBER: i64 = pietto_project::_editor_names::ENUM_MEMBER;

/// A name to offer: its label, its `CompletionItemKind` and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub label: String,
    pub kind: i64,
    pub detail: String,
}

/// What is known of the buffer's module.
pub struct Known<'a> {
    pub scope: &'a EditorScope,
    /// The scope of the module that an import path names.
    pub module: &'a dyn Fn(&str) -> Option<Arc<EditorScope>>,
    /// The text that the analysis read.
    pub text: &'a [char],
}

/// What a list holds after the names that its place can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    /// The vocabulary and the words of the buffer.
    All,
    /// The words of the buffer.
    Words,
    Nothing,
}

/// A word, or a sign of one character. Comments and strings are none, but for the string of an
/// import path.
#[derive(Clone, Debug)]
struct Token {
    start: usize,
    end: usize,
    text: String,
    word: bool,
}

/// The tokens of one statement line; a line inside parentheses continues the one before it.
#[derive(Clone, Debug)]
struct Line {
    indent: usize,
    start: usize,
    tokens: Vec<Token>,
}

impl Line {
    fn word(&self, index: usize) -> &str {
        self.tokens.get(index).map_or("", |token| token.text.as_str())
    }

    /// Whether the line opens a block or a body of its own: `query NAME...:` or `let NAME:`.
    fn relation(&self) -> bool {
        match self.word(0) {
            "table" | "query" | "check" | "model" => self.indent == 0 && self.word(1) != ":",
            "let" => self.word(2) == ":",
            _ => false,
        }
    }

    /// The place of the word `join` of a JOIN.
    fn join(&self) -> Option<usize> {
        self.tokens.iter().take(4).position(|token| token.text == "join")
    }

    /// Whether its parentheses are not closed.
    fn open(&self) -> bool {
        let count = |sign: &str| self.tokens.iter().filter(|token| token.text == sign).count();
        count("(") > count(")") || count("[") > count("]")
    }
}

/// The words that start a declaration: none continues an unclosed parenthesis.
const DECLARES: &[&str] = &[
    "from",
    "export",
    "type",
    "enum",
    "shape",
    "constraint",
    "derive",
    "def",
    "source",
    "table",
    "query",
    "check",
    "change",
    "relationship",
    "model",
];

fn lines(text: &[char]) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    // An open buffer can hold a byte order mark before its first line.
    let mark = usize::from(text.first() == Some(&'\u{feff}'));
    let (mut start, mut depth, mut at) = (mark, 0_usize, mark);
    let mut fresh = true;
    while at < text.len() {
        let c = text[at];
        if matches!(c, '\r' | '\n') {
            at += 1;
            start = at;
            fresh = true;
            continue;
        }
        if matches!(c, ' ' | '\t') {
            at += 1;
            continue;
        }
        let (end, word) = _token_at(text, at).unwrap_or((at + 1, false));
        let written: String = text.get(at..end).unwrap_or_default().iter().collect();
        let token = Token { start: at, end, text: written, word };
        if c != '#' {
            let declares = fresh && at == start && DECLARES.contains(&token.text.as_str());
            if declares {
                depth = 0;
            }
            // A closing delimiter at the start of a physical line still belongs
            // to the call or declaration that opened it.
            let continued = !fresh || depth != 0;
            match token.text.as_str() {
                "(" | "[" => depth += 1,
                ")" | "]" => depth = depth.saturating_sub(1),
                _ => {}
            }
            match lines.last_mut().filter(|_| continued) {
                Some(line) => line.tokens.push(token),
                None => lines.push(Line { indent: at - start, start, tokens: vec![token] }),
            }
            fresh = false;
        }
        at = end;
    }
    lines
}

/// A relation that a body reads: the name of its rows, its columns, and whether a JOIN can leave
/// them out.
#[derive(Clone)]
struct Input {
    name: String,
    relation: Arc<EditorRelation>,
    optional: bool,
    /// Whether a path leads to several of them from one row.
    many: bool,
    /// What the rows have of the relation's model: those of an `any(...)` have fields alone.
    reads: Reads,
    /// Whether the body captures the row, whose names it reads behind the row's alone.
    captured: bool,
}

impl Input {
    fn of(name: &str, relation: Arc<EditorRelation>, optional: bool) -> Self {
        Self { name: name.to_owned(), relation, optional, many: false, reads: Reads::All, captured: false }
    }

    /// Rows that have fields alone.
    fn bare(name: &str, relation: Arc<EditorRelation>) -> Self {
        Self { reads: Reads::Fields, ..Self::of(name, relation, false) }
    }
}

/// The members of a model that a place can read, beside its paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reads {
    /// Fields and rows alone: the condition of a JOIN or of a path.
    Fields,
    /// What a row of an `any(...)` can come from.
    Paths,
    Dimensions,
    /// Measures too: what a query shows of a group, and an item of a model.
    All,
}

struct Reader<'a> {
    lines: &'a [Line],
    known: &'a Known<'a>,
    /// What the buffer's import lines name, where the last good analysis does not know it.
    imported: BTreeMap<(i64, String), Arc<EditorName>>,
    /// The lines of the last good text.
    earlier: OnceCell<Vec<Line>>,
}

/// Whether `offset` stands in a comment or a string.
fn silent(text: &[char], offset: usize) -> bool {
    let line = text.get(..offset).unwrap_or_default().iter().rposition(|c| matches!(c, '\r' | '\n'));
    let mut at = line.map_or(0, |end| end + 1);
    while at < offset {
        let end = _token_at(text, at).map_or(at + 1, |(end, _)| end);
        match text.get(at) {
            Some('#') => return true,
            Some(quote @ ('"' | '\'')) if offset <= end => {
                // A string that nothing closes goes on behind its last character.
                let closed = [text.get(at..end).unwrap_or_default(), &[*quote]].concat();
                return offset < end || _token_at(&closed, 0).is_some_and(|(past, _)| past > end - at);
            }
            _ => at = end,
        }
    }
    false
}

/// The names that the place `offset` of `text` can read, the nearest first, or none where nothing
/// is `known`; and what the place can hold beside them.
pub fn offers(text: &[char], offset: usize, known: Option<&Known<'_>>) -> (Vec<Offer>, Rest) {
    if silent(text, offset) {
        return (Vec::new(), Rest::Nothing);
    }
    let lines = lines(text);
    let imported = known.map_or_else(BTreeMap::new, |known| imported(&lines, known));
    let reader = known.map(|known| Reader { lines: &lines, known, imported, earlier: OnceCell::new() });
    let line = lines.partition_point(|line| line.tokens.first().is_some_and(|token| token.start < offset));
    let Some(current) = line.checked_sub(1).and_then(|index| Some((index, lines.get(index)?))) else {
        return (reader.map(|reader| reader.module(|_| true)).unwrap_or_default(), Rest::All);
    };
    let (index, held) = current;
    // The tokens before the word that is being typed.
    let before: Vec<&Token> = held.tokens.iter().filter(|token| token.end < offset || !token.word).collect();
    let before: Vec<&Token> = before.into_iter().filter(|token| token.end <= offset).collect();
    let past = held.tokens.last().is_none_or(|token| token.end < offset);
    let fresh = past && text.get(held.start..offset).is_some_and(|text| text.contains(&'\n')) && !held.open();
    if !fresh
        && let [before @ .., dot] = before.as_slice()
        && dot.text == "."
    {
        // `orders.customer.`: an input and the paths behind it. `orders.amount.` and `1.` lead nowhere.
        let words = before.iter().rev().enumerate();
        let words = words.take_while(|(at, token)| if at % 2 == 0 { token.word } else { token.text == "." });
        let from = before.len() - words.count();
        let owners: Vec<&str> =
            before.get(from..).unwrap_or_default().iter().step_by(2).map(|token| token.text.as_str()).collect();
        let whole = owners.len() * 2 == before.len() - from + 1;
        return match &reader {
            _ if owners.is_empty() || !whole => (Vec::new(), Rest::Nothing),
            Some(reader) => (reader.after_dot(index, before.get(..from).unwrap_or_default(), &owners), Rest::Nothing),
            None if owners.len() == 1 => (Vec::new(), Rest::Words),
            None => (Vec::new(), Rest::Nothing),
        };
    }
    let Some(reader) = reader else { return (Vec::new(), Rest::All) };
    if !fresh
        && let [from, _, import, ..] = before.as_slice()
        && from.text == "from"
        && import.text == "import"
    {
        return reader.import(&before).map_or((Vec::new(), Rest::All), |found| (found, Rest::Nothing));
    }
    let typed = text.get(..offset).unwrap_or_default();
    let line_start = typed.iter().rposition(|c| matches!(c, '\r' | '\n')).map_or(0, |at| at + 1);
    let found = if fresh {
        reader.here((index + 1, offset - line_start), None, &[])
    } else {
        reader.here((index, held.indent), Some(held), &before)
    };
    (found, Rest::All)
}

/// What the module of `scope` exports as `kind` `name`: a shape, a `def` and a relation can share one.
fn exported<'a>(scope: &'a EditorScope, kind: &str, name: &str) -> Option<&'a Arc<EditorName>> {
    let kind = match kind {
        "type" | "shape" => CLASS,
        "enum" => ENUM,
        "constant" => CONSTANT,
        "def" | "relationship" => FUNCTION,
        _ => STRUCT,
    };
    scope.names.iter().find(|declared| declared.kind == kind && declared.name == name)
}

/// The kind, the name and the local name of each item of an import line.
fn imports(line: &Line) -> Vec<(&str, &str, &str)> {
    let item = |at: usize| {
        let named = line.tokens.get(at).filter(|token| token.word && line.word(at - 1) != "as")?;
        let kind = line.tokens.get(at - 1).filter(|kind| kind.word && kind.text != "import")?;
        let local = if line.word(at + 1) == "as" { line.word(at + 2) } else { &named.text };
        (named.text != "as").then_some((kind.text.as_str(), named.text.as_str(), local))
    };
    (4..line.tokens.len()).filter_map(item).collect()
}

/// The names that the buffer's imports bring in, by their kinds and local names.
fn imported(lines: &[Line], known: &Known<'_>) -> BTreeMap<(i64, String), Arc<EditorName>> {
    let mut found = BTreeMap::new();
    for line in lines.iter().filter(|line| line.word(0) == "from" && line.word(2) == "import") {
        let Some(scope) = path(line.word(1)).and_then(known.module) else { continue };
        for (kind, declared, local) in imports(line) {
            if !scope.exports.iter().any(|(exported, name)| *exported == kind && *name == declared) {
                continue;
            }
            let Some(name) = exported(&scope, kind, declared) else { continue };
            let mut name = Arc::clone(name);
            // Only a model brings the members of its relation.
            if kind != "model"
                && let Some(relation) = name.relation.as_ref().filter(|relation| relation.model.is_some())
            {
                let relation = EditorRelation { model: None, ..EditorRelation::clone(relation) };
                Arc::make_mut(&mut name).relation = Some(Arc::new(relation));
            }
            found.insert((name.kind, local.to_owned()), name);
        }
    }
    found
}

/// The names of the outputs that a line of a `select` writes.
fn selected(line: &Line) -> Vec<&str> {
    let words = line.tokens.iter().skip_while(|token| matches!(token.text.as_str(), "select" | "distinct" | ":"));
    let words: Vec<&str> = words.map(|token| token.text.as_str()).collect();
    let mut depth = 0;
    let items = words.split(|word| {
        match *word {
            "(" | "[" => depth += 1,
            ")" | "]" => depth -= 1,
            _ => {}
        }
        depth == 0 && *word == ","
    });
    let name = |item: &[_]| match *item {
        [name, "=", value, ..] if value != "=" => Some(name),
        // A field or a member, also behind the steps of a path.
        [.., name] if item.len() % 2 == 1 && item.iter().skip(1).step_by(2).all(|dot| *dot == ".") => Some(name),
        _ => None,
    };
    items.filter_map(name).collect()
}

/// The word that starts the clause of the body under `header` which holds the place at the line
/// `index`, which `indent` spaces start. `line` is what the place's line holds.
fn clause<'a>(
    lines: &'a [Line],
    header: usize,
    (index, indent): (usize, usize),
    line: Option<&'a Line>,
) -> Option<&'a str> {
    let first = lines.get(header + 1)?;
    let above = lines.get(header + 1..index).unwrap_or_default();
    let clause = |line: &&Line| line.indent == first.indent;
    let held = if indent == first.indent { line } else { above.iter().rev().find(clause) };
    held.map(|line| line.word(0))
}

/// Whether that clause can read the outputs of the body's `select`.
fn reads_outputs(lines: &[Line], header: usize, place: (usize, usize), line: Option<&Line>) -> bool {
    let clause = clause(lines, header, place, line).filter(|_| lines[header].word(0) != "model");
    matches!(clause, Some("having" | "qualify" | "order" | "ensure"))
}

/// Whether `before`, the first tokens of `line`, ends in the argument of an aggregate, which takes no
/// measure.
fn aggregates(before: &[&Token], line: Option<&Line>) -> bool {
    let mut closed = 0;
    let mut opened = before.iter().enumerate().rev().filter(|(_, token)| {
        match token.text.as_str() {
            ")" => closed += 1,
            "(" if closed > 0 => closed -= 1,
            sign => return sign == "(",
        }
        false
    });
    opened.any(|(at, _)| {
        let name = at.checked_sub(1).and_then(|at| before.get(at)).map_or("", |name| name.text.as_str());
        // `max(a, b)` is the larger of two values of one row, or of two measures.
        let values = matches!(name, "max" | "min") && line.is_some_and(|line| holds_comma(line, at));
        !values && (SEMANTIC_AGGREGATE_NAMES.contains(&name) || GROUP_TEST_AGGREGATE_NAMES.contains(&name))
    })
}

/// Whether a comma stands between the parenthesis of `line` that opens at `at` and its end, in none
/// that opens there.
fn holds_comma(line: &Line, at: usize) -> bool {
    let mut depth = 0;
    let signs = line.tokens.iter().skip(at).map(|token| {
        depth += i32::from(matches!(token.text.as_str(), "(" | "["));
        depth -= i32::from(matches!(token.text.as_str(), ")" | "]"));
        (depth, token.text.as_str())
    });
    signs.take_while(|(depth, _)| *depth > 0).any(|(depth, sign)| depth == 1 && sign == ",")
}

/// Whether `before` ends in the keys of a `total(..., by ...)`.
fn names_keys(before: &[&Token]) -> bool {
    let by = before.windows(2).rposition(|pair| pair[0].text == "," && pair[1].text == "by");
    by.is_some_and(|by| before.iter().skip(by).all(|token| token.text != ")"))
}

/// Whether `before` ends in `for ROW in`.
fn follows_for(before: &[&Token]) -> bool {
    matches!(before, [.., row, _, last] if row.text == "for" && last.text == "in")
}

/// The members of models that the place at the line `index`, which `indent` spaces start, of the body
/// under `header` can read. `line` is what the place's line holds, and `before` the tokens before it.
fn reads_members(
    lines: &[Line],
    header: Option<usize>,
    place: (usize, usize),
    line: Option<&Line>,
    before: &[&Token],
) -> Reads {
    let header = header.filter(|header| lines.len() > header + 1);
    let Some((header, opened)) = header.and_then(|header| Some((header, lines.get(header)?))) else {
        return Reads::Fields;
    };
    let after = |word: &str| before.iter().any(|token| token.text == word);
    let most = if aggregates(before, line) || names_keys(before) { Reads::Dimensions } else { Reads::All };
    if follows_for(before) {
        return Reads::Paths;
    }
    if opened.word(0) == "model" {
        return if after("on") { Reads::Fields } else { most };
    }
    if line.is_some_and(|line| line.join().is_some()) && after("on") {
        return Reads::Fields;
    }
    match clause(lines, header, place, line) {
        Some("select" | "having") => most,
        _ => Reads::Dimensions,
    }
}

/// Whether that place can read a field of many rows behind a path: in an aggregate of a query, and
/// where the query groups its rows, which can be by the field.
fn reads_many(
    lines: &[Line],
    header: Option<usize>,
    place: (usize, usize),
    line: Option<&Line>,
    before: &[&Token],
) -> bool {
    let Some((header, opened)) = header.and_then(|header| Some((header, lines.get(header)?))) else { return false };
    let grouped = || body(lines, header).iter().any(|line| line.word(0) == "group" && line.word(1) == "by");
    opened.word(0) != "model"
        && clause(lines, header, place, line) != Some("where")
        && (aggregates(before, line) || grouped())
}

/// The outputs that the `select` of the body under `header` writes above the line `until`, each with
/// its line. A set operation and `values` write no `select`.
fn written(lines: &[Line], header: usize, until: usize) -> Option<Vec<(usize, &str)>> {
    let indent = lines.get(header + 1)?.indent;
    let above = lines.get(..until)?;
    let is = |line: &Line| line.indent == indent && line.word(0) == "select";
    let select = (header + 1..until).find(|at| above.get(*at).is_some_and(is))?;
    let under = above.iter().enumerate().skip(select + 1).take_while(|(_, line)| line.indent > indent);
    let least = under.clone().map(|(_, line)| line.indent).min();
    let items = under.filter(|(_, line)| Some(line.indent) == least);
    let all = above.iter().enumerate().skip(select).take(1).chain(items);
    Some(all.flat_map(|(at, line)| selected(line).into_iter().map(move |name| (at, name))).collect())
}

/// The path that a string token writes.
fn path(written: &str) -> Option<&str> {
    let inner = written.strip_prefix(['"', '\''])?;
    Some(inner.strip_suffix(['"', '\'']).unwrap_or(inner))
}

fn offer(name: &EditorName, label: &str) -> Offer {
    Offer { label: label.to_owned(), kind: name.kind, detail: name.detail.clone() }
}

/// The headers of the bodies that hold the line at `index`, whose indentation is `indent`, the
/// innermost first.
fn bodies(lines: &[Line], index: usize, mut indent: usize) -> Vec<usize> {
    let mut found = Vec::new();
    for at in (0..index.min(lines.len())).rev() {
        let line = &lines[at];
        if line.indent < indent {
            indent = line.indent;
            if line.relation() {
                found.push(at);
            }
            if indent == 0 {
                break;
            }
        }
    }
    found
}

/// The statement lines of the body under the header at `header`, without those of a relation
/// `let` in it.
fn body(lines: &[Line], header: usize) -> Vec<&Line> {
    let Some(opened) = lines.get(header) else { return Vec::new() };
    let mut found = Vec::new();
    let mut inner = None;
    for line in lines.iter().skip(header + 1).take_while(|line| line.indent > opened.indent) {
        if inner.is_some_and(|indent| line.indent > indent) {
            continue;
        }
        inner = line.relation().then_some(line.indent);
        found.push(line);
    }
    found
}

impl Reader<'_> {
    /// The module's own and imported names that `admits` takes.
    fn module(&self, admits: impl Fn(&EditorName) -> bool) -> Vec<Offer> {
        let known = self.known.scope.names.iter().map(|name| (name.name.as_str(), name));
        let imported = self.imported.iter().map(|((_, local), name)| (local.as_str(), name));
        let mut names: BTreeMap<&str, &EditorName> = BTreeMap::new();
        for (local, name) in known.chain(imported).filter(|(_, name)| admits(name)) {
            names.entry(local).or_insert(name);
        }
        names.into_iter().map(|(local, name)| offer(name, local)).collect()
    }

    /// `from "module" import ...`: what the module exports.
    fn import(&self, before: &[&Token]) -> Option<Vec<Offer>> {
        let [_, written, _, rest @ ..] = before else { return None };
        let scope = path(&written.text).and_then(self.known.module)?;
        let kind = rest.last().filter(|token| token.word).map(|token| token.text.as_str());
        // After a kind stands its name, and after a name nothing that can be known.
        let named = |kind: &str| scope.exports.iter().any(|(exported, _)| *exported == kind);
        if kind.is_some_and(|kind| !named(kind)) {
            return None;
        }
        let offers = scope.exports.iter().filter_map(|(exported, name)| {
            let declared = self::exported(&scope, exported, name)?;
            match kind {
                Some(kind) => (*exported == kind).then(|| offer(declared, name)),
                None => Some(offer(declared, &format!("{exported} {name}"))),
            }
        });
        Some(offers.collect())
    }

    /// The top-level declaration that holds the line at `index`, by its header.
    fn declaration(&self, index: usize) -> Option<&Line> {
        self.lines.get(..index.min(self.lines.len()))?.iter().rev().find(|line| line.indent == 0)
    }

    /// The relation `name` where the declaration `owner` reads it.
    fn relation(&self, owner: Option<&Line>, name: &str) -> Option<Arc<EditorRelation>> {
        let locals = owner.and_then(|owner| self.known.scope.locals.get(owner.word(1)));
        let local = locals.into_iter().flatten().find(|local| local.kind == STRUCT && local.name == name);
        local.map_or_else(|| self.columns(STRUCT, name), |local| local.relation.clone())
    }

    /// The columns of the relation or shape `name`: a shape can have the name of a relation, and so
    /// can a relationship and a `def`.
    fn columns(&self, kind: i64, name: &str) -> Option<Arc<EditorRelation>> {
        self.declared(kind, name)?.relation.clone()
    }

    fn declared(&self, kind: i64, name: &str) -> Option<&Arc<EditorName>> {
        let declared = self.known.scope.names.iter().find(|declared| declared.kind == kind && declared.name == name);
        declared.or_else(|| self.imported.get(&(kind, name.to_owned())))
    }

    /// The relation that a body with these `let`s calls `name`: a `let` of a value can have the name
    /// of a relation, and hides none.
    fn read(&self, owner: Option<&Line>, named: &HashMap<&str, &str>, name: &str) -> Option<Arc<EditorRelation>> {
        let let_of = named.get(name).and_then(|relation| self.relation(owner, relation));
        let_of.or_else(|| self.relation(owner, name))
    }

    /// The relation behind each name that a `let NAME = RELATION` of the body under `header` gives.
    fn named(&self, header: usize) -> HashMap<&str, &str> {
        let mut named: HashMap<&str, &str> = HashMap::new();
        for line in body(self.lines, header) {
            if line.word(0) == "let" && line.word(2) == "=" && line.tokens.len() == 4 {
                let relation = line.word(3);
                named.insert(line.word(1), named.get(relation).copied().unwrap_or(relation));
            }
        }
        named
    }

    /// What the body under the header at `header` reads, in order. A body around it is read once,
    /// for the rows that it captures.
    fn inputs(&self, header: usize) -> Vec<Input> {
        let mut around = bodies(self.lines, header, self.lines.get(header).map_or(0, |line| line.indent));
        around.reverse();
        around.push(header);
        around.into_iter().fold(Vec::new(), |outer, header| self.reads(header, &outer))
    }

    /// What the body under the header at `header`, which can capture rows of `outer`, reads.
    fn reads(&self, header: usize, outer: &[Input]) -> Vec<Input> {
        let owner = self.declaration(header + 1);
        let mut earlier = None;
        let mut inputs: Vec<Input> = Vec::new();
        let named = self.named(header);
        if let Some(model) = owner.filter(|owner| owner.word(0) == "model") {
            let relation = self.columns(STRUCT, model.word(1));
            return relation.map(|relation| Input::of(model.word(1), relation, false)).into_iter().collect();
        }
        // The rows of a list or of a function, by the name that they have here.
        let mut unnested: HashMap<&str, Arc<EditorRelation>> = HashMap::new();
        for line in body(self.lines, header) {
            let words: Vec<&str> = line.tokens.iter().map(|token| token.text.as_str()).collect();
            match words.as_slice() {
                ["let", _, "=", _] => {}
                ["capture", name, ..] => {
                    let row = outer.iter().find(|input| input.name == *name).cloned();
                    inputs.extend(row.map(|row| Input { captured: true, ..row }));
                }
                ["let", name, "=", "unnest", "(", row, ".", field, ")"] => {
                    let list = inputs.iter().find(|input| input.name == *row);
                    let list = list.and_then(|list| list.relation.columns.iter().find(|column| column.name == *field));
                    let columns = list.map(|list| list.elements.clone()).unwrap_or_default();
                    let title = format!("list {field}");
                    unnested.insert(name, Arc::new(EditorRelation { title, columns, model: None }));
                }
                ["from", function, "(", .., "as", name] => {
                    let title = (*function).to_owned();
                    let relation = Arc::new(EditorRelation { title, columns: Vec::new(), model: None });
                    inputs.push(Input::of(name, relation, false));
                }
                ["from", rest @ ..] => {
                    let name = rest.first().copied().unwrap_or_default();
                    let relation = self.read(owner, &named, name);
                    let own = named.contains_key(name).then_some(name);
                    let found = relation.map(|relation| Input::of(name, relation, false));
                    let stood = || self.stood(header, &mut earlier, &inputs, own);
                    inputs.extend(found.or_else(stood));
                }
                _ => {
                    let Some(join) = line.join() else { continue };
                    let name = words.get(join + 1).copied().unwrap_or_default();
                    let own = (words.get(join + 2) == Some(&"as")).then(|| words.get(join + 3)).flatten();
                    let kind = |kind: &str| words.get(..join).is_some_and(|words| words.contains(&kind));
                    if kind("right") || kind("full") {
                        inputs.iter_mut().for_each(|input| input.optional = true);
                    }
                    let optional = kind("left") || kind("full");
                    let known = || self.read(owner, &named, name);
                    let relation = unnested.get(name).cloned().or_else(known);
                    let own = own.copied().or(named.contains_key(name).then_some(name));
                    let found = relation.map(|relation| Input::of(own.unwrap_or(name), relation, optional));
                    let stood = || Some(Input { optional, ..self.stood(header, &mut earlier, &inputs, own)? });
                    inputs.extend(found.or_else(stood));
                }
            }
        }
        inputs
    }

    /// The input of the last good text that stood where the body under `header` reads a relation
    /// that nobody knows, as one whose name is being typed: the next one after `inputs`. Its rows
    /// have the name `own` where the buffer gives them one.
    fn stood(
        &self,
        header: usize,
        earlier: &mut Option<Vec<Input>>,
        inputs: &[Input],
        own: Option<&str>,
    ) -> Option<Input> {
        let stood = earlier.get_or_insert_with(|| self.earlier(header)).get(inputs.len())?;
        let name = own.unwrap_or(&stood.name).to_owned();
        (!inputs.iter().any(|input| input.name == name)).then(|| Input { name, ..stood.clone() })
    }

    /// What the body under the header at `header` read in the last good text.
    fn earlier(&self, header: usize) -> Vec<Input> {
        let lines = self.earlier.get_or_init(|| lines(self.known.text));
        let earlier = OnceCell::from(Vec::new());
        let reader = Reader { lines, known: self.known, imported: BTreeMap::new(), earlier };
        let names = |lines: &[Line], header: usize| -> Vec<String> {
            let indent = lines.get(header).map_or(0, |line| line.indent);
            let headers = [vec![header], bodies(lines, header, indent)].concat();
            headers.into_iter().filter_map(|at| Some(lines.get(at)?.word(1).to_owned())).collect()
        };
        let own = names(self.lines, header);
        let same = |at: &usize| lines[*at].relation() && lines[*at].word(1) == own[0] && names(lines, *at) == own;
        (0..lines.len()).find(same).map(|at| reader.inputs(at)).unwrap_or_default()
    }

    /// The members of the model of `relation`, as its reader sees it.
    fn members(&self, relation: &EditorRelation) -> &[EditorMember] {
        relation.model.and_then(|model| self.known.scope.models.get(model)).map_or(&[], |model| &model.members)
    }

    /// The rows behind the path `name` of the model of `input`.
    fn path(&self, input: &Input, name: &str) -> Option<Input> {
        let members = self.members(&input.relation).iter().filter(|_| input.reads != Reads::Fields);
        let mut leads = members.filter_map(|member| match &member.kind {
            EditorMemberKind::Path { relation, many } if member.name == name => Some((relation, many)),
            _ => None,
        });
        let (relation, many) = leads.next()?;
        Some(Input { many: input.many || *many, ..Input::of(name, Arc::clone(relation), true) })
    }

    /// The rows that `names` lead to: one of `inputs` or a path of only one of them, then the paths
    /// from there.
    fn way(&self, inputs: &[Input], names: &[&str]) -> Option<Input> {
        let (first, rest) = names.split_first()?;
        let input = inputs.iter().find(|input| input.name == *first).cloned();
        let input = input.or_else(|| {
            let mut paths = inputs.iter().filter_map(|input| self.path(input, first));
            paths.next().filter(|_| paths.next().is_none())
        });
        rest.iter().try_fold(input?, |input, name| self.path(&input, name))
    }

    /// The rows that `for ROW in RELATION` names in `line` of the declaration `owner`, in the body
    /// under `header`, which reads `inputs`: where no relation is named `group`, a row of it is one of
    /// the only input. A path of a model can stand for the relation, also behind its input.
    fn rows(&self, owner: Option<&Line>, line: &Line, header: Option<usize>, inputs: &[Input]) -> Vec<Input> {
        let named = header.map(|header| self.named(header)).unwrap_or_default();
        let rows = line.tokens.iter().enumerate().filter(|(_, token)| token.text == "for").filter_map(|(at, _)| {
            let name = (line.word(at + 2) == "in").then_some(line.word(at + 3))?;
            let row = line.word(at + 1);
            if line.word(at + 4) == "." {
                return Some(Input::bare(row, self.way(inputs, &[name, line.word(at + 5)])?.relation));
            }
            match (self.read(owner, &named, name), inputs) {
                (Some(relation), _) => Some(Input::bare(row, relation)),
                (None, [input]) if name == "group" => {
                    let relation = Arc::clone(&input.relation);
                    Some(Input { reads: Reads::Dimensions, ..Input::of(row, relation, false) })
                }
                (None, _) => Some(Input::bare(row, self.way(inputs, &[name])?.relation)),
            }
        });
        rows.collect()
    }

    /// The parameters that a declaration's header writes, each with its type.
    fn parameters(&self, header: &Line) -> Vec<(String, String)> {
        let mut found = Vec::new();
        if header.word(2) != "(" {
            return found;
        }
        let mut depth = 1;
        let mut at = 3;
        while depth > 0 && at < header.tokens.len() {
            let mut names = vec![header.word(at).to_owned()];
            // `a, b: Order` gives both rows one shape.
            while header.word(at + 1) == "," {
                at += 2;
                names.push(header.word(at).to_owned());
            }
            if header.word(at + 1) != ":" {
                break;
            }
            at += 2;
            let mut type_text = String::new();
            while let Some(token) = header.tokens.get(at) {
                match token.text.as_str() {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
                at += 1;
                if depth == 0 || (depth == 1 && token.text == ",") {
                    break;
                }
                if matches!(token.text.as_str(), "|" | "None") {
                    type_text.push(' ');
                }
                type_text.push_str(&token.text);
                if token.text == "," {
                    type_text.push(' ');
                }
            }
            found.extend(names.into_iter().map(|name| (name, type_text.clone())));
        }
        found
    }

    /// What stands after `owners`, each with its dot, in the line at `index`, behind `before`.
    fn after_dot(&self, index: usize, before: &[&Token], owners: &[&str]) -> Vec<Offer> {
        let Some(line) = self.lines.get(index) else { return Vec::new() };
        let header = if line.indent == 0 { Some(line) } else { self.declaration(index) };
        let body = bodies(self.lines, index, line.indent).first().copied();
        // `scalar totals.n`, and the lines of a walk, read a column of a relation itself.
        let clause = body.and_then(|body| clause(self.lines, body, (index, line.indent), Some(line)));
        if let [owner] = owners
            && (clause == Some("recursive") || before.last().is_some_and(|token| token.text == "scalar"))
        {
            let named = body.map(|body| self.named(body)).unwrap_or_default();
            let relation = self.read(header, &named, owner).map(|relation| Input::bare(owner, relation));
            return relation.map(|input| columns(&input, |name| name.to_owned())).unwrap_or_default();
        }
        let fields = body.map(|body| self.inputs(body)).unwrap_or_default();
        let mut inputs = self.rows(header, line, body, &fields);
        inputs.extend(fields);
        if let Some(header) = header.filter(|header| header.word(0) == "relationship") {
            let rows = self.parameters(header).into_iter();
            inputs.extend(rows.filter_map(|(name, shape)| Some(Input::bare(&name, self.columns(CLASS, &shape)?))));
        }
        let reads = reads_members(self.lines, body, (index, line.indent), Some(line), before);
        if reads == Reads::Fields {
            // The row that the path of this line reaches has the path's name.
            inputs.extend(self.reached(header, line));
        }
        let input = match (owners, reads) {
            // A test takes one path of an input.
            ([owner], Reads::Fields | Reads::Paths) => inputs.iter().find(|input| input.name == *owner).cloned(),
            (_, Reads::Fields | Reads::Paths) => None,
            _ => self.way(&inputs, owners),
        };
        if let Some(input) = input {
            let mut found = Vec::new();
            let apart = input.many && !reads_many(self.lines, body, (index, line.indent), Some(line), before);
            if reads != Reads::Paths && !apart {
                found.extend(columns(&input, |name| name.to_owned()));
            }
            let members = self.readable(&input, reads);
            let members = members.filter(|member| !apart || member.kind != EditorMemberKind::Dimension);
            found.extend(members.map(|member| offered_member(&input, member, member.name.clone())));
            return found;
        }
        let [owner] = owners else { return Vec::new() };
        // Only a rule of a shape reads an enum's member.
        let ruled = header.is_some_and(|header| header.word(0) == "shape");
        if let Some(name) = self.declared(ENUM, owner).filter(|_| ruled) {
            let member = |member: &String| Offer {
                label: member.clone(),
                kind: ENUM_MEMBER,
                detail: format!("enum {}", name.name),
            };
            return name.members.iter().map(member).collect();
        }
        let connector = FUNCTIONS.iter().filter_map(|function| {
            let name = function.name.strip_prefix(*owner)?.strip_prefix('.')?;
            let detail = function.forms.first().copied().unwrap_or_default().to_owned();
            Some(Offer { label: name.to_owned(), kind: FUNCTION, detail })
        });
        connector.collect()
    }

    /// The row that the path which `line` of the model `owner` declares reaches, by the path's name.
    fn reached(&self, owner: Option<&Line>, line: &Line) -> Option<Input> {
        let path = owner.is_some_and(|owner| owner.word(0) == "model") && line.word(3) == "on";
        let relation = self.columns(STRUCT, line.word(2)).filter(|_| path)?;
        Some(Input::bare(line.word(0), relation))
    }

    /// The members of the rows of `input` that a place with `reads` can read.
    fn readable(&self, input: &Input, reads: Reads) -> impl Iterator<Item = &EditorMember> {
        let reads = reads.min(input.reads);
        self.members(&input.relation).iter().filter(move |member| match member.kind {
            EditorMemberKind::Path { .. } => reads != Reads::Fields,
            EditorMemberKind::Dimension => matches!(reads, Reads::Dimensions | Reads::All),
            EditorMemberKind::Measure => reads == Reads::All,
        })
    }

    /// The members of `inputs` that a place with `reads` can read, each behind its input where its
    /// name is that of an input or is `shared`.
    fn members_of(&self, inputs: &[Input], reads: Reads, shared: &dyn Fn(&str) -> bool) -> Vec<Offer> {
        let taken = |name: &str| shared(name) || inputs.iter().any(|input| input.name == name);
        let offers = inputs.iter().flat_map(|input| {
            let label = move |name: &str| labelled(input, name, taken(name));
            self.readable(input, reads).map(move |member| offered_member(input, member, label(&member.name)))
        });
        offers.collect()
    }

    /// The names that a statement at the place of the line `index` can read, where `line` is the
    /// one begun there; `before` are its tokens before the place.
    fn here(&self, (index, indent): (usize, usize), line: Option<&Line>, before: &[&Token]) -> Vec<Offer> {
        let last = before.last().map_or("", |token| token.text.as_str());
        let bodies = bodies(self.lines, index, indent);
        let header = if indent == 0 { line } else { self.declaration(index) };
        // A model has the name of its relation, whose `let`s are none of it.
        let own = header.filter(|header| header.word(0) != "model");
        let locals = own.and_then(|header| self.known.scope.locals.get(header.word(1)));
        let locals: Vec<_> = locals.into_iter().flatten().collect();
        let mut found: Vec<Offer> = Vec::new();
        let sets = line.is_some_and(|line| matches!(line.word(0), "union" | "intersect" | "except"));
        let reads = reads_members(self.lines, bodies.first().copied(), (index, indent), line, before);
        let relations = matches!(last, "from" | "join" | "in" | "scalar" | "collect" | "exists") || sets;
        if let Some(own) = own.filter(|_| relations && !bodies.is_empty()) {
            let own = own.word(1);
            if reads == Reads::Paths {
                let inputs = bodies.first().map(|body| self.inputs(*body)).unwrap_or_default();
                found.extend(self.members_of(&inputs, reads, &|name| self.relation(header, name).is_some()));
            }
            for opened in &bodies {
                let named = self.named(*opened);
                for line in body(self.lines, *opened) {
                    if let Some(relation) = named.get(line.word(1)).filter(|_| line.word(0) == "let") {
                        self.row(header, line.word(1), relation, &mut found);
                    }
                }
            }
            if let Some((opened, line)) = bodies.first().zip(line).filter(|_| last == "join") {
                found.extend(self.lists(*opened, line));
            }
            found.extend(locals.iter().filter(|local| local.kind == STRUCT).map(|local| offer(local, &local.name)));
            found.extend(self.module(|name| name.kind == STRUCT && name.name != own));
            return once(found);
        }
        if let Some(body) = bodies.first() {
            found.extend(self.outputs(header, *body, (index, indent), line));
        }
        let fields = bodies.first().map(|body| self.inputs(*body)).unwrap_or_default();
        let mut inputs = line.map(|line| self.rows(header, line, bodies.first().copied(), &fields)).unwrap_or_default();
        let reached = line.filter(|_| reads == Reads::Fields).and_then(|line| self.reached(header, line));
        let fields: Vec<Input> = fields.into_iter().chain(reached).collect();
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for input in fields.iter().filter(|input| !input.captured) {
            let members = self.readable(input, reads).map(|member| member.name.as_str());
            for name in input.relation.columns.iter().map(|column| column.name.as_str()).chain(members) {
                *seen.entry(name).or_default() += 1;
            }
        }
        // A name of two inputs reads neither alone.
        let shared = |name: &str| seen.get(name) != Some(&1);
        for input in &fields {
            found.extend(columns(input, |name| labelled(input, name, shared(name))));
        }
        let mut lets = Vec::new();
        for body in bodies.iter().take(1) {
            self.lets(*body, &locals, &mut lets);
        }
        let parameters = header.map(|header| self.parameters(header)).unwrap_or_default();
        // A `let`, a parameter and the row of a generator hide the member of their name.
        let hidden = |name: &str| {
            lets.iter().any(|own| own.label == name)
                || parameters.iter().any(|(own, _)| own == name)
                || inputs.iter().any(|row| row.name == name)
        };
        found.extend(self.members_of(&fields, reads, &|name| shared(name) || hidden(name)));
        inputs.extend(fields);
        for input in &inputs {
            let detail = format!("row of {}", input.relation.title);
            found.push(Offer { label: input.name.clone(), kind: VARIABLE, detail });
        }
        if let Some(header) = header {
            if header.word(0) == "shape"
                && let Some(relation) = self.columns(CLASS, header.word(1))
            {
                let input = Input::bare("", relation);
                found.extend(columns(&input, |name| name.to_owned()));
            }
            let rows = header.word(0) == "relationship";
            for (name, type_text) in parameters {
                let detail = if rows { format!("row of shape {type_text}") } else { type_text };
                found.push(Offer { label: name, kind: VARIABLE, detail });
            }
        }
        found.extend(lets);
        found.extend(locals.iter().filter(|local| local.kind == STRUCT).map(|local| offer(local, &local.name)));
        let own = |name: &EditorName| header.is_some_and(|header| header.word(1) == name.name);
        found.extend(self.module(|name| (!matches!(name.kind, CLASS | ENUM) || bodies.is_empty()) && !own(name)));
        once(found)
    }

    /// The outputs of the body under `header`, where the place is in a clause that can read them.
    fn outputs(
        &self,
        owner: Option<&Line>,
        header: usize,
        (index, indent): (usize, usize),
        line: Option<&Line>,
    ) -> Vec<Offer> {
        if !reads_outputs(self.lines, header, (index, indent), line) {
            return Vec::new();
        }
        let relation = self.lines.get(header).and_then(|header| self.relation(owner, header.word(1)));
        let columns = || relation.iter().flat_map(|relation| &relation.columns);
        let offer = |name: &str| {
            let known = columns().find(|column| column.name == name);
            Offer {
                label: name.to_owned(),
                kind: FIELD,
                detail: known.map(|column| column.shown()).unwrap_or_default(),
            }
        };
        match written(self.lines, header, index) {
            Some(names) => names.into_iter().map(|(_, name)| offer(name)).collect(),
            None => columns().map(|column| offer(&column.name)).collect(),
        }
    }

    /// The rows of each list that a JOIN in `line` of the body under `header` can read: a `let` above it
    /// unnests the list, and no other JOIN reads the rows.
    fn lists(&self, header: usize, line: &Line) -> Vec<Offer> {
        let own = body(self.lines, header);
        let read = |name: &str| {
            let mut others = own.iter().filter(|other| other.start != line.start);
            others.any(|other| other.join().is_some_and(|join| other.word(join + 1) == name))
        };
        let above = own.iter().take_while(|own| own.start < line.start);
        let lists = above.filter_map(|own| match own.tokens.as_slice() {
            [form, name, _, call, _, _, _, list, _] if form.text == "let" && call.text == "unnest" => {
                (!read(&name.text)).then_some((name, list))
            }
            _ => None,
        });
        let offer = |(name, list): (&Token, &Token)| Offer {
            label: name.text.clone(),
            kind: VARIABLE,
            detail: format!("row of list {}", list.text),
        };
        lists.map(offer).collect()
    }

    fn row(&self, owner: Option<&Line>, name: &str, relation: &str, found: &mut Vec<Offer>) {
        if let Some(relation) = self.relation(owner, relation) {
            let detail = format!("row of {}", relation.title);
            found.push(Offer { label: name.to_owned(), kind: VARIABLE, detail });
        }
    }

    /// The value `let`s of the body under `header`: those of the text, each with the type that the
    /// last good analysis found for the name.
    fn lets(&self, header: usize, locals: &[&Arc<EditorName>], found: &mut Vec<Offer>) {
        let mut names: Vec<&str> = Vec::new();
        let mut block = None;
        for line in body(self.lines, header) {
            if block.is_some_and(|indent| line.indent > indent) {
                let starts = (0..line.tokens.len()).filter(|at| line.word(at + 1) == "=" && line.word(at + 2) != "=");
                names.extend(starts.map(|at| line.word(at)));
                continue;
            }
            block = (line.word(0) == "let" && line.word(1) == ":").then_some(line.indent);
            if line.word(0) == "let" && line.word(2) == "=" {
                names.push(line.word(1));
            }
        }
        for name in names {
            let known = locals.iter().find(|local| local.kind == VARIABLE && local.name == name);
            let detail = known.map(|local| local.detail.clone()).unwrap_or_default();
            found.push(Offer { label: name.to_owned(), kind: VARIABLE, detail });
        }
    }
}

/// `name`, behind the name of `input` where it is `shared` or the row is captured.
fn labelled(input: &Input, name: &str, shared: bool) -> String {
    if shared || input.captured { format!("{}.{name}", input.name) } else { name.to_owned() }
}

fn offered_member(input: &Input, member: &EditorMember, label: String) -> Offer {
    let kind = if matches!(member.kind, EditorMemberKind::Path { .. }) { VARIABLE } else { FIELD };
    Offer { label, kind, detail: member.detail(input.optional) }
}

fn columns(input: &Input, label: impl Fn(&str) -> String) -> Vec<Offer> {
    let columns = input.relation.columns.iter().map(|column| {
        let mut column = column.clone();
        if input.optional {
            column.nullability = EffectiveNullability::Nullable;
        }
        Offer { label: label(&column.name), kind: FIELD, detail: column.shown() }
    });
    columns.collect()
}

/// Each label once, as it first stands.
fn once(offers: Vec<Offer>) -> Vec<Offer> {
    let mut found: Vec<Offer> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for offer in offers {
        if seen.insert(offer.label.clone()) {
            found.push(offer);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODELS: &str = r#"export (source orders, source customers, query paid, def twice)

enum State: open, closed

most: Int = 3

shape Order:
    id: Int
    buyer: Int
    amount: Decimal(9, 2)
    placed: Date | None
    order_key = unique(id)

shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)

source orders: Order = postgres.table("shop.orders")
source customers: Customer = postgres.table("shop.customers")

relationship Buyer(o: Order, c: Customer): o.buyer == c.id

def twice(x: Float) -> Float: return x + x

query paid:
    from orders
    where amount > 0
    select:
        id
        net = amount
"#;

    /// What the place `§` of `text`, a part of the module after [`MODELS`], is offered, each name
    /// with its detail, and what follows them.
    fn offered(text: &str) -> (Vec<String>, Rest) {
        offered_after(MODELS, text)
    }

    fn offered_after(models: &str, text: &str) -> (Vec<String>, Rest) {
        let (diagnostics, facts) = crate::_lsp::_check_text_with_editor_facts(models, None);
        // One warning: a single file exports nothing.
        assert!(matches!(diagnostics.as_slice(), [warning] if warning.code == "PIE-S2708"), "{diagnostics:?}");
        let text = format!("{models}\n{text}");
        let (before, after) = text.split_once('§').unwrap_or_default();
        let at = before.chars().count();
        let text: Vec<char> = before.chars().chain(after.chars()).collect();
        let module = |path: &str| (path == "models.pietto").then(|| Arc::clone(&facts.scope));
        let good: Vec<char> = models.chars().collect();
        let known = Known { scope: &facts.scope, module: &module, text: &good };
        let (found, rest) = offers(&text, at, Some(&known));
        let shown = |offer: Offer| match offer.detail.as_str() {
            "" => offer.label,
            detail => format!("{}: {detail}", offer.label),
        };
        (found.into_iter().map(shown).collect(), rest)
    }

    const RELATIONS: &[&str] = &["customers: source customers", "orders: source orders", "paid: query paid"];
    const ORDER: &[&str] = &["id: Int", "buyer: Int", "amount: Decimal(9, 2)", "placed: Date | None"];

    /// The module's names, but for the relations of `inputs`, which stand before them as rows.
    fn module(inputs: &[&str]) -> Vec<&'static str> {
        let names = [
            "Buyer: relationship Buyer(o: Order, c: Customer)",
            "customers: source customers",
            "most: constant most: Int = 3",
            "orders: source orders",
            "paid: query paid",
            "twice: def twice(x: Float) -> Float",
        ];
        names.into_iter().filter(|name| !inputs.iter().any(|input| name.starts_with(input))).collect()
    }

    #[test]
    fn a_body_reads_its_columns_rows_parameters_and_lets_whatever_is_typed() {
        let rest = ["orders: row of source orders", "least: Int | None", "share"];
        let expected = [ORDER, &rest, &module(&["orders"])].concat();
        for typed in ["where amuont > §", "where §", "where am§ > 2", "where (amount +\n        §", "select id, §"]
        {
            let text = format!(
                "query q(least: Int | None):\n    from orders\n    let share = amount * 2\n    {typed}\n\nquery r:"
            );
            let expected = expected.iter().map(|name| (*name).to_owned()).collect();
            assert_eq!(offered(&text), (expected, Rest::All), "{typed}");
        }
        // An empty line of the body, and one outside it.
        let text = "query q(least: Int | None):\n    from orders\n    let share = amount * 2\n";
        assert_eq!(offered(&format!("{text}    §\n")).0, expected);
        assert!(!offered(&format!("{text}§\n")).0.contains(&"buyer: Int".to_owned()));
    }

    #[test]
    fn a_dot_leads_to_one_input() {
        let body = "query q:\n    let c = customers\n    from orders\n    left join c on §\n";
        for (typed, expected) in [
            ("c.§", vec!["id: Int | None", "name: Text | None"]),
            ("c.na§ == 1 and orders.id == 1", vec!["id: Int | None", "name: Text | None"]),
            ("orders.§", ORDER.to_vec()),
            ("any(p.§ for p in paid)", vec!["id: Int", "net: Decimal(9, 2)"]),
        ] {
            let found = offered(&body.replace('§', typed));
            assert_eq!(found, (expected.into_iter().map(str::to_owned).collect(), Rest::Nothing), "{typed}");
        }
        // A row of `group` is one of the input only where nothing else has that name, and a `let`
        // gives a relation a name, also behind another `let`.
        let sums = "query q:\n    from orders\n    select n = sum(1 for g in group if g.§)\n";
        assert_eq!(offered(sums).0, ORDER);
        let paid = ["id: Int", "net: Decimal(9, 2)"];
        for (names, typed) in [
            ("    let group = paid\n    from orders\n", "where any(g.§ for g in group)"),
            ("    let first = paid\n    let c = first\n    from orders\n", "where any(g.§ for g in c)"),
            ("    from orders\n    let first = paid\n    let c = first\n", "inner join c on c.§"),
        ] {
            assert_eq!(offered(&format!("query q:\n{names}    {typed}\n")).0, paid, "{names}");
        }
        let import = "from \"models.pietto\" import (query paid as group)\n\n";
        assert_eq!(
            offered(&format!("{import}{}", sums.replace("sum(1 for g in group if g.§", "any(g.§ for g in group"))).0,
            paid
        );
        // An unknown name, a column and a number lead nowhere.
        for typed in ["other.§", "orders.amount.§", "id > 1.§"] {
            let text = format!("query q:\n    from orders\n    where {typed}\n");
            assert_eq!(offered(&text), (Vec::new(), Rest::Nothing), "{typed}");
        }
        // `State.open` is refused in a query, so nothing offers it there.
        assert_eq!(offered("query q:\n    from orders\n    where State.§\n"), (Vec::new(), Rest::Nothing));
        let (found, rest) = offered("shape Kept:\n    state: State\n    known = check(state == State.§\n");
        assert_eq!((found, rest), (vec!["open: enum State".into(), "closed: enum State".into()], Rest::Nothing));
        let (found, _) = offered("relationship Same(l: Order, r: Customer):\n    l.§\n");
        assert_eq!(found, ORDER);
        let (found, _) = offered("source more: Order = postgres.§\n");
        assert_eq!(found, ["table: postgres.table(name: Text)"]);
    }

    /// A dot after `scalar`, and after a relation in `anchor` and `step`, leads to a relation that is
    /// no input; two rows of a relationship can share a shape.
    #[test]
    fn a_dot_leads_to_a_relation_that_is_no_input() {
        let walk = "query q:\n    let walk:\n        recursive union distinct:\n            ";
        let joined = "query q:\n    let c = customers\n    from orders\n    left join c on c.id == buyer\n    ";
        let paid = ["id: Int", "net: Decimal(9, 2)"];
        let customer = ["id: Int | None", "name: Text | None"];
        for (text, expected) in [
            ("query q:\n    from orders\n    where amount > scalar paid.§\n".to_owned(), paid.to_vec()),
            (format!("{walk}anchor paid.§\n"), paid.to_vec()),
            (format!("{walk}anchor paid.id\n            step (orders.id, 1), (orders.§\n"), ORDER.to_vec()),
            ("relationship Same(l, r: Order):\n    l.§\n".to_owned(), ORDER.to_vec()),
            ("relationship Same(l, r: Order):\n    r.§\n".to_owned(), ORDER.to_vec()),
            // An output and a column can have the name of such a word.
            ("query q:\n    from orders\n    select:\n        step = paid.§\n".to_owned(), Vec::new()),
            (format!("{joined}where:\n        step > c.§\n"), customer.to_vec()),
        ] {
            assert_eq!(offered(&text), (expected.into_iter().map(str::to_owned).collect(), Rest::Nothing), "{text}");
        }
    }

    /// A body reads the names of a captured row behind the row alone, and those of its own rows as if
    /// the row were not there.
    #[test]
    fn a_captured_row_is_read_behind_its_name() {
        let body =
            "query q:\n    let mine:\n        capture customers\n        from orders\n        §\n    from customers\n";
        let captured = ["customers.id: Int", "customers.name: Text"];
        let expected = [&captured[..], ORDER, &["customers: row of source customers", "orders: row of source orders"]];
        let (found, _) = offered(&body.replace('§', "where §"));
        assert_eq!(found[..8], expected.concat());
        assert_eq!(offered(&body.replace('§', "where customers.§")).0, ["id: Int", "name: Text"]);
        // Two rows of its own still share a name.
        let (found, _) = offered(&body.replace('§', "inner join paid on §"));
        assert!(["orders.id: Int", "paid.id: Int"].iter().all(|name| found.contains(&(*name).to_owned())));
    }

    /// The rows of a list stand after `join`, by the name that a `let` gives them: for one JOIN below
    /// the `let`, in the same body.
    #[test]
    fn a_join_can_read_the_rows_of_a_list() {
        let (from, line) = ("query q:\n    from orders\n    ", "let line = unnest(orders.lines)\n    ");
        let read = "left join line on True\n    ";
        for (text, takes) in [
            (format!("{from}{line}left join §\n"), true),
            (format!("{from}{line}left join l§ on True\n"), true),
            (format!("{from}{line}where any(p.id for p in §\n"), false),
            (format!("{from}left join §\n    {line}"), false),
            (format!("{from}{line}{read}left join §\n"), false),
            (format!("{from}{line}left join §\n    {read}"), false),
            (format!("{from}{line}let few:\n        from paid\n        inner join §\n"), false),
        ] {
            let found = offered(&text).0;
            assert_eq!(found.contains(&"line: row of list lines".to_owned()), takes, "{text}");
        }
    }

    /// A shape can have the name of a relation, and so can a `let` of a value: neither hides it, here
    /// and in a module that exports both.
    #[test]
    fn a_shape_and_a_value_hide_no_relation() {
        let shapes = "shape group:\n    other: Int\n\nshape paid:\n    raw: Text\n\nshape Customer:";
        let models = MODELS.replace("shape Customer:", shapes).replace("query paid, ", "shape paid, query paid, ");
        let paid = ["id: Int", "net: Decimal(9, 2)"];
        let grouped = "query q:\n    from orders\n    group by buyer\n    ";
        let import = "from \"models.pietto\" import (shape paid as due, query paid as due)\n\nquery q:\n    ";
        for (text, expected) in [
            (format!("{grouped}select buyer, n = sum(g.id for g in group if g.§)\n"), ORDER.to_vec()),
            ("query q:\n    from orders\n    where any(p.§ for p in paid)\n".to_owned(), paid.to_vec()),
            ("query q:\n    from paid\n    where paid.§\n".to_owned(), paid.to_vec()),
            (format!("{import}from due\n    where due.§\n"), paid.to_vec()),
            ("relationship Same(l: paid, r: Order):\n    l.§\n".to_owned(), vec!["raw: Text"]),
            (
                "query q:\n    from orders\n    let paid = buyer\n    where any(p.§ for p in paid)\n".to_owned(),
                paid.to_vec(),
            ),
            (
                "query q:\n    from orders\n    let paid = buyer\n    inner join paid on paid.§\n".to_owned(),
                paid.to_vec(),
            ),
        ] {
            assert_eq!(offered_after(&models, &text).0, expected, "{text}");
        }
        assert_eq!(offered_after(&models, "query q:\n    from §\n").0, RELATIONS);
        let (exported, _) = offered_after(&models, "from \"models.pietto\" import (query §\n");
        assert_eq!(exported, ["paid: query paid"]);
    }

    /// A name that two inputs have is offered with its row's.
    #[test]
    fn a_shared_name_is_offered_with_its_row() {
        let (found, _) = offered("query q:\n    from orders\n    full join customers on §\n");
        let own = ["orders.id: Int | None", "buyer: Int | None"];
        assert_eq!(found[..2], own);
        assert!(found.contains(&"customers.id: Int | None".to_owned()) && !found.contains(&"id: Int".to_owned()));
        assert!(found.contains(&"name: Text | None".to_owned()));
    }

    const MEMBERS: &str = r#"
model customers:
    referrer = customers2 on referrer.id == customers.id
    size = len(name)

table customers2:
    from customers
    select id

model orders:
    client = customers on client.id == buyer
    same = orders on same.buyer == orders.buyer and same.id == orders.id
    late = placed is None
    total = sum(amount)
"#;

    /// What the last good text of [`MODELS`] with [`MEMBERS`] offers at the place in `text`.
    fn member_names(text: &str) -> Vec<String> {
        offered_after(&format!("{MODELS}{MEMBERS}"), text).0
    }

    /// The members of an input stand after its columns, and each step of a path leads on; a measure
    /// stands where a query shows a value of its groups.
    #[test]
    fn a_row_has_the_members_of_its_model() {
        let paths = ["client: path to source customers", "same: path to source orders"];
        let late = "late: dimension Bool";
        let total = "total: measure Decimal(28, 2)";
        for (typed, members) in [
            ("select orders.§", vec![paths[0], paths[1], late, total]),
            ("having orders.§", vec![paths[0], paths[1], late, total]),
            ("select:\n        n = orders.§", vec![paths[0], paths[1], late, total]),
            ("where orders.§", vec![paths[0], paths[1], late]),
            ("let x = orders.§", vec![paths[0], paths[1], late]),
            ("inner join customers on orders.§", vec![]),
        ] {
            let found = member_names(&format!("query q:\n    from orders\n    {typed}\n"));
            assert_eq!(found, [ORDER, &members].concat(), "{typed}");
        }
        for (typed, expected) in [
            // Every field and dimension behind a path can be None.
            ("orders.client.§", vec!["id: Int | None", "name: Text | None"]),
            ("client.§", vec!["id: Int | None", "name: Text | None"]),
            ("client.referrer.§", vec!["id: Int | None"]),
            ("orders.same.client.referrer.§", vec!["id: Int | None"]),
            ("orders.amount.§", vec![]),
            ("orders.late.§", vec![]),
            ("client.name.§", vec![]),
            ("client.gone.§", vec![]),
        ] {
            let found = member_names(&format!("query q:\n    from orders\n    where {typed}\n"));
            let own = |name: &&String| !name.contains("path to") && !name.contains("dimension");
            assert_eq!(found.iter().filter(own).collect::<Vec<_>>(), expected, "{typed}");
        }
        let behind = member_names("query q:\n    from orders\n    where orders.same.§\n");
        assert_eq!(behind[4..], [paths[0], paths[1], "late: dimension Bool | None"]);
    }

    /// Two inputs with one name offer each behind its row, and a path that is named as an input too.
    #[test]
    fn a_member_with_a_shared_name_stands_behind_its_row() {
        let rows =
            "query q:\n    let client = customers\n    from orders\n    left join client on client.id == buyer\n";
        let found = member_names(&format!("{rows}    select §\n"));
        assert!(found.contains(&"orders.client: path to source customers".to_owned()), "{found:?}");
        assert!(found.contains(&"client: row of source customers".to_owned()));
        assert!(found.contains(&"total: measure Decimal(28, 2)".to_owned()));
        let found = member_names(&format!("{rows}    where §\n"));
        assert!(!found.contains(&"total: measure Decimal(28, 2)".to_owned()));
        // The relation wins the name in a dot, as the check reads it.
        let found = member_names(&format!("{rows}    where client.§\n"));
        assert_eq!(found[..2], ["id: Int | None", "name: Text | None"]);
    }

    /// So does one whose name is that of a `let`, of a parameter or of the row of a generator.
    #[test]
    fn a_hidden_member_stands_behind_its_row() {
        let (late, total) = ("late: dimension Bool", "total: measure Decimal(28, 2)");
        for (header, typed, hidden) in [
            ("query q:", "let late = buyer\n    where §", late),
            ("query q(late: Int):", "where §", late),
            ("query q(total: Int):", "select §", total),
            ("query q:", "where any(§ for late in paid)", late),
        ] {
            let found = member_names(&format!("{header}\n    from orders\n    {typed}\n"));
            let bare = found.iter().any(|name| name == hidden);
            assert!(!bare && found.contains(&format!("orders.{hidden}")), "{typed}: {found:?}");
        }
    }

    /// The larger of two values can be that of two measures, and the largest one of a group none.
    #[test]
    fn the_larger_of_two_values_reads_measures() {
        let total = "total: measure Decimal(28, 2)".to_owned();
        for (typed, measures) in [
            ("max(total, §)", true),
            ("min(§, total)", true),
            ("max(abs(buyer), orders.§)", true),
            ("max(total, 1) + max(§)", false),
            ("max(orders.§)", false),
            ("max(coalesce(amount, §))", false),
            ("sum(max(amount, §))", false),
        ] {
            let found = member_names(&format!("query q:\n    from orders\n    select x = {typed}\n"));
            assert_eq!(found.contains(&total), measures, "{typed}");
        }
    }

    /// The fields and dimensions of many rows are offered where a query takes them together or can
    /// group by them, and no item of a model reads them.
    #[test]
    fn many_rows_behind_a_path_have_no_field_of_one() {
        let path = "    others = orders on others.buyer == orders.buyer\n    late =";
        let models = format!("{MODELS}{MEMBERS}").replace("    late =", path);
        let grouped = "group by others.placed\n    select others.placed, x =";
        for (typed, fields) in [
            ("where orders.others.§", false),
            ("where others.client.§", false),
            ("let x = others.§", false),
            ("select x = others.§", false),
            ("select x = count(others.§)", true),
            ("select x = max(others.same.§)", true),
            ("group by others.§", true),
            (&format!("{grouped} others.§"), true),
            ("where others.§\n    group by buyer", false),
            ("where client.§", true),
        ] {
            let (found, _) = offered_after(&models, &format!("query q:\n    from orders\n    {typed}\n"));
            assert_eq!(found.iter().any(|name| name.starts_with("id: ")), fields, "{typed}");
            let dimension = "late: dimension Bool | None".to_owned();
            assert_eq!(found.contains(&dimension), fields && !typed.contains("client"), "{typed}");
        }
        let (found, _) = offered_after(&models, "model customers:\n    x = 1\n\nmodel orders:\n    x = others.§\n");
        let own = ["client: path to source customers", "same: path to source orders", "others: path to source orders"];
        assert_eq!(found, [&own[..], &["total: measure Decimal(28, 2)"]].concat());
    }

    /// `any(... for l in PATH)` reads the rows of a path, by its name or behind its input, and these
    /// have fields alone.
    #[test]
    fn a_test_reads_the_rows_of_a_path() {
        let customer = ["id: Int", "name: Text"];
        for typed in ["any(c.§ for c in client)", "any(c.§ for c in orders.client)"] {
            let found = member_names(&format!("query q:\n    from orders\n    where {typed}\n"));
            assert_eq!(found, customer, "{typed}");
        }
        let found = member_names("query q:\n    from orders\n    where any(c.id == 1 for c in orders.§)\n");
        assert_eq!(found, ["client: path to source customers", "same: path to source orders"]);
        // One path of an input, and no path behind it.
        let found = member_names("query q:\n    from orders\n    where any(c.id == 1 for c in orders.client.§)\n");
        assert_eq!(found, [""; 0]);
        // A row of a group has the dimensions of its relation.
        let found = member_names("query q:\n    from orders\n    select n = sum(1 for o in group if o.§)\n");
        assert_eq!(
            found[4..],
            ["client: path to source customers", "same: path to source orders", "late: dimension Bool"]
        );
        let found = member_names("query q:\n    from orders\n    where any(c.id == 1 for c in §)\n");
        assert_eq!(found[..2], ["client: path to source customers", "same: path to source orders"]);
        assert!(found.contains(&"customers: source customers".to_owned()));
        // After the `in` of a value stands a relation.
        let found = member_names("query q:\n    from orders\n    where id in §\n");
        assert!(!found.iter().any(|name| name.contains("path to")), "{found:?}");
    }

    /// An item of a model reads the row of its relation, and the condition of a path the two rows.
    #[test]
    fn a_model_reads_its_relation_and_its_members() {
        let model = |typed: &str| {
            let models = format!("{MODELS}{MEMBERS}");
            let (before, _) = models.split_once("    total = sum(amount)").unwrap_or_default();
            let (diagnostics, facts) = crate::_lsp::_check_text_with_editor_facts(&models, None);
            assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
            let text: Vec<char> = format!("{before}{typed}").chars().collect();
            let good: Vec<char> = models.chars().collect();
            let known = Known { scope: &facts.scope, module: &|_| None, text: &good };
            let (found, _) = offers(&text, text.len(), Some(&known));
            found.into_iter().map(|offer| offer.label).collect::<Vec<_>>()
        };
        let own = ["id", "buyer", "amount", "placed", "client", "same", "late", "total"];
        assert_eq!(model("    twice = orders."), own);
        assert_eq!(model("    twice = total("), model("    twice = "));
        assert_eq!(model("    twice = ")[..8], own);
        // An aggregate takes no measure.
        assert_eq!(model("    total = sum(orders."), own[..7]);
        assert_eq!(model("    total = sum(1 for o in group if o."), own[..7]);
        assert_eq!(model("    total = sum(amount) + orders."), own);
        assert_eq!(model("    total = client."), ["id", "name", "referrer", "size"]);
        assert_eq!(model("    other = customers on other."), ["id", "name"]);
        assert_eq!(model("    other = customers on orders."), own[..4]);
        assert!(!model("    other = customers on ").contains(&"total".to_owned()));
        // `order` is a name here and no clause of a query.
        assert_eq!(model("    order = orders on order."), own[..4]);
        let names = model("    order = customers on ");
        assert!(names.contains(&"orders.id".to_owned()) && !names.contains(&"id".to_owned()));
        // A constant can have the name `model`.
        assert_eq!(
            model("\nmodel: Int = 3\n\nquery q:\n    from orders\n    where client."),
            ["id", "name", "referrer", "size"]
        );
    }

    /// A relation that a module imports without its model has fields alone.
    #[test]
    fn an_imported_relation_has_no_members() {
        let models = MODELS.replace("export (", "export (model customers, ");
        let models = format!("{models}{MEMBERS}");
        for (kind, expected) in [
            ("source", vec!["id: Int", "name: Text"]),
            ("model", vec!["id: Int", "name: Text", "referrer: path to table customers2", "size: dimension Int"]),
        ] {
            let text =
                format!("from \"models.pietto\" import {kind} customers as c\n\nquery q:\n    from c\n    where c.§\n");
            assert_eq!(offered_after(&models, &text).0, expected, "{kind}");
        }
    }

    #[test]
    fn a_relation_stands_after_from_join_and_in() {
        for typed in ["from §", "from ord§", "from orders\n    inner join §", "from orders\n    where id in §"] {
            assert_eq!(offered(&format!("query q:\n    {typed}\n")).0, RELATIONS, "{typed}");
        }
        assert_eq!(offered("query q:\n    union all orders, §\n").0, RELATIONS);
        // With the names that a `let` gives, also behind another one.
        let (found, _) = offered("query q:\n    let p = paid\n    let c = p\n    from orders\n    inner join §\n");
        assert_eq!(found[..2], ["p: row of query paid", "c: row of query paid"]);
        // The relation that is being written, and one of another body, are none of them.
        let (found, _) = offered("query paid:\n    from §\n");
        assert_eq!(found, RELATIONS[..2]);
    }

    #[test]
    fn an_import_offers_what_the_module_exports() {
        let of = |text: &str| offered(&format!("from \"models.pietto\" import {text}\n"));
        let all = [
            "source orders: source orders",
            "source customers: source customers",
            "query paid: query paid",
            "def twice: def twice(x: Float) -> Float",
        ];
        assert_eq!(of("§"), (all.map(str::to_owned).to_vec(), Rest::Nothing));
        assert_eq!(of("(source orders, §").0, all);
        let sources = vec!["orders: source orders".into(), "customers: source customers".into()];
        assert_eq!(of("source §"), (sources, Rest::Nothing));
        assert_eq!(offered("from \"other.pietto\" import §\n"), (Vec::new(), Rest::All));
        // The names that the buffer imports have the columns of that module.
        let text = "from \"models.pietto\" import query paid as sold\n\nquery q:\n    from sold\n    where §\n";
        assert_eq!(offered(text).0[..3], ["id: Int", "net: Decimal(9, 2)", "sold: row of query paid"]);
    }

    /// Nothing stands in a comment or in a string, which a line that is being typed may not close.
    #[test]
    fn a_comment_and_a_string_are_offered_nothing() {
        for typed in
            ["where id > 1 # or §", "# Read them.§", "where \"am§\" == \"a\"", "where state == \"a.§", "where 'a\\'§"]
        {
            let text = format!("query q:\n    from orders\n    {typed}\n    select id\n");
            assert_eq!(offered(&text), (Vec::new(), Rest::Nothing), "{typed}");
        }
        assert!(!offered("query q:\n    from orders\n    where \"a\"§\n").0.is_empty());
    }

    /// A file that never checked has its own words after a dot, and nothing in a comment.
    #[test]
    fn an_unknown_file_has_its_words_after_a_dot() {
        for (typed, rest) in
            [("orders.", Rest::Words), ("# orders.", Rest::Nothing), ("1.", Rest::Nothing), ("", Rest::All)]
        {
            let text: Vec<char> = format!("query q:\n    from orders\n    where {typed}").chars().collect();
            assert_eq!(offers(&text, text.len(), None), (Vec::new(), rest), "{typed}");
        }
    }

    /// The clauses after `select` read its outputs, those of the text with the types of the last
    /// good analysis.
    #[test]
    fn a_clause_after_select_reads_the_outputs() {
        let paid = |select: &str, clause: &str| {
            offered(&format!("query paid:\n    from orders\n    {select}\n    {clause}\n")).0
        };
        let outputs = ["id: Int", "net: Decimal(9, 2)", "twin"];
        for select in [
            "select:\n        id\n        net = amount\n        twin = coalesce(id,\n            2)",
            "select orders.id, net = amount, twin = coalesce(id, 2)",
        ] {
            for clause in ["having §", "qualify ne§ > 1", "order by id, §", "having:\n        §"] {
                assert_eq!(paid(select, clause)[..3], outputs, "{select} {clause}");
            }
            assert_eq!(paid(select, "limit §")[..2], ORDER[..2]);
        }
        assert_eq!(paid("where id == 1", "select §")[..2], ORDER[..2]);
        // A set operation writes no `select`: its rows have the columns of the relation.
        assert_eq!(offered("query paid:\n    union all orders, orders\n    order by §\n").0[..2], outputs[..2]);
    }

    /// A relation whose name is being typed has the columns of the one that stood there.
    #[test]
    fn a_misspelled_relation_hides_no_column() {
        for typed in ["from order", "from"] {
            assert_eq!(offered(&format!("query paid:\n    {typed}\n    where §\n")).0[..4], *ORDER, "{typed}");
            let found = offered(&format!("query paid:\n    {typed}\n    where orders.§\n"));
            assert_eq!(found.0, ORDER, "{typed}");
        }
        // Another query never stood anywhere, and a relation that is known is what the text says.
        assert!(!offered("query other:\n    from order\n    where §\n").0.contains(&"buyer: Int".to_owned()));
        assert_eq!(offered("query paid:\n    from customers\n    where §\n").0[..2], ["id: Int", "name: Text"]);
    }

    /// Each body is read once, however many lines capture from it.
    #[test]
    fn deep_captures_take_no_time() {
        let mut text = "query q:\n    from orders\n".to_owned();
        for level in 1..60 {
            let indent = "    ".repeat(level);
            text += &format!("{indent}let r{level}:\n");
            text += &format!("{indent}    capture orders\n").repeat(4);
        }
        let found = offered(&format!("{text}{}where §\n", "    ".repeat(60)));
        assert!(found.0.contains(&"orders: row of source orders".to_owned()));
    }

    #[test]
    fn the_rows_of_a_list_and_of_a_function_have_names() {
        let list = "query kept:\n    from paid\n    let row = unnest(paid.rows)\n    cross join row\n    where row.§\n";
        // The columns of a list come from the query that collects it, which has none here.
        assert_eq!(offered(list), (Vec::new(), Rest::Nothing));
        let series = "query days:\n    from generate_series(1, 9) as n\n    where §\n";
        assert_eq!(offered(series).0[0], "n: row of generate_series");
    }
}

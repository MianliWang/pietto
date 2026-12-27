//! The statements that the answer at a word rests on: those that bring in the rows that it reads,
//! those that introduce a name, and the declarations behind them, in every module on the way. An
//! answer of an older text holds only while all of them still stand, whatever else was edited.
//! They are found by name, so they can be more than the analysis read, and never less.

use super::*;
use crate::_editor_completion::_is_lexer_word;

/// What one answer rests on in one text.
#[derive(Debug)]
pub struct Behind {
    shows: Shows,
    /// Whether the filters of a relation count too: its premises come from them.
    filters: bool,
    /// What counts of each declaration, of each body around the word and of what names a row, by
    /// what holds it.
    held: BTreeMap<String, Held>,
    /// The path of a module and the name that it declares, for each name that comes from another.
    pub imports: BTreeSet<(String, String)>,
    /// The words of the statements: the fields that they can read, in another module too. With
    /// [`EVERY`] they read every field, in its order.
    pub names: HashSet<String>,
}

/// What counts of one declaration or body.
#[derive(Debug, Default)]
struct Held {
    /// The clauses around each statement and its tokens.
    statements: BTreeSet<String>,
    /// The JOINs, by where each starts: one changes the columns before it, not those after it.
    joins: BTreeMap<usize, Join>,
    /// How often a statement introduces a name.
    introduced: BTreeMap<(String, String), usize>,
}

#[derive(Debug)]
struct Join {
    /// What it brings in, where its rows count or it can leave the others out.
    brought: String,
    leaves_out: bool,
    /// The clauses around an inner JOIN and its `on`, with the fields that it compares: none is None
    /// behind it.
    on: String,
    fields: Vec<String>,
}

/// Every field: of a list of columns, and of the sides of a set operation, which pairs them by place.
const EVERY: &str = "*";

/// What holds the names, each with what introduces it.
const NAMES: &str = "names";

impl Behind {
    /// Whether all of it stands in `now`, what the same word rests on in a newer text, and nothing
    /// came that changes the answer. `read` are the fields that anything on the way reads.
    pub fn stands(&self, now: &Self, read: &HashSet<String>) -> bool {
        self.held.iter().all(|(holder, held)| now.held.get(holder).is_some_and(|now| held.stands(now, read)))
    }
}

impl Held {
    /// Whether each statement stands in `now`, and the JOINs in their order, without a new JOIN that
    /// can leave rows out or compares a field that is read, and without another statement that
    /// introduces one of the names.
    fn stands(&self, now: &Self, read: &HashSet<String>) -> bool {
        let reads = |name: &String| read.contains(name) || read.contains(EVERY);
        let compares = |join: &&Join| join.fields.iter().any(reads);
        let same = |was: &Join, now: &Join| {
            was.brought == now.brought && compares(&was) == compares(&now) && (!compares(&was) || was.on == now.on)
        };
        let mut left = self.joins.values().filter(|join| !join.brought.is_empty() || compares(join)).peekable();
        for join in now.joins.values() {
            if left.next_if(|was| same(was, join)).is_none() && (join.leaves_out || compares(&join)) {
                return false;
            }
        }
        left.next().is_none()
            && self.statements.is_subset(&now.statements)
            && !now
                .introduced
                .iter()
                .any(|(by, count)| read.contains(&by.0) && self.introduced.get(by).is_none_or(|before| before < count))
    }
}

/// A module's text, read once for all that is asked of it.
pub struct Module(Vec<Line>);

impl Module {
    pub fn new(text: &[char]) -> Self {
        Self(lines(text))
    }

    /// The paths of the modules that it imports.
    pub fn imports(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter(|line| line.indent == 0 && line.word(0) == "from").filter_map(|line| path(line.word(1)))
    }
}

/// How much of a declaration an answer shows.
#[derive(Clone, Copy, Debug)]
pub struct Shows {
    /// A value of the rows that the word's own body reads.
    pub value: bool,
    /// Every column of a relation, and at its own name the rules that it relies on.
    pub columns: bool,
    /// The keys of a relation, wherever the word stands: what a path of a model reaches.
    pub keys: bool,
    /// Every member of a model.
    pub members: bool,
}

/// Clauses that change no column, and no type of one but where the `on` of an inner JOIN compares it.
const FILTERS: &[&str] = &["where", "having", "qualify", "order", "limit", "ensure", "on"];

enum Top<'a> {
    /// The declaration at this line.
    Block(usize),
    /// A module's path, and the name that it declares.
    Import(&'a str, &'a str),
}

struct Walk<'a> {
    lines: &'a [Line],
    tops: HashMap<&'a str, Vec<Top<'a>>>,
    /// The lines of the word's own declaration that introduce a name.
    own: HashMap<&'a str, Vec<usize>>,
    /// The headers of the bodies around the word, the innermost first.
    around: Vec<usize>,
    /// The parameters of that declaration, and the rows that the word's own line names.
    bound: HashMap<&'a str, Vec<&'a [Token]>>,
    /// The fields that an importing module reads.
    fields: &'a HashSet<String>,
    names: HashSet<&'a str>,
    left: Vec<&'a str>,
    /// The declarations and `let`s that count.
    blocks: BTreeSet<usize>,
    found: Behind,
}

/// The tokens of `line` that say what it brings in.
fn brought(line: &Line) -> &[Token] {
    let ends = |token: &Token| match token.text.as_str() {
        "on" => line.join().is_some(),
        "=" => line.indent == 0 && line.word(0) == "source",
        "ensure" => true,
        _ => false,
    };
    let end = line.tokens.iter().position(ends).unwrap_or(line.tokens.len());
    line.tokens.get(..end).unwrap_or_default()
}

fn joined(tokens: &[Token]) -> String {
    tokens.iter().map(|token| token.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// What `line` brings in, as one text.
fn brought_text(line: &Line) -> String {
    joined(brought(line))
}

/// The word before the `join` of a JOIN, `inner` of an `asof inner join` too.
fn kind(line: &Line) -> &str {
    line.join().and_then(|at| at.checked_sub(1)).map_or("", |at| line.word(at))
}

/// Whether a statement pairs the columns of its sides by their place.
fn pairs(line: &Line) -> bool {
    matches!(line.word(0), "union" | "intersect" | "except")
}

/// Whether `line` introduces the name at `at`: `NAME = value` or `NAME: type`.
fn introduces(line: &Line, at: usize) -> bool {
    match line.word(at + 1) {
        "=" => line.word(at + 2) != "=",
        ":" => true,
        _ => false,
    }
}

/// The names that `line` introduces. `select:` and the other clauses are none; of a shape or of a
/// table, `NAME:` is one of its `fields`.
fn introduced(line: &Line, fields: bool) -> impl Iterator<Item = &str> {
    let names =
        line.tokens.iter().enumerate().filter(move |(at, token)| {
            token.word && introduces(line, *at) && (fields || *at > 0 || line.word(1) != ":")
        });
    names.map(|(_, token)| token.text.as_str())
}

/// The names of the parameters that `header` writes, each with its part of the header.
fn parameters(header: &Line) -> Vec<(&str, &[Token])> {
    let mut found = Vec::new();
    if header.word(2) != "(" {
        return found;
    }
    let (mut depth, mut start, mut names) = (1, 3, Vec::new());
    for (at, token) in header.tokens.iter().enumerate().skip(3) {
        match token.text.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            _ => {}
        }
        if depth == 0 || (depth == 1 && token.text == ",") {
            let written = header.tokens.get(start..at).unwrap_or_default();
            names.push(header.word(start));
            // `l, r: Order` gives both the one type.
            if header.word(start + 1) == ":" {
                found.extend(names.drain(..).map(|name| (name, written)));
            }
            start = at + 1;
        }
        if depth == 0 {
            break;
        }
    }
    found
}

impl<'a> Walk<'a> {
    fn new(lines: &'a [Line], shows: Shows, filters: bool, fields: &'a HashSet<String>) -> Self {
        let mut tops: HashMap<&str, Vec<Top<'_>>> = HashMap::new();
        for (at, line) in lines.iter().enumerate().filter(|(_, line)| line.indent == 0) {
            match line.word(0) {
                "from" => {
                    let Some(module) = path(line.word(1)) else { continue };
                    for (_, name, local) in imports(line) {
                        tops.entry(local).or_default().push(Top::Import(module, name));
                    }
                }
                "export" => {}
                name if line.word(1) == ":" => tops.entry(name).or_default().push(Top::Block(at)),
                _ => tops.entry(line.word(1)).or_default().push(Top::Block(at)),
            }
        }
        let every = shows.columns || fields.contains(EVERY);
        Self {
            lines,
            tops,
            own: HashMap::new(),
            around: Vec::new(),
            bound: HashMap::new(),
            fields,
            names: every.then_some(EVERY).into_iter().collect(),
            left: Vec::new(),
            blocks: BTreeSet::new(),
            found: Behind {
                shows,
                filters,
                held: BTreeMap::from([(NAMES.to_owned(), Held::default())]),
                imports: BTreeSet::new(),
                names: HashSet::new(),
            },
        }
    }

    fn name(&mut self, name: &'a str) {
        if self.names.insert(name) {
            self.left.push(name);
        }
    }

    fn held(&mut self, holder: &str) -> &mut Held {
        self.found.held.entry(holder.to_owned()).or_default()
    }

    /// The statement `by` in `holder` introduces `name`.
    fn introduce(&mut self, holder: &str, name: &str, by: String) {
        *self.held(holder).introduced.entry((name.to_owned(), by)).or_default() += 1;
    }

    /// The tokens of a statement in `clause` count, and so does what introduces each of its names.
    fn add(&mut self, holder: &str, clause: &str, tokens: &'a [Token]) {
        self.held(holder).statements.insert(format!("{clause} {}", joined(tokens)));
        for token in tokens.iter().filter(|token| token.word) {
            self.name(&token.text);
        }
    }

    /// A line that brings in rows or a value counts, a filter that it holds only by what it compares.
    fn line(&mut self, holder: &str, clause: &str, line: &'a Line) {
        let brought = brought(line);
        self.add(holder, clause, brought);
        if pairs(line) {
            self.names.insert(EVERY);
        }
        self.join(holder, clause, line, true);
    }

    /// Keep the JOIN `line` in its place: what it brings in if its rows `count`, and what an inner
    /// one compares, itself or by the relationship that it calls.
    fn join(&mut self, holder: &str, clause: &str, line: &'a Line, count: bool) {
        if line.join().is_none() {
            return;
        }
        let leaves_out = matches!(kind(line), "right" | "full");
        let mut on = line.tokens.get(brought(line).len()..).unwrap_or_default();
        if kind(line) != "inner" {
            on = &[];
        }
        let mut fields = Vec::new();
        for (at, token) in on.iter().enumerate().filter(|(_, token)| token.word && !_is_lexer_word(&token.text)) {
            match on.get(at + 1).map_or("", |next| next.text.as_str()) {
                "." => {}
                "(" => self.name(&token.text),
                _ => fields.push(token.text.clone()),
            }
        }
        let brought = if count || leaves_out { brought_text(line) } else { String::new() };
        let on = format!("{clause} {}", joined(on));
        self.held(holder).joins.insert(line.start, Join { brought, leaves_out, on, fields });
    }

    /// The lines under the one at `at`, by their place.
    fn under(&self, at: usize) -> impl Iterator<Item = (usize, &'a Line)> + use<'a> {
        let lines = self.lines;
        let indent = lines.get(at).map_or(0, |line| line.indent);
        (at + 1..lines.len()).map(|at| (at, &lines[at])).take_while(move |(_, line)| line.indent > indent)
    }

    /// What is in the statement at `at`, for [`Self::block`]: one of the word's own declaration
    /// with each relation `let` that holds it, by its name or by its place around the word, and with
    /// the statement of a `change` that holds it.
    fn holder(&self, at: usize) -> String {
        let Some(head) = self.lines.get(at) else { return String::new() };
        if head.indent == 0 {
            return format!("{} {}", head.word(0), head.word(1));
        }
        let place = |at: usize| match self.around.iter().position(|around| *around == at) {
            Some(level) => level.to_string(),
            None => self.lines.get(at).map_or("", |line| line.word(1)).to_owned(),
        };
        let within: Vec<String> = bodies(self.lines, at, head.indent).into_iter().map(place).collect();
        let above = self.lines.get(..at).and_then(|lines| lines.iter().rfind(|line| line.indent < head.indent));
        let changes = |line: &&Line| matches!(line.word(0), "create" | "insert" | "update" | "delete");
        let table = above.filter(changes).map(brought_text).unwrap_or_default();
        format!("own {} {} in {} {table}", head.indent, head.word(1), within.join(" "))
    }

    /// Whether the declaration at `at` is a `shape` or a `model`, of which the lines count whose names
    /// something here reads.
    fn listed(&self, at: usize) -> bool {
        self.lines
            .get(at)
            .is_some_and(|line| line.indent == 0 && matches!(line.word(0), "shape" | "model") && line.word(1) != ":")
    }

    /// The lines that count of those under the one at `at`, each with the bodies and the clause that
    /// it is in: of a shape or a model the fields and members that something here reads, and of a
    /// relation all but its filters.
    fn counted(&self, at: usize) -> Vec<(String, &'a Line)> {
        let Some(head) = self.lines.get(at) else { return Vec::new() };
        let Shows { value, columns, .. } = self.found.shows;
        let listed = self.listed(at);
        // A signature is all that a function shows.
        if !(listed || value || columns || head.word(0) == "enum") {
            return Vec::new();
        }
        // A relation has the name of its model, whose members only the model shows.
        let every = self.names.contains(EVERY) && (head.word(0) != "model" || self.found.shows.members);
        let mut counted = Vec::new();
        let mut above = vec![head];
        let mut passed = None;
        for (_, line) in self.under(at) {
            if passed.is_some_and(|indent| line.indent > indent) {
                continue;
            }
            passed = None;
            while above.last().is_some_and(|above| above.indent >= line.indent) {
                above.pop();
            }
            let within = |above: &&Line| match above.relation() {
                true => format!("{} {}", above.word(0), above.word(1)),
                false => above.word(0).to_owned(),
            };
            let clause = above.iter().skip(1).map(within).collect::<Vec<_>>().join(" ");
            above.push(line);
            if listed {
                let field = line.word(0);
                if every || self.names.contains(field) || self.fields.contains(field) {
                    counted.push((clause, line));
                }
                continue;
            }
            // A field or a row can have the name `order`.
            let named = matches!(line.word(1), "" | "." | "," | "=");
            let filter = !self.found.filters && FILTERS.contains(&line.word(0)) && !named;
            if filter || line.word(0) == "values" {
                passed = Some(line.indent);
            }
            if !filter {
                counted.push((clause, line));
            }
        }
        counted
    }

    /// The statement at `at` with what counts under it. The lines of a shape or a model wait for the
    /// names.
    fn block(&mut self, at: usize) {
        let Some(head) = self.lines.get(at) else { return };
        if !self.blocks.insert(at) {
            return;
        }
        let holder = self.holder(at);
        self.line(&holder, "", head);
        if !self.listed(at) {
            self.lines_of(at);
            self.introduced_by(at);
        }
    }

    /// The lines that count under the statement at `at`.
    fn lines_of(&mut self, at: usize) {
        let holder = self.holder(at);
        for (clause, line) in self.counted(at) {
            match self.found.filters {
                true => self.add(&holder, &clause, &line.tokens),
                false => self.line(&holder, &clause, line),
            }
        }
    }

    /// The names that the lines under the statement at `at` introduce; a shape has fields alone.
    fn introduced_by(&mut self, at: usize) {
        let holder = self.holder(at);
        for (_, line) in self.counted(at) {
            introduced(line, false).for_each(|name| self.introduce(&holder, name, brought_text(line)));
        }
    }

    /// Follow every name to what introduces it.
    fn finish(mut self) -> Behind {
        loop {
            while let Some(name) = self.left.pop() {
                for at in self.own.get(name).cloned().unwrap_or_default() {
                    let by = self.lines.get(at).map(brought_text).unwrap_or_default();
                    self.introduce(NAMES, name, format!("{} {by}", self.holder(at)));
                    self.block(at);
                }
                // A line can name two rows alike: each stays in its place.
                for (place, tokens) in self.bound.get(name).cloned().unwrap_or_default().into_iter().enumerate() {
                    self.introduce(NAMES, name, joined(tokens));
                    self.add("bound", &place.to_string(), tokens);
                }
                for top in self.tops.remove(name).unwrap_or_default() {
                    match top {
                        Top::Block(at) => {
                            self.introduce(NAMES, name, self.holder(at));
                            self.block(at);
                        }
                        Top::Import(module, declared) => {
                            let by = format!("import {module} {declared}");
                            self.held(NAMES).statements.insert(format!("{name} {by}"));
                            self.introduce(NAMES, name, by);
                            self.found.imports.insert((module.to_owned(), declared.to_owned()));
                        }
                    }
                }
            }
            for at in self.blocks.clone().into_iter().filter(|at| self.listed(*at)).collect::<Vec<_>>() {
                self.lines_of(at);
            }
            if self.left.is_empty() {
                break;
            }
        }
        for at in self.blocks.clone() {
            if self.lines.get(at).is_some_and(|head| head.word(0) == "model") {
                self.introduced_by(at);
            }
            // The members of an enum are shown in their order.
            if self.names.contains(EVERY) || self.lines.get(at).is_some_and(|head| head.word(0) == "enum") {
                let lines: Vec<String> = self.counted(at).iter().map(|(_, line)| brought_text(line)).collect();
                let holder = self.holder(at);
                self.held(&holder).statements.insert(lines.join(" ; "));
            }
        }
        if self.found.filters {
            // Premises stand in the order of the declarations.
            let order: Vec<String> = self.blocks.iter().map(|at| self.holder(*at)).collect();
            self.held("order").statements.insert(order.join(" "));
        }
        self.found.names = self.names.into_iter().map(str::to_owned).collect();
        self.found
    }
}

/// What the answer at the word that starts at `at` of `text` rests on.
pub fn behind_word(text: &[char], at: usize, shows: Shows) -> Option<Behind> {
    let (lines, fields) = (lines(text), HashSet::new());
    let index = lines.partition_point(|line| line.start <= at).checked_sub(1)?;
    let line = lines.get(index)?;
    let place = line.tokens.iter().position(|token| token.start == at)?;
    let top = lines.get(..=index)?.iter().rposition(|line| line.indent == 0)?;
    let header = lines.get(top)?;
    let mut walk = Walk::new(&lines, shows, shows.columns && (index == top || shows.keys), &fields);

    // What the word is here: in which declaration and clause, before a dot, a name that it
    // introduces, a call.
    let clause = lines.get(..index)?.iter().rev().find(|above| above.indent < line.indent);
    let clause = clause.map_or("", |above| above.word(0));
    let own = Some(line.word(0)).filter(|word| place > 0 && _is_lexer_word(word)).unwrap_or_default();
    // A member says of which enum it is.
    let holder = if header.word(0) == "enum" { header.word(1) } else { "" };
    let dotted = place.checked_sub(2).filter(|_| line.word(place - 1) == ".");
    let owner = dotted.map_or("", |owner| line.word(owner));
    // The names before it: an input, or a path of a model of one, then paths from there.
    let steps = |at: &usize| at.checked_sub(2).filter(|_| line.word(at - 1) == ".");
    let first = std::iter::successors(dotted, steps).last();
    let next = match line.word(place + 1) {
        next @ ("." | "(") => next,
        _ if introduces(line, place) => "=",
        _ => "",
    };
    // An output shows what it reads, a word of a value does not.
    let before_it = first.unwrap_or(place).checked_sub(1).map_or("", |at| line.word(at));
    let before = line.tokens.get(..place).unwrap_or_default();
    let count = |signs: [&str; 2]| before.iter().filter(|token| signs.contains(&token.text.as_str())).count();
    let alone = count(["(", "["]) == count([")", "]"])
        && matches!(before_it, "" | "," | ":" | "select" | "distinct")
        && matches!(line.word(place + 1), "" | ",");
    let context = format!("{} {holder} {clause} {own} {owner} {next} {alone}", header.word(0));
    walk.held("word").statements.insert(context);
    walk.name(line.word(place));
    first.into_iter().flat_map(|first| (first..place).step_by(2)).for_each(|step| walk.name(line.word(step)));
    // An item of a model reads the rows of its relation.
    if header.word(0) == "model" {
        walk.name(header.word(1));
    }

    for (name, written) in parameters(header) {
        walk.bound.entry(name).or_default().push(written);
    }
    // Whether the row before the dot is one of `group` or of a path, which the inputs of the body
    // bring in.
    let mut grouped = false;
    let head = first.map_or("", |first| line.word(first));
    // How deep in parentheses each token stands: a row is read where they do not end between the two.
    let depths = line.tokens.iter().scan(0, |depth, token| {
        let here = *depth;
        *depth += i32::from(token.text == "(") - i32::from(token.text == ")");
        Some(here)
    });
    let depths: Vec<i32> = depths.collect();
    let mut rows = Vec::new();
    for (at, _) in line.tokens.iter().enumerate().filter(|(_, token)| token.text == "for") {
        let end = if line.word(at + 4) == "." { at + 6 } else { at + 4 };
        if let (Some(row), "in") = (line.tokens.get(at..end), line.word(at + 2)) {
            walk.bound.entry(line.word(at + 1)).or_default().push(row);
            let read = line.word(at + 3);
            let named = || lines.iter().any(|line| line.word(0) == "let" && line.word(1) == read);
            let relation = end == at + 4 && read != "group" && (walk.tops.contains_key(read) || named());
            grouped |= line.word(at + 1) == head && !relation;
            // A name without a dot can be a column of that row.
            if dotted.is_none() {
                walk.name(line.word(at + 1));
                let between = depths.get(at.min(place)..=at.max(place)).unwrap_or_default();
                if between.iter().all(|depth| depths.get(at).is_some_and(|row| depth >= row)) {
                    rows.push(joined(row));
                }
            }
        }
    }
    walk.held("word").statements.insert(format!("rows {}", rows.join(" ; ")));
    for (at, line) in walk.under(top) {
        for name in introduced(line, matches!(header.word(0), "shape" | "change")) {
            walk.own.entry(name).or_default().push(at);
        }
    }
    match header.word(0) {
        "from" => {
            let module = path(header.word(1))?;
            for (_, name, _) in imports(header).into_iter().filter(|(_, name, _)| *name == line.word(place)) {
                walk.tops.entry(name).or_default().push(Top::Import(module, name));
            }
        }
        "change" => {
            // The statements up to its own that name its table made the columns, in their order.
            let indent = lines.get(top + 1).map_or(0, |line| line.indent);
            let above =
                lines.iter().enumerate().take(index + 1).skip(top + 1).filter(|(_, line)| line.indent == indent);
            let above: Vec<(usize, &Line)> = above.collect();
            let table = above.last().map_or("", |(_, own)| own.word(if own.word(0) == "update" { 1 } else { 2 }));
            let names = |(_, line): &(usize, &Line)| line.tokens.iter().any(|token| token.text == table);
            let made: Vec<(usize, &Line)> = above.into_iter().filter(names).collect();
            // Two of them can create it, each with a column of the word's name.
            let column = |(_, under): &(usize, &Line)| shows.columns || under.word(0) == line.word(place);
            let with_column = |(at, made): &(usize, &'_ Line)| {
                let columns = walk.under(*at).filter(column).map(|(_, line)| joined(&line.tokens));
                [vec![joined(&made.tokens)], columns.collect()].concat().join(" , ")
            };
            let order = made.iter().map(with_column).collect::<Vec<_>>().join(" ; ");
            walk.held("change").statements.insert(order);
            made.into_iter().for_each(|(_, line)| walk.add("change", "", &line.tokens));
        }
        _ => {}
    }
    if line.word(place) == "self" {
        walk.add("self", "", brought(line));
        walk.add("self", "", brought(header));
    }
    let bodies = bodies(&lines, index, line.indent);
    walk.around.clone_from(&bodies);
    if let Some(&body) = bodies.first() {
        // A window reads the outputs of the whole `select` around it.
        let holds = |line: &Line| line.tokens.iter().any(|token| token.text == "window");
        let mut indent = line.indent;
        let mut around = lines.get(body + 1..index).unwrap_or_default().iter().rev().filter(|above| {
            let holds = above.indent < indent;
            indent = indent.min(above.indent);
            holds
        });
        let window = before.iter().any(|token| token.text == "window") || around.any(holds);
        let until = if window { lines.len() } else { index };
        if window || reads_outputs(&lines, body, (index, line.indent), Some(line)) {
            for (at, name) in written(&lines, body, until).unwrap_or_default() {
                walk.own.entry(name).or_default().push(at);
            }
        }
    }
    if shows.value {
        for (level, body) in bodies.into_iter().enumerate() {
            let brings = |line: &&Line| {
                let word = line.word(0);
                line.join().is_some() || pairs(line) || matches!(word, "from" | "capture" | "values")
            };
            let holder = format!("body {level}");
            walk.held(&holder);
            // A JOIN and a `where` before one read the columns as the JOINs above them leave them.
            let ends = level == 0 && (line.join().is_some() || line.word(0) == "where");
            let above = |input: &&Line| !ends || input.join().is_none() || input.start <= line.start;
            let inputs: Vec<&Line> = self::body(&lines, body).into_iter().filter(brings).filter(above).collect();
            let names = |input: &Line| input.tokens.iter().any(|token| token.text == head);
            // A path of a model stands behind any of them.
            let path = !walk.bound.contains_key(head) && !inputs.iter().any(|input| names(input));
            // A `from` that is deeper is a side of a set operation, or of a `let` without its name.
            let indent = lines.get(body + 1).map_or(0, |line| line.indent);
            for &input in &inputs {
                let clause = if input.indent > indent { "in" } else { "" };
                // A name behind a dot is of one row: of the others only a JOIN can matter that
                // leaves that row out.
                let other = dotted.is_some() && !grouped && !path && !names(input);
                if std::ptr::eq(input, line) {
                    // A JOIN compares the fields as they were before it.
                    walk.add(&holder, clause, brought(line));
                } else if other && !pairs(input) {
                    walk.join(&holder, clause, input, false);
                } else {
                    walk.line(&holder, clause, input);
                }
            }
            if inputs.iter().any(|input| pairs(input)) {
                let inputs: Vec<String> = inputs.into_iter().map(brought_text).collect();
                walk.held(&holder).statements.insert(inputs.join(" ; "));
            }
        }
    }
    Some(walk.finish())
}

/// Where each relation `let` and the declaration that hold the place `at` of `text` start, with
/// their kinds and names, the innermost first.
pub fn holders(text: &[char], at: usize) -> Vec<(usize, String)> {
    let lines = lines(text);
    let Some(index) = lines.partition_point(|line| line.start <= at).checked_sub(1) else { return Vec::new() };
    let mut found = bodies(&lines, index, lines[index].indent);
    let top = lines[..=index].iter().rposition(|line| line.indent == 0);
    found.extend(top.filter(|top| !found.contains(top)));
    found.into_iter().map(|at| (lines[at].start, format!("{} {}", lines[at].word(0), lines[at].word(1)))).collect()
}

/// What the declarations of `names` in `module` rest on, for the answer that rests on `reader` in
/// the modules that import them; `read` are the fields that these read.
pub fn behind_names(module: &Module, names: &BTreeSet<String>, reader: &Behind, read: &HashSet<String>) -> Behind {
    let mut walk = Walk::new(&module.0, reader.shows, reader.filters, read);
    names.iter().for_each(|name| walk.name(name));
    walk.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"from "models.pietto" import (source customers, def twice as double)

type Money = Decimal(9, 2)

shape Order:
    id: Int
    buyer: Int
    amount: Money

source orders: Order = postgres.table("shop.orders")

query paid:
    let c = customers
    from orders
    left join c on orders.buyer == c.id
    let net = double(amount)
    where net > 1
    select:
        orders.id
        c.name
        net

query late(least: Int):
    from paid
    where net > least
    select id
"#;
    const VALUE: Shows = Shows { value: true, columns: false, keys: false, members: false };

    /// Whether the answer at `word` of the last line that holds `line` stands after `edit`.
    fn stands(line: &str, word: &str, shows: Shows, edit: (&str, &str)) -> bool {
        stands_in(TEXT, (line, word), shows, edit)
    }

    fn stands_in(text: &str, (line, word): (&str, &str), shows: Shows, edit: (&str, &str)) -> bool {
        let behind = |text: &str| {
            let at = text.rfind(line)? + line.rfind(word)?;
            behind_word(&text.chars().collect::<Vec<_>>(), text.get(..at)?.chars().count(), shows)
        };
        assert_eq!(text.matches(edit.0).count(), 1, "{edit:?}");
        let (was, now) = (behind(text), behind(&text.replace(edit.0, edit.1)));
        assert!(was.is_some() && now.is_some(), "{edit:?}");
        was.zip(now).is_some_and(|(was, now)| was.stands(&now, &was.names))
    }

    /// A column rests on what brings in its rows, and on each declaration behind it.
    #[test]
    fn a_column_rests_on_its_rows() {
        for edit in [
            ("from orders", "from customers"),
            ("let c = customers", "let c = orders"),
            ("left join c", "full join c"),
            ("orders: Order", "orders: Customer"),
            ("amount: Money", "amount: Int"),
            ("Decimal(9, 2)", "Decimal(9, 3)"),
            ("source customers", "source buyers as customers"),
            ("    where net > 1", "    right join paid on net > 1"),
        ] {
            assert!(!stands("double(amount)", "amount", VALUE, edit), "{edit:?}");
        }
        for edit in [
            ("where net > 1", "where net >"),
            ("orders.buyer == c.id", "orders.buyer =="),
            ("buyer: Int", "buyer: Text"),
            ("    where net > 1", "    inner join paid on net > 1"),
            ("def twice", "def thrice"),
            ("from paid", "from pad"),
            ("amount: Money", "amount: Money\n    note: Text"),
        ] {
            assert!(stands("double(amount)", "amount", VALUE, edit), "{edit:?}");
        }
    }

    /// What a value was computed from is behind it, in an upstream relation too.
    #[test]
    fn a_value_rests_on_what_it_is_computed_from() {
        for edit in [
            ("from orders", "from customers"),
            ("double(amount)", "double(id)"),
            ("def twice", "def thrice"),
            ("amount: Money", "amount: Int"),
        ] {
            assert!(!stands("where net > least", "net", VALUE, edit), "{edit:?}");
        }
        assert!(stands("where net > least", "net", VALUE, ("where net > 1", "where")));
        // A parameter rests on its declaration alone.
        let shown = Shows { value: false, columns: false, keys: false, members: false };
        assert!(stands("where net > least", "least", shown, ("from paid", "from orders")));
        assert!(!stands("where net > least", "least", shown, ("least: Int", "least: Text")));
    }

    /// The `on` of an inner JOIN leaves out the rows without a value that it compares.
    #[test]
    fn a_column_rests_on_the_inner_joins_that_compare_it() {
        let inner = TEXT.replace("left join c", "inner join c");
        let edit = ("orders.buyer == c.id", "orders.amount == c.id");
        let amount = ("double(amount)", "amount");
        assert!(!stands_in(&inner, amount, VALUE, edit));
        assert!(!stands_in(&inner.replace(edit.0, edit.1), amount, VALUE, (edit.1, edit.0)));
        assert!(stands_in(&inner, ("c.name", "name"), VALUE, edit));
        assert!(stands_in(TEXT, amount, VALUE, edit));
        assert!(!stands_in(&inner.replace("inner join", "asof inner join"), amount, VALUE, edit));
        let called = inner.replace(edit.0, "Buyer(orders, c)");
        let called = format!("relationship Buyer(o: Order, c: Order):\n    {}\n\n{called}", edit.0);
        assert!(!stands_in(&called, amount, VALUE, edit));
        // Its own condition compares the fields as they were before it.
        assert!(stands_in(&inner, ("orders.buyer ==", "buyer"), VALUE, ("== c.id", "== c.")));
    }

    const SIDES: &str = r#"enum Status:
    draft
    paid

shape Left:
    id: Int

shape Right:
    other: Int
    more: Int

source lhs: Left = postgres.table("lhs")
source rhs: Right = postgres.table("rhs")

table both:
    union all:
        from lhs
        from rhs

query result:
    from both
    group by id
    select:
        id
        n = count()
    order by id
"#;

    /// A set operation pairs its columns by place: each field of its sides counts, in its order.
    #[test]
    fn a_column_of_a_set_operation_rests_on_every_field_of_its_sides() {
        let id = ("group by id", "id");
        for edit in [
            ("other: Int", "other: Text"),
            ("    other: Int\n    more: Int", "    more: Int\n    other: Int"),
            ("from lhs\n        from rhs", "from rhs\n        from lhs"),
        ] {
            assert!(!stands_in(SIDES, id, VALUE, edit), "{edit:?}");
        }
        assert!(stands_in(SIDES, id, VALUE, ("n = count()", "n = coun(")));
    }

    const MODEL: &str = r#"shape Person:
    pid: Int
    name: Text
    person_key = unique(pid)

shape Order:
    oid: Int
    buyer: Int
    amount: Int

source people: Person = postgres.table("people")

source orders: Order = postgres.table("orders")

model people:
    tall = pid > 3

model orders:
    person = people on person.pid == buyer
    total = sum(amount)
    count = count()
    share = total / count

query shown:
    from orders
    where any(p.pid > 1 for p in person)
    group by person.name
    select:
        person.name
        orders.total
        share
"#;

    /// A field over a path rests on the path, and a member on what it reads, not on the others.
    #[test]
    fn a_member_rests_on_the_model() {
        let name = ("        person.name", "name");
        let total = ("orders.total", "total");
        let share = ("        share", "share");
        let person = ("        person.name", "person");
        for (edit, broken) in [
            (("person.pid == buyer", "person.pid == oid"), vec![name, person]),
            (("person = people", "person = orders"), vec![name, person]),
            (("sum(amount)", "max(amount)"), vec![total, share]),
            (("    count = count()", "    count = sum(oid)"), vec![share]),
            (("amount: Int", "amount: Text"), vec![total, share]),
            (("    name: Text", "    name: Int"), vec![name]),
            (("    from orders", "    from people"), vec![name, person, total, share]),
            (("model orders", "model ordered"), vec![name, person, total, share]),
        ] {
            for word in [name, person, total, share] {
                assert_eq!(!stands_in(MODEL, word, VALUE, edit), broken.contains(&word), "{edit:?} {word:?}");
            }
        }
        // What a path reaches follows from the keys: the hover of one rests on them.
        let keys = Shows { columns: true, keys: true, ..VALUE };
        let key = ("    person_key = unique(pid)\n", "");
        assert!(stands_in(MODEL, person, VALUE, key) && !stands_in(MODEL, person, keys, key));
        // Another item with the name of one, and one with a name that nothing here reads.
        let item = |name: &str| format!("    {name} = count()\n    share =");
        assert!(!stands_in(MODEL, total, VALUE, ("    share =", &item("total"))));
        assert!(stands_in(MODEL, total, VALUE, ("    share =", &item("other"))));
        // The rows of a path in a test, and an item of the model itself.
        let row = ("where any(p.pid", "pid");
        assert!(!stands_in(MODEL, row, VALUE, ("person = people", "person = orders")));
        assert!(stands_in(MODEL, row, VALUE, ("sum(amount)", "max(amount)")));
        let read = ("share = total / count", "total");
        assert!(!stands_in(MODEL, read, VALUE, ("sum(amount)", "max(amount)")));
        assert!(!stands_in(MODEL, ("sum(amount)", "amount"), VALUE, ("orders: Order", "orders: Person")));
        assert!(stands_in(MODEL, read, VALUE, ("tall = pid > 3", "tall = pid >")));
    }

    /// An output without a name of its own has that of the last step, and rests on every step before
    /// it; a window reads the outputs around it.
    #[test]
    fn an_output_rests_on_the_steps_that_it_is_read_through() {
        let text = MODEL
            .replace("    tall =", "    chief = people on chief.pid == people.pid\n    tall =")
            .replace("        person.name\n        orders.total", "        person.chief.name\n        orders.total");
        let text = [&text, "        place = rank() window(order by total)\n    order by name\n"].concat();
        let (name, total) = (("order by name", "name"), ("(order by total", "total"));
        for (edit, broken) in [
            (("    name: Text", "    name: Int"), vec![name]),
            (("chief = people", "chief = orders"), vec![name]),
            (("person = people", "person = orders"), vec![name]),
            (("        person.chief.name\n", ""), vec![name]),
            (("        orders.total\n", ""), vec![total]),
            (("tall = pid > 3", "tall = pid > 4"), vec![]),
        ] {
            for word in [name, total] {
                assert_eq!(!stands_in(&text, word, VALUE, edit), broken.contains(&word), "{edit:?} {word:?}");
            }
        }
        // Also in a window over several lines, and of an output below it.
        let block = "        orders.total\n        place = rank() window:\n            order by total\n";
        let moved = "        place = rank() window:\n            order by total\n        orders.total\n";
        for select in [block, moved] {
            let text = MODEL.replace("        orders.total\n", select);
            let gone = ("        orders.total\n", "");
            assert!(!stands_in(&text, ("            order by total", "total"), VALUE, gone), "{select}");
        }
    }

    /// A row and a field can have the name `order`: their lines are no `order by`.
    #[test]
    fn a_row_with_the_name_order_is_no_filter() {
        let near = "\nrelationship Near(order: Order, c: Order):\n    order.buyer == c.id\n\nquery called:\n    \
                    from orders\n    let flag = any(Near(orders, o) for o in orders)\n    where flag\n    select:\n        \
                    order = id\n        id\n\nquery last:\n    from called\n    where order > 1\n    select id\n";
        let text = [TEXT, near].concat();
        assert!(!stands_in(&text, ("where flag", "flag"), VALUE, ("order.buyer == c.id", "order.amount == c.id")));
        assert!(!stands_in(&text, ("where order", "order"), VALUE, ("order = id", "order = buyer")));
        assert!(stands_in(&text, ("where order", "order"), VALUE, ("where flag", "where")));
    }

    /// A name in `order by` can be an output, and the columns of a relation are those of its `select`.
    #[test]
    fn a_line_counts_in_its_clause() {
        let gone = ("        id\n        n =", "        n =");
        assert!(!stands_in(SIDES, ("order by id", "id"), VALUE, gone));
        assert!(!stands_in(
            SIDES,
            ("query result", "result"),
            Shows { value: false, columns: true, keys: false, members: false },
            gone
        ));
        assert!(stands_in(SIDES, ("group by id", "id"), VALUE, gone));
        let renamed = ("enum Status", "enum State");
        assert!(!stands_in(
            SIDES,
            ("    paid", "paid"),
            Shows { value: false, columns: false, keys: false, members: false },
            renamed
        ));
    }

    /// The word itself keeps its owner and its part in the statement.
    #[test]
    fn a_word_keeps_its_owner() {
        assert!(!stands("id\n        c.name", "id", VALUE, ("        orders.id", "        c.id")));
        assert!(!stands("select id", "id", VALUE, ("select id", "select id = net")));
        assert!(!stands("name\n        net", "name", VALUE, ("        c.name", "        name")));
        assert!(!stands("net > least", "net", VALUE, ("where net > least", "having net > least")));
        // Behind a dot the row before it counts, and a JOIN that leaves that row out.
        for (edit, stands) in [
            (("from orders", "from paid"), true),
            (("orders: Order", "orders: Customer"), true),
            (("left join c", "inner join c"), false),
            (("let c = customers", "let c = orders"), false),
            (("    where net > 1", "    right join paid on net > 1"), false),
        ] {
            assert_eq!(self::stands("c.name\n        net", "name", VALUE, edit), stands, "{edit:?}");
        }
    }

    /// A list of columns changes with a new one, and a relation's own name shows its premises.
    #[test]
    fn a_list_rests_on_every_column() {
        let columns = Shows { value: false, columns: true, keys: false, members: false };
        for edit in [("c.name", "name = c.id"), ("        c.name", "        c.name\n        buyer")] {
            assert!(!stands("from paid", "paid", columns, edit), "{edit:?}");
        }
        assert!(stands("from paid", "paid", columns, ("where net > 1", "where net > 2")));
        assert!(!stands("query paid", "paid", columns, ("where net > 1", "where net > 2")));
        let sources = TEXT
            .replace("(source customers, def twice", "(def twice")
            .replace("query paid", "source customers: Order = postgres.table(\"shop.customers\")\n\nquery paid");
        let (first, last) = ("source orders", "source customers");
        let swapped = sources.replace(first, "source old").replace(last, first).replace("source old", last);
        let behind = |text: &str| {
            let at = text.rfind("query paid")? + "query ".len();
            behind_word(&text.chars().collect::<Vec<_>>(), at, columns)
        };
        assert_eq!(behind(&sources).zip(behind(&swapped)).map(|(was, now)| was.stands(&now, &was.names)), Some(false));
        // A place to go to rests on no column.
        assert!(stands("from paid", "paid", Shows { columns: false, ..columns }, ("c.name", "name = c.id")));
    }

    /// A row that `for` names brings its relation in, and one of `group` what its body reads.
    #[test]
    fn a_column_rests_on_the_rows_of_a_for() {
        let text = TEXT.replace("where net > 1", "where any(name == \"a\" for who in customers)").replace(
            "query late",
            "query summed:\n    from orders\n    select total = sum(o.id for o in group if o.id > 1)\n\nquery late",
        );
        let any = ("any(name", "name");
        assert!(!stands_in(&text, any, VALUE, ("in customers", "in orders")));
        assert!(!stands_in(&text, any, VALUE, ("source customers", "source buyers as customers")));
        assert!(stands_in(&text, any, VALUE, ("for o in group", "for o in grou")));
        // Two rows of one name can stand in a line.
        let two = |first: &str, second: &str| format!("for who in {first}) and any(name == \"b\" for who in {second})");
        let twice = text.replace("for who in customers)", &two("customers", "paid"));
        let swapped = two("paid", "customers");
        assert!(!stands_in(&twice, ("any(name == \"a\"", "name"), VALUE, (&two("customers", "paid"), &swapped)));
        // Two rows of other names too: a name without a dot is read from those around it, in their order.
        let other = |a: &str, b: &str| format!("{a}) and any(name == \"b\" {b})");
        let (who, one) = ("for who in customers", "for one in paid");
        let apart = text.replace("for who in customers)", &other(who, one));
        assert!(!stands_in(&apart, ("any(name == \"a\"", "name"), VALUE, (&other(who, one), &other(one, who))));
        let inner = text.replace("name == \"a\" for who in customers", &format!("any(name == \"a\" {who}) {one}"));
        let edit = (&*format!("{who}) {one}"), &*format!("{one}) {who}"));
        assert!(!stands_in(&inner, any, VALUE, edit));
        // A row beside them changes nothing.
        assert!(stands_in(&text, ("any(name == \"a\"", "name"), VALUE, ("for who in customers)", &other(who, one))));
        let group = ("sum(o.id", "id");
        for edit in [
            ("summed:\n    from orders", "summed:\n    from paid"),
            ("orders: Order", "orders: Customer"),
            ("shape Order:\n    id: Int", "shape Order:\n    id: Text"),
            ("for o in group", "for o in orders"),
        ] {
            assert!(!stands_in(&text, group, VALUE, edit), "{edit:?}");
        }
        assert!(stands_in(&text, group, VALUE, ("amount: Money", "amount: Int")));
    }

    const JOINS: &str = r#"
query joined:
    let c = customers
    let p = paid
    from orders
    inner join c on orders.buyer == c.id
    left join p on orders.buyer == p.id
    where orders.id > 1
    select:
        orders.id

query over:
    let up:
        from joined
        select id
    let low:
        from paid
        select id
    let other = low
    from up
    left join other on up.id == other.id
    where up.id > 2
    select up.id
"#;

    /// A JOIN changes the columns before it, in the word's own body and in a relation behind it.
    #[test]
    fn a_column_rests_on_the_order_of_the_joins() {
        let text = [TEXT, JOINS].concat();
        let (inner, left) = ("    inner join c on orders.buyer == c.id\n", "    left join p on orders.buyer == p.id\n");
        let (both, swapped) = ([inner, left].concat(), [left, inner].concat());
        let buyer = (left.trim_end(), "buyer");
        assert!(!stands_in(&text, buyer, VALUE, (&both, &swapped)));
        // A JOIN behind the word's own changes nothing there, whatever it is.
        let after = [&both, "    full join late on orders.id == late.id\n"].concat();
        assert!(stands_in(&text, buyer, VALUE, (&both, &after)));
        for word in [("where orders.id", "id"), ("where up.id", "id")] {
            assert!(!stands_in(&text, word, VALUE, (&both, &after)), "{word:?}");
            assert!(stands_in(&text, word, VALUE, (&both, &[&both, "    left join late on true\n"].concat())));
        }
        let full = [left, &inner.replace("inner", "full")].concat();
        let text = text.replace(&both, &full);
        let back = [&inner.replace("inner", "full"), left].concat();
        assert!(!stands_in(&text, ("where orders.id", "id"), VALUE, (&full, &back)));
        assert!(!stands_in(&text, ("where up.id", "id"), VALUE, (&full, &back)));
    }

    /// Statements of the same text are told apart by what holds them.
    #[test]
    fn a_statement_stays_where_it_is() {
        let text = [TEXT, JOINS].concat();
        let names = (
            "let up:\n        from joined\n        select id\n    let low:",
            "let low:\n        from joined\n        select id\n    let up:",
        );
        assert!(!stands_in(&text, ("where up.id", "id"), VALUE, names));
        let over = [&text, "\nquery last:\n    from over\n    where id > 3\n    select id\n"].concat();
        assert!(!stands_in(&over, ("where id > 3", "id"), VALUE, names));
        // So are two JOINs that differ in their `on` alone.
        let part = |name: &str, on: &str| {
            format!(
                "    let {name}:\n        from orders\n        inner join customers on {on} == customers.id\n        select orders.id\n"
            )
        };
        let two = |first: &str, second: &str| [part(first, "orders.id"), part(second, "orders.buyer")].concat();
        let last = "    from up\n    where exists low\n    select id\n\nquery last:\n    from over\n    where id > 3\n    select id\n";
        let over = [TEXT, "\nquery over:\n", &two("up", "low"), last].concat();
        assert!(!stands_in(&over, ("where id > 3", "id"), VALUE, (&two("up", "low"), &two("low", "up"))));
        // The `from` under a `let` that lost its name is not the one of the query.
        let around = "\nquery around:\n    let first:\n        from orders\n        select id\n    from orders\n    \
                      where exists first\n    select id\n";
        let first = "    let first:\n        from orders\n        select id\n    from orders";
        let lost = "    let\n        from orders\n        select id\n    from customers";
        assert!(!stands_in(&[TEXT, around].concat(), ("select id", "id"), VALUE, (first, lost)));
        // An output shows what it reads, the same word in a value does not, nor between the commas
        // of a call.
        let shown = ("        orders.id\n        c.name", "        x = orders.id\n        c.name");
        assert!(!stands("orders.id\n        c.name", "id", VALUE, shown));
        let called = [TEXT, "\nquery called:\n    from orders\n    select x = max(buyer, id, 3)\n"].concat();
        let gone = ("select x = max(buyer, id, 3)", "select buyer, id, z = 3");
        assert!(!stands_in(&called, ("buyer, id, ", "id"), VALUE, gone));
        assert!(stands_in(&called, ("buyer, id, ", "id"), VALUE, ("select x = max(", "select y = 1, x = max(")));
    }

    /// Two relation `let`s can each have a row `let` of one name.
    #[test]
    fn a_let_stays_in_the_let_that_holds_it() {
        let body = |name: &str, value: &str, more: &str| {
            format!(
                "    let {name}:\n        from orders\n        let net = {value}\n        where net > {more}\n        select id\n"
            )
        };
        let (low, high) = (body("low", "amount", "1"), body("high", "id", "2"));
        let both = [low.as_str(), &high].concat();
        let text = [
            TEXT,
            "\nquery either:\n",
            &both,
            "    from orders\n    where exists low and exists high\n    select id\n",
        ]
        .concat();
        let swapped = [body("low", "id", "1"), body("high", "amount", "2")].concat();
        for line in ["where net > 1\n        select id", "where net > 2"] {
            assert!(!stands_in(&text, (line, "net"), VALUE, (&both, &swapped)), "{line}");
        }
        // The body around the word counts by its place: a new name changes nothing in it.
        let renamed = both.replace("let high", "let higher");
        assert!(stands_in(&text, ("where net > 2", "net"), VALUE, (&both, &renamed)));
    }

    /// A column of a `change` is what the statements above make of its own table.
    #[test]
    fn a_column_of_a_change_rests_on_the_statements_of_its_table() {
        let text = "change prepare:\n    create table notes:\n        key: Int\n        old: Int | None\n    \
                    create table marks:\n        key: Int | None\n    update notes:\n        where key == 1\n    \
                    update marks:\n        where key == 2\n    drop table marks\n";
        let stands = |word: (&str, &str), edit: (&str, &str)| stands_in(text, word, VALUE, edit);
        let (first, second) = (("where key == 1", "key"), ("where key == 2", "key"));
        assert!(!stands(first, ("update notes:", "update marks:")));
        assert!(!stands(second, ("update marks:", "update notes:")));
        let notes =
            "notes:\n        key: Int\n        old: Int | None\n    create table marks:\n        key: Int | None\n";
        let marks = notes.replace("notes", "\0").replace("marks", "notes").replace('\0', "marks");
        assert!(!stands(first, (notes, &marks)) && !stands(second, (notes, &marks)));
        // Two new names before it make its column another one, and what comes behind it makes none.
        let renamed =
            "    alter table notes rename column key to gone\n    alter table notes rename column old to key\n";
        assert!(!stands(first, ("    update notes:", &[renamed, "    update notes:"].concat())));
        assert!(stands(first, ("    update marks:", &[renamed, "    update marks:"].concat())));
        assert!(stands(first, ("drop table marks", "drop table mar")));
        assert!(stands(first, ("    update notes:", "    drop table others\n    update notes:")));
    }

    /// A table that the block creates twice has the columns of the last one before the word.
    #[test]
    fn a_column_of_a_change_rests_on_the_table_that_is_created_last() {
        let made = |first: &str, second: &str| {
            format!(
                "change prepare:\n    create table notes:\n        key: {first}\n        old: Int\n    \
                 update notes:\n        where key == 1\n    drop table notes\n    \
                 create table notes:\n        key: {second}\n        old: Int\n    update notes:\n        where key == 2\n"
            )
        };
        let (text, swapped) = (made("Int", "Int | None"), made("Int | None", "Int"));
        for line in ["where key == 1", "where key == 2"] {
            assert!(!stands_in(&text, (line, "key"), VALUE, (&text, &swapped)), "{line}");
        }
    }

    /// The members of an enum are shown in their order.
    #[test]
    fn an_enum_rests_on_the_order_of_its_members() {
        let name = ("enum Status", "Status");
        let shown = Shows { value: false, columns: false, keys: false, members: false };
        assert!(!stands_in(SIDES, name, shown, ("    draft\n    paid", "    paid\n    draft")));
        assert!(stands_in(SIDES, name, shown, ("    id: Int", "    id: Text")));
    }

    /// The first declaration is behind a byte order mark.
    #[test]
    fn a_byte_order_mark_is_no_word() {
        let text = format!("\u{feff}{}", TEXT.split_once("\n\n").map_or("", |(_, rest)| rest));
        assert!(!stands_in(&text, ("double(amount)", "amount"), VALUE, ("Decimal(9, 2)", "Decimal(9, 3)")));
    }

    /// A name that something else introduces now is another one.
    #[test]
    fn a_new_name_hides_an_older_one() {
        let shape = ("type Money = Decimal(9, 2)", "type Money = Decimal(9, 2)\n\nshape Int:\n    x: Text");
        assert!(!stands("least: Int", "Int", Shows { value: false, ..VALUE }, shape));
        assert!(!stands("select id", "id", VALUE, ("from paid", "from paid\n    let id = 1")));
        // Also of one that an output has already, and in a relation behind it.
        let output = SIDES.replace("        id\n        n", "        id = lower(id)\n        n");
        let new = ("    from both", "    from both\n    let id = 1");
        assert!(!stands_in(&output, ("order by id", "id"), VALUE, new));
        let net = "    let net = double(amount)";
        for (name, still) in [("amount", false), ("more", true)] {
            let added = format!("    let {name} = 1\n{net}");
            assert_eq!(stands("where net > least", "net", VALUE, (net, &added)), still, "{name}");
        }
    }
}

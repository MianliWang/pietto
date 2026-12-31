//! A rename is a proposed source edit. Follow exact declaration links, including
//! implicit SELECT names, then check the edited buffers and compare every binding.
//! No database object, contract or file is ever changed by the server.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::_editor_completion::{_is_lexer_word, is_identifier};
use pietto_project::_editor_facts::{EditorHint, EditorRole};
use pietto_syntax::parser_api::_MAX_SOURCE_UTF8_BYTES;

type Module = Option<PyStr>;

struct Document<'a> {
    uri: PyStr,
    open: Option<&'a _Document>,
    table: &'a _Lines,
    facts: &'a EditorFacts,
}

/// Each use has one declaration. A column introduced implicitly by `select id`
/// can itself name a declaration. Explicit aliases are separate bindings.
struct Bindings<'a> {
    words: HashMap<&'a SourceLocation, Option<&'a EditorUse>>,
    uses: HashMap<&'a SourceLocation, Vec<&'a EditorUse>>,
}

impl<'a> Bindings<'a> {
    fn new(snapshot: &'a _EditorSnapshot) -> Self {
        let mut words = HashMap::new();
        let mut uses = HashMap::<&SourceLocation, Vec<&EditorUse>>::new();
        for word in snapshot.facts.values().flat_map(|facts| &facts.uses) {
            words.entry(word.location.as_ref()).and_modify(|held| *held = None).or_insert(Some(word.as_ref()));
            if let Some(target) = &word.target {
                uses.entry(&target.location).or_default().push(word);
            }
        }
        Self { words, uses }
    }

    /// From a downstream reference to an implicit output, follow its name back
    /// to the actual binding. An ambiguous word, missing module or cycle stops here.
    fn binding(&self, at: &SourceLocation) -> Option<&'a EditorDeclaration> {
        let mut target = self.words.get(at)?.as_ref()?.target.as_deref()?;
        let mut seen = HashSet::new();
        while target.role == EditorRole::Output {
            let source = self.words.get(&*target.location)?.as_ref()?.target.as_deref()?;
            if source.location == target.location {
                break;
            }
            if !seen.insert(&target.location) || target.name != source.name {
                return None;
            }
            target = source;
        }
        matches!(target.role, EditorRole::Let | EditorRole::Field | EditorRole::Table | EditorRole::Output)
            .then_some(target)
    }

    fn changes(&self, target: &'a EditorDeclaration, docs: &IndexMap<Module, Document<'_>>) -> Option<Changes<'a>> {
        let mut changes = Changes::default();
        let inherited = (target.role == EditorRole::Table).then(|| table_scopes(target, docs));
        let mut pending = vec![target.location.as_ref()];
        while let Some(anchor) = pending.pop() {
            if !changes.bindings.insert(anchor) {
                continue;
            }
            for word in self.uses.get(anchor)? {
                let at = word.location.as_ref();
                if self.words.get(at)?.is_none() {
                    return None;
                }
                let doc = docs.get(&at.path)?;
                if identifier(doc.table, at)? != target.name {
                    continue;
                }
                if let Some(scopes) = &inherited {
                    // The token before `as` reads the exporting module's name.
                    // The alias and its readers use the importing module's name.
                    let import = doc.facts.scope.table_imports.get(&(at.line, at.column));
                    let scope = import.map_or(at.path.as_ref(), |(source, _)| Some(source));
                    if !scopes.contains(&scope) {
                        continue;
                    }
                }
                changes.sites.entry(&at.path).or_default().push(at);
                if self.uses.contains_key(at) {
                    pending.push(at);
                }
            }
        }
        for sites in changes.sites.values_mut() {
            sites.sort_unstable();
            sites.dedup();
            if sites.windows(2).any(|pair| pair[0].line == pair[1].line && pair[0].end_column > Some(pair[1].column)) {
                return None;
            }
        }
        Some(changes)
    }
}

/// Follow re-exports only through imports that inherit the table name. An
/// explicit alias stops the chain even if it reuses the original spelling.
fn table_scopes<'a>(
    target: &'a EditorDeclaration,
    docs: &'a IndexMap<Module, Document<'_>>,
) -> HashSet<Option<&'a PyStr>> {
    let mut readers = HashMap::<_, Vec<_>>::new();
    for (path, doc) in docs {
        for (source, name) in doc.facts.scope.table_imports.values() {
            if name.as_ref() == Some(&target.name) {
                readers.entry(Some(source)).or_default().push(path.as_ref());
            }
        }
    }
    let mut scopes = HashSet::new();
    let mut pending = vec![target.location.path.as_ref()];
    while let Some(path) = pending.pop() {
        if scopes.insert(path)
            && let Some(next) = readers.get(&path)
        {
            pending.extend(next);
        }
    }
    scopes
}

/// Check the complete token at the compiler's one-based code-point coordinates.
fn identifier(table: &_Lines, at: &SourceLocation) -> Option<String> {
    if at.end_line != Some(at.line) {
        return None;
    }
    let line = table.lines.get(usize::try_from(at.line).ok()?.checked_sub(1)?)?;
    let start = usize::try_from(at.column).ok()?.checked_sub(1)?;
    let width = usize::try_from(at.end_column?.checked_sub(at.column)?).ok()?;
    let mut chars = line.code_points().filter_map(char::from_u32);
    let continues = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if start > 0 && continues(chars.nth(start - 1)?) {
        return None;
    }
    let name: String = chars.by_ref().take(width).collect();
    (name.len() == width && is_identifier(&name) && !chars.next().is_some_and(continues)).then_some(name)
}

/// `hint` with the word `old` of its type as `new`: a nested type names its fields.
fn reworded(hint: Option<&EditorHint>, old: &str, new: &str) -> Option<EditorHint> {
    let continues = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut hint = hint?.clone();
    hint.value_type = hint.value_type.map(|text| {
        let parts = text.split_inclusive(|c| !continues(c)).map(|part| match part.strip_prefix(old) {
            Some(rest) if !rest.starts_with(continues) => format!("{new}{rest}"),
            _ => part.to_owned(),
        });
        parts.collect::<String>().into()
    });
    Some(hint)
}

#[derive(Default)]
struct Changes<'a> {
    bindings: HashSet<&'a SourceLocation>,
    sites: HashMap<&'a Module, Vec<&'a SourceLocation>>,
}

impl Changes<'_> {
    /// Rebase both ends of the use and declaration spans. No replacement
    /// introduces a line break, and all changed identifiers are ASCII.
    fn shifted(&self, at: &SourceLocation, delta: i64) -> Option<SourceLocation> {
        let Some(sites) = self.sites.get(&at.path) else { return Some(at.clone()) };
        let column = |line: i64, col: i64| {
            let first = sites.partition_point(|site| site.line < line);
            let past = sites.partition_point(|site| (site.line, site.end_column) <= (line, Some(col)));
            let count = i64::try_from(past.checked_sub(first)?).ok()?;
            col.checked_add(count.checked_mul(delta)?)
        };
        Some(SourceLocation {
            column: column(at.line, at.column)?,
            end_column: match (at.end_line, at.end_column) {
                (Some(line), Some(col)) => Some(column(line, col)?),
                _ => at.end_column,
            },
            ..at.clone()
        })
    }

    /// Checking the new source alone cannot rule out capture by a like-named
    /// local or import. Every word, including unedited ones, must still point
    /// at its original declaration, translated by just the proposed edits.
    fn preserves(&self, before: &EditorFacts, after: &EditorFacts, old: &str, new: &str) -> bool {
        let Some(delta) = i64::try_from(new.len()).ok().zip(i64::try_from(old.len()).ok()).map(|(a, b)| a - b) else {
            return false;
        };
        let stands = |a: &EditorUse, b: &EditorUse| {
            let hint = |word: &EditorUse| reworded(word.hint.as_ref(), old, new);
            if self.shifted(&a.location, delta).as_ref() != Some(&b.location)
                || (a.hint != b.hint && hint(a) != hint(b))
            {
                return false;
            }
            match (&a.target, &b.target) {
                (None, None) => true,
                (Some(from), Some(to)) => {
                    let renamed = self.bindings.contains(&*from.location) && from.name == old;
                    let name = if renamed { new } else { &from.name };
                    from.role == to.role
                        && from.kind == to.kind
                        && name == to.name
                        && self.shifted(&from.location, delta).as_ref() == Some(&to.location)
                }
                _ => false,
            }
        };
        before.declarations.len() == after.declarations.len()
            && before.uses.len() == after.uses.len()
            && before.uses.iter().zip(&after.uses).all(|(a, b)| stands(a, b))
    }
}

/// Walk the original source once, preserving CRLF, a possible BOM and all
/// untouched bytes. Refuse expansion past the parser limit before allocating.
fn rewritten(source: &str, sites: &[&SourceLocation], old: &str, new: &str) -> Option<String> {
    let capacity = source
        .len()
        .checked_sub(sites.len().checked_mul(old.len())?)?
        .checked_add(sites.len().checked_mul(new.len())?)?;
    if capacity > _MAX_SOURCE_UTF8_BYTES {
        return None;
    }
    let mut result = String::with_capacity(capacity);
    let mut chars = source.chars().peekable();
    if chars.next_if_eq(&'\u{feff}').is_some() {
        result.push('\u{feff}');
    }
    let (mut line, mut column) = (1, 1);
    for site in sites {
        while (line, column) < (site.line, site.column) {
            let c = chars.next()?;
            result.push(c);
            if matches!(c, '\r' | '\n') {
                if c == '\r' && chars.next_if_eq(&'\n').is_some() {
                    result.push('\n');
                }
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
        if (line, column) != (site.line, site.column) {
            return None;
        }
        for c in old.chars() {
            chars.next_if_eq(&c)?;
            column += 1;
        }
        if Some(column) != site.end_column {
            return None;
        }
        result.push_str(new);
    }
    result.extend(chars);
    (result.len() == capacity).then_some(result)
}

impl<I: _Inbox, W: Write, E: Write> _Server<I, W, E> {
    pub(super) fn rename(
        &self,
        owner: &_Key,
        snapshot: &_EditorSnapshot,
        uri: &PyStr,
        position: &Position,
        new: Option<&str>,
    ) -> Result<Value, PyError> {
        if !snapshot.editable {
            return Ok(Value::Null);
        }
        let Some(document) = self.documents.get(uri) else { return Ok(Value::Null) };
        // A file outside a project is normally checked per URI. A rename
        // would address a physical file and must have one open version of it.
        if document.path.as_ref().is_some_and(|path| self._uris(path).len() > 1) {
            return Ok(Value::Null);
        }
        let Some(facts) = snapshot.facts.get(&document.path) else { return Ok(Value::Null) };
        let Some(table) = snapshot.tables.get(&document.path) else { return Ok(Value::Null) };
        let Some(found) = _editor_use_at(facts, table, position)? else { return Ok(Value::Null) };
        let bindings = Bindings::new(snapshot);
        let Some(target) = bindings.binding(&found.location) else { return Ok(Value::Null) };
        let old = target.name.as_str();
        if new.is_some_and(|name| {
            name == old || name.len() > _MAX_SOURCE_UTF8_BYTES || !is_identifier(name) || _is_lexer_word(name)
        }) {
            return Ok(Value::Null);
        }
        let mut docs = IndexMap::new();
        for (path, facts) in &snapshot.facts {
            let Some(uri) = self._target_uri(path.clone(), owner, snapshot)? else { return Ok(Value::Null) };
            let open = self.documents.get(&uri);
            if open.is_some_and(|doc| doc.contract || doc.replaced || doc.refused) {
                return Ok(Value::Null);
            }
            let key = match (owner, path) {
                (_Key::Root(index), Some(path)) => Some(relative_to(path, &self.roots[*index]).as_posix()),
                (_Key::File(_), _) => path.as_ref().map(PurePath::to_pystr),
                _ => return Ok(Value::Null),
            };
            let Some(table) = snapshot.tables.get(path) else { return Ok(Value::Null) };
            if docs.insert(key, Document { uri, open, table, facts }).is_some() {
                return Ok(Value::Null);
            }
        }
        let Some(changes) = bindings.changes(target, &docs) else { return Ok(Value::Null) };
        if !changes.sites.get(&found.location.path).is_some_and(|sites| sites.contains(&found.location.as_ref())) {
            return Ok(Value::Null);
        }
        let confirm = self.features.confirm_edits;
        let mut selected = Vec::new();
        for (key, doc) in &docs {
            let Some(sites) = changes.sites.get(key) else { continue };
            let version = match doc.open {
                Some(document) => {
                    let Some(version) = &document.version else { return Ok(Value::Null) };
                    if version.decimal_unlimited().parse::<i32>().is_err() {
                        return Ok(Value::Null);
                    }
                    Value::Int(version.clone())
                }
                None if confirm => Value::Null,
                _ => return Ok(Value::Null),
            };
            selected.push((doc, sites, version));
        }
        let Some(name) = new else {
            return Ok(_object(vec![("range", table.range(&found.location)?.to_value()), ("placeholder", text(old))]));
        };
        // Check the aggregate source-size limit and the bindings before copying
        // a potentially long name into every protocol edit.
        if !self.rechecks(owner, &docs, &changes, old, name)? {
            return Ok(Value::Null);
        }
        let mut documents = Vec::new();
        for (doc, sites, version) in selected {
            let document = _object(vec![("uri", Value::Str(doc.uri.clone())), ("version", version)]);
            let mut edits = Vec::new();
            for at in sites {
                let mut edit = vec![("range", doc.table.range(at)?.to_value()), ("newText", text(name))];
                if confirm {
                    edit.push(("annotationId", text("pietto.rename")));
                }
                edits.push(_object(edit));
            }
            documents.push(_object(vec![("textDocument", document), ("edits", Value::Array(edits))]));
        }
        let mut edit = vec![("documentChanges", Value::Array(documents))];
        if confirm {
            let annotation = _object(vec![
                ("label", text("Review Pietto rename")),
                ("needsConfirmation", Value::Bool(true)),
                (
                    "description",
                    text(
                        "Only Pietto source changes. Review database columns, contracts and external callers separately.",
                    ),
                ),
            ]);
            edit.push(("changeAnnotations", _object(vec![("pietto.rename", annotation)])));
        }
        Ok(_object(edit))
    }

    fn rechecks(
        &self,
        owner: &_Key,
        docs: &IndexMap<Module, Document<'_>>,
        changes: &Changes<'_>,
        old: &str,
        new: &str,
    ) -> Result<bool, PyError> {
        if let _Key::File(_) = owner {
            let Some((path, doc)) = docs.first() else { return Ok(false) };
            let (Some(open), Some(sites)) = (doc.open, changes.sites.get(path)) else { return Ok(false) };
            let Some(source) = rewritten(&open.text, sites, old, new) else { return Ok(false) };
            let (diagnostics, after) = _check_text_with_editor_facts(&source, path.as_ref());
            return Ok(!diagnostics.iter().any(|d| d.severity == Severity::Error)
                && changes.preserves(doc.facts, &after, old, new));
        }
        let _Key::Root(index) = owner else { return Ok(false) };
        let root = ProjectStrOrPath::Path(os_path(&self.roots[*index])?);
        let mut overlays = self._overlays(*index);
        let mut parses = ModuleParses::default();
        // Reopen closed modules through the project reader, with all current
        // buffers. Never pretend that cached disk text is an editor overlay.
        let before = editor_diagnostics(&root, &overlays, &mut parses);
        if !before.editable || before.facts.len() != docs.len() {
            return Ok(false);
        }
        for (key, doc) in docs {
            let Some(path) = key else { return Ok(false) };
            let Some(source) = before.report.texts.get(path) else { return Ok(false) };
            let now = _Lines::new(Some(&PyStr::from(source.as_str())), doc.open.is_some());
            let Some(current) = before.facts.get(path) else { return Ok(false) };
            if now.lines != doc.table.lines || now.shift != doc.table.shift || current.uses != doc.facts.uses {
                return Ok(false);
            }
            if let Some(sites) = changes.sites.get(key) {
                let Some(replaced) = rewritten(source, sites, old, new) else { return Ok(false) };
                overlays.insert(path.clone(), replaced);
            }
        }
        let after = editor_diagnostics(&root, &overlays, &mut parses);
        if !after.editable || before.report.paths != after.report.paths {
            return Ok(false);
        }
        for (key, doc) in docs {
            let Some(path) = key else { return Ok(false) };
            let Some(facts) = after.facts.get(path) else { return Ok(false) };
            let expected = overlays.get(path).or_else(|| before.report.texts.get(path));
            if expected != after.report.texts.get(path) || !changes.preserves(doc.facts, facts, old, new) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

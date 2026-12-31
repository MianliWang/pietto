//! Answers for an open document that does not check: from the last analysis that found no error in
//! it, at the words of its text that still stand. A hover and a definition are those of the older
//! text, shown where the word and the place it leads to stand now, while every statement that they
//! rest on stands too ([`behind_word`]). A word that an edit touched has no answer, and neither has one
//! that leads to an edited place. Completion takes the names of the same analysis.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_project::_editor_names::EditorScope;

use super::*;
use crate::_editor_completion::{_token_at, offset_in};
use crate::_editor_scope::Known;
use crate::_editor_scope::behind::{Module, Shows, behind_names, behind_word, holders};

/// The names of each module of one analysis.
pub(super) type Scopes = HashMap<PurePath, Arc<EditorScope>>;

/// The last facts of an open document, and what the edits since then kept of its text.
#[derive(Clone, Debug)]
pub(super) struct Earlier {
    facts: Arc<EditorFacts>,
    tables: Arc<Tables>,
    scopes: Arc<Scopes>,
    text: Vec<char>,
    kept: Kept,
}

/// The unedited parts of an older text: where each starts in it and in the current text, in code
/// points, and its length.
#[derive(Clone, Debug)]
struct Kept(Vec<(usize, usize, usize)>);

/// A range of code points.
type Part = (usize, usize);

impl Kept {
    /// What one edit of `old`, which made it `new`, kept.
    fn between(old: &[char], new: &[char]) -> Self {
        let most = old.len().min(new.len());
        let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let end = old.iter().rev().zip(new.iter().rev()).take(most - start).take_while(|(a, b)| a == b).count();
        Self(vec![(0, 0, start), (old.len() - end, new.len() - end, end)])
    }

    /// What an edit that kept `next` leaves of these parts.
    fn then(&self, next: &Self) -> Self {
        let mut parts = Vec::new();
        for &(old, middle, length) in &self.0 {
            for &(from, new, kept) in &next.0 {
                let start = middle.max(from);
                let end = (middle + length).min(from + kept);
                if start < end {
                    parts.push((old + (start - middle), new + (start - from), end - start));
                }
            }
        }
        Self(parts)
    }

    /// Where `part` of the older text stands now, if no edit touched it.
    fn now(&self, (start, end): Part) -> Option<Part> {
        let held = self.0.iter().find(|(old, _, length)| *old <= start && end <= old + length);
        held.map(|(old, new, _)| (new + (start - old), new + (end - old)))
    }

    /// Where `part` of the current text stood.
    fn before(&self, (start, end): Part) -> Option<Part> {
        let held = self.0.iter().find(|(_, new, length)| *new <= start && end <= new + length);
        held.map(|(old, new, _)| (old + (start - new), old + (end - new)))
    }
}

/// The word of `text` that holds `offset`, outside comments and strings.
fn word(text: &[char], offset: usize) -> Option<Part> {
    let mut at = 0;
    while at <= offset {
        match _token_at(text, at) {
            Some((end, word)) if offset < end => return word.then_some((at, end)),
            Some((end, _)) => at = end,
            None => at += 1,
        }
    }
    None
}

/// The first word `name` of `text` at or after `from`.
fn named(text: &[char], from: usize, name: &str) -> Option<Part> {
    let mut at = from;
    while at < text.len() {
        let Some((end, word)) = _token_at(text, at) else {
            at += 1;
            continue;
        };
        if word && text.get(at..end)?.iter().copied().eq(name.chars()) {
            return Some((at, end));
        }
        at = end;
    }
    None
}

fn position(text: &[char], offset: usize) -> Position {
    let (mut line, mut character, mut at) = (0, 0, 0);
    while at < offset {
        let Some(c) = text.get(at) else { break };
        at += 1;
        if matches!(c, '\r' | '\n') {
            if *c == '\r' && text.get(at) == Some(&'\n') {
                at += 1;
            }
            (line, character) = (line + 1, 0);
        } else {
            character += if u32::from(*c) > 0xFFFF { 2 } else { 1 };
        }
    }
    Position { line, character }
}

fn part(text: &[char], range: &Range) -> Option<Part> {
    let offset = |at: &Position| offset_in(text, at.line, at.character);
    Some((offset(&range.start)?, offset(&range.end)?))
}

/// Whether a place is in the declaration and the relation `let`s that it was in: in each that holds
/// the word too, or else in one of the same name. Each text comes with the place and the word.
fn same_holders(old: (&[char], usize, usize), new: (&[char], usize, usize)) -> bool {
    let held = |(text, place, word): (&[char], usize, usize)| {
        let around = holders(text, word);
        holders(text, place).into_iter().map(|holder| (around.contains(&holder), holder.1)).collect::<Vec<_>>()
    };
    let (old, new) = (held(old), held(new));
    old.len() == new.len() && old.iter().zip(&new).all(|(old, new)| if old.0 { new.0 } else { old.1 == new.1 })
}

fn shown(text: &[char], (start, end): Part) -> Range {
    Range { start: position(text, start), end: position(text, end) }
}

impl<I: _Inbox, W: Write, E: Write> _Server<I, W, E> {
    /// Keep the facts of the open document at `uri`, which `unit` found no error in. Those of a
    /// document that reads a module with an error lack the names from there: they are not `whole`,
    /// and replace no others.
    pub(super) fn _keep(
        &mut self,
        (unit, uri): (&_Key, &PyStr),
        (facts, whole): (&Arc<EditorFacts>, bool),
        tables: &Arc<Tables>,
        scopes: &Arc<Scopes>,
    ) {
        let Some(document) = self.documents.get(uri).filter(|document| !document.refused) else { return };
        let key = (unit.clone(), document.path.clone());
        if !whole && self.earlier.contains_key(&key) {
            return;
        }
        let text: Vec<char> = document.text.chars().collect();
        let kept = Kept(vec![(0, 0, text.len())]);
        let mut facts = Arc::clone(facts);
        // An error in a model of another module takes the facts of all models, but no name of this one.
        if !facts.scope.unproved.is_empty()
            && let Some(earlier) = self.earlier.get(&key)
        {
            let scope = facts.scope.with_members(&earlier.facts.scope);
            Arc::make_mut(&mut facts).scope = Arc::new(scope);
        }
        let earlier = Earlier { facts, tables: Arc::clone(tables), scopes: Arc::clone(scopes), text, kept };
        self.earlier.insert(key, earlier);
    }

    /// The document at `uri` changes from `old` to `new`.
    pub(super) fn _edited(&mut self, uri: &PyStr, path: Option<&PurePath>, old: &str, new: &str) {
        let mut edit = None;
        for ((unit, held), earlier) in &mut self.earlier {
            let own = match unit {
                _Key::File(file) => file == uri,
                _ => path.is_some() && held.as_ref() == path,
            };
            if own {
                let edit = edit.get_or_insert_with(|| {
                    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
                    Kept::between(&old, &new)
                });
                earlier.kept = earlier.kept.then(edit);
            }
        }
    }

    /// Forget the facts of the document at `uri`, which is opened or closed.
    pub(super) fn _forget(&mut self, uri: &PyStr, path: Option<&PurePath>) {
        self.earlier.retain(|(unit, held), _| match unit {
            _Key::File(file) => file != uri,
            _ => path.is_none() || held.as_ref() != path,
        });
    }

    /// The hover or definition at `at` of the open document at `uri`, which `owner` has no current
    /// facts of.
    pub(super) fn _earlier_answer(
        &self,
        method: &str,
        owner: &_Key,
        uri: &PyStr,
        at: &Position,
    ) -> Result<Option<Value>, PyError> {
        let Some(document) = self.documents.get(uri).filter(|document| !document.refused) else { return Ok(None) };
        let Some(earlier) = self.earlier.get(&(owner.clone(), document.path.clone())) else { return Ok(None) };
        let Some(table) = earlier.tables.get(&document.path) else { return Ok(None) };
        let text: Vec<char> = document.text.chars().collect();
        let here = offset_in(&text, at.line, at.character).and_then(|offset| word(&text, offset));
        let Some(here) = here else { return Ok(None) };
        let then = earlier.kept.before(here);
        // The word had the same ends: `total` is no part of the `subtotal` that it was.
        let Some(then) = then.filter(|then| word(&earlier.text, then.0) == Some(*then)) else { return Ok(None) };
        let Some(found) = self._use_at(owner, &earlier.facts, table, &position(&earlier.text, then.0))? else {
            return Ok(None);
        };
        let is = |kinds: &[&str]| kinds.iter().any(|kind| found.detail.starts_with(kind));
        let lines = !found.lines.is_empty() || found.detail.contains('\n');
        let shows = Shows {
            value: is(&["field ", "output ", "let ", "row ", "path ", "dimension ", "measure "]),
            keys: is(&["path ", "model "]),
            members: is(&["model "]),
            // Also of a shape that writes no field yet, and of the rows in a nested result's type.
            columns: method == "textDocument/hover"
                && (is(&["shape ", "source ", "table ", "query ", "row ", "path ", "model "])
                    || found.detail.contains(" list of (")
                    || (lines && !is(&["field ", "output ", "dimension ", "measure "]))),
        };
        // The digits of a call are those of the values that it was given, not of its name; a query
        // computes a measure by all that it reads, and a count over a path reads whichever field says
        // that a row is there.
        let end = match () {
            () if is(&["measure "]) => "\n",
            () if !earlier.facts.scope.models.is_empty() => "\nreads: ",
            () => "\nhere: ",
        };
        if !self._stands(owner, earlier, [(&earlier.text, then.0), (&text, here.0)], shows) {
            return Ok(None);
        }
        let stands = |range: &Range| part(&earlier.text, range).and_then(|part| earlier.kept.now(part));
        let Some(range) = stands(&table.range(&found.location)?) else { return Ok(None) };
        if method == "textDocument/hover" {
            let found = self._with_columns(Some(found), owner)?;
            let hover = |found: Arc<EditorUse>| {
                let detail = found.text();
                let detail = detail.split("\nhere: ").next().unwrap_or_default();
                let detail = detail.split(end).next().unwrap_or_default();
                _hover_at(detail, self.hover_plaintext, &shown(&text, range))
            };
            return Ok(found.map(hover));
        }
        let Some(target) = &found.target else { return Ok(None) };
        let path = target.location.path.as_ref().map(path_of);
        if path == document.path || matches!(owner, _Key::File(_)) {
            let declared = part(&earlier.text, &table.range(&target.location)?);
            let range = declared.and_then(|(start, end)| {
                // The name still stands where it was declared, and nothing before it changed.
                let (_, past) = named(&earlier.text, start, &target.name)?;
                let (now, name) = earlier.kept.now((start, past))?;
                let whole = word(&text, name - 1)?.1 == name
                    && same_holders((&earlier.text, start, then.0), (&text, now, here.0));
                let end = earlier.kept.now((end - 1, end)).map_or(name, |(_, end)| end);
                whole.then_some((now, end))
            });
            return Ok(range.map(|range| _location_at(uri, &shown(&text, range))));
        }
        let Some(path) = path else { return Ok(None) };
        let target_uri = self._uri(&path)?;
        if self._owner(&target_uri, Some(&path))?.as_ref() != Some(owner) {
            return Ok(None);
        }
        let current = self._lines_now(owner, &target_uri, &path);
        let (Some(old), Some(new)) = (earlier.tables.get(&Some(path)), current) else { return Ok(None) };
        let Some(location) = old.moved(&new, &target.location) else { return Ok(None) };
        let range = new.range(&location)?;
        let (old_text, new_text) = (old.text(), new.text());
        let places = part(&old_text, &old.range(&target.location)?).zip(part(&new_text, &range));
        let names = |text: &[char], at| holders(text, at).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
        let held = places.is_some_and(|((old, _), (new, _))| names(&old_text, old) == names(&new_text, new));
        Ok(held.then(|| _location_at(&target_uri, &range)))
    }

    /// The lines of the module at `path` now: of its open document, else of the file that the last
    /// analysis read.
    fn _lines_now(&self, owner: &_Key, uri: &PyStr, path: &PurePath) -> Option<Arc<_Lines>> {
        match self.documents.get(uri) {
            Some(open) => Some(Arc::new(_Lines::new(Some(&PyStr::from(open.text.as_str())), true))),
            None => self.snapshots.get(owner).and_then(|snapshot| snapshot.tables.get(&Some(path.clone())).cloned()),
        }
    }

    /// The path of the module that `earlier`'s document imports as `written`.
    fn _imported(&self, owner: &_Key, earlier: &Earlier, written: &str) -> Option<PurePath> {
        let _Key::Root(index) = owner else { return None };
        let link = earlier.facts.links.iter().find(|link| link.written == written);
        Some(match link {
            Some(link) => path_of(&link.target),
            None => _join(&self.roots[*index], &PyStr::from(written)),
        })
    }

    /// Whether each statement that the answer at a word of the document rests on stands as it did, in
    /// the document and in every module on the way. The word starts at one place of the
    /// `old` text and at another of the `new` one.
    fn _stands(&self, owner: &_Key, earlier: &Earlier, [old, new]: [(&[char], usize); 2], shows: Shows) -> bool {
        let (Some(was), Some(now)) = (behind_word(old.0, old.1, shows), behind_word(new.0, new.1, shows)) else {
            return false;
        };
        if !was.stands(&now, &was.names) {
            return false;
        }
        // The modules behind the document, each after all that it imports. The older texts checked, so
        // no import leads back.
        let path = |written: &str| self._imported(owner, earlier, written);
        let mut modules: HashMap<PurePath, Module> = HashMap::new();
        let mut order = Vec::new();
        let mut left: Vec<_> = was.imports.iter().filter_map(|(written, _)| Some((path(written)?, false))).collect();
        while let Some((at, imported)) = left.pop() {
            if imported {
                order.push(at);
            } else if !modules.contains_key(&at)
                && let Some(table) = earlier.tables.get(&Some(at.clone()))
            {
                let module = Module::new(&table.text());
                left.push((at.clone(), true));
                left.extend(module.imports().filter_map(path).map(|path| (path, false)));
                modules.insert(at, module);
            }
        }
        // Each is read once, for all that the modules before it read.
        let mut read = was.names.clone();
        let mut wanted: HashMap<PurePath, BTreeSet<String>> = HashMap::new();
        let want = |imports: &BTreeSet<(String, String)>, wanted: &mut HashMap<_, BTreeSet<_>>| {
            for (module, name) in imports.iter().filter_map(|(written, name)| Some((path(written)?, name))) {
                wanted.entry(module).or_default().insert(name.clone());
            }
        };
        want(&was.imports, &mut wanted);
        while let Some(at) = order.pop() {
            let Some((names, module)) = wanted.remove(&at).zip(modules.remove(&at)) else { continue };
            #[cfg(test)]
            seam::step("behind_names", true, "");
            let older = behind_names(&module, &names, &was, &read);
            let new = self._uri(&at).ok().and_then(|uri| self._lines_now(owner, &uri, &at));
            let (Some(old), Some(new)) = (earlier.tables.get(&Some(at)), new) else { return false };
            let changed = old.lines != new.lines;
            let newer = changed.then(|| behind_names(&Module::new(&new.text()), &names, &was, &read));
            read.extend(older.names.iter().cloned());
            if newer.is_some_and(|newer| !older.stands(&newer, &read)) {
                return false;
            }
            want(&older.imports, &mut wanted);
        }
        true
    }

    /// Both typing aids can answer while the current statement is still incomplete.
    pub(super) fn _assist(&self, uri: &PyStr, at: &Position, signature: bool) -> Result<Value, PyError> {
        let document = self.documents.get(uri).filter(|document| !document.refused);
        let text = document.map(|document| document.text.as_str());
        let path = document.and_then(|document| document.path.clone());
        let owner = self._owner(uri, path.as_ref())?;
        let earlier = owner.as_ref().and_then(|owner| self.earlier.get(&(owner.clone(), path.clone())));
        if signature {
            let imported = |written: &str| {
                let owner @ _Key::Root(index) = owner.as_ref()? else { return None };
                let target = match earlier {
                    Some(earlier) => self._imported(owner, earlier, written)?,
                    None => _join(&self.roots[*index], &PyStr::from(written)),
                };
                // Even when the caller is incomplete, a checked sibling can
                // supply a header. Never show it once its own buffer has changed.
                let key = Some(target.clone());
                let uri = self._uri(&target).ok()?;
                if self._owner(&uri, Some(&target)).ok()?.as_ref() != Some(owner) {
                    return None;
                }
                let (tables, scopes) = self.last.get(owner)?;
                let table = tables.get(&key)?;
                let open = self.documents.get(&uri).map(|open| PyStr::from(open.text.as_str()));
                let stands = open.is_none_or(|text| _Lines::new(Some(&text), true).lines == table.lines);
                scopes.get(&target).filter(|_| stands).cloned()
            };
            return Ok(text.and_then(|source| features::signature(source, at, &imported)).unwrap_or(Value::Null));
        }
        let module = |written: &str| {
            let earlier = earlier?;
            earlier.scopes.get(&self._imported(owner.as_ref()?, earlier, written)?).cloned()
        };
        let known = earlier.map(|earlier| Known { scope: &earlier.facts.scope, module: &module, text: &earlier.text });
        #[cfg(test)]
        seam::step("completion_items", true, "");
        Ok(Value::Array(completion_items(text, at.line, at.character, known.as_ref())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    /// Two edits in a row keep the text before, between and after them, and no part of a word that
    /// one of them touched.
    #[test]
    fn edits_keep_what_they_do_not_touch() {
        let (first, second, third) =
            (text("one two three four"), text("one tw three four"), text("one tw three fou!r"));
        let kept = Kept::between(&first, &second).then(&Kept::between(&second, &third));
        assert_eq!(kept.now((0, 3)), Some((0, 3)));
        assert_eq!(kept.now((4, 7)), None);
        assert_eq!(kept.now((8, 13)), Some((7, 12)));
        assert_eq!(kept.now((14, 18)), None);
        assert_eq!(kept.before((7, 12)), Some((8, 13)));
        assert_eq!(kept.before((13, 18)), None);
    }

    /// A word is one token: no part of a comment, of a string or of a number.
    #[test]
    fn words_are_whole_tokens() {
        let line = text("a1.b # c\n'd' 2e");
        assert_eq!(word(&line, 1), Some((0, 2)));
        assert_eq!(word(&line, 2), None);
        assert_eq!(word(&line, 3), Some((3, 4)));
        assert_eq!(word(&line, 7), None);
        assert_eq!(word(&line, 10), None);
        assert_eq!(position(&line, 9), Position { line: 1, character: 0 });
    }
}

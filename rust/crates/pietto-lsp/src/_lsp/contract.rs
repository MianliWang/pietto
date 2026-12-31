//! Contract help at a `source` declaration of a project root: the code action that writes its
//! contract entry, and the snapshot's columns in its hover. The files are the ones that
//! `[contract.FAMILY]` of `pietto.toml` names. They are read when the request is answered, since
//! no document event reports a change of them, and nothing is written here: the client applies
//! the edit.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_contract::editor::{offer, relation_lines};
use pietto_contract::project::read_project;
use pietto_contract::snapshot::{MAX_BYTES, Snapshot, read_snapshot};
use pietto_package::_project::config::load_project_config;
use pietto_project_base::_project::path_trust::_open_pinned_file;

use super::*;

impl<I: _Inbox, W: Write, E: Write> _Server<I, W, E> {
    /// Whether a code action request can take a quick fix, the one kind this server has: the
    /// client reads `CodeAction` literals, and `context.only`, when given, includes the kind.
    pub(super) fn _wants_quick_fixes(&self, params: &Value) -> bool {
        self.code_actions
            && match _get(_field(params, &["context"]), "only") {
                Some(Value::Array(kinds)) => kinds.contains(&text("quickfix")) || kinds.contains(&text("")),
                _ => true,
            }
    }

    /// The code actions for `range` of the document at `path`, which `owner` checks and the client
    /// opens as `uri`.
    pub(super) fn _code_actions(
        &self,
        owner: &_Key,
        snapshot: &_EditorSnapshot,
        (path, uri): (&Option<PurePath>, &PyStr),
        range: &Range,
    ) -> Result<Value, PyError> {
        let Some(lines) = snapshot.tables.get(path) else { return Ok(Value::Array(Vec::new())) };
        let fixes = snapshot.fixes.get(path).into_iter().flatten();
        let mut actions: Vec<Value> = fixes.filter_map(|fix| fix.action(uri, range)).collect();
        if let (_Key::Root(index), Some(facts)) = (owner, snapshot.facts.get(path))
            && let Some(source) = source_at(facts, lines, range)?
        {
            actions.extend(self._contract_action(*index, &source)?);
        }
        Ok(Value::Array(actions))
    }

    /// The edit that writes the contract entry of `source`, or `None` where
    /// [`offer`] has none, a file does not read, or the client cannot apply it.
    fn _contract_action(&self, index: usize, source: &EditorDeclaration) -> Result<Option<Value>, PyError> {
        let root = &self.roots[index];
        let (Some((family, _)), Some(module)) = (&source.connector, &source.location.path) else { return Ok(None) };
        let Some((Some(contract), file, snapshot)) = self._catalog(index, family) else { return Ok(None) };
        let (module, contract) = (path_of(module), PyStr::from(contract.as_str()));
        let (path, os_root) = (_join(root, &contract), os_path(root)?);
        let found = std::fs::symlink_metadata(os_path(&path)?).ok();
        let exists = found.is_some();
        // The open buffer is the contract: the client applies the edit to it.
        let open = match &self._uris(&path)[..] {
            [] => None,
            [uri] => match self.documents.get(uri) {
                Some(open) if !open.refused && !open.replaced => Some(open.text.as_str()),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        // Its text replaces what the file holds, which is then not read. A link stays refused.
        let saved = (exists && open.is_none()).then_some(&contract);
        if saved.is_none()
            && !((open.is_some() || self.creates_files)
                && found.is_none_or(|found| found.is_file())
                && creatable(&os_root, &contract))
        {
            return Ok(None);
        }
        let read = read_project(&os_root, saved, family, &self._overlays(index));
        let Ok(project) = read else { return Ok(None) };
        let Ok(disk) = std::str::from_utf8(&project.context.contract_bytes) else { return Ok(None) };
        let written = open.unwrap_or(disk);
        // An empty file is what `create` leaves until the user saves the contract, whose text only
        // the client has: an edit made without it would be of the wrong text.
        if exists && open.is_none() && written.trim().is_empty() {
            return Ok(None);
        }
        let position = (project.sources.iter())
            .position(|item| item.name == source.name && _join(root, &PyStr::from(item.module.as_str())) == module);
        let Some(offer) = position.and_then(|at| offer(&snapshot, &project, Some(written), at, &file)) else {
            return Ok(None);
        };
        let uri = self._uri(&path)?;
        let start = Position { line: 0, character: 0 };
        let whole = Range { start, end: _end(&PyStr::from(written))? };
        let edits = Value::Array(vec![_object(vec![("range", whole.to_value()), ("newText", text(&offer.contract))])]);
        let edit = if exists || open.is_some() {
            _object(vec![("changes", Value::Object(vec![(Key::Str(uri), edits)]))])
        } else {
            let document = _object(vec![("uri", Value::Str(uri.clone())), ("version", Value::Null)]);
            _object(vec![(
                "documentChanges",
                Value::Array(vec![
                    _object(vec![("kind", text("create")), ("uri", Value::Str(uri))]),
                    _object(vec![("textDocument", document), ("edits", edits)]),
                ]),
            )])
        };
        Ok(Some(_object(vec![("title", text(&offer.title)), ("kind", text("quickfix")), ("edit", edit)])))
    }

    /// The hover `found` with the snapshot's columns when it is a name of a source.
    pub(super) fn _with_columns(
        &self,
        found: Option<Arc<EditorUse>>,
        owner: &_Key,
    ) -> Result<Option<Arc<EditorUse>>, PyError> {
        let (_Key::Root(index), Some(named)) = (owner, &found) else { return Ok(found) };
        let columns = named.target.as_ref().and_then(|source| {
            let (family, connector) = source.connector.as_ref()?;
            let (_, file, snapshot) = self._catalog(*index, family)?;
            Some(format!("{}\n{}", named.text(), relation_lines(&snapshot, connector, &file)?))
        });
        Ok(match columns {
            Some(detail) => {
                let location = Arc::clone(&named.location);
                Some(Arc::new(EditorUse {
                    location,
                    detail: detail.into(),
                    lines: Vec::new(),
                    target: None,
                    hint: None,
                }))
            }
            None => found,
        })
    }

    /// Ask the client for the events of each contract file that it was not asked for yet. Most
    /// clients send `*.pietto` documents alone, and a quick fix leaves its text unsaved, so that
    /// the file does not tell what the next edit replaces. The pattern leaves the root out: a
    /// client that maps paths, as one that starts the server through `wsl.exe`, maps the URIs of
    /// its events but no pattern.
    pub(super) fn _register_contracts(&mut self) -> Done {
        if !self.registers {
            return Ok(());
        }
        let mut selector = Vec::new();
        for index in 0..self.roots.len() {
            for (name, contract) in self._named_files(index) {
                if contract && !self.registered.contains(&name) {
                    let pattern = format!("**/{}", literal(&name));
                    selector.push(_object(vec![("scheme", text("file")), ("pattern", text(&pattern))]));
                    self.registered.push(name);
                }
            }
        }
        if selector.is_empty() {
            return Ok(());
        }
        let id = format!("contracts-{}", self.registered.len());
        let registrations = ["didOpen", "didChange", "didClose"].map(|event| {
            let mut options = vec![("documentSelector", Value::Array(selector.clone()))];
            if event == "didChange" {
                options.push(("syncKind", self.sync_kind()));
            }
            _object(vec![
                ("id", text(&format!("{id}-{event}"))),
                ("method", text(&format!("textDocument/{event}"))),
                ("registerOptions", _object(options)),
            ])
        });
        self._send_registrations(&id, registrations.into(), false)
    }

    /// The client answered the request that `registering` holds. It sends `didOpen` of a contract
    /// that is open already only after its answer to the registration, so a second request, which
    /// registers nothing, follows: the client has written that event before it answers this one.
    pub(super) fn _registration_answered(&mut self, last: bool, accepted: bool) -> Done {
        self.registering = None;
        if accepted && !last {
            let id = format!("contracts-{}-opened", self.registered.len());
            return self._send_registrations(&id, Vec::new(), true);
        }
        self._answer_held()
    }

    fn _send_registrations(&mut self, id: &str, registrations: Vec<Value>, last: bool) -> Done {
        self.registering = Some((text(id), last));
        self._send(&_object(vec![
            ("jsonrpc", text("2.0")),
            ("id", text(id)),
            ("method", text("client/registerCapability")),
            ("params", _object(vec![("registrations", Value::Array(registrations))])),
        ]))
    }

    /// Whether the file at `path` is no Pietto source: `pietto.toml` of a root names it as a
    /// contract or a snapshot, or a registered pattern matches it, wherever it lies.
    pub(super) fn _is_contract_file(&self, path: &PurePath) -> bool {
        let posix = path.as_posix();
        let posix = posix.as_str().unwrap_or_default();
        let registered = |name: &String| posix.strip_suffix(name.as_str()).is_some_and(|dir| dir.ends_with('/'));
        !posix.ends_with(".pietto")
            && (self.registered.iter().any(registered)
                || (0..self.roots.len()).filter(|&index| is_relative_to(path, &self.roots[index])).any(|index| {
                    let named = |name: &str| _join(&self.roots[index], &PyStr::from(name)) == *path;
                    self._named_files(index).iter().any(|(name, _)| named(name))
                }))
    }

    /// The files that the `[contract.FAMILY]` tables of one root name, relative to it, and
    /// whether each is a contract or else a snapshot.
    fn _named_files(&self, index: usize) -> Vec<(String, bool)> {
        let Ok(root) = os_path(&self.roots[index]) else { return Vec::new() };
        let loaded = load_project_config(&PackageStrOrPath::Path(root), _PASS_FRAMES);
        let families = loaded.config.iter().flat_map(|config| config.contracts.values());
        families
            .flat_map(|files| [(&files.emission_contract, true), (&files.snapshot, false)])
            .filter_map(|(name, contract)| Some((name.clone()?, contract)))
            .collect()
    }

    /// The contract file and the snapshot that `[contract.FAMILY]` of one root names, with the
    /// snapshot's name.
    fn _catalog(&self, index: usize, family: &str) -> Option<(Option<String>, String, Snapshot)> {
        let root = os_path(&self.roots[index]).ok()?;
        let loaded = load_project_config(&PackageStrOrPath::Path(root), _PASS_FRAMES);
        let files = loaded.config.as_ref()?.contracts.get(family)?;
        let (name, pinned) = (files.snapshot.clone()?, loaded.pinned_root.as_ref()?);
        let file = _open_pinned_file(pinned, &pinned.canonical_path.join(&name)).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut data = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut data).ok()?;
        Some((files.emission_contract.clone(), name, read_snapshot(&data, Some(family)).ok()?))
    }
}

/// The one source declaration that `range` touches; several name no one entry.
fn source_at(facts: &EditorFacts, lines: &_Lines, range: &Range) -> Result<Option<Arc<EditorDeclaration>>, PyError> {
    let mut found = None;
    for item in facts.declarations.iter().filter(|item| item.connector.is_some()) {
        if touches(&lines.range(&item.location)?, range) && found.replace(item.clone()).is_some() {
            return Ok(None);
        }
    }
    Ok(found)
}

/// A path as a glob pattern that matches it alone.
fn literal(path: &str) -> String {
    let mut pattern = String::new();
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '{' | '}') {
            pattern.push_str(&format!("[{c}]"));
        } else {
            pattern.push(c);
        }
    }
    pattern
}

/// Whether a new file at `relative` stays in the project root: the directories on its way that
/// exist are directories, not links. An editor creates the others.
fn creatable(root: &std::path::Path, relative: &PyStr) -> bool {
    let Some(relative) = relative.as_str() else { return false };
    let mut path = root.to_path_buf();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        if parts.peek().is_none() {
            break;
        }
        match std::fs::symlink_metadata(&path) {
            Ok(found) if found.is_dir() => {}
            Ok(_) => return false,
            Err(error) => return error.kind() == ErrorKind::NotFound,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::literal;

    #[test]
    fn a_pattern_matches_one_path() {
        assert_eq!(literal("a b/contracts/pg.json"), "a b/contracts/pg.json");
        assert_eq!(literal("[x]{y}*?/pg.json"), "[[]x[]][{]y[}][*][?]/pg.json");
    }
}

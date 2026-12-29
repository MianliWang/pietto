//! Optional editor features. Preserve the original capabilities and method set for
//! clients which did not ask for them.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::_editor_completion::offset_in;
use crate::_editor_scope::signature::help;
use pietto_project::_editor_facts::EditorRole;
use pietto_project::_editor_names::EditorScope;

pub(super) type Unresolved = HashMap<Option<PurePath>, Vec<Range>>;

#[derive(Default)]
pub(super) struct Support {
    pub signature: bool,
    hints: bool,
    legend: Vec<(Option<EditorRole>, &'static str)>,
    rename: bool,
    pub(super) confirm_edits: bool,
}

impl Support {
    pub(super) fn negotiate(params: &Value, providers: &mut Vec<(&'static str, Value)>) -> Self {
        let client = _field(params, &["capabilities", "textDocument"]);
        let has = |name| matches!(_get(client, name), Some(Value::Object(_)));
        let signature = has("signatureHelp");
        if signature {
            providers.push((
                "signatureHelpProvider",
                _object(vec![
                    ("triggerCharacters", Value::Array(vec![text("("), text(",")])),
                    ("retriggerCharacters", Value::Array(vec![text(")")])),
                ]),
            ));
        }
        let hints = has("inlayHint");
        if hints {
            providers.push(("inlayHintProvider", Value::Bool(true)));
        }
        let legend = legend(_field(client, &["semanticTokens"]));
        if !legend.is_empty() {
            let names = legend.iter().map(|(_, name)| text(name)).collect();
            let kinds =
                _object(vec![("tokenTypes", Value::Array(names)), ("tokenModifiers", Value::Array(Vec::new()))]);
            providers.push(("semanticTokensProvider", _object(vec![("legend", kinds), ("full", Value::Bool(true))])));
        }
        let rename_client = _field(client, &["rename"]);
        let edits = _field(params, &["capabilities", "workspace", "workspaceEdit"]);
        let rename = matches!(_get(rename_client, "prepareSupport"), Some(Value::Bool(true)))
            && matches!(_get(edits, "documentChanges"), Some(Value::Bool(true)));
        let confirm_edits = matches!(_get(rename_client, "honorsChangeAnnotations"), Some(Value::Bool(true)))
            && matches!(_get(edits, "changeAnnotationSupport"), Some(Value::Object(_)));
        if rename {
            providers.push(("renameProvider", _object(vec![("prepareProvider", Value::Bool(true))])));
        }
        Self { signature, hints, legend, rename, confirm_edits }
    }

    pub(super) fn supports(&self, name: &str) -> bool {
        match name {
            "textDocument/inlayHint" => self.hints,
            "textDocument/semanticTokens/full" => !self.legend.is_empty(),
            "textDocument/prepareRename" | "textDocument/rename" => self.rename,
            _ => false,
        }
    }

    pub(super) fn track_unknown(
        &self,
        found: &mut Unresolved,
        path: &Option<PurePath>,
        table: &_Lines,
        diagnostic: &Diagnostic,
    ) -> Result<(), PyError> {
        if self.legend.iter().any(|(role, _)| role.is_none())
            && let Some(at) = unknown(table, diagnostic)
        {
            found.entry(path.clone()).or_default().push(table.range(&at)?);
        }
        Ok(())
    }

    pub(super) fn tokens(
        &self,
        facts: Option<&EditorFacts>,
        table: &_Lines,
        errors: &[Range],
    ) -> Result<Value, PyError> {
        let kind = |role| {
            self.legend.iter().position(|(offered, _)| *offered == role).and_then(|index| i64::try_from(index).ok())
        };
        let mut words = Vec::new();
        for found in facts.into_iter().flat_map(|facts| &facts.uses) {
            if let Some(target) = &found.target
                && let Some(kind) = kind(Some(target.role))
            {
                words.push((table.range(&found.location)?, kind));
            }
        }
        if let Some(kind) = kind(None) {
            words.extend(errors.iter().map(|range| (*range, kind)));
        }
        words.sort_unstable_by_key(|(at, kind)| (at.start, at.end, *kind));
        words.dedup();
        let mut previous = Position { line: 0, character: 0 };
        let mut past = previous;
        let mut data = Vec::new();
        let mut words = words.into_iter().peekable();
        while let Some((at, kind)) = words.next() {
            let Range { start, end } = at;
            let conflict = start < past || words.peek().is_some_and(|(next, _)| next.start < end);
            past = past.max(end);
            if conflict || start.line != end.line || start >= end {
                continue;
            }
            let line = start.line - previous.line;
            let column = start.character - if line == 0 { previous.character } else { 0 };
            data.extend([int(line), int(column), int(end.character - start.character), int(kind), int(0)]);
            previous = start;
        }
        Ok(_object(vec![("data", Value::Array(data))]))
    }
}

/// Offer only names that this client understands. An unresolved name has no
/// standard type, so leave it uncoloured unless the editor opted in.
fn legend(client: &Value) -> Vec<(Option<EditorRole>, &'static str)> {
    let (Some(Value::Array(formats)), Some(Value::Array(names))) =
        (_get(client, "formats"), _get(client, "tokenTypes"))
    else {
        return Vec::new();
    };
    if !formats.contains(&text("relative"))
        || !matches!(_get(_field(client, &["requests"]), "full"), Some(Value::Bool(true) | Value::Object(_)))
    {
        return Vec::new();
    }
    [
        (Some(EditorRole::Measure), "piettoMeasure", "function"),
        (Some(EditorRole::Dimension), "piettoDimension", "property"),
        (Some(EditorRole::Path), "piettoPath", "namespace"),
        (Some(EditorRole::Constant), "piettoConstant", "variable"),
        (None, "piettoUnresolved", ""),
    ]
    .into_iter()
    .filter_map(|(role, custom, standard)| {
        let name = [custom, standard].into_iter().find(|name| !name.is_empty() && names.contains(&text(name)))?;
        Some((role, name))
    })
    .collect()
}

/// A diagnostic can cover an entire call or FROM clause. Mark only the final
/// identifier of its lookup, never its arguments, qualifier, or enclosing clause.
fn unknown(table: &_Lines, diagnostic: &Diagnostic) -> Option<SourceLocation> {
    use crate::_editor_completion::_token_at;
    let code = diagnostic.code.as_str();
    if !matches!(code, "PIE-S2002" | "PIE-S2102" | "PIE-S2103" | "PIE-S2301") {
        return None;
    }
    let at = &diagnostic.location;
    let last = at.end_line?;
    let mut name = None;
    // Stop at the call's opening parenthesis. Its arguments may extend over
    // several lines and have their own diagnostics.
    for line in at.line..=last {
        let text = table.lines.get(usize::try_from(line.checked_sub(1)?).ok()?)?;
        let column = if line == at.line { at.column } else { 1 };
        let skip = usize::try_from(column.checked_sub(1)?).ok()?;
        let take = if line == last { usize::try_from(at.end_column?.checked_sub(column)?).ok()? } else { usize::MAX };
        let chars: Vec<_> = text.code_points().skip(skip).take(take).map(char::from_u32).collect::<Option<_>>()?;
        let mut i = 0;
        while let Some(c) = chars.get(i) {
            match c {
                '#' => break,
                '(' if code == "PIE-S2103" => return name,
                '.' if name.is_some() => name = None,
                c if c.is_ascii_whitespace() => {}
                _ if name.is_none() => {
                    let (end, _) = _token_at(&chars, i).filter(|(_, word)| *word)?;
                    let clause = code == "PIE-S2301"
                        && line == at.line
                        && i == 0
                        && matches!(chars.get(..end)?.iter().collect::<String>().as_str(), "from" | "join");
                    if !clause {
                        name = Some(SourceLocation {
                            line,
                            column: column.checked_add(i64::try_from(i).ok()?)?,
                            end_line: Some(line),
                            end_column: Some(column.checked_add(i64::try_from(end).ok()?)?),
                            ..SourceLocation::clone(at)
                        });
                    }
                    i = end;
                    continue;
                }
                _ => return None,
            }
            i += 1;
        }
    }
    name
}

pub(super) fn hints(facts: &EditorFacts, table: &_Lines, request: &Range) -> Result<Value, PyError> {
    let mut labels = BTreeMap::new();
    for found in &facts.uses {
        let Some(hint) = &found.hint else { continue };
        let position = table.range(&found.location)?.end;
        if _contains(request, &position) {
            let label = labels.entry(position).or_insert(Some(hint));
            if *label != Some(hint) {
                *label = None;
            }
        }
    }
    let hints = labels
        .into_iter()
        .filter_map(|(position, label)| {
            let hint = label?;
            let label = match (&hint.value_type, hint.overlaps) {
                (Some(value), true) => format!(": {value} · non-additive"),
                (Some(value), false) => format!(": {value}"),
                (None, true) => "non-additive".to_owned(),
                (None, false) => return None,
            };
            let mut item = vec![("position", position.to_value()), ("label", text(&label))];
            if hint.value_type.is_some() {
                item.push(("kind", int(1)));
            } else {
                item.push(("paddingLeft", Value::Bool(true)));
            }
            Some(_object(item))
        })
        .collect();
    Ok(Value::Array(hints))
}

pub(super) fn signature(
    source: &str,
    at: &Position,
    module: &dyn Fn(&str) -> Option<Arc<EditorScope>>,
) -> Option<Value> {
    if source.len() > pietto_syntax::parser_api::_MAX_SOURCE_UTF8_BYTES {
        return None;
    }
    let chars: Vec<_> = source.chars().collect();
    let help = help(&chars, offset_in(&chars, at.line, at.character)?, module)?;
    let forms = help
        .forms
        .into_iter()
        .map(|form| {
            let parameters = form.parameters.iter().map(|name| _object(vec![("label", text(name))])).collect();
            let mut fields = vec![("label", text(&form.label)), ("parameters", Value::Array(parameters))];
            if let Some(sentence) = form.documentation {
                fields.push(("documentation", text(sentence)));
            }
            _object(fields)
        })
        .collect();
    Some(_object(vec![
        ("signatures", Value::Array(forms)),
        ("activeSignature", int(i64::try_from(help.form).ok()?)),
        ("activeParameter", int(i64::try_from(help.argument).ok()?)),
    ]))
}

//! The quick fixes that diagnostics carry (`Diagnostic::fixes`), as code actions.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_diag::errors::{Fix, Piece};

use super::*;

/// The quick fixes of one analysis, by the document that they change.
pub(super) type Fixes = HashMap<Option<PurePath>, Vec<QuickFix>>;

/// The edits of a document that do what a diagnostic says.
#[derive(Clone, Debug)]
pub struct QuickFix {
    title: String,
    text: String,
    range: Range,
    also: Vec<(Range, String)>,
    /// Where the diagnostic stands, as the client shows it.
    shown: (Range, Value),
}

/// The quick fixes of `diagnostic`, which the client shows as `shown` at `range` of the text of
/// `lines`. An edit of another file is left out, and one of a place that does not hold what the
/// check read there.
pub(super) fn quick_fixes(
    diagnostic: &Diagnostic,
    range: Range,
    shown: &Value,
    lines: &_Lines,
) -> Result<Vec<QuickFix>, PyError> {
    let own = diagnostic.fixes.iter().filter(|fix| fix.location.path == diagnostic.location.path);
    let place = |fix: &Fix| if fix.open { lines.closed(&fix.location) } else { Some((*fix.location).clone()) };
    let holds = |fix: &Fix, at: &SourceLocation| fix.read.as_ref().is_none_or(|read| lines.holds(at, read));
    own.filter_map(|fix| Some((fix, place(fix)?)))
        .filter(|(fix, location)| holds(fix, location))
        .map(|(fix, location)| {
            Ok(QuickFix {
                title: fix.title.clone(),
                text: fix.text.clone(),
                range: lines.range(&location)?,
                also: (fix.also.iter())
                    .map(|edit| {
                        let texts = edit.text.iter().map(|piece| match piece {
                            Piece::Text(text) => text.clone(),
                            Piece::Lines(first, last) => lines.copied(*first, *last),
                        });
                        Ok((lines.range(&edit.location)?, texts.collect()))
                    })
                    .collect::<Result<_, PyError>>()?,
                shown: (range, shown.clone()),
            })
        })
        .collect()
}

/// Whether two ranges share a place, their ends included.
pub(super) fn touches(one: &Range, other: &Range) -> bool {
    one.start <= other.end && other.start <= one.end
}

impl QuickFix {
    /// The code action in the document `uri`, where `range` touches the diagnostic or what the edit
    /// replaces.
    pub(super) fn action(&self, uri: &PyStr, range: &Range) -> Option<Value> {
        if !touches(&self.shown.0, range) && !touches(&self.range, range) {
            return None;
        }
        let edit = |range: &Range, new: &str| _object(vec![("range", range.to_value()), ("newText", text(new))]);
        let own = std::iter::once(edit(&self.range, &self.text));
        let edits = own.chain(self.also.iter().map(|(range, text)| edit(range, text))).collect();
        let changes = Value::Object(vec![(Key::Str(uri.clone()), Value::Array(edits))]);
        Some(_object(vec![
            ("title", text(&self.title)),
            ("kind", text("quickfix")),
            ("diagnostics", Value::Array(vec![self.shown.1.clone()])),
            ("edit", _object(vec![("changes", changes)])),
        ]))
    }
}

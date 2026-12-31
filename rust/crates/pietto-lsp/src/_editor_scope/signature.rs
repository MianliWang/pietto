//! Signature labels for a call in progress. Work on the same words and logical lines as
//! completion, before a closing parenthesis or even a complete argument is available.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::{Arc, EditorScope, Line, Token, exported, imports, lines, path, silent};
use pietto_semantic::semantic::function_table::function;

pub(crate) struct Signature {
    pub label: String,
    pub parameters: Vec<String>,
    pub documentation: Option<&'static str>,
}

pub(crate) struct Help {
    pub forms: Vec<Signature>,
    pub form: usize,
    pub argument: usize,
}

const DEFINES: &[&str] = &["def", "relationship", "derive", "constraint"];

/// Find the innermost unfinished call. A nested expression or list owns its commas.
fn call(line: &Line, offset: usize) -> Option<(String, usize)> {
    let mut stack = Vec::new();
    for (i, token) in line.tokens.iter().take_while(|token| token.end <= offset).enumerate() {
        match token.text.as_str() {
            "(" | "[" => stack.push((i, 0)),
            ")" | "]" => {
                let (open, _) = stack.pop()?;
                if (line.word(open) == "(") != (token.text == ")") {
                    return None;
                }
            }
            "," => {
                if let Some((_, count)) = stack.last_mut() {
                    *count += 1;
                }
            }
            _ => {}
        }
    }
    let (open, argument) = stack.into_iter().rev().find(|(open, _)| {
        line.word(*open) == "(" && open.checked_sub(1).and_then(|i| line.tokens.get(i)).is_some_and(|t| t.word)
    })?;
    if open == 2 && DEFINES.contains(&line.word(0)) {
        return None;
    }
    let mut start = open - 1;
    while start > 0 && line.word(start - 1) == "." {
        start = start.checked_sub(2)?;
        if !line.tokens.get(start)?.word {
            return None;
        }
    }
    let name = line.tokens.get(start..open)?.iter().map(|token| token.text.as_str()).collect();
    Some((name, argument))
}

/// A label is presentation only. A comma in a Decimal type or in a string is never
/// a parameter boundary, whether the label is written locally or supplied by the compiler.
fn signature(label: String, documentation: Option<&'static str>) -> Option<Signature> {
    let chars: Vec<_> = label.chars().collect();
    let words = lines(&chars);
    let tokens = &words.first()?.tokens;
    let open = tokens.iter().position(|token| token.text == "(")?;
    let mut start = tokens.get(open)?.end;
    let mut depth = 0_usize;
    let mut parameters = Vec::new();
    for token in tokens.iter().skip(open + 1) {
        match token.text.as_str() {
            ")" | "," if depth == 0 => {
                let parameter: String = chars.get(start..token.start)?.iter().collect();
                if !parameter.trim().is_empty() {
                    parameters.push(parameter.trim().to_owned());
                }
                if token.text == ")" {
                    return Some(Signature { label, parameters, documentation });
                }
                start = token.end;
            }
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

/// Only the header belongs in the label. In particular, do not include the body of
/// a one-line definition or comments between parameters.
fn header(chars: &[char], line: &Line) -> Option<String> {
    if line.word(2) != "(" {
        return None;
    }
    let mut depth = 0_usize;
    let mut previous = None;
    let mut label = String::new();
    for Token { text, start, end, .. } in &line.tokens {
        match text.as_str() {
            ":" if depth == 0 => return Some(label),
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.checked_sub(1)?,
            _ => {}
        }
        if previous.is_some_and(|past| past < *start) {
            label.push(' ');
        }
        label.extend(chars.get(*start..*end)?);
        previous = Some(*end);
    }
    None
}

pub(crate) fn help(chars: &[char], offset: usize, module: &dyn Fn(&str) -> Option<Arc<EditorScope>>) -> Option<Help> {
    if silent(chars, offset) {
        return None;
    }
    let lines = lines(chars);
    let line = lines.iter().rev().find(|line| line.start < offset)?;
    let (name, argument) = call(line, offset)?;
    let mut local =
        lines.iter().filter(|line| line.indent == 0 && DEFINES.contains(&line.word(0)) && line.word(1) == name);
    let first = local.next();
    if local.next().is_some() {
        return None;
    }
    // Consult only the single matching callable import. A missing or ambiguous
    // declaration must not fall through to a built-in with the same spelling.
    let mut external = None;
    for line in lines.iter().filter(|line| line.word(0) == "from" && line.word(2) == "import") {
        for (kind, declared, local) in imports(line) {
            if !matches!(kind, "def" | "relationship") || local != name {
                continue;
            }
            if external.is_some() {
                return None;
            }
            let scope = module(path(line.word(1))?)?;
            if !scope.exports.iter().any(|(of, name)| *of == kind && name == declared) {
                return None;
            }
            external = Some(Arc::clone(exported(&scope, kind, declared)?));
        }
    }
    let forms: Vec<_> = match (first, external) {
        (Some(_), Some(_)) => return None,
        (Some(line), None) => vec![signature(header(chars, line)?, None)?],
        (None, Some(found)) => vec![signature(found.detail.clone(), None)?],
        (None, None) => {
            let builtin = function(&name)?;
            builtin.forms.iter().filter_map(|form| signature((*form).to_owned(), Some(builtin.gives))).collect()
        }
    };
    // A last parameter `...` stands for every further argument.
    let more = |form: &Signature| form.parameters.last().is_some_and(|last| last == "...");
    let form = forms
        .iter()
        .position(|form| argument < form.parameters.len() || more(form))
        .or_else(|| forms.iter().position(|form| argument == 0 && form.parameters.is_empty()))?;
    let last = forms.get(form)?.parameters.len().saturating_sub(1);
    Some(Help { forms, form, argument: argument.min(last) })
}

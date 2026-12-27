//! `pietto migrate`. Without `--since` it modernizes the spelling of one old file. With
//! `--since RELEASE` it lists affected expressions. Unless `--list` is set, it also prints the file
//! with affected sums rewritten to keep their old meaning.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

mod enums;
mod sums;
mod uuids;

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use pietto_argparse::argparse::{Arg, ArgumentParser, Nargs};
use pietto_ast::ast_nodes::{Ast, Expr, Id, Script, Span};
use pietto_diag::errors::{Diagnostic, Severity, StrOrPath};
use pietto_emit::_project::project_sql_emission_cli::_once;
use pietto_project::_project::check::describe_project;
use pietto_project::_project_explain::lineage::opened_text;
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pietto_project_core::_project::module_package_compilation::_dependency_package;
use pietto_semantic::semantic::constructor_calls::shadowed_builtin_names;
use pietto_semantic::semantic::typed_places::{TypedPlaces, keeping_types};
use pietto_syntax::lexer::Tok;
use pietto_syntax::parser_api::{parse_source, read_bounded, size_failure_result};
use pietto_syntax::source_format::_tokens;
use pietto_syntax::tokens::NEWLINE;
use pyvalue::{PyStr, pycat};

use super::{
    _EXIT_DIAGNOSTIC_ERROR, _EXIT_USAGE_ERROR, _cli_error_message, _command_usage_error,
    _escape_cli_text, _escape_cli_text_py, _has_errors, _package_version, _print_cli_error,
    _print_project_error, _render_diagnostics, _run_migrate, _write_stderr, _write_stderr_py,
    _write_stdout_bytes, _write_stdout_py, Namespace, Out, PATH, PROJECT_ROOT_ARGUMENT, analyse,
    ns_bool, ns_list, ns_str, os_path, path_of, read_failure,
};

type Release = [u32; 3];

/// A change of what a source means.
struct Change {
    /// The first release that has it.
    release: Release,
    find: fn(&Source<'_>) -> Vec<Place>,
}

/// The last release that also changed what `CHANGES` has no row for: its release notes say it.
const LAST_IN_PART: Release = [0, 2, 9];

/// Each change, the oldest first.
const CHANGES: &[Change] = &[
    // A `sum` over no rows, or over None alone, is 0 (f14).
    Change {
        release: [0, 2, 9],
        find: sums::find,
    },
    // MySQL files order enum labels by declaration and compare UUIDs by their bytes.
    Change {
        release: [0, 2, 9],
        find: enums::find_mysql,
    },
];

/// A source that passes its check, as its author wrote it.
struct Source<'a> {
    ast: &'a Ast,
    script: Id<Script>,
    types: &'a TypedPlaces,
    text: &'a Text,
    shadowed: &'a BTreeSet<String>,
    /// A module of a project, and no file of its own.
    module: bool,
}

impl Source<'_> {
    /// Where the author wrote `value`, which a chain of comparisons can hold twice.
    fn span(&self, value: Expr) -> Span {
        Span {
            occurrence: 0,
            ..pietto_semantic::py::span(self.ast, value.raw()).clone()
        }
    }
}

/// A place that means something else now.
struct Place {
    /// What `text` replaces to keep the old meaning.
    bytes: Range<usize>,
    /// Empty where no text keeps it: such a place is only listed.
    text: String,
    /// What the list says between the two.
    change: &'static str,
}

/// The text of a source without its BOM, and its tokens: layout but for the end of a line is none.
struct Text {
    body: String,
    tokens: Vec<Tok>,
}

impl Text {
    fn new(source: &str) -> Self {
        let body = source.strip_prefix(BOM).unwrap_or(source).to_owned();
        let tokens = _tokens(&body).1.tokens;
        Self { body, tokens }
    }

    /// The tokens of `span`.
    fn at(&self, span: &Span) -> Range<usize> {
        let before = |place: (u32, u32)| {
            (self.tokens).partition_point(|token| (token.line, token.col + 1) < place)
        };
        let start = before((span.line, span.column));
        let mut end = before((span.end_line, span.end_column));
        while end > start && self.tokens[end - 1].ty == NEWLINE {
            end -= 1;
        }
        start..end
    }

    fn bytes(&self, tokens: Range<usize>) -> Range<usize> {
        match &self.tokens[tokens] {
            [] => 0..0,
            [first, .., last] => first.b0 as usize..last.b1 as usize,
            [only] => only.b0 as usize..only.b1 as usize,
        }
    }

    /// The text of the token at `index`; empty for the end of a line and outside the source.
    fn word(&self, index: usize) -> &str {
        (self.tokens.get(index))
            .filter(|token| token.ty != NEWLINE && token.fixed == 0)
            .map_or("", |token| token.text(&self.body))
    }

    /// The text of `tokens` on one line, without its comments.
    fn line(&self, tokens: Range<usize>) -> String {
        let mut line = String::new();
        let mut end = None;
        for index in tokens {
            let word = self.word(index);
            let token = &self.tokens[index];
            let gap = end.is_some_and(|end| end < token.b0);
            if gap && !line.ends_with('(') && word != ")" {
                line.push(' ');
            }
            line.push_str(word);
            end = Some(token.b1);
        }
        line
    }

    /// The tokens within `bytes`.
    fn within(&self, bytes: &Range<usize>) -> Range<usize> {
        let before = |at: usize| (self.tokens).partition_point(|token| (token.b0 as usize) < at);
        before(bytes.start)..before(bytes.end)
    }

    /// The line and the column of the token at `index`.
    fn place(&self, index: usize) -> (u32, u32) {
        (self.tokens.get(index)).map_or((0, 0), |token| (token.line, token.col + 1))
    }
}

const BOM: char = '\u{feff}';

/// What `--since` reads.
enum Input {
    File(PyStr, String),
    Project(PyStr),
}

struct Module {
    path: PyStr,
    source: String,
    ast: Ast,
    script: Id<Script>,
    shadowed: BTreeSet<String>,
}

/// An input that does not pass its check: the exit code, and what `check` says of it.
struct Refused {
    code: i64,
    errors: Vec<Arc<pietto_project_core::_project::model::ProjectDiscoveryError>>,
    diagnostics: Vec<Arc<Diagnostic>>,
}

impl Input {
    /// The sources that the author can change, each as `rewritten` has it, and the types that their
    /// check finds.
    fn check(
        &self,
        rewritten: &HashMap<PyStr, String>,
    ) -> Out<Result<(Vec<Module>, TypedPlaces), Refused>> {
        let refused = |code, errors, diagnostics| Refused {
            code,
            errors,
            diagnostics,
        };
        Ok(match self {
            Self::File(path, source) => {
                let source = rewritten.get(path).unwrap_or(source);
                let parsed = parse_source(source, Some(StrOrPath::Path(path)));
                let Some(script) = parsed.ast.filter(|_| !_has_errors(&parsed.diagnostics)) else {
                    let code = _EXIT_DIAGNOSTIC_ERROR;
                    return Ok(Err(refused(code, Vec::new(), parsed.diagnostics)));
                };
                let (checked, types) = keeping_types(|| analyse(parsed.nodes, script, None, true));
                if _has_errors(&checked.semantic.diagnostics) {
                    let found = checked.semantic.diagnostics.clone();
                    return Ok(Err(refused(_EXIT_DIAGNOSTIC_ERROR, Vec::new(), found)));
                }
                let expansions = &checked.semantic.model.type_expansions;
                let types = types.without_aliases(&checked.nodes, expansions);
                let module = Module {
                    path: path.clone(),
                    source: source.clone(),
                    shadowed: shadowed_builtin_names(&checked.nodes, script),
                    ast: checked.nodes,
                    script,
                };
                Ok((vec![module], types))
            }
            Self::Project(root) => {
                let root = pietto_project::py::StrOrPath::Path(os_path(root)?);
                let rewritten = rewritten.clone().into_iter().collect();
                let found = describe_project(&mut Ast::new(), &root, &rewritten);
                let parsed = &found.parse;
                if !found.ok {
                    let code = if parsed.errors.is_empty() {
                        _EXIT_DIAGNOSTIC_ERROR
                    } else {
                        _EXIT_USAGE_ERROR
                    };
                    let diagnostics = [&parsed.diagnostics[..], &found.diagnostics].concat();
                    return Ok(Err(refused(code, parsed.errors.clone(), diagnostics)));
                }
                // A package keeps its bytes: it is migrated in its own project.
                let packages = parsed.package_compilation.as_deref();
                let mut modules: Vec<_> = (parsed.inputs.iter())
                    .filter(|input| _dependency_package(packages, &input.path).is_none())
                    .filter_map(|input| {
                        let source = opened_text(parsed, &input.path)?.to_owned();
                        // TypedPlaces uses the project's slash-separated path on every host.
                        let parsed = parse_source(&source, Some(StrOrPath::Str(&input.path)));
                        let script = parsed.ast?;
                        Some(Module {
                            path: input.path.clone(),
                            source,
                            script,
                            shadowed: shadowed_builtin_names(&parsed.nodes, script),
                            ast: parsed.nodes,
                        })
                    })
                    .collect();
                if parsed.compilation_mode == ProjectCompilationMode::LegacyFlat {
                    // All files share a callable namespace in a schema 1 project.
                    let shadowed = modules
                        .iter()
                        .flat_map(|m| m.shadowed.iter().cloned())
                        .collect();
                    for module in &mut modules {
                        module.shadowed.clone_from(&shadowed);
                    }
                }
                Ok((modules, found.types))
            }
        })
    }
}

/// One line of the list.
struct Note {
    module: usize,
    place: (u32, u32),
    text: String,
}

/// A text that stands for one of the author's.
struct Written {
    /// What the author wrote.
    own: Range<usize>,
    change: &'static str,
    /// As the last pass left it.
    text: String,
    /// Where it stands in the source now; None once the text of an outer place holds it.
    at: Option<Range<usize>>,
}

/// Where the places of a source are once other texts stand in it. For each text its end, and how much
/// was written and taken away up to there.
struct Moves(Vec<[usize; 3]>);

impl Moves {
    /// `texts`: what each replaces, in order, and its length.
    fn new(texts: impl Iterator<Item = (Range<usize>, usize)>) -> Self {
        let mut all = [0; 3];
        let add = |(bytes, length): (Range<usize>, usize)| {
            all = [bytes.end, all[1] + length, all[2] + bytes.len()];
            all
        };
        Self(texts.map(add).collect())
    }

    /// `bytes`, which are inside none of the texts.
    fn of(&self, bytes: &Range<usize>) -> Range<usize> {
        let of = |at: usize| {
            let before = &self.0[..self.0.partition_point(|text| text[0] <= at)];
            before.last().map_or(at, |[_, more, less]| at + more - less)
        };
        of(bytes.start)..of(bytes.end)
    }
}

/// Whether one of `ranges`, which are apart and in order, holds `bytes`.
fn inside(bytes: &Range<usize>, ranges: &[Range<usize>]) -> bool {
    let next = ranges.partition_point(|range| range.end < bytes.end);
    (ranges.get(next)).is_some_and(|range| range.start <= bytes.start)
}

/// What `changes` find in an input that passes its check.
struct Migrated {
    paths: Vec<PyStr>,
    /// In the order of the modules and their lines.
    notes: Vec<Note>,
    /// Each module that a change rewrites, with the old meaning kept.
    sources: HashMap<PyStr, String>,
    /// Why the rewritten sources do not hold.
    broken: Option<String>,
}

/// Limit rewriting passes. The result of the last pass still needs its check.
const PASSES: usize = 100;

/// Rewrites the innermost places, and checks and looks again until none is left: what an outer place
/// means can depend on an inner one, also through the output of an earlier query.
fn migrate(input: &Input, changes: &[&Change]) -> Out<Result<Migrated, Refused>> {
    let mut found = Migrated {
        paths: Vec::new(),
        notes: Vec::new(),
        sources: HashMap::new(),
        broken: None,
    };
    let mut written: Vec<Text> = Vec::new();
    // What the passes wrote into each module, in the order of its source, an outer text first.
    let mut edits: Vec<Vec<Written>> = Vec::new();
    for round in 0.. {
        let (modules, types) = match input.check(&found.sources)? {
            Ok(checked) => checked,
            Err(refused) if edits.is_empty() => return Ok(Err(refused)),
            Err(refused) => {
                let first = (refused.diagnostics.iter())
                    .find(|item| item.severity == Severity::Error)
                    .map(|item| {
                        let message = item.message.as_str().unwrap_or_default();
                        format!("does not pass its check ({}: {message})", item.code)
                    });
                found.broken = Some(first.unwrap_or_else(|| "cannot be read".to_owned()));
                break;
            }
        };
        if edits.is_empty() {
            found.paths = modules.iter().map(|module| module.path.clone()).collect();
            written = (modules.iter())
                .map(|module| Text::new(&module.source))
                .collect();
            edits = modules.iter().map(|_| Vec::new()).collect();
        }
        let mut rewrote = false;
        for (index, module) in modules.iter().enumerate() {
            let text = Text::new(&module.source);
            let source = Source {
                ast: &module.ast,
                script: module.script,
                types: &types,
                text: &text,
                shadowed: &module.shadowed,
                module: matches!(input, Input::Project(_)),
            };
            let places = changes.iter().flat_map(|change| (change.find)(&source));
            let (mut places, only_listed): (Vec<Place>, Vec<Place>) =
                places.partition(|place| !place.text.is_empty());
            // A later round finds the same ones again, some of them twice.
            for place in only_listed.iter().filter(|_| round == 0) {
                let own = written[index].within(&place.bytes);
                found.notes.push(Note {
                    module: index,
                    place: written[index].place(own.start),
                    text: format!("{} {}", written[index].line(own), place.change),
                });
            }
            places.sort_by_key(|place| (place.bytes.start, Reverse(place.bytes.end)));
            places.dedup_by(|one, other| one.bytes == other.bytes);
            let holds_next: Vec<bool> = (places.windows(2))
                .map(|pair| pair[1].bytes.start < pair[0].bytes.end)
                .chain([false])
                .collect();
            let places: Vec<Place> = (places.into_iter().zip(holds_next))
                .filter_map(|(place, holds)| (!holds).then_some(place))
                .collect();
            if places.is_empty() {
                continue;
            }
            if round == PASSES {
                found.broken = Some("still has such places".to_owned());
                break;
            }
            let mut body = String::new();
            let mut end = 0;
            for place in &places {
                body.push_str(&text.body[end..place.bytes.start]);
                body.push_str(&place.text);
                end = place.bytes.end;
            }
            body.push_str(&text.body[end..]);
            note(&mut edits[index], places, &body);
            if module.source.starts_with(BOM) {
                body.insert(0, BOM);
            }
            found.sources.insert(module.path.clone(), body);
            rewrote = true;
        }
        if !rewrote {
            break;
        }
    }
    for (module, (text, edits)) in written.iter().zip(&edits).enumerate() {
        found.notes.extend(edits.iter().map(|one| {
            let own = text.within(&one.own);
            let kept = Text::new(&one.text);
            Note {
                module,
                place: text.place(own.start),
                // As the author wrote it, and what to write in its place.
                text: format!(
                    "{} {}: {}",
                    text.line(own),
                    one.change,
                    kept.line(0..kept.tokens.len()),
                ),
            }
        }));
    }
    found.notes.sort_by_key(|note| (note.module, note.place));
    Ok(Ok(found))
}

/// Brings `edits` up to a pass that wrote `places` and left `body`. A place in a text that an earlier
/// pass wrote is none of the author's: it only changes that text.
fn note(edits: &mut Vec<Written>, places: Vec<Place>, body: &str) {
    let texts = || (edits.iter()).filter_map(|one| Some((one.at.clone()?, one.own.len())));
    let author = Moves::new(texts());
    let earlier: Vec<Range<usize>> = texts().map(|(at, _)| at).collect();
    let now = Moves::new((places.iter()).map(|place| (place.bytes.clone(), place.text.len())));
    let new: Vec<Place> = (places.into_iter())
        .filter(|place| !inside(&place.bytes, &earlier))
        .collect();
    let outer: Vec<Range<usize>> = new.iter().map(|place| place.bytes.clone()).collect();
    for one in edits.iter_mut() {
        one.at = one.at.take().filter(|at| !inside(at, &outer));
    }
    edits.extend(new.into_iter().map(|place| Written {
        own: author.of(&place.bytes),
        change: place.change,
        text: place.text,
        at: Some(place.bytes),
    }));
    edits.sort_by_key(|one| (one.own.start, Reverse(one.own.end)));
    for one in edits {
        if let Some(at) = &mut one.at {
            *at = now.of(at);
            body[at.clone()].clone_into(&mut one.text);
        }
    }
}

/// The `migrate` command of the `pietto` parser.
pub(super) fn configure(parser: &mut ArgumentParser) {
    let Some(migrate) = parser.add_parser(
        "migrate",
        Some("write migrated Pietto source to stdout without changing the input"),
    ) else {
        return;
    };
    migrate.add_argument(
        Arg::positional("path")
            .type_(PATH)
            .nargs(Nargs::ZeroOrMore)
            .help("Pietto source file; several with --since and --list"),
    );
    migrate.add_argument(
        Arg::option(&["--project"])
            .custom(_once)
            .type_(PROJECT_ROOT_ARGUMENT)
            .help("explicit Pietto project root, with --since and --list"),
    );
    migrate.add_argument(
        Arg::option(&["--since"])
            .custom(_once)
            .metavar("RELEASE")
            .help(
                "source release, such as 0.2.8: rewrite sums and flag MySQL enum and UUID changes",
            ),
    );
    migrate.add_argument(
        Arg::option(&["--list"])
            .store_true()
            .help("with --since: only print each place that means something else now"),
    );
}

pub(super) fn run(args: &Namespace, parser: &ArgumentParser, columns: i64) -> Out<i64> {
    let paths: Vec<PyStr> = ns_list(args, "path").iter().map(path_of).collect();
    let root = ns_str(args, "project").map(|root| path_of(&root));
    let list = ns_bool(args, "list");
    let usage = |message: String| _command_usage_error(parser, columns, "migrate", message);
    let since = ns_str(args, "since");
    let wrong = match (&root, paths.len()) {
        (Some(_), 1..) => "argument path: not allowed with argument --project",
        (None, 0) => "the following arguments are required: path",
        _ if since.is_none() && (list || root.is_some()) => "--list and --project need --since",
        (Some(_), _) if !list => "--project needs --list",
        (None, 2..) if since.is_none() || !list => "several paths need --since and --list",
        _ => "",
    };
    if !wrong.is_empty() {
        return usage(wrong.to_owned());
    }
    let Some(since) = since else {
        return paths.first().map_or(Ok(0), _run_migrate);
    };
    let Some(since) = since.as_str().and_then(release) else {
        return usage("argument --since: expected a release such as 0.2.8".to_owned());
    };
    let newest = (release(&_package_version()).into_iter())
        .chain(CHANGES.iter().map(|change| change.release))
        .max();
    if let Some([major, minor, patch]) = newest.filter(|newest| since > *newest) {
        return usage(format!(
            "argument --since: this Pietto knows no release after {major}.{minor}.{patch}"
        ));
    }
    if since < LAST_IN_PART {
        let [major, minor, patch] = LAST_IN_PART;
        _write_stderr(&format!(
            "pietto migrate: note: not every change up to {major}.{minor}.{patch} is found here; the \
             release notes have them all\n"
        ));
    }
    let changes: Vec<&Change> = (CHANGES.iter())
        .filter(|change| change.release > since)
        .collect();
    if let Some(root) = root {
        return migrate_input(&Input::Project(root), &changes, list);
    }
    let mut code = 0;
    for path in paths {
        let one = match read_bounded(&path) {
            Ok(Some(source)) => migrate_input(&Input::File(path, source), &changes, list)?,
            Ok(None) => {
                _render_diagnostics(&size_failure_result(&path).diagnostics, &path);
                _EXIT_DIAGNOSTIC_ERROR
            }
            Err(error) => {
                _print_cli_error(
                    &path,
                    &_cli_error_message(&read_failure(error), Some(&path)),
                );
                _EXIT_USAGE_ERROR
            }
        };
        code = code.max(one);
    }
    Ok(code)
}

fn release(text: &str) -> Option<Release> {
    let mut parts = text.split('.').map(|part| {
        let digits = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        part.parse().ok().filter(|_| digits)
    });
    let release = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(release)
}

fn migrate_input(input: &Input, changes: &[&Change], list: bool) -> Out<i64> {
    let (Input::File(shown, _) | Input::Project(shown)) = input;
    let found = match migrate(input, changes)? {
        Ok(found) => found,
        Err(refused) => {
            for error in &refused.errors {
                _print_project_error(error);
            }
            let shown = match input {
                Input::File(path, _) => path.clone(),
                Input::Project(_) => PyStr::from("."),
            };
            _render_diagnostics(&refused.diagnostics, &shown);
            return Ok(refused.code);
        }
    };
    let lines: Vec<PyStr> = (found.notes.iter())
        .map(|note| {
            pycat!(
                _escape_cli_text_py(&found.paths[note.module]),
                format!(":{}:{}  ", note.place.0, note.place.1),
                _escape_cli_text(&note.text),
                "\n"
            )
        })
        .collect();
    let lines = PyStr::join("", &lines);
    if list && !lines.is_empty() {
        _write_stdout_py(&lines)?;
    } else {
        _write_stderr_py(&lines);
    }
    if let Some(broken) = found.broken {
        let message = format!(
            "the source with the old meaning kept {broken}; change the listed places by hand"
        );
        _print_cli_error(shown, &message);
        return Ok(_EXIT_DIAGNOSTIC_ERROR);
    }
    if let (false, Input::File(path, source)) = (list, input) {
        _write_stdout_bytes(found.sources.get(path).unwrap_or(source).as_bytes())?;
    }
    Ok(0)
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    /// The sums of `s` are places only once the query that gives `s` is rewritten, as they are where
    /// the type of a sum is never None.
    fn later(source: &Source<'_>) -> Vec<Place> {
        let body = &source.text.body;
        let rewritten = body.contains("count(fee)");
        (sums::find(source).into_iter())
            .filter(|place| rewritten || &body[place.bytes.clone()] != "sum(s)")
            .collect()
    }

    #[test]
    fn an_outer_line_holds_what_a_later_pass_finds_in_it() {
        let source = r#"shape Order:
    id: Int
    month: Int
    fee: Int | None

source orders: Order = postgres.table("app.orders")

query m:
    from orders
    group by id, month
    select id, month, s = sum(fee), t = min(fee)

query q:
    from m
    group by month
    select:
        month
        s = sum(s)
        before = sum(sum(s)) window(order by month rows 1 preceding exclude current row) + 1
        none = sum(sum(s)) window(order by month rows 1 preceding exclude current row) is None
        both = sum(sum(t) - sum(s)) window() * 2
"#;
        let input = Input::File(PyStr::from("later.pietto"), source.to_owned());
        let change = Change {
            release: [0, 0, 0],
            find: later,
        };
        let Ok(Ok(found)) = migrate(&input, &[&change]) else {
            panic!("the source passes its check");
        };

        let was = "is 0 where it was None, over no rows or only None; to keep None";
        let kept = |name: &str| format!("sum({name}) if count({name}) > 0 else None");
        let (s, t) = (kept("s"), kept("t"));
        let frame = "window(order by month rows 1 preceding exclude current row)";
        let before = format!("(sum({s}) {frame} if count({s}) {frame} > 0 else None)");
        let none = format!("count({s}) {frame} == 0");
        let both = format!("({t}) - ({s})");
        let both = format!("(sum({both}) window() if count({both}) window() > 0 else None)");
        let lines: Vec<_> = (found.notes.iter())
            .map(|note| (note.place, note.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                ((11, 27), &*format!("sum(fee) {was}: {}", kept("fee"))),
                ((18, 13), &*format!("sum(s) {was}: {s}")),
                ((19, 18), &*format!("sum(sum(s)) {frame} {was}: {before}")),
                (
                    (20, 16),
                    &*format!(
                        "sum(sum(s)) {frame} is None is False where it was True, over no rows or \
                         only None; to keep True: {none}"
                    )
                ),
                (
                    (21, 16),
                    &*format!("sum(sum(t) - sum(s)) window() {was}: {both}")
                ),
                ((21, 20), &*format!("sum(t) {was}: ({t})")),
                ((21, 29), &*format!("sum(s) {was}: ({s})")),
            ]
        );
        let written = source
            .replace("= sum(fee)", &format!("= {}", kept("fee")))
            .replace("= sum(s)", &format!("= {s}"))
            .replace(&format!("sum(sum(s)) {frame} is None"), &none)
            .replace(&format!("sum(sum(s)) {frame}"), &before)
            .replace("sum(sum(t) - sum(s)) window()", &both);
        assert_eq!(found.sources.into_values().collect::<Vec<_>>(), [written]);
        assert_eq!(found.broken, None);
    }
}

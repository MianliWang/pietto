//! `argparse.ArgumentParser` of CPython 3.13.13 for the features listed in
//! the crate docs, or of the interpreter [`ArgumentParser::set_python`] names
//! ([`Version`]). Every text function takes `columns`, the value of
//! `shutil.get_terminal_size().columns` ([`crate::shutil`]) that CPython
//! reads whenever it builds a `HelpFormatter`.
//!
//! Where CPython prints and exits, parsing returns an [`Exit`]: the caller
//! decides how to write it, as Pietto's parser subclasses do (`error`,
//! `_print_message`).

use std::collections::BTreeMap;

use pyvalue::PyStr;
use pyvalue::repr::repr_str;
use pyvalue::unicode::{is_printable, is_re_digit, is_space, upper};

use crate::unicode_delta::DIGIT_ON_314;
use crate::{Version, textwrap};

type Text = Vec<u32>;

fn text(s: &str) -> Text {
    s.chars().map(u32::from).collect()
}

fn pystr(t: &[u32]) -> PyStr {
    PyStr::from_code_points(t.iter().copied()).unwrap_or_else(|_| PyStr::new())
}

fn eq(t: &[u32], s: &str) -> bool {
    t.iter().copied().eq(s.chars().map(u32::from))
}

fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

/// `repr(s)` on `python` (U1): pyvalue's `repr_str` is 3.13's (Unicode 15.1); a code point whose
/// `str.isprintable()` differs on that interpreter's Unicode version is escaped or printed instead.
fn repr_on(s: &PyStr, python: Version) -> String {
    let flips = python.printable_flips();
    let full = repr_str(s);
    if !s.code_points().any(|cp| in_ranges(flips, cp)) {
        return full;
    }
    let quote = if full.starts_with('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for cp in s.code_points() {
        if in_ranges(flips, cp) {
            // Never a quote, a backslash or below U+0100: only its own escape changes.
            match char::from_u32(cp).filter(|_| !is_printable(cp)) {
                Some(c) => out.push(c),
                None if cp <= 0xFFFF => out.push_str(&format!("\\u{cp:04x}")),
                None => out.push_str(&format!("\\U{cp:08x}")),
            }
        } else if cp == u32::from(quote) {
            out.push('\\');
            out.push(quote);
        } else {
            let one = repr_str(&PyStr::from_code_points([cp]).expect("a str's code point"));
            out.push_str(&one[1..one.len() - 1]);
        }
    }
    out.push(quote);
    out
}

fn char_len(s: &str) -> i64 {
    i64::try_from(s.chars().count()).unwrap_or(i64::MAX)
}

/// 3.12's `re.findall(r'\(.*?\)+(?=\s|$)|\[.*?\]+(?=\s|$)|\S+', usage)` (N1): a bracketed run
/// that ends before whitespace or the end is one part, else each run of non-space.
fn usage_regexp_parts(usage: &str) -> Vec<String> {
    let chars: Vec<char> = usage.chars().collect();
    let ends_part = |i: usize| chars.get(i).is_none_or(|c| c.is_whitespace());
    let mut parts = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let close = match chars[i] {
            '(' => Some(')'),
            '[' => Some(']'),
            _ => None,
        };
        let mut end = None;
        let mut j = i + 1;
        // `.*?` grows one character (never a newline) at a time; `\)+` then takes the whole run.
        while let (Some(close), None, Some(&c)) = (close, end, chars.get(j)) {
            if c == close {
                let run = j + chars[j..].iter().take_while(|&&d| d == close).count();
                end = ends_part(run).then_some(run);
            }
            if c == '\n' {
                break;
            }
            j += 1;
        }
        let end = end.unwrap_or_else(|| i + chars[i..].iter().take_while(|c| !c.is_whitespace()).count());
        parts.push(chars[i..end].iter().collect());
        i = end;
    }
    parts
}

const DASH: u32 = '-' as u32;
const EQUALS: u32 = '=' as u32;

/// A value in the namespace.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `None`.
    None,
    /// `bool`.
    Bool(bool),
    /// `str`.
    Str(PyStr),
    /// `list`.
    List(Vec<Value>),
    /// `tuple`.
    Tuple(Vec<Value>),
}

impl Value {
    /// `repr(value)`.
    #[must_use]
    pub fn py_repr(&self) -> String {
        let items = |values: &[Value]| values.iter().map(Value::py_repr).collect::<Vec<_>>().join(", ");
        match self {
            Self::None => "None".into(),
            Self::Bool(true) => "True".into(),
            Self::Bool(false) => "False".into(),
            Self::Str(s) => repr_str(s),
            Self::List(values) => format!("[{}]", items(values)),
            Self::Tuple(values) if values.len() == 1 => format!("({},)", items(values)),
            Self::Tuple(values) => format!("({})", items(values)),
        }
    }

    /// `str(value)`.
    #[must_use]
    pub fn py_str(&self) -> PyStr {
        match self {
            Self::Str(s) => s.clone(),
            other => PyStr::from(other.py_repr()),
        }
    }
}

/// `nargs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nargs {
    /// `None`: one value.
    Single,
    /// `'?'`.
    Optional,
    /// `'*'`.
    ZeroOrMore,
    /// `'+'`.
    OneOrMore,
    /// `argparse.PARSER` (subparsers).
    Parser,
    /// An integer; `Exactly(0)` for flags.
    Exactly(usize),
}

/// What a `type` callable raised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeError {
    /// `ArgumentTypeError(message)`.
    ArgumentType(String),
    /// `TypeError` or `ValueError`: "invalid <name> value: <repr>".
    Invalid,
}

/// A `type` callable and its `__name__`.
#[derive(Clone, Copy, Debug)]
pub struct Type {
    /// `type.__name__`.
    pub name: &'static str,
    /// The call.
    pub convert: fn(&PyStr) -> Result<Value, TypeError>,
}

/// A custom `Action.__call__(parser, namespace, values, option_string)`;
/// `Err(message)` is `parser.error(message)`.
pub type CustomAction = fn(&mut Namespace, &Action, Value, Option<&PyStr>) -> Result<(), PyStr>;

/// The action class.
#[derive(Clone, Debug)]
pub enum Kind {
    /// `store` (and the default).
    Store,
    /// `store_const`, `store_true`.
    StoreConst,
    /// `append`.
    Append,
    /// `help`.
    Help,
    /// `version`, with its text.
    Version(String),
    /// The subparsers action.
    Parsers(SubParsers),
    /// A user `Action` subclass.
    Custom(CustomAction),
}

/// `_SubParsersAction`'s state.
#[derive(Clone, Debug)]
pub struct SubParsers {
    prog_prefix: String,
    parsers: Vec<(String, ArgumentParser)>,
    choices_actions: Vec<Action>,
}

/// An `argparse.Action`. `dest: None` and `default: None` are `SUPPRESS`.
#[derive(Clone, Debug)]
pub struct Action {
    /// `option_strings`.
    pub option_strings: Vec<String>,
    /// `dest`.
    pub dest: Option<String>,
    /// `nargs`.
    pub nargs: Nargs,
    /// `const`.
    pub const_value: Value,
    /// `default`.
    pub default: Option<Value>,
    /// `type`.
    pub type_: Option<Type>,
    /// `choices`.
    pub choices: Option<Vec<String>>,
    /// `required`.
    pub required: bool,
    /// `help`.
    pub help: Option<String>,
    /// `metavar`.
    pub metavar: Option<String>,
    /// The action class.
    pub kind: Kind,
}

/// The keyword arguments of one `add_argument` call.
#[derive(Clone, Debug)]
pub struct Arg {
    option_strings: Vec<String>,
    dest: Option<String>,
    nargs: Option<Nargs>,
    const_value: Option<Value>,
    default: Option<Option<Value>>,
    type_: Option<Type>,
    choices: Option<Vec<String>>,
    required: bool,
    help: Option<String>,
    metavar: Option<String>,
    kind: Kind,
    /// The action class's own default; `None` is `SUPPRESS`.
    class_default: Option<Value>,
}

impl Arg {
    fn new(option_strings: Vec<String>, dest: Option<String>) -> Self {
        Self {
            option_strings,
            dest,
            nargs: None,
            const_value: None,
            default: None,
            type_: None,
            choices: None,
            required: false,
            help: None,
            metavar: None,
            kind: Kind::Store,
            class_default: Some(Value::None),
        }
    }

    /// `add_argument(dest, ...)`.
    #[must_use]
    pub fn positional(dest: &str) -> Self {
        Self::new(Vec::new(), Some(dest.to_owned()))
    }

    /// `add_argument(*option_strings, ...)`; each starts with `-`.
    #[must_use]
    pub fn option(option_strings: &[&str]) -> Self {
        Self::new(option_strings.iter().map(|s| (*s).to_owned()).collect(), None)
    }

    /// `dest=`.
    #[must_use]
    pub fn dest(mut self, dest: &str) -> Self {
        self.dest = Some(dest.to_owned());
        self
    }

    /// `nargs=`.
    #[must_use]
    pub fn nargs(mut self, nargs: Nargs) -> Self {
        self.nargs = Some(nargs);
        self
    }

    /// `default=`; `None` is `SUPPRESS`.
    #[must_use]
    pub fn default(mut self, default: Option<Value>) -> Self {
        self.default = Some(default);
        self
    }

    /// `type=`.
    #[must_use]
    pub fn type_(mut self, type_: Type) -> Self {
        self.type_ = Some(type_);
        self
    }

    /// `choices=`.
    #[must_use]
    pub fn choices(mut self, choices: &[&str]) -> Self {
        self.choices = Some(choices.iter().map(|s| (*s).to_owned()).collect());
        self
    }

    /// `required=True`.
    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// `help=`.
    #[must_use]
    pub fn help(mut self, help: &str) -> Self {
        self.help = Some(help.to_owned());
        self
    }

    /// `metavar=`.
    #[must_use]
    pub fn metavar(mut self, metavar: &str) -> Self {
        self.metavar = Some(metavar.to_owned());
        self
    }

    /// `action="store_true"`.
    #[must_use]
    pub fn store_true(mut self) -> Self {
        self.kind = Kind::StoreConst;
        self.nargs = Some(Nargs::Exactly(0));
        self.const_value = Some(Value::Bool(true));
        self.class_default = Some(Value::Bool(false));
        self
    }

    /// `action="append"`.
    #[must_use]
    pub fn append(mut self) -> Self {
        self.kind = Kind::Append;
        self
    }

    /// `action="version", version=`.
    #[must_use]
    pub fn version(mut self, version: &str) -> Self {
        self.kind = Kind::Version(version.to_owned());
        self.nargs = Some(Nargs::Exactly(0));
        self.help.get_or_insert_with(|| "show program's version number and exit".to_owned());
        self.class_default = None;
        self
    }

    /// `action=<an Action subclass>` whose `__init__` is `Action`'s.
    #[must_use]
    pub fn custom(mut self, call: CustomAction) -> Self {
        self.kind = Kind::Custom(call);
        self
    }
}

/// A mutually exclusive group: `required` and its actions (indices).
#[derive(Clone, Debug)]
struct MutexGroup {
    required: bool,
    actions: Vec<usize>,
}

/// A handle from [`ArgumentParser::add_mutually_exclusive_group`].
#[derive(Clone, Copy, Debug)]
pub struct GroupId(usize);

/// `argparse.Namespace`: attributes in insertion order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Namespace(pub Vec<(String, Value)>);

impl Namespace {
    /// `getattr(namespace, name, None)`, `None` when absent.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    /// `setattr(namespace, name, value)`.
    pub fn set(&mut self, name: &str, value: Value) {
        match self.0.iter_mut().find(|(key, _)| key == name) {
            Some(slot) => slot.1 = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }

    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
}

/// Where CPython's parser would print and exit.
#[derive(Clone, Debug, PartialEq)]
pub enum Exit {
    /// `parser.error(message)` on the parser that failed (a subparser for
    /// its own arguments), with its `prog` and `format_usage()`.
    Error {
        /// `parser.prog`.
        prog: String,
        /// `parser.format_usage()`.
        usage: String,
        /// The message.
        message: PyStr,
    },
    /// `_print_message(text, sys.stdout)` then `exit(0)`: help or version.
    Print(String),
}

/// `argparse.ArgumentParser`.
#[derive(Clone, Debug)]
pub struct ArgumentParser {
    /// `prog`.
    pub prog: String,
    /// `usage`.
    pub usage: Option<String>,
    /// `description`.
    pub description: Option<String>,
    /// `epilog`.
    pub epilog: Option<String>,
    /// `allow_abbrev`.
    pub allow_abbrev: bool,
    actions: Vec<Action>,
    /// `_action_groups` titles and actions: positionals, then options.
    action_groups: Vec<(&'static str, Vec<usize>)>,
    mutex_groups: Vec<MutexGroup>,
    option_string_actions: Vec<(String, usize)>,
    defaults: Vec<(String, Value)>,
    subparsers: Option<usize>,
    python: Version,
}

/// `_negative_number_matcher.match(arg)`: from 3.14 `-\.?\d`, before it
/// `^-\d+$|^-\d*\.\d+$` (`$` also before a final newline).
fn looks_negative(arg: &[u32], python: Version) -> bool {
    if python.is_314() {
        let digit_at = |i: usize| arg.get(i).is_some_and(|&c| is_re_digit(c) || in_ranges(DIGIT_ON_314, c));
        return arg.first() == Some(&DASH) && (digit_at(1) || (arg.get(1) == Some(&u32::from('.')) && digit_at(2)));
    }
    let body = match arg.split_last() {
        Some((&last, rest)) if last == u32::from('\n') => rest,
        _ => arg,
    };
    let Some((&first, digits)) = body.split_first() else { return false };
    if first != DASH {
        return false;
    }
    let all_digits = |t: &[u32]| !t.is_empty() && t.iter().all(|&c| is_re_digit(c));
    if all_digits(digits) {
        return true;
    }
    digits
        .iter()
        .position(|&c| c == u32::from('.'))
        .is_some_and(|dot| digits[..dot].iter().all(|&c| is_re_digit(c)) && all_digits(&digits[dot + 1..]))
}

fn partition(t: &[u32]) -> (&[u32], Option<&[u32]>) {
    match t.iter().position(|&c| c == EQUALS) {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    }
}

impl ArgumentParser {
    /// `ArgumentParser(prog=prog)` with `add_help=True`.
    #[must_use]
    pub fn new(prog: &str) -> Self {
        let mut parser = Self {
            prog: prog.to_owned(),
            usage: None,
            description: None,
            epilog: None,
            allow_abbrev: true,
            actions: Vec::new(),
            action_groups: vec![("positional arguments", Vec::new()), ("options", Vec::new())],
            mutex_groups: Vec::new(),
            option_string_actions: Vec::new(),
            defaults: Vec::new(),
            subparsers: None,
            python: Version::ANCHOR,
        };
        let mut help = Arg::option(&["-h", "--help"]).default(None).help("show this help message and exit");
        help.kind = Kind::Help;
        help.nargs = Some(Nargs::Exactly(0));
        help.class_default = None;
        parser.add_argument(help);
        parser
    }

    fn build(&self, arg: Arg) -> Action {
        let positional = arg.option_strings.is_empty();
        let dest = arg.dest.unwrap_or_else(|| {
            let first = arg.option_strings.iter().find(|s| s.starts_with("--")).or(arg.option_strings.first());
            first.map(|s| s.trim_start_matches('-').replace('-', "_")).unwrap_or_default()
        });
        let nargs = arg.nargs.unwrap_or(Nargs::Single);
        let default = match arg.default {
            Some(default) => default,
            None => match self.defaults.iter().find(|(key, _)| *key == dest) {
                Some((_, value)) => Some(value.clone()),
                None => arg.class_default,
            },
        };
        let required = if positional {
            !matches!(nargs, Nargs::Optional | Nargs::ZeroOrMore | Nargs::Exactly(0))
        } else {
            arg.required
        };
        Action {
            option_strings: arg.option_strings,
            dest: Some(dest),
            nargs,
            const_value: arg.const_value.unwrap_or(Value::None),
            default,
            type_: arg.type_,
            choices: arg.choices,
            required,
            help: arg.help,
            metavar: arg.metavar,
            kind: arg.kind,
        }
    }

    fn push_action(&mut self, action: Action) -> usize {
        let index = self.actions.len();
        for option in &action.option_strings {
            self.option_string_actions.push((option.clone(), index));
        }
        let group = usize::from(!action.option_strings.is_empty());
        self.action_groups[group].1.push(index);
        self.actions.push(action);
        index
    }

    /// `add_argument(...)`.
    pub fn add_argument(&mut self, arg: Arg) {
        let action = self.build(arg);
        self.push_action(action);
    }

    /// `add_mutually_exclusive_group(required=)`.
    pub fn add_mutually_exclusive_group(&mut self, required: bool) -> GroupId {
        self.mutex_groups.push(MutexGroup { required, actions: Vec::new() });
        GroupId(self.mutex_groups.len() - 1)
    }

    /// `group.add_argument(...)`.
    pub fn add_group_argument(&mut self, group: GroupId, arg: Arg) {
        let action = self.build(arg);
        let index = self.push_action(action);
        if let Some(group) = self.mutex_groups.get_mut(group.0) {
            group.actions.push(index);
        }
    }

    /// `set_defaults(dest=value)`.
    pub fn set_defaults(&mut self, dest: &str, value: Value) {
        match self.defaults.iter_mut().find(|(key, _)| key == dest) {
            Some(slot) => slot.1 = value.clone(),
            None => self.defaults.push((dest.to_owned(), value.clone())),
        }
        for action in &mut self.actions {
            if action.dest.as_deref() == Some(dest) {
                action.default = Some(value.clone());
            }
        }
    }

    /// Print `python`'s `argparse` and `textwrap` text, here and in every
    /// subparser (lead ruling R-W9-45); the default is [`Version::ANCHOR`].
    pub fn set_python(&mut self, python: Version) {
        self.python = python;
        for action in &mut self.actions {
            if let Kind::Parsers(sub) = &mut action.kind {
                for (_, parser) in &mut sub.parsers {
                    parser.set_python(python);
                }
            }
        }
    }

    /// `_has_negative_number_optionals`: an option string looks like a negative number.
    fn has_negative_number_optionals(&self) -> bool {
        self.option_string_actions.iter().any(|(option, _)| looks_negative(&text(option), self.python))
    }

    /// `add_subparsers(dest=)`; `columns` is the width CPython reads here to
    /// build the subcommands' prog prefix from this parser's usage.
    pub fn add_subparsers(&mut self, dest: Option<&str>, columns: i64) {
        let positionals: Vec<usize> =
            (0..self.actions.len()).filter(|&i| self.actions[i].option_strings.is_empty()).collect();
        let formatter = HelpFormatter::new(&self.prog, columns, self.python);
        let usage = formatter.format_usage(self, self.usage.as_deref(), &positionals, "");
        let prog_prefix = formatter.finish(usage).trim_matches(|c| is_space(u32::from(c))).to_owned();
        let action = Action {
            option_strings: Vec::new(),
            dest: dest.map(str::to_owned),
            nargs: Nargs::Parser,
            const_value: Value::None,
            default: Some(Value::None),
            type_: None,
            choices: None,
            required: false,
            help: None,
            metavar: None,
            kind: Kind::Parsers(SubParsers { prog_prefix, parsers: Vec::new(), choices_actions: Vec::new() }),
        };
        self.subparsers = Some(self.push_action(action));
    }

    /// `subparsers.add_parser(name, help=)`: the new parser, for its arguments
    /// and `epilog`; `None` before [`Self::add_subparsers`].
    pub fn add_parser(&mut self, name: &str, help: Option<&str>) -> Option<&mut ArgumentParser> {
        let Kind::Parsers(sub) = &mut self.actions.get_mut(self.subparsers?)?.kind else { return None };
        if let Some(help) = help {
            sub.choices_actions.push(Action {
                option_strings: Vec::new(),
                dest: Some(name.to_owned()),
                nargs: Nargs::Single,
                const_value: Value::None,
                default: Some(Value::None),
                type_: None,
                choices: None,
                required: false,
                help: Some(help.to_owned()),
                metavar: Some(name.to_owned()),
                kind: Kind::Store,
            });
        }
        let prog = format!("{} {name}", sub.prog_prefix);
        let mut parser = ArgumentParser::new(&prog);
        parser.python = self.python;
        sub.parsers.push((name.to_owned(), parser));
        sub.parsers.last_mut().map(|(_, parser)| parser)
    }

    /// The subparser for `name`, if this parser has one.
    #[must_use]
    pub fn subparser(&self, name: &str) -> Option<&ArgumentParser> {
        let Kind::Parsers(sub) = &self.actions.get(self.subparsers?)?.kind else { return None };
        sub.parsers.iter().find(|(key, _)| key == name).map(|(_, parser)| parser)
    }

    /// The subparsers in `add_parser` order.
    #[must_use]
    pub fn subparsers(&self) -> Vec<(&str, &ArgumentParser)> {
        match self.subparsers.and_then(|i| self.actions.get(i)).map(|a| &a.kind) {
            Some(Kind::Parsers(sub)) => sub.parsers.iter().map(|(name, parser)| (name.as_str(), parser)).collect(),
            _ => Vec::new(),
        }
    }

    fn lookup(&self, option: &[u32]) -> Option<usize> {
        self.option_string_actions.iter().find(|(key, _)| eq(option, key)).map(|&(_, index)| index)
    }

    fn error(&self, message: &[u32], columns: i64) -> Exit {
        Exit::Error { prog: self.prog.clone(), usage: self.format_usage(columns), message: pystr(message) }
    }

    /// `parse_args(args)`.
    ///
    /// # Errors
    /// Where CPython would print and exit.
    pub fn parse_args(&self, args: &[PyStr], columns: i64) -> Result<Namespace, Exit> {
        let (namespace, extras) = self.parse_known_args(args, columns)?;
        if extras.is_empty() {
            return Ok(namespace);
        }
        let mut message = text("unrecognized arguments: ");
        for (i, extra) in extras.iter().enumerate() {
            if i > 0 {
                message.push(u32::from(' '));
            }
            message.extend(extra.code_points());
        }
        Err(self.error(&message, columns))
    }

    /// `parse_known_args(args)`.
    ///
    /// # Errors
    /// Where CPython would print and exit.
    pub fn parse_known_args(&self, args: &[PyStr], columns: i64) -> Result<(Namespace, Vec<PyStr>), Exit> {
        let args: Vec<Text> = args.iter().map(|a| a.code_points().collect()).collect();
        let (namespace, extras) = self.parse_known(args, columns)?;
        Ok((namespace, extras.iter().map(|e| pystr(e)).collect()))
    }

    /// `_parse_known_args2` with a fresh namespace.
    fn parse_known(&self, args: Vec<Text>, columns: i64) -> Result<(Namespace, Vec<Text>), Exit> {
        let mut namespace = Namespace::default();
        for action in &self.actions {
            if let (Some(dest), Some(default)) = (&action.dest, &action.default)
                && !namespace.has(dest)
            {
                namespace.set(dest, default.clone());
            }
        }
        for (dest, value) in &self.defaults {
            if !namespace.has(dest) {
                namespace.set(dest, value.clone());
            }
        }
        let mut run = Run::new(self, &args, namespace, columns);
        match run.parse() {
            Ok(mut extras) => {
                extras.append(&mut run.unrecognized);
                Ok((run.namespace, extras))
            }
            Err(Fail::Exit(exit)) => Err(exit),
            Err(Fail::Arg { name, message }) => {
                let message = match name {
                    Some(name) => [text(&format!("argument {name}: ")), message].concat(),
                    None => message,
                };
                Err(self.error(&message, columns))
            }
        }
    }

    /// `parse_optional(arg_string)`.
    fn parse_optional(&self, arg: &[u32]) -> Option<Vec<OptionTuple>> {
        if arg.first() != Some(&DASH) {
            return None;
        }
        if let Some(action) = self.lookup(arg) {
            return Some(vec![OptionTuple { action: Some(action), option: arg.to_vec(), sep: None, explicit: None }]);
        }
        if arg.len() == 1 {
            return None;
        }
        if let (option, Some(explicit)) = partition(arg)
            && let Some(action) = self.lookup(option)
        {
            return Some(vec![OptionTuple {
                action: Some(action),
                option: option.to_vec(),
                sep: Some(Sep::Equals),
                explicit: Some(explicit.to_vec()),
            }]);
        }
        let tuples = self.option_tuples(arg);
        if !tuples.is_empty() {
            return Some(tuples);
        }
        if looks_negative(arg, self.python) && !self.has_negative_number_optionals() {
            return None;
        }
        if arg.contains(&u32::from(' ')) {
            return None;
        }
        Some(vec![OptionTuple { action: None, option: arg.to_vec(), sep: None, explicit: None }])
    }

    /// `_get_option_tuples(option_string)`.
    fn option_tuples(&self, arg: &[u32]) -> Vec<OptionTuple> {
        let mut result = Vec::new();
        let (prefix, explicit) = partition(arg);
        let sep = explicit.map(|_| Sep::Equals);
        let explicit = explicit.map(<[u32]>::to_vec);
        let starts = |option: &str| text(option).starts_with(prefix);
        if arg[1] == DASH {
            if self.allow_abbrev {
                for (option, index) in &self.option_string_actions {
                    if starts(option) {
                        result.push(OptionTuple {
                            action: Some(*index),
                            option: text(option),
                            sep,
                            explicit: explicit.clone(),
                        });
                    }
                }
            }
        } else {
            let (short, short_explicit) = arg.split_at(2);
            for (option, index) in &self.option_string_actions {
                if eq(short, option) {
                    result.push(OptionTuple {
                        action: Some(*index),
                        option: text(option),
                        sep: Some(Sep::Empty),
                        explicit: Some(short_explicit.to_vec()),
                    });
                } else if self.allow_abbrev && starts(option) {
                    result.push(OptionTuple {
                        action: Some(*index),
                        option: text(option),
                        sep,
                        explicit: explicit.clone(),
                    });
                }
            }
        }
        result
    }

    /// `_get_values(action, arg_strings)`; from 3.14 a default it falls back to
    /// is not checked against the choices.
    fn values(&self, action: &Action, args: &[Text]) -> Result<Value, Fail> {
        let check_default = !self.python.is_314();
        let positional = action.option_strings.is_empty();
        match (args, action.nargs) {
            ([], Nargs::Optional) => {
                let value =
                    if positional { action.default.clone().unwrap_or(Value::None) } else { action.const_value.clone() };
                if let Value::Str(s) = &value {
                    let value = self.value(action, &s.code_points().collect::<Text>())?;
                    if check_default {
                        self.check(action, &value)?;
                    }
                    return Ok(value);
                }
                Ok(value)
            }
            ([], Nargs::ZeroOrMore) if positional => match &action.default {
                Some(Value::None) | None => Ok(Value::List(Vec::new())),
                Some(default) => {
                    if check_default {
                        self.check(action, default)?;
                    }
                    Ok(default.clone())
                }
            },
            ([arg], Nargs::Single | Nargs::Optional) => {
                let value = self.value(action, arg)?;
                self.check(action, &value)?;
                Ok(value)
            }
            (_, Nargs::Parser) => {
                let values = args.iter().map(|a| self.value(action, a)).collect::<Result<Vec<_>, _>>()?;
                if let Some(first) = values.first() {
                    self.check(action, first)?;
                }
                Ok(Value::List(values))
            }
            _ => {
                let values = args.iter().map(|a| self.value(action, a)).collect::<Result<Vec<_>, _>>()?;
                for value in &values {
                    self.check(action, value)?;
                }
                Ok(Value::List(values))
            }
        }
    }

    /// `_get_value(action, arg_string)`.
    fn value(&self, action: &Action, arg: &[u32]) -> Result<Value, Fail> {
        let Some(type_) = action.type_ else { return Ok(Value::Str(pystr(arg))) };
        (type_.convert)(&pystr(arg)).map_err(|error| {
            let message = match error {
                TypeError::ArgumentType(message) => message,
                TypeError::Invalid => format!("invalid {} value: {}", type_.name, repr_on(&pystr(arg), self.python)),
            };
            Fail::arg(action, text(&message))
        })
    }

    /// `_check_value(action, value)`.
    fn check(&self, action: &Action, value: &Value) -> Result<(), Fail> {
        let Some(choices) = action_choices(action) else { return Ok(()) };
        let found = match value {
            Value::Str(s) => choices.iter().any(|c| s.as_str() == Some(c.as_str())),
            _ => false,
        };
        if found {
            return Ok(());
        }
        let choices = if self.python.quotes_choices() {
            choices.iter().map(|c| repr_on(&PyStr::from(c.as_str()), self.python)).collect()
        } else {
            choices
        };
        let message =
            format!("invalid choice: {} (choose from {})", repr_on(&value.py_str(), self.python), choices.join(", "));
        Err(Fail::arg(action, text(&message)))
    }

    /// `format_usage()`.
    #[must_use]
    pub fn format_usage(&self, columns: i64) -> String {
        let formatter = HelpFormatter::new(&self.prog, columns, self.python);
        let all: Vec<usize> = (0..self.actions.len()).collect();
        let usage = formatter.format_usage(self, self.usage.as_deref(), &all, "usage: ");
        formatter.finish(usage)
    }

    /// `format_help()`.
    #[must_use]
    pub fn format_help(&self, columns: i64) -> String {
        let mut formatter = HelpFormatter::new(&self.prog, columns, self.python);
        // The add phase: each section indents while its actions are added.
        formatter.indent();
        for (_, actions) in &self.action_groups {
            for &action in actions {
                formatter.add_argument(&self.actions[action]);
            }
        }
        formatter.dedent();
        let all: Vec<usize> = (0..self.actions.len()).collect();
        let mut root = vec![formatter.format_usage(self, self.usage.as_deref(), &all, "usage: ")];
        root.push(self.description.as_deref().map(|d| formatter.format_text(d)).unwrap_or_default());
        for (title, actions) in &self.action_groups {
            formatter.indent();
            let items: String = actions.iter().map(|&a| formatter.format_action(&self.actions[a])).collect();
            formatter.dedent();
            if !items.is_empty() {
                let indent = " ".repeat(usize::try_from(formatter.current_indent).unwrap_or(0));
                root.push(format!("\n{indent}{title}:\n{items}\n"));
            }
        }
        root.push(self.epilog.as_deref().map(|e| formatter.format_text(e)).unwrap_or_default());
        formatter.finish(root.concat())
    }

    fn version_text(&self, version: &str, columns: i64) -> String {
        let formatter = HelpFormatter::new(&self.prog, columns, self.python);
        let item = formatter.format_text(version);
        formatter.finish(item)
    }
}

fn action_choices(action: &Action) -> Option<Vec<String>> {
    match &action.kind {
        Kind::Parsers(sub) => Some(sub.parsers.iter().map(|(name, _)| name.clone()).collect()),
        _ => action.choices.clone(),
    }
}

/// `_get_action_name(argument)`.
fn action_name(action: &Action) -> Option<String> {
    if !action.option_strings.is_empty() {
        return Some(action.option_strings.join("/"));
    }
    if let Some(metavar) = &action.metavar {
        return Some(metavar.clone());
    }
    if let Some(dest) = &action.dest {
        return Some(dest.clone());
    }
    action_choices(action).filter(|c| !c.is_empty()).map(|c| format!("{{{}}}", c.join(",")))
}

/// `sep` of an option tuple: `''` or `'='` (`None` is `Option::None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sep {
    Empty,
    Equals,
}

#[derive(Clone, Debug)]
struct OptionTuple {
    action: Option<usize>,
    option: Text,
    sep: Option<Sep>,
    explicit: Option<Text>,
}

/// An `ArgumentError` (`name` from `_get_action_name`) or a print-and-exit.
enum Fail {
    Arg { name: Option<String>, message: Text },
    Exit(Exit),
}

impl Fail {
    fn arg(action: &Action, message: Text) -> Self {
        Self::Arg { name: action_name(action), message }
    }
}

/// One `nargs` regex: groups of `(class, min, max)` atoms, matched greedily.
type Atom = (&'static [u8], usize, usize);

fn nargs_pattern(action: &Action) -> Vec<Atom> {
    const MANY: usize = usize::MAX;
    if action.option_strings.is_empty() {
        match action.nargs {
            Nargs::Single => vec![(b"-", 0, MANY), (b"A", 1, 1), (b"-", 0, MANY)],
            Nargs::Optional => vec![(b"-", 0, MANY), (b"A", 0, 1), (b"-", 0, MANY)],
            Nargs::ZeroOrMore => vec![(b"-", 0, MANY), (b"A-", 0, MANY)],
            Nargs::OneOrMore => vec![(b"-", 0, MANY), (b"A", 1, 1), (b"A-", 0, MANY)],
            Nargs::Parser => vec![(b"-", 0, MANY), (b"A", 1, 1), (b"-AO", 0, MANY)],
            Nargs::Exactly(n) => {
                let mut atoms = Vec::new();
                for _ in 0..n {
                    atoms.extend([(&b"-"[..], 0, MANY), (&b"A"[..], 1, 1)]);
                }
                atoms.push((b"-", 0, MANY));
                atoms
            }
        }
    } else {
        match action.nargs {
            Nargs::Single => vec![(b"A", 1, 1)],
            Nargs::Optional => vec![(b"A", 0, 1)],
            Nargs::ZeroOrMore => vec![(b"A", 0, MANY)],
            Nargs::OneOrMore => vec![(b"A", 1, MANY)],
            Nargs::Parser => vec![(b"A", 1, 1), (b"AO", 0, MANY)],
            Nargs::Exactly(n) => vec![(b"AO", n, n)],
        }
    }
}

/// `re.match` of the concatenated groups: each group's length, or `None`.
fn match_groups(groups: &[Vec<Atom>], pattern: &[u8]) -> Option<Vec<usize>> {
    fn step(atoms: &[(Atom, usize)], pattern: &[u8], pos: usize, counts: &mut [usize]) -> bool {
        let Some((((class, min, max), _), rest)) = atoms.split_first().map(|(a, r)| (*a, r)) else { return true };
        let available = pattern[pos..].iter().take(max).take_while(|c| class.contains(c)).count();
        if available < min {
            return false;
        }
        for count in (min..=available).rev() {
            counts[counts.len() - atoms.len()] = count;
            if step(rest, pattern, pos + count, counts) {
                return true;
            }
        }
        false
    }
    let atoms: Vec<(Atom, usize)> =
        groups.iter().enumerate().flat_map(|(g, atoms)| atoms.iter().map(move |a| (*a, g))).collect();
    let mut counts = vec![0; atoms.len()];
    if !step(&atoms, pattern, 0, &mut counts) {
        return None;
    }
    let mut lengths = vec![0; groups.len()];
    for ((_, group), count) in atoms.iter().zip(counts) {
        lengths[*group] += count;
    }
    Some(lengths)
}

/// The state of one `_parse_known_args` call.
struct Run<'a> {
    parser: &'a ArgumentParser,
    args: &'a [Text],
    namespace: Namespace,
    columns: i64,
    pattern: Vec<u8>,
    options: BTreeMap<usize, Vec<OptionTuple>>,
    conflicts: Vec<Vec<usize>>,
    seen: Vec<bool>,
    seen_non_default: Vec<bool>,
    positionals: Vec<usize>,
    extras: Vec<Text>,
    unrecognized: Vec<Text>,
}

impl<'a> Run<'a> {
    fn new(parser: &'a ArgumentParser, args: &'a [Text], namespace: Namespace, columns: i64) -> Self {
        let n = parser.actions.len();
        Self {
            parser,
            args,
            namespace,
            columns,
            pattern: Vec::new(),
            options: BTreeMap::new(),
            conflicts: vec![Vec::new(); n],
            seen: vec![false; n],
            seen_non_default: vec![false; n],
            positionals: (0..n).filter(|&i| parser.actions[i].option_strings.is_empty()).collect(),
            extras: Vec::new(),
            unrecognized: Vec::new(),
        }
    }

    fn parse(&mut self) -> Result<Vec<Text>, Fail> {
        for group in &self.parser.mutex_groups {
            for (i, &action) in group.actions.iter().enumerate() {
                self.conflicts[action].extend(&group.actions[..i]);
                self.conflicts[action].extend(&group.actions[i + 1..]);
            }
        }
        let mut double_dash = false;
        for (i, arg) in self.args.iter().enumerate() {
            if double_dash {
                self.pattern.push(b'A');
            } else if eq(arg, "--") {
                double_dash = true;
                self.pattern.push(b'-');
            } else if let Some(tuples) = self.parser.parse_optional(arg) {
                self.options.insert(i, tuples);
                self.pattern.push(b'O');
            } else {
                self.pattern.push(b'A');
            }
        }
        let max_option = self.options.keys().next_back().copied();
        let mut start = 0;
        while max_option.is_some_and(|max| start <= max) {
            let next = self.options.range(start..).next().map_or(start, |(&i, _)| i);
            if start != next {
                let end = self.consume_positionals(start)?;
                if end > start {
                    start = end;
                    continue;
                }
                start = end;
            }
            if !self.options.contains_key(&start) {
                self.extras.extend_from_slice(&self.args[start..next]);
                start = next;
            }
            start = self.consume_optional(start)?;
        }
        let stop = self.consume_positionals(start)?;
        self.extras.extend_from_slice(&self.args[stop..]);
        self.finish()?;
        Ok(std::mem::take(&mut self.extras))
    }

    fn finish(&mut self) -> Result<(), Fail> {
        let mut required = Vec::new();
        for (i, action) in self.parser.actions.iter().enumerate() {
            if self.seen[i] {
                continue;
            }
            if action.required {
                required.push(action_name(action).unwrap_or_default());
            } else if let (Some(Value::Str(default)), Some(dest)) = (&action.default, &action.dest)
                // shortcut: CPython tests `default is getattr(namespace, dest)`; equality
                // differs only when another action stored an equal string under this dest.
                && self.namespace.get(dest) == Some(&Value::Str(default.clone()))
            {
                let value = self.parser.value(action, &default.code_points().collect::<Text>())?;
                self.namespace.set(dest, value);
            }
        }
        if !required.is_empty() {
            let message = format!("the following arguments are required: {}", required.join(", "));
            return Err(Fail::Arg { name: None, message: text(&message) });
        }
        for group in &self.parser.mutex_groups {
            if group.required && !group.actions.iter().any(|&a| self.seen_non_default[a]) {
                let names: Vec<String> =
                    group.actions.iter().map(|&a| action_name(&self.parser.actions[a]).unwrap_or_default()).collect();
                let message = format!("one of the arguments {} is required", names.join(" "));
                return Err(Fail::Arg { name: None, message: text(&message) });
            }
        }
        Ok(())
    }

    fn take_action(&mut self, index: usize, args: Vec<Text>, option: Option<&[u32]>) -> Result<(), Fail> {
        let parser = self.parser;
        let action = &parser.actions[index];
        self.seen[index] = true;
        let values = parser.values(action, &args)?;
        if !action.option_strings.is_empty() || !args.is_empty() {
            self.seen_non_default[index] = true;
            if let Some(&conflict) = self.conflicts[index].iter().find(|&&c| self.seen_non_default[c]) {
                let name = action_name(&parser.actions[conflict]).unwrap_or_default();
                return Err(Fail::arg(action, text(&format!("not allowed with argument {name}"))));
            }
        }
        let dest = action.dest.as_deref();
        match &action.kind {
            Kind::Store => {
                if let Some(dest) = dest {
                    self.namespace.set(dest, values);
                }
            }
            Kind::StoreConst => {
                if let Some(dest) = dest {
                    self.namespace.set(dest, action.const_value.clone());
                }
            }
            Kind::Append => {
                if let Some(dest) = dest {
                    let mut items = match self.namespace.get(dest) {
                        Some(Value::List(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    items.push(values);
                    self.namespace.set(dest, Value::List(items));
                }
            }
            Kind::Help => return Err(Fail::Exit(Exit::Print(parser.format_help(self.columns)))),
            Kind::Version(version) => return Err(Fail::Exit(Exit::Print(parser.version_text(version, self.columns)))),
            Kind::Parsers(sub) => {
                let Value::List(values) = values else { return Ok(()) };
                let Some(Value::Str(name)) = values.first() else { return Ok(()) };
                if let Some(dest) = dest {
                    self.namespace.set(dest, Value::Str(name.clone()));
                }
                let Some((_, parser)) = sub.parsers.iter().find(|(key, _)| name.as_str() == Some(key.as_str())) else {
                    let names: Vec<&str> = sub.parsers.iter().map(|(key, _)| key.as_str()).collect();
                    let message =
                        format!("unknown parser {} (choices: {})", repr_on(name, parser.python), names.join(", "));
                    return Err(Fail::arg(action, text(&message)));
                };
                let rest: Vec<Text> = values[1..]
                    .iter()
                    .map(|v| match v {
                        Value::Str(s) => s.code_points().collect(),
                        _ => Text::new(),
                    })
                    .collect();
                let (namespace, mut extras) = parser.parse_known(rest, self.columns).map_err(Fail::Exit)?;
                for (key, value) in namespace.0 {
                    self.namespace.set(&key, value);
                }
                self.unrecognized.append(&mut extras);
            }
            Kind::Custom(call) => {
                let option = option.map(pystr);
                call(&mut self.namespace, action, values, option.as_ref()).map_err(|message| {
                    Fail::Exit(parser.error(&message.code_points().collect::<Text>(), self.columns))
                })?;
            }
        }
        Ok(())
    }

    fn match_argument(&self, index: usize, pattern: &[u8]) -> Result<usize, Fail> {
        let action = &self.parser.actions[index];
        if let Some(lengths) = match_groups(&[nargs_pattern(action)], pattern) {
            return Ok(lengths[0]);
        }
        let message = match action.nargs {
            Nargs::Single => "expected one argument".to_owned(),
            Nargs::Optional => "expected at most one argument".to_owned(),
            Nargs::OneOrMore => "expected at least one argument".to_owned(),
            Nargs::Exactly(1) => "expected 1 argument".to_owned(),
            Nargs::Exactly(n) => format!("expected {n} arguments"),
            Nargs::ZeroOrMore | Nargs::Parser => String::new(),
        };
        Err(Fail::arg(action, text(&message)))
    }

    fn consume_optional(&mut self, start: usize) -> Result<usize, Fail> {
        let parser = self.parser;
        let tuples = self.options[&start].clone();
        if tuples.len() > 1 {
            let mut message = text("ambiguous option: ");
            message.extend(&self.args[start]);
            message.extend(text(" could match "));
            for (i, tuple) in tuples.iter().enumerate() {
                if i > 0 {
                    message.extend(text(", "));
                }
                message.extend(&tuple.option);
            }
            return Err(Fail::Arg { name: None, message });
        }
        let OptionTuple { mut action, mut option, mut sep, mut explicit } = tuples[0].clone();
        let mut action_tuples: Vec<(usize, Vec<Text>, Text)> = Vec::new();
        let stop;
        loop {
            let Some(index) = action else {
                self.extras.push(self.args[start].clone());
                return Ok(start + 1);
            };
            let Some(explicit_arg) = explicit.clone() else {
                let from = start + 1;
                let count = self.match_argument(index, &self.pattern[from..])?;
                stop = from + count;
                action_tuples.push((index, self.args[from..stop].to_vec(), option));
                break;
            };
            let count = self.match_argument(index, b"A")?;
            let ignored = |explicit: &[u32]| {
                let message = format!("ignored explicit argument {}", repr_on(&pystr(explicit), self.parser.python));
                Fail::arg(&parser.actions[index], text(&message))
            };
            if count == 0 && option.get(1) != Some(&DASH) && !explicit_arg.is_empty() {
                if sep == Some(Sep::Equals) || explicit_arg[0] == DASH {
                    return Err(ignored(&explicit_arg));
                }
                action_tuples.push((index, Vec::new(), option.clone()));
                let next = vec![option[0], explicit_arg[0]];
                if let Some(next_action) = parser.lookup(&next) {
                    action = Some(next_action);
                    option = next;
                    let rest = &explicit_arg[1..];
                    (sep, explicit) = match rest.first() {
                        None => (None, None),
                        Some(&c) if c == EQUALS => (Some(Sep::Equals), Some(rest[1..].to_vec())),
                        Some(_) => (Some(Sep::Empty), Some(rest.to_vec())),
                    };
                } else {
                    let mut extra = vec![option[0]];
                    extra.extend(&explicit_arg);
                    self.extras.push(extra);
                    stop = start + 1;
                    break;
                }
            } else if count == 1 {
                stop = start + 1;
                action_tuples.push((index, vec![explicit_arg], option));
                break;
            } else {
                return Err(ignored(&explicit_arg));
            }
        }
        for (index, args, option) in action_tuples {
            self.take_action(index, args, Some(&option))?;
        }
        Ok(stop)
    }

    fn consume_positionals(&mut self, mut start: usize) -> Result<usize, Fail> {
        let selected = &self.pattern[start..];
        let mut counts = Vec::new();
        for i in (1..=self.positionals.len()).rev() {
            let groups: Vec<Vec<Atom>> =
                self.positionals[..i].iter().map(|&a| nargs_pattern(&self.parser.actions[a])).collect();
            if let Some(mut lengths) = match_groups(&groups, selected) {
                let end: usize = lengths.iter().sum();
                if selected.get(end) == Some(&b'O') {
                    while lengths.last() == Some(&0) {
                        lengths.pop();
                    }
                }
                counts = lengths;
                break;
            }
        }
        let consumed: Vec<usize> = self.positionals[..counts.len()].to_vec();
        for (&index, &count) in consumed.iter().zip(&counts) {
            let mut args = self.args[start..start + count].to_vec();
            let strip = if self.parser.actions[index].nargs == Nargs::Parser {
                self.pattern.get(start) == Some(&b'-')
            } else {
                self.pattern[start..start + count].contains(&b'-')
            };
            if strip && let Some(at) = args.iter().position(|a| eq(a, "--")) {
                args.remove(at);
            }
            start += count;
            self.take_action(index, args, None)?;
        }
        self.positionals.drain(..counts.len());
        Ok(start)
    }
}

/// `argparse.HelpFormatter` (indent increment 2, max help position 24).
struct HelpFormatter<'a> {
    prog: &'a str,
    python: Version,
    max_help_position: i64,
    width: i64,
    current_indent: i64,
    action_max_length: i64,
}

impl<'a> HelpFormatter<'a> {
    fn new(prog: &'a str, columns: i64, python: Version) -> Self {
        let width = columns.saturating_sub(2);
        Self {
            prog,
            python,
            max_help_position: 24.min(width.saturating_sub(20).max(4)),
            width,
            current_indent: 0,
            action_max_length: 0,
        }
    }

    fn indent(&mut self) {
        self.current_indent += 2;
    }

    fn dedent(&mut self) {
        self.current_indent -= 2;
    }

    /// The root section's `format_help` over its items, then `format_help`.
    fn finish(&self, items: String) -> String {
        if items.is_empty() {
            return String::new();
        }
        let mut help = String::new();
        let mut newlines = 0;
        for c in format!("\n{items}\n").chars() {
            if c == '\n' {
                newlines += 1;
                continue;
            }
            help.push_str(if newlines >= 2 {
                "\n\n"
            } else if newlines == 1 {
                "\n"
            } else {
                ""
            });
            newlines = 0;
            help.push(c);
        }
        help.trim_start_matches('\n').to_owned() + "\n"
    }

    fn add_argument(&mut self, action: &Action) {
        let mut length = char_len(&self.invocation(action)) + self.current_indent;
        if let Kind::Parsers(sub) = &action.kind {
            self.indent();
            for subaction in &sub.choices_actions {
                length = length.max(char_len(&self.invocation(subaction)) + self.current_indent);
            }
            self.dedent();
        }
        self.action_max_length = self.action_max_length.max(length);
    }

    fn format_text(&self, text: &str) -> String {
        let text = if text.contains("%(prog)") {
            percent(text, |name| (name == "prog").then(|| self.prog.to_owned()))
        } else {
            text.to_owned()
        };
        let width = (self.width - self.current_indent).max(11);
        let indent = " ".repeat(usize::try_from(self.current_indent).unwrap_or(0));
        fill_text(&text, width, &indent, self.python) + "\n\n"
    }

    fn format_usage(&self, parser: &ArgumentParser, usage: Option<&str>, actions: &[usize], prefix: &str) -> String {
        let prog = self.prog;
        let usage = if let Some(usage) = usage {
            percent(usage, |name| (name == "prog").then(|| prog.to_owned()))
        } else if actions.is_empty() {
            prog.to_owned()
        } else {
            let (optionals, positionals): (Vec<usize>, Vec<usize>) =
                actions.iter().partition(|&&a| !parser.actions[a].option_strings.is_empty());
            let ordered: Vec<usize> = optionals.iter().chain(&positionals).copied().collect();
            let (parts, _) = self.usage_parts(parser, &ordered, None);
            let action_usage = parts.join(" ");
            let usage =
                [prog, action_usage.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
            let text_width = self.width - self.current_indent;
            if char_len(prefix) + char_len(&usage) > text_width {
                let (mut parts, pos_start) = self.usage_parts(parser, &ordered, Some(optionals.len()));
                let mut pos_start = pos_start.unwrap_or(parts.len());
                if self.python.splits_usage_by_regexp() {
                    let opt_parts = usage_regexp_parts(&self.usage_parts(parser, &optionals, None).0.join(" "));
                    pos_start = opt_parts.len();
                    let pos_usage = self.usage_parts(parser, &positionals, None).0.join(" ");
                    parts = [opt_parts, usage_regexp_parts(&pos_usage)].concat();
                }
                let (opt_parts, pos_parts) = parts.split_at(pos_start);
                let get_lines = |parts: &[String], indent: &str, prefix: Option<&str>| {
                    let mut lines: Vec<String> = Vec::new();
                    let mut line: Vec<&str> = Vec::new();
                    let indent_length = char_len(indent);
                    let mut line_len = prefix.map_or(indent_length, char_len) - 1;
                    for part in parts {
                        if line_len + 1 + char_len(part) > text_width && !line.is_empty() {
                            lines.push(format!("{indent}{}", line.join(" ")));
                            line.clear();
                            line_len = indent_length - 1;
                        }
                        line.push(part);
                        line_len += char_len(part) + 1;
                    }
                    if !line.is_empty() {
                        lines.push(format!("{indent}{}", line.join(" ")));
                    }
                    if prefix.is_some()
                        && let Some(first) = lines.first_mut()
                    {
                        *first = first.chars().skip(indent.chars().count()).collect();
                    }
                    lines
                };
                let prog_part = [prog.to_owned()];
                #[allow(clippy::cast_precision_loss)]
                let short_prog = (char_len(prefix) + char_len(prog)) as f64 <= 0.75 * text_width as f64;
                let lines = if short_prog {
                    let indent = " ".repeat(prefix.chars().count() + prog.chars().count() + 1);
                    if !opt_parts.is_empty() {
                        let mut lines = get_lines(&[&prog_part[..], opt_parts].concat(), &indent, Some(prefix));
                        lines.extend(get_lines(pos_parts, &indent, None));
                        lines
                    } else if !pos_parts.is_empty() {
                        get_lines(&[&prog_part[..], pos_parts].concat(), &indent, Some(prefix))
                    } else {
                        vec![prog.to_owned()]
                    }
                } else {
                    let indent = " ".repeat(prefix.chars().count());
                    let mut lines = get_lines(&[opt_parts, pos_parts].concat(), &indent, None);
                    if lines.len() > 1 {
                        lines = get_lines(opt_parts, &indent, None);
                        lines.extend(get_lines(pos_parts, &indent, None));
                    }
                    [vec![prog.to_owned()], lines].concat()
                };
                lines.join("\n")
            } else {
                usage
            }
        };
        format!("{prefix}{usage}\n\n")
    }

    /// One action's usage part: a positional in a group loses its outer `[]`, an optional not
    /// required (by itself or its group) nor in a group gains them.
    fn action_usage(&self, action: &Action, in_group: bool, group_required: bool) -> String {
        if action.option_strings.is_empty() {
            let part = self.format_args(action, action.dest.as_deref().unwrap_or_default());
            return if in_group && part.starts_with('[') && part.ends_with(']') {
                part[1..part.len() - 1].to_owned()
            } else {
                part
            };
        }
        let option = &action.option_strings[0];
        let part = if action.nargs == Nargs::Exactly(0) {
            option.clone()
        } else {
            format!("{option} {}", self.format_args(action, &default_optional_metavar(action)))
        };
        if action.required || group_required || in_group { part } else { format!("[{part}]") }
    }

    /// `_get_actions_usage_parts` from 3.14.3 (N1): each mutually exclusive group whole at its
    /// first member, the optionals' entries first, then each positional with its group's
    /// options in front; `pos_start` is always given.
    fn regrouped_usage_parts(&self, parser: &ArgumentParser, actions: &[usize]) -> (Vec<String>, Option<usize>) {
        // `action_groups`: each action with the last group that lists it, popped as it is taken.
        let mut free: Vec<(usize, Option<&MutexGroup>)> = actions
            .iter()
            .map(|&a| (a, parser.mutex_groups.iter().rev().find(|group| group.actions.contains(&a))))
            .collect();
        fn take<'g>(free: &mut Vec<(usize, Option<&'g MutexGroup>)>, action: usize) -> Option<Option<&'g MutexGroup>> {
            free.iter().position(|&(a, _)| a == action).map(|i| free.remove(i).1)
        }
        let is_option = |a: usize| !parser.actions[a].option_strings.is_empty();
        let gather = |free: &mut Vec<(usize, Option<&MutexGroup>)>, group: &MutexGroup| {
            let mut members = Vec::new();
            for &other in &group.actions {
                if is_option(other) && take(free, other).flatten().is_some() {
                    members.push(other);
                }
            }
            members
        };
        let mut positionals: Vec<(bool, Vec<usize>)> = Vec::new();
        for &action in actions.iter().filter(|&&a| !is_option(a)) {
            match take(&mut free, action).flatten() {
                Some(group) => positionals.push((group.required, [gather(&mut free, group), vec![action]].concat())),
                None => positionals.push((false, vec![action])),
            }
        }
        let mut optionals: Vec<(bool, Vec<usize>)> = Vec::new();
        for &action in actions.iter().filter(|&&a| is_option(a)) {
            match take(&mut free, action) {
                Some(Some(group)) => {
                    optionals.push((group.required, [vec![action], gather(&mut free, group)].concat()))
                }
                Some(None) => optionals.push((false, vec![action])),
                None => {}
            }
        }
        let optional_count = optionals.len();
        let (mut parts, mut pos_start) = (Vec::<String>::new(), None);
        for (i, (required, group)) in optionals.into_iter().chain(positionals).enumerate() {
            let start = parts.len();
            if i == optional_count {
                pos_start = Some(start);
            }
            let in_group = group.len() > 1;
            parts.extend(group.iter().map(|&a| self.action_usage(&parser.actions[a], in_group, required)));
            if in_group {
                parts[start].insert_str(0, if required { "(" } else { "[" });
                let last = parts.len() - 1;
                for part in &mut parts[start..last] {
                    part.push_str(" |");
                }
                parts[last].push_str(if required { ")" } else { "]" });
            }
        }
        let pos_start = pos_start.unwrap_or(parts.len());
        (parts, Some(pos_start))
    }

    /// `_get_actions_usage_parts_with_split`.
    fn usage_parts(
        &self,
        parser: &ArgumentParser,
        actions: &[usize],
        opt_count: Option<usize>,
    ) -> (Vec<String>, Option<usize>) {
        if self.python.regroups_usage() {
            return self.regrouped_usage_parts(parser, actions);
        }
        let mut group_actions: Vec<usize> = Vec::new();
        let mut inserts: BTreeMap<(usize, usize), &MutexGroup> = BTreeMap::new();
        for group in &parser.mutex_groups {
            let Some(&first) = group.actions.first() else { continue };
            let Some(start) = actions.iter().position(|&a| a == first) else { continue };
            let end = start + group.actions.len();
            if actions.get(start..end) == Some(group.actions.as_slice()) {
                group_actions.extend(&group.actions);
                inserts.insert((start, end), group);
            }
        }
        let mut parts: Vec<Option<String>> = Vec::new();
        for &index in actions {
            let part = self.action_usage(&parser.actions[index], group_actions.contains(&index), false);
            parts.push(Some(part));
        }
        let mut separated: Vec<usize> = Vec::new();
        for (&(start, end), group) in inserts.iter().rev() {
            let mut group_parts: Vec<String> = parts[start..end].iter().flatten().cloned().collect();
            let size = group_parts.len();
            let (open, close) = if group.required { if size > 1 { ("(", ")") } else { ("", "") } } else { ("[", "]") };
            if let Some(first) = group_parts.first_mut() {
                first.insert_str(0, open);
            }
            if let Some(last) = group_parts.last_mut() {
                last.push_str(close);
            }
            for (i, part) in (start..).zip(&group_parts[..size.saturating_sub(1)]) {
                if !separated.contains(&i) {
                    parts[i] = Some(format!("{part} |"));
                    separated.push(i);
                }
            }
            if let Some(last) = group_parts.last() {
                parts[start + size - 1] = Some(last.clone());
            }
            for part in &mut parts[start + size..end] {
                *part = None;
            }
        }
        let pos_start = opt_count.map(|count| parts[..count].iter().flatten().count());
        (parts.into_iter().flatten().collect(), pos_start)
    }

    fn invocation(&self, action: &Action) -> String {
        if action.option_strings.is_empty() {
            return self.metavar(action, action.dest.as_deref().unwrap_or_default());
        }
        let options = action.option_strings.join(", ");
        if action.nargs == Nargs::Exactly(0) {
            return options;
        }
        format!("{options} {}", self.format_args(action, &default_optional_metavar(action)))
    }

    fn metavar(&self, action: &Action, default: &str) -> String {
        if let Some(metavar) = &action.metavar {
            return metavar.clone();
        }
        match action_choices(action) {
            Some(choices) => format!("{{{}}}", choices.join(",")),
            None => default.to_owned(),
        }
    }

    fn format_args(&self, action: &Action, default: &str) -> String {
        let m = self.metavar(action, default);
        match action.nargs {
            Nargs::Single => m,
            Nargs::Optional => format!("[{m}]"),
            Nargs::ZeroOrMore => format!("[{m} ...]"),
            Nargs::OneOrMore => format!("{m} [{m} ...]"),
            Nargs::Parser => format!("{m} ..."),
            Nargs::Exactly(n) => vec![m; n].join(" "),
        }
    }

    fn format_action(&mut self, action: &Action) -> String {
        let help_position = (self.action_max_length + 2).min(self.max_help_position);
        let help_width = (self.width - help_position).max(11);
        let action_width = help_position - self.current_indent - 2;
        let header = self.invocation(action);
        let indent = " ".repeat(usize::try_from(self.current_indent).unwrap_or(0));
        let help = action.help.as_deref().unwrap_or_default();
        let (header, indent_first) = if help.is_empty() {
            (format!("{indent}{header}\n"), 0)
        } else if char_len(&header) <= action_width {
            let pad = usize::try_from(action_width).unwrap_or(0);
            (format!("{indent}{header:<pad$}  "), 0)
        } else {
            (format!("{indent}{header}\n"), help_position)
        };
        let mut parts = vec![header.clone()];
        if !help.chars().all(|c| is_space(u32::from(c))) {
            let help_text = self.expand_help(action);
            if !help_text.is_empty() {
                let lines = split_lines(&help_text, help_width, self.python);
                let first = usize::try_from(indent_first).unwrap_or(0);
                let rest = usize::try_from(help_position).unwrap_or(0);
                for (i, line) in lines.iter().enumerate() {
                    parts.push(format!("{:w$}{line}\n", "", w = if i == 0 { first } else { rest }));
                }
            }
        } else if !header.ends_with('\n') {
            parts.push("\n".to_owned());
        }
        if let Kind::Parsers(sub) = &action.kind {
            self.indent();
            for subaction in &sub.choices_actions {
                parts.push(self.format_action(subaction));
            }
            self.dedent();
        }
        parts.concat()
    }

    /// `_expand_help`: `help % dict(vars(action), prog=prog)`.
    fn expand_help(&self, action: &Action) -> String {
        let help = action.help.as_deref().unwrap_or_default();
        percent(help, |name| match name {
            "prog" => Some(self.prog.to_owned()),
            "dest" => action.dest.clone(),
            "metavar" => Some(action.metavar.clone().unwrap_or_else(|| "None".to_owned())),
            "default" => action.default.as_ref().map(|d| d.py_str().as_str().unwrap_or_default().to_owned()),
            "choices" => Some(action_choices(action).map_or_else(|| "None".to_owned(), |c| c.join(", "))),
            "type" => Some(action.type_.map_or("None", |t| t.name).to_owned()),
            "required" => Some(if action.required { "True" } else { "False" }.to_owned()),
            _ => None,
        })
    }
}

/// `action.dest.upper()`.
fn default_optional_metavar(action: &Action) -> String {
    let dest = PyStr::from(action.dest.as_deref().unwrap_or_default());
    upper(&dest).as_str().unwrap_or_default().to_owned()
}

/// `text % params` for the `%(name)s` and `%%` specs argparse texts use.
// shortcut: other specs (flags, widths, %r) are copied as written; Pietto's texts have none.
fn percent(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let spec = &rest[at..];
        if let Some(after) = spec.strip_prefix("%%") {
            out.push('%');
            rest = after;
        } else if let Some((name, after)) = spec.strip_prefix("%(").and_then(|s| s.split_once(")s"))
            && let Some(value) = lookup(name)
        {
            out.push_str(&value);
            rest = after;
        } else {
            out.push('%');
            rest = &spec[1..];
        }
    }
    out.push_str(rest);
    out
}

/// `_whitespace_matcher.sub(' ', text).strip()` (`\s` under `re.ASCII`).
fn collapse(text: &str) -> String {
    let mut out = String::new();
    let mut in_space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c') {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out.trim_matches(|c| is_space(u32::from(c))).to_owned()
}

fn split_lines(text: &str, width: i64, python: Version) -> Vec<String> {
    textwrap::wrap(&collapse(text), width, python)
}

fn fill_text(text: &str, width: i64, indent: &str, python: Version) -> String {
    textwrap::fill(&collapse(text), width, indent, indent, python)
}

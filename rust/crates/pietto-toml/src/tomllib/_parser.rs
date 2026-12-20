//! `tomllib._parser`, function for function. A Python function that calls
//! other Python functions runs inside [`Parser::frame`]; a leaf only checks
//! with [`Parser::need`] that its frames exist, which is where CPython would
//! raise `RecursionError`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use pyvalue::PyStr;
use pyvalue::repr::repr_str;

use super::_re;
use super::_types::{Key, Pos};
use crate::value::{Table, Value};

/// What `tomllib.loads` raises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// `TOMLDecodeError`; the message is `str(error)`.
    Decode(String),
    /// The `ValueError` of `int()` for a decimal integer over 4300 digits.
    Value(String),
    /// `RecursionError`.
    Recursion,
}

type R<T> = Result<T, Error>;

/// `Flags.FROZEN` and `Flags.EXPLICIT_NEST`, as bits.
const FROZEN: u8 = 1;
const EXPLICIT_NEST: u8 = 2;

/// The `NestedDict()` and `Flags()` call sites (see the module docs of
/// [`super`]): whether CPython has run each one before in this process.
static LOADS_NESTED_DICT: AtomicBool = AtomicBool::new(false);
static LOADS_FLAGS: AtomicBool = AtomicBool::new(false);
static INLINE_NESTED_DICT: AtomicBool = AtomicBool::new(false);
static INLINE_FLAGS: AtomicBool = AtomicBool::new(false);

fn toml_ws(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn toml_ws_and_newline(c: char) -> bool {
    toml_ws(c) || c == '\n'
}

fn bare_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// `ILLEGAL_BASIC_STR_CHARS` = `ILLEGAL_LITERAL_STR_CHARS` = `ILLEGAL_COMMENT_CHARS`.
fn illegal_basic_str_char(c: char) -> bool {
    (c < ' ' || c == '\x7f') && c != '\t'
}

/// `ILLEGAL_MULTILINE_BASIC_STR_CHARS` = `ILLEGAL_MULTILINE_LITERAL_STR_CHARS`.
fn illegal_multiline_str_char(c: char) -> bool {
    illegal_basic_str_char(c) && c != '\n'
}

fn repr(s: &str) -> String {
    repr_str(&PyStr::from(s))
}

/// `repr(key)` of a `tuple[str, ...]`.
fn key_repr(key: &[String]) -> String {
    let parts: Vec<String> = key.iter().map(|part| repr(part)).collect();
    if parts.len() == 1 {
        format!("({},)", parts[0])
    } else {
        format!("({})", parts.join(", "))
    }
}

#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct FlagNode {
    flags: u8,
    recursive_flags: u8,
    nested: HashMap<String, FlagNode>,
}

/// A table header or a dotted key nests one node for each of its parts, so the derived drop
/// would recurse once per part and overflow the stack on a long key, as `Value`'s would.
impl Drop for FlagNode {
    fn drop(&mut self) {
        let mut pending: Vec<Self> = std::mem::take(&mut self.nested).into_values().collect();
        while let Some(mut node) = pending.pop() {
            pending.extend(std::mem::take(&mut node.nested).into_values());
        }
    }
}

/// `Flags`: flags that map to parsed keys/namespaces. Its methods are leaves.
#[derive(Default)]
struct Flags {
    flags: HashMap<String, FlagNode>,
    /// `_pending_flags`, a set in Python; order and repeats do not change
    /// what `finalize_pending` leaves. One entry `(key, flag)` stands for
    /// the flag on every prefix of `key` under the table header that was
    /// current when it was added. Python adds one tuple per prefix of a
    /// dotted key, each beginning with the header: a copy of each costs
    /// memory quadratic in the key's length, and a copy of the header in
    /// each costs the header's length times the number of keys.
    pending: Vec<(Key, u8)>,
}

impl Flags {
    fn add_pending_prefixes(&mut self, key: Key, flag: u8) {
        self.pending.push((key, flag));
    }

    /// These are the flags below the table header the pending keys were read under: they
    /// are finalized before the next header replaces it.
    fn finalize_pending(&mut self) {
        // `self.set(&key[..parts], flag, false)` for each prefix: one walk for each key.
        for (key, flag) in std::mem::take(&mut self.pending) {
            let mut cont = &mut self.flags;
            for k in &key {
                let node = cont.entry(k.clone()).or_default();
                node.flags |= flag;
                cont = &mut node.nested;
            }
        }
    }

    /// The parts of the shortest prefix of `key` for which `is_` holds: one
    /// walk in place of one `is_` per prefix.
    fn first_flagged_prefix(&self, key: &[String], flag: u8) -> Option<usize> {
        let mut cont = &self.flags;
        for (index, k) in key.iter().enumerate() {
            let node = cont.get(k)?;
            if (node.flags | node.recursive_flags) & flag != 0 {
                return Some(index + 1);
            }
            cont = &node.nested;
        }
        None
    }

    fn unset_all(&mut self, key: &[String]) {
        let (stem, parent) = key.split_last().expect("a parsed key");
        let mut cont = &mut self.flags;
        for k in parent {
            match cont.get_mut(k) {
                Some(node) => cont = &mut node.nested,
                None => return,
            }
        }
        cont.remove(stem);
    }

    fn set(&mut self, key: &[String], flag: u8, recursive: bool) {
        let (stem, parent) = key.split_last().expect("a parsed key");
        let mut cont = &mut self.flags;
        for k in parent {
            cont = &mut cont.entry(k.clone()).or_default().nested;
        }
        let node = cont.entry(stem.clone()).or_default();
        if recursive {
            node.recursive_flags |= flag;
        } else {
            node.flags |= flag;
        }
    }

    fn is_(&self, key: &[String], flag: u8) -> bool {
        let Some((stem, parent)) = key.split_last() else {
            return false; // document root has no flags
        };
        let mut cont = &self.flags;
        for k in parent {
            let Some(inner) = cont.get(k) else {
                return false;
            };
            if inner.recursive_flags & flag != 0 {
                return true;
            }
            cont = &inner.nested;
        }
        cont.get(stem)
            .is_some_and(|node| (node.flags | node.recursive_flags) & flag != 0)
    }
}

/// `NestedDict.get_or_create_nest`; `None` is its `KeyError`. A leaf.
fn get_or_create_nest<'a>(
    mut cont: &'a mut Table,
    key: &[String],
    access_lists: bool,
) -> Option<&'a mut Table> {
    for k in key {
        cont = match cont
            .entry(k.clone())
            .or_insert_with(|| Value::Table(Table::new()))
        {
            Value::Table(table) => table,
            // Flags keep every inline array out of reach, so an array reached
            // here is an array of tables, never empty.
            Value::Array(list) if access_lists => {
                match list.last_mut().expect("an array of tables") {
                    Value::Table(table) => table,
                    _ => return None,
                }
            }
            _ => return None,
        };
    }
    Some(cont)
}

/// `NestedDict.append_nest_to_list`; `None` is its `KeyError`. Two frames.
fn append_nest_to_list(data: &mut Table, key: &[String]) -> Option<()> {
    let (last_key, parent) = key.split_last().expect("a parsed key");
    let cont = get_or_create_nest(data, parent, true)?;
    match cont.get_mut(last_key) {
        Some(Value::Array(list)) => list.push(Value::Table(Table::new())),
        Some(_) => return None,
        None => {
            cont.insert(
                last_key.clone(),
                Value::Array(vec![Value::Table(Table::new())]),
            );
        }
    }
    Some(())
}

/// `nest` and `nest_flags` change places with the table of the table header `header` and the
/// flags below it. `None`, a path that does not hold them, cannot occur: the header's rule
/// made both paths and only a later header changes them.
fn swap_nest(
    data: &mut Table,
    flags: &mut Flags,
    header: &[String],
    nest: &mut Table,
    nest_flags: &mut Flags,
) -> Option<()> {
    std::mem::swap(get_or_create_nest(data, header, true)?, nest);
    let mut cont = &mut flags.flags;
    for k in header {
        cont = &mut cont.get_mut(k)?.nested;
    }
    std::mem::swap(cont, &mut nest_flags.flags);
    Some(())
}

/// The source after `\r\n` → `\n`, and the Python frames left.
struct Parser {
    src: Vec<char>,
    left: u32,
}

/// `tomllib.loads(s)`, called with `frames` Python frames left (`loads`
/// itself included). More than [`crate::RECURSION_LIMIT`] counts as that
/// limit, so a parse never needs more than about 512 KiB of Rust stack in a
/// release build (4 MiB unoptimized); it runs on a thread of
/// `PARSE_STACK_BYTES`, so the caller's stack (1 MiB on a Windows main
/// thread) never decides between a `RecursionError` and a crash.
///
/// # Errors
/// `TOMLDecodeError`, the `ValueError` of a too-long decimal integer, or
/// `RecursionError` when the parse needs more than `frames` frames.
///
/// ```
/// use pietto_toml::tomllib::{loads, Error};
/// let doc = loads("[a]\nb.c = 'd'", 999).unwrap();
/// assert_eq!(doc.keys().collect::<Vec<_>>(), ["a"]);
/// assert_eq!(
///     loads("[a]\n[a]", 999).unwrap_err(),
///     Error::Decode("Cannot declare ('a',) twice (at line 2, column 3)".into())
/// );
/// let deep = format!("a = {}{}", "[".repeat(600), "]".repeat(600));
/// assert_eq!(loads(&deep, 999).unwrap_err(), Error::Recursion);
/// ```
pub fn loads(s: &str, frames: u32) -> Result<Table, Error> {
    let parse = || {
        let mut parser = Parser {
            src: s.replace("\r\n", "\n").chars().collect(),
            left: frames.min(crate::RECURSION_LIMIT),
        };
        parser.frame(Parser::loads)
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(PARSE_STACK_BYTES);
        match thread.spawn_scoped(scope, parse) {
            Ok(handle) => handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            // No thread to be had: the caller's stack, as the syntax parse does.
            Err(_) => parse(),
        }
    })
}

/// The parse thread's stack: 8 times what [`crate::RECURSION_LIMIT`] frames
/// need unoptimized (reserved, not committed, on every platform).
const PARSE_STACK_BYTES: usize = 32 << 20;

impl Parser {
    /// Check that `n` nested frames can be pushed from here.
    fn need(&self, n: u32) -> R<()> {
        if self.left < n {
            Err(Error::Recursion)
        } else {
            Ok(())
        }
    }

    /// Run `body` as one more Python frame.
    fn frame<T>(&mut self, body: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.need(1)?;
        self.left -= 1;
        let out = body(self);
        self.left += 1;
        out
    }

    /// A `NestedDict()` or `Flags()` call: its `__init__`, plus the shim
    /// frame once the site is specialized.
    fn init(&self, site: &AtomicBool) -> R<()> {
        let specialized = site.swap(true, Ordering::Relaxed);
        self.need(if specialized { 2 } else { 1 })
    }

    fn at(&self, pos: Pos) -> Option<char> {
        self.src.get(pos).copied()
    }

    fn starts_with(&self, pos: Pos, prefix: &str) -> bool {
        prefix
            .chars()
            .enumerate()
            .all(|(i, c)| self.at(pos + i) == Some(c))
    }

    /// `src[start:end]`.
    fn slice(&self, start: Pos, end: Pos) -> String {
        let end = end.min(self.src.len());
        self.src[start.min(end)..end].iter().collect()
    }

    /// `suffixed_err(src, pos, msg)`, which pushes itself and `coord_repr`.
    fn suffixed_err(&self, pos: Pos, msg: &str) -> Error {
        if self.need(2).is_err() {
            return Error::Recursion;
        }
        let coord = if pos >= self.src.len() {
            "end of document".to_owned()
        } else {
            let before = &self.src[..pos];
            match before.iter().rposition(|c| *c == '\n') {
                None => format!("line 1, column {}", pos + 1),
                Some(newline) => {
                    let line = before.iter().filter(|c| **c == '\n').count() + 1;
                    format!("line {line}, column {}", pos - newline)
                }
            }
        };
        Error::Decode(format!("{msg} (at {coord})"))
    }

    fn loads(&mut self) -> R<Table> {
        self.init(&LOADS_NESTED_DICT)?;
        self.init(&LOADS_FLAGS)?;
        self.need(1)?; // Output.__new__, then make_safe_parse_float
        let mut data = Table::new();
        let mut flags = Flags::default();
        let mut header: Key = Vec::new();
        // The table of `header` and the flags below it, taken out: a line walks only its key.
        let mut nest = Table::new();
        let mut nest_flags = Flags::default();
        let mut pos = 0;
        loop {
            pos = self.skip_chars(pos, toml_ws)?;
            let Some(char) = self.at(pos) else { break };
            if char == '\n' {
                pos += 1;
                continue;
            }
            if bare_key_char(char) || char == '"' || char == '\'' {
                pos = self.key_value_rule(pos, &mut nest, &mut nest_flags, &header)?;
                pos = self.skip_chars(pos, toml_ws)?;
            } else if char == '[' {
                let second_char = self.at(pos + 1);
                self.need(if nest_flags.pending.is_empty() { 1 } else { 2 })?;
                nest_flags.finalize_pending();
                swap_nest(&mut data, &mut flags, &header, &mut nest, &mut nest_flags)
                    .ok_or_else(|| self.suffixed_err(pos, "Cannot overwrite a value"))?;
                (pos, header) = if second_char == Some('[') {
                    self.create_list_rule(pos, &mut data, &mut flags)?
                } else {
                    self.create_dict_rule(pos, &mut data, &mut flags)?
                };
                swap_nest(&mut data, &mut flags, &header, &mut nest, &mut nest_flags)
                    .ok_or_else(|| self.suffixed_err(pos, "Cannot overwrite a value"))?;
                pos = self.skip_chars(pos, toml_ws)?;
            } else if char != '#' {
                return Err(self.suffixed_err(pos, "Invalid statement"));
            }
            pos = self.skip_comment(pos)?;
            let Some(char) = self.at(pos) else { break };
            if char != '\n' {
                return Err(
                    self.suffixed_err(pos, "Expected newline or end of document after a statement")
                );
            }
            pos += 1;
        }
        swap_nest(&mut data, &mut flags, &header, &mut nest, &mut nest_flags)
            .ok_or_else(|| self.suffixed_err(pos, "Cannot overwrite a value"))?;
        Ok(data)
    }

    fn skip_chars(&self, mut pos: Pos, chars: fn(char) -> bool) -> R<Pos> {
        self.need(1)?;
        while self.at(pos).is_some_and(chars) {
            pos += 1;
        }
        Ok(pos)
    }

    fn skip_until(
        &mut self,
        pos: Pos,
        expect: &str,
        error_on: fn(char) -> bool,
        error_on_eof: bool,
    ) -> R<Pos> {
        self.frame(|p| {
            let len = expect.chars().count();
            let found =
                (pos..(p.src.len() + 1).saturating_sub(len)).find(|i| p.starts_with(*i, expect));
            let new_pos = match found {
                Some(found) => found,
                None if error_on_eof => {
                    return Err(p.suffixed_err(p.src.len(), &format!("Expected {}", repr(expect))));
                }
                None => p.src.len(),
            };
            if let Some(bad) = (pos..new_pos).find(|i| error_on(p.src[*i])) {
                return Err(p.suffixed_err(
                    bad,
                    &format!("Found invalid character {}", repr(&p.src[bad].to_string())),
                ));
            }
            Ok(new_pos)
        })
    }

    fn skip_comment(&mut self, pos: Pos) -> R<Pos> {
        self.frame(|p| {
            if p.at(pos) == Some('#') {
                return p.skip_until(pos + 1, "\n", illegal_basic_str_char, false);
            }
            Ok(pos)
        })
    }

    fn skip_comments_and_array_ws(&mut self, pos: Pos) -> R<Pos> {
        self.frame(|p| {
            let mut pos = pos;
            loop {
                let pos_before_skip = pos;
                pos = p.skip_chars(pos, toml_ws_and_newline)?;
                pos = p.skip_comment(pos)?;
                if pos == pos_before_skip {
                    return Ok(pos);
                }
            }
        })
    }

    fn create_dict_rule(&mut self, pos: Pos, data: &mut Table, flags: &mut Flags) -> R<(Pos, Key)> {
        self.frame(|p| {
            let pos = p.skip_chars(pos + 1, toml_ws)?;
            let (pos, key) = p.parse_key(pos)?;
            p.need(1)?;
            if flags.is_(&key, EXPLICIT_NEST) || flags.is_(&key, FROZEN) {
                return Err(
                    p.suffixed_err(pos, &format!("Cannot declare {} twice", key_repr(&key)))
                );
            }
            flags.set(&key, EXPLICIT_NEST, false);
            if get_or_create_nest(data, &key, true).is_none() {
                return Err(p.suffixed_err(pos, "Cannot overwrite a value"));
            }
            if !p.starts_with(pos, "]") {
                return Err(p.suffixed_err(pos, "Expected ']' at the end of a table declaration"));
            }
            Ok((pos + 1, key))
        })
    }

    fn create_list_rule(&mut self, pos: Pos, data: &mut Table, flags: &mut Flags) -> R<(Pos, Key)> {
        self.frame(|p| {
            let pos = p.skip_chars(pos + 2, toml_ws)?;
            let (pos, key) = p.parse_key(pos)?;
            p.need(1)?;
            if flags.is_(&key, FROZEN) {
                return Err(p.suffixed_err(
                    pos,
                    &format!("Cannot mutate immutable namespace {}", key_repr(&key)),
                ));
            }
            flags.unset_all(&key);
            flags.set(&key, EXPLICIT_NEST, false);
            p.need(2)?;
            if append_nest_to_list(data, &key).is_none() {
                return Err(p.suffixed_err(pos, "Cannot overwrite a value"));
            }
            if !p.starts_with(pos, "]]") {
                return Err(p.suffixed_err(pos, "Expected ']]' at the end of an array declaration"));
            }
            Ok((pos + 2, key))
        })
    }

    /// `data` and `flags` are the table of `header` and the flags below it: every key here
    /// is relative to them, and only a message names the header.
    fn key_value_rule(
        &mut self,
        pos: Pos,
        data: &mut Table,
        flags: &mut Flags,
        header: &[String],
    ) -> R<Pos> {
        self.frame(|p| {
            let (pos, key, value) = p.parse_key_value_pair(pos)?;
            let (key_stem, key_parent) = key.split_last().expect("a parsed key");
            // The generator of relative path keys runs at the depth
            // parse_key_value_pair just reached, so its frames always fit.
            // Its keys are the prefixes of `key_parent`, each after `header`.
            if !key_parent.is_empty() {
                p.need(1)?;
                if let Some(parts) = flags.first_flagged_prefix(key_parent, EXPLICIT_NEST) {
                    return Err(p.suffixed_err(
                        pos,
                        &format!(
                            "Cannot redefine namespace {}",
                            key_repr(&[header, &key_parent[..parts]].concat())
                        ),
                    ));
                }
                flags.add_pending_prefixes(key_parent.to_vec(), EXPLICIT_NEST);
            }
            p.need(1)?;
            if flags.is_(key_parent, FROZEN) {
                return Err(p.suffixed_err(
                    pos,
                    &format!(
                        "Cannot mutate immutable namespace {}",
                        key_repr(&[header, key_parent].concat())
                    ),
                ));
            }
            let Some(nest) = get_or_create_nest(data, key_parent, true) else {
                return Err(p.suffixed_err(pos, "Cannot overwrite a value"));
            };
            if nest.contains_key(key_stem) {
                return Err(p.suffixed_err(pos, "Cannot overwrite a value"));
            }
            if matches!(value, Value::Table(_) | Value::Array(_)) {
                flags.set(&key, FROZEN, true);
            }
            nest.insert(key_stem.clone(), value);
            Ok(pos)
        })
    }

    fn parse_key_value_pair(&mut self, pos: Pos) -> R<(Pos, Key, Value)> {
        self.frame(|p| {
            let (pos, key) = p.parse_key(pos)?;
            if p.at(pos) != Some('=') {
                return Err(p.suffixed_err(pos, "Expected '=' after a key in a key/value pair"));
            }
            let pos = p.skip_chars(pos + 1, toml_ws)?;
            let (pos, value) = p.parse_value(pos)?;
            Ok((pos, key, value))
        })
    }

    fn parse_key(&mut self, pos: Pos) -> R<(Pos, Key)> {
        self.frame(|p| {
            let (pos, key_part) = p.parse_key_part(pos)?;
            let mut key = vec![key_part];
            let mut pos = p.skip_chars(pos, toml_ws)?;
            while p.at(pos) == Some('.') {
                pos = p.skip_chars(pos + 1, toml_ws)?;
                let (next, key_part) = p.parse_key_part(pos)?;
                key.push(key_part);
                pos = p.skip_chars(next, toml_ws)?;
            }
            Ok((pos, key))
        })
    }

    fn parse_key_part(&mut self, pos: Pos) -> R<(Pos, String)> {
        self.frame(|p| match p.at(pos) {
            Some(c) if bare_key_char(c) => {
                let end = p.skip_chars(pos, bare_key_char)?;
                Ok((end, p.slice(pos, end)))
            }
            Some('\'') => p.parse_literal_str(pos),
            Some('"') => p.parse_one_line_basic_str(pos),
            _ => Err(p.suffixed_err(pos, "Invalid initial character for a key part")),
        })
    }

    fn parse_one_line_basic_str(&mut self, pos: Pos) -> R<(Pos, String)> {
        self.frame(|p| p.parse_basic_str(pos + 1, false))
    }

    fn parse_array(&mut self, pos: Pos) -> R<(Pos, Value)> {
        self.frame(|p| {
            let mut array = Vec::new();
            let mut pos = p.skip_comments_and_array_ws(pos + 1)?;
            if p.starts_with(pos, "]") {
                return Ok((pos + 1, Value::Array(array)));
            }
            loop {
                let (next, val) = p.parse_value(pos)?;
                array.push(val);
                pos = p.skip_comments_and_array_ws(next)?;
                match p.at(pos) {
                    Some(']') => return Ok((pos + 1, Value::Array(array))),
                    Some(',') => {}
                    _ => return Err(p.suffixed_err(pos, "Unclosed array")),
                }
                pos = p.skip_comments_and_array_ws(pos + 1)?;
                if p.starts_with(pos, "]") {
                    return Ok((pos + 1, Value::Array(array)));
                }
            }
        })
    }

    fn parse_inline_table(&mut self, pos: Pos) -> R<(Pos, Value)> {
        self.frame(|p| {
            p.init(&INLINE_NESTED_DICT)?;
            p.init(&INLINE_FLAGS)?;
            let mut nested_dict = Table::new();
            let mut flags = Flags::default();
            let mut pos = p.skip_chars(pos + 1, toml_ws)?;
            if p.starts_with(pos, "}") {
                return Ok((pos + 1, Value::Table(nested_dict)));
            }
            loop {
                let (next, key, value) = p.parse_key_value_pair(pos)?;
                pos = next;
                let (key_stem, key_parent) = key.split_last().expect("a parsed key");
                p.need(1)?;
                if flags.is_(&key, FROZEN) {
                    return Err(p.suffixed_err(
                        pos,
                        &format!("Cannot mutate immutable namespace {}", key_repr(&key)),
                    ));
                }
                let Some(nest) = get_or_create_nest(&mut nested_dict, key_parent, false) else {
                    return Err(p.suffixed_err(pos, "Cannot overwrite a value"));
                };
                if nest.contains_key(key_stem) {
                    return Err(p.suffixed_err(
                        pos,
                        &format!("Duplicate inline table key {}", repr(key_stem)),
                    ));
                }
                let container = matches!(value, Value::Table(_) | Value::Array(_));
                nest.insert(key_stem.clone(), value);
                pos = p.skip_chars(pos, toml_ws)?;
                match p.at(pos) {
                    Some('}') => return Ok((pos + 1, Value::Table(nested_dict))),
                    Some(',') => {}
                    _ => return Err(p.suffixed_err(pos, "Unclosed inline table")),
                }
                if container {
                    flags.set(&key, FROZEN, true);
                }
                pos = p.skip_chars(pos + 1, toml_ws)?;
            }
        })
    }

    fn parse_basic_str_escape(&mut self, pos: Pos, multiline: bool) -> R<(Pos, String)> {
        self.frame(|p| {
            let escape_id = p.slice(pos, pos + 2);
            let mut pos = pos + 2;
            if multiline && matches!(escape_id.as_str(), "\\ " | "\\\t" | "\\\n") {
                // Skip whitespace until next non-whitespace character or end of
                // the doc. Error if non-whitespace is found before newline.
                if escape_id != "\\\n" {
                    pos = p.skip_chars(pos, toml_ws)?;
                    match p.at(pos) {
                        None => return Ok((pos, String::new())),
                        Some('\n') => pos += 1,
                        Some(_) => return Err(p.suffixed_err(pos, "Unescaped '\\' in a string")),
                    }
                }
                return Ok((p.skip_chars(pos, toml_ws_and_newline)?, String::new()));
            }
            let replacement = match escape_id.as_str() {
                "\\u" => return p.parse_hex_char(pos, 4),
                "\\U" => return p.parse_hex_char(pos, 8),
                "\\b" => '\u{8}',
                "\\t" => '\t',
                "\\n" => '\n',
                "\\f" => '\u{c}',
                "\\r" => '\r',
                "\\\"" => '"',
                "\\\\" => '\\',
                _ => return Err(p.suffixed_err(pos, "Unescaped '\\' in a string")),
            };
            Ok((pos, replacement.to_string()))
        })
    }

    fn parse_basic_str_escape_multiline(&mut self, pos: Pos) -> R<(Pos, String)> {
        self.frame(|p| p.parse_basic_str_escape(pos, true))
    }

    fn parse_hex_char(&mut self, pos: Pos, hex_len: usize) -> R<(Pos, String)> {
        self.frame(|p| {
            let hex_str = p.slice(pos, pos + hex_len);
            if hex_str.chars().count() != hex_len || !hex_str.chars().all(|c| c.is_ascii_hexdigit())
            {
                return Err(p.suffixed_err(pos, "Invalid hex value"));
            }
            let pos = pos + hex_len;
            let hex_int = u32::from_str_radix(&hex_str, 16).expect("at most eight hex digits");
            p.need(1)?; // is_unicode_scalar_value
            match char::from_u32(hex_int) {
                Some(c) => Ok((pos, c.to_string())),
                None => Err(p.suffixed_err(pos, "Escaped character is not a Unicode scalar value")),
            }
        })
    }

    fn parse_literal_str(&mut self, pos: Pos) -> R<(Pos, String)> {
        self.frame(|p| {
            let start_pos = pos + 1; // Skip starting apostrophe
            let pos = p.skip_until(start_pos, "'", illegal_basic_str_char, true)?;
            Ok((pos + 1, p.slice(start_pos, pos))) // Skip ending apostrophe
        })
    }

    fn parse_multiline_str(&mut self, pos: Pos, literal: bool) -> R<(Pos, String)> {
        self.frame(|p| {
            let mut pos = pos + 3;
            if p.starts_with(pos, "\n") {
                pos += 1;
            }
            let (delim, mut result);
            if literal {
                delim = '\'';
                let end_pos = p.skip_until(pos, "'''", illegal_multiline_str_char, true)?;
                result = p.slice(pos, end_pos);
                pos = end_pos + 3;
            } else {
                delim = '"';
                (pos, result) = p.parse_basic_str(pos, true)?;
            }
            // Add at maximum two extra apostrophes/quotes if the end sequence
            // is 4 or 5 chars long instead of just 3.
            for _ in 0..2 {
                if p.at(pos) != Some(delim) {
                    break;
                }
                pos += 1;
                result.push(delim);
            }
            Ok((pos, result))
        })
    }

    fn parse_basic_str(&mut self, pos: Pos, multiline: bool) -> R<(Pos, String)> {
        self.frame(|p| {
            let error_on = if multiline {
                illegal_multiline_str_char
            } else {
                illegal_basic_str_char
            };
            let mut result = String::new();
            let (mut start_pos, mut pos) = (pos, pos);
            loop {
                let Some(char) = p.at(pos) else {
                    return Err(p.suffixed_err(pos, "Unterminated string"));
                };
                if char == '"' {
                    if !multiline {
                        return Ok((pos + 1, result + &p.slice(start_pos, pos)));
                    }
                    if p.starts_with(pos, "\"\"\"") {
                        return Ok((pos + 3, result + &p.slice(start_pos, pos)));
                    }
                    pos += 1;
                    continue;
                }
                if char == '\\' {
                    result += &p.slice(start_pos, pos);
                    let (next, parsed_escape) = if multiline {
                        p.parse_basic_str_escape_multiline(pos)?
                    } else {
                        p.parse_basic_str_escape(pos, false)?
                    };
                    result += &parsed_escape;
                    (start_pos, pos) = (next, next);
                    continue;
                }
                if error_on(char) {
                    return Err(p.suffixed_err(
                        pos,
                        &format!("Illegal character {}", repr(&char.to_string())),
                    ));
                }
                pos += 1;
            }
        })
    }

    fn parse_value(&mut self, pos: Pos) -> R<(Pos, Value)> {
        self.frame(|p| {
            let string = |(pos, s): (Pos, String)| (pos, Value::Str(s));
            match p.at(pos) {
                Some('"') if p.starts_with(pos, "\"\"\"") => {
                    return p.parse_multiline_str(pos, false).map(string);
                }
                Some('"') => return p.parse_one_line_basic_str(pos).map(string),
                Some('\'') if p.starts_with(pos, "'''") => {
                    return p.parse_multiline_str(pos, true).map(string);
                }
                Some('\'') => return p.parse_literal_str(pos).map(string),
                Some('t') if p.starts_with(pos, "true") => return Ok((pos + 4, Value::Bool(true))),
                Some('f') if p.starts_with(pos, "false") => {
                    return Ok((pos + 5, Value::Bool(false)));
                }
                Some('[') => return p.parse_array(pos),
                Some('{') => return p.parse_inline_table(pos),
                _ => {}
            }
            if let Some(datetime_match) = _re::re_datetime(&p.src, pos) {
                return match _re::match_to_datetime(&datetime_match, p.left) {
                    Ok(datetime_obj) => Ok((datetime_match.end, datetime_obj)),
                    Err(Error::Value(_)) => Err(p.suffixed_err(pos, "Invalid date or datetime")),
                    Err(error) => Err(error),
                };
            }
            if let Some(localtime_match) = _re::re_localtime(&p.src, pos) {
                p.need(1)?;
                return Ok((
                    localtime_match.end,
                    _re::match_to_localtime(&localtime_match),
                ));
            }
            if let Some(number_match) = _re::re_number(&p.src, pos) {
                return Ok((
                    number_match.end,
                    _re::match_to_number(&p.src, pos, &number_match, p.left)?,
                ));
            }
            let first_three = p.slice(pos, pos + 3);
            if matches!(first_three.as_str(), "inf" | "nan") {
                return Ok((pos + 3, Value::Float(_re::float(&first_three))));
            }
            let first_four = p.slice(pos, pos + 4);
            if matches!(first_four.as_str(), "-inf" | "+inf" | "-nan" | "+nan") {
                return Ok((pos + 4, Value::Float(_re::float(&first_four))));
            }
            Err(p.suffixed_err(pos, "Invalid value"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator: the tests need variety, not randomness.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, below: u64) -> u64 {
            self.0 = (self.0)
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % below
        }

        fn key(&mut self, longest: u64) -> Vec<String> {
            (0..=self.next(longest))
                .map(|_| ["a", "b"][self.next(2) as usize].to_owned())
                .collect()
        }
    }

    /// `first_flagged_prefix` is the shortest prefix for which `is_` holds, with plain and
    /// recursive flags on the path, beside it and below a missing part.
    #[test]
    fn the_one_walk_finds_the_prefix_that_is_finds_one_by_one() {
        let mut random = Lcg(79);
        for _ in 0..4000 {
            let mut flags = Flags::default();
            for _ in 0..random.next(5) {
                let flag = [FROZEN, EXPLICIT_NEST][random.next(2) as usize];
                flags.set(&random.key(4), flag, random.next(3) == 0);
            }
            let key = random.key(6);
            for flag in [FROZEN, EXPLICIT_NEST] {
                let one_by_one = (1..=key.len()).find(|&parts| flags.is_(&key[..parts], flag));
                assert_eq!(
                    flags.first_flagged_prefix(&key, flag),
                    one_by_one,
                    "{key:?} flag {flag}"
                );
            }
        }
    }

    /// One pending entry leaves what `set` of every prefix leaves, repeats included, and no
    /// pending entry leaves nothing.
    #[test]
    fn one_pending_entry_sets_every_prefix() {
        let mut random = Lcg(97);
        for _ in 0..2000 {
            let (mut compact, mut one_by_one) = (Flags::default(), Flags::default());
            for _ in 0..random.next(4) {
                let key = random.key(6);
                compact.add_pending_prefixes(key.clone(), EXPLICIT_NEST);
                for parts in 1..=key.len() {
                    one_by_one.set(&key[..parts], EXPLICIT_NEST, false);
                }
            }
            assert!(compact.flags.is_empty());
            compact.finalize_pending();
            assert!(compact.pending.is_empty());
            assert_eq!(compact.flags, one_by_one.flags);
        }
    }

    /// A dotted key holds one pending entry of its own parts: not one copy of each prefix,
    /// and no copy of the table header. A key of one part holds none. A line reads and writes
    /// the header's own table and flags, which hold none of the header's parts.
    #[test]
    fn a_dotted_key_keeps_one_pending_entry() {
        let parts = 3000;
        let text = format!("{} = 1\nplain = 2\n", vec!["a"; parts].join("."));
        let mut parser = Parser {
            src: text.chars().collect(),
            left: 100,
        };
        let (mut data, mut flags) = (Table::new(), Flags::default());
        let header = vec!["t".to_owned(); 200];
        let pos = parser
            .key_value_rule(0, &mut data, &mut flags, &header)
            .expect("the dotted key");
        let stored: Vec<_> = flags.pending.iter().map(|(key, _)| key.len()).collect();
        assert_eq!(stored, [parts - 1]);
        parser
            .key_value_rule(pos + 1, &mut data, &mut flags, &header)
            .expect("the plain key");
        assert_eq!(flags.pending.len(), 1);
        assert_eq!(data.keys().collect::<Vec<_>>(), ["a", "plain"]);
        // The second dotted key of the section extends the namespace; a later table cannot.
        flags.finalize_pending();
        let path = vec!["a".to_owned(); parts - 1];
        assert!(flags.is_(&path, EXPLICIT_NEST) && flags.is_(&path[..1], EXPLICIT_NEST));
        assert_eq!(flags.flags.keys().collect::<Vec<_>>(), ["a"]);
    }

    /// Python's rules with every key absolute and every walk from the document root, the
    /// oracle of reading a header's lines on its own table and flags: the document, or the
    /// message without its position. A statement is `[key]`, `[[key]]`, `key = true`,
    /// `key = {}` or `key = []`.
    fn from_root(statements: &[(u64, Key)]) -> Result<Table, String> {
        let (mut data, mut flags, mut header) = (Table::new(), Flags::default(), Key::new());
        let mut pending: Vec<Key> = Vec::new();
        let overwrite = || "Cannot overwrite a value".to_owned();
        for (kind, key) in statements {
            if *kind < 2 {
                for cont_key in pending.drain(..) {
                    flags.set(&cont_key, EXPLICIT_NEST, false);
                }
                if *kind == 0 {
                    if flags.is_(key, EXPLICIT_NEST) || flags.is_(key, FROZEN) {
                        return Err(format!("Cannot declare {} twice", key_repr(key)));
                    }
                    flags.set(key, EXPLICIT_NEST, false);
                    get_or_create_nest(&mut data, key, true).ok_or_else(overwrite)?;
                } else {
                    if flags.is_(key, FROZEN) {
                        return Err(format!(
                            "Cannot mutate immutable namespace {}",
                            key_repr(key)
                        ));
                    }
                    flags.unset_all(key);
                    flags.set(key, EXPLICIT_NEST, false);
                    append_nest_to_list(&mut data, key).ok_or_else(overwrite)?;
                }
                header.clone_from(key);
                continue;
            }
            let abs_key = [&header[..], &key[..]].concat();
            let (key_stem, abs_key_parent) = abs_key.split_last().expect("a key");
            for parts in header.len() + 1..abs_key.len() {
                if flags.is_(&abs_key[..parts], EXPLICIT_NEST) {
                    return Err(format!(
                        "Cannot redefine namespace {}",
                        key_repr(&abs_key[..parts])
                    ));
                }
                pending.push(abs_key[..parts].to_vec());
            }
            if flags.is_(abs_key_parent, FROZEN) {
                return Err(format!(
                    "Cannot mutate immutable namespace {}",
                    key_repr(abs_key_parent)
                ));
            }
            let nest = get_or_create_nest(&mut data, abs_key_parent, true).ok_or_else(overwrite)?;
            if nest.contains_key(key_stem) {
                return Err(overwrite());
            }
            let value = match kind {
                2 => Value::Bool(true),
                3 => Value::Table(Table::new()),
                _ => Value::Array(Vec::new()),
            };
            if *kind > 2 {
                flags.set(&abs_key, FROZEN, true);
            }
            nest.insert(key_stem.clone(), value);
        }
        Ok(data)
    }

    /// With each header's table and flags out of the trees while its lines are read, a
    /// document parses to what the walks from the root give, and is refused with their
    /// message: headers that reopen a table above or below an earlier one, arrays of tables,
    /// dotted keys and frozen values, in any order.
    #[test]
    fn a_header_s_lines_read_on_its_own_table_as_from_the_root() {
        let mut random = Lcg(113);
        let mut outcomes = std::collections::BTreeMap::new();
        for _ in 0..6000 {
            // Three statements in eight are `[key]`, and half of the lines end in a name of
            // their own: a refusal that is not of a repeated key needs earlier statements.
            let statements: Vec<(u64, Key)> = (0..=random.next(10))
                .map(|index| {
                    let kind = [0, 0, 0, 1, 2, 2, 3, 4][random.next(8) as usize];
                    let mut key = random.key(3);
                    if kind > 1 && random.next(2) == 0 {
                        key.push(format!("k{index}"));
                    }
                    (kind, key)
                })
                .collect();
            let text: String = statements
                .iter()
                .map(|(kind, key)| {
                    let key = key.join(".");
                    match kind {
                        0 => format!("[{key}]\n"),
                        1 => format!("[[{key}]]\n"),
                        2 => format!("{key} = true\n"),
                        3 => format!("{key} = {{}}\n"),
                        _ => format!("{key} = []\n"),
                    }
                })
                .collect();
            let got = match loads(&text, 999) {
                Ok(table) => Ok(format!("{table:?}")),
                Err(Error::Decode(message)) => {
                    Err(message.split(" (at ").next().unwrap_or("").to_owned())
                }
                Err(other) => panic!("{other:?}"),
            };
            let want = from_root(&statements).map(|table| format!("{table:?}"));
            assert_eq!(got, want, "{text}");
            // `parsed`, or the message's verb: declare, mutate, overwrite, redefine.
            let outcome = match &want {
                Ok(_) => "parsed".to_owned(),
                Err(message) => message.split(' ').nth(1).unwrap_or("").to_owned(),
            };
            *outcomes.entry(outcome).or_insert(0) += 1;
        }
        assert!(
            outcomes.len() == 5 && outcomes.values().all(|count| *count > 100),
            "{outcomes:?}"
        );
    }

    /// A key of many parts leaves a flag node per part: dropping them takes no stack frame
    /// per part, in a table header or in a dotted key.
    #[test]
    fn a_long_key_drops_its_flags_on_a_small_stack() {
        let key = vec!["a"; 200_000].join(".");
        for text in [format!("[{key}]\nx = 1\n"), format!("{key} = 1\n")] {
            let table = loads(&text, 999).expect("parsed");
            assert_eq!(table.keys().collect::<Vec<_>>(), ["a"]);
        }
        let mut flags = Flags::default();
        flags.set(&vec!["a".to_owned(); 200_000], EXPLICIT_NEST, false);
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || drop(flags))
            .expect("a thread")
            .join()
            .expect("dropped");
    }

    /// The whole parse of long dotted keys: the nesting, a second key under the same
    /// namespace, and the refusal of a table that reopens it (messages of CPython 3.13.13).
    #[test]
    fn long_dotted_keys_parse_and_keep_their_namespace_rules() {
        let parts = 5000;
        let stem = vec!["a"; parts - 1].join(".");
        let parsed = loads(&format!("{stem}.x = 1\n{stem}.y = 2\n"), 999).expect("parsed");
        let mut table = &parsed;
        for _ in 0..parts - 1 {
            let Some(Value::Table(inner)) = table.get("a") else {
                panic!("a nested table");
            };
            table = inner;
        }
        assert_eq!(table.keys().collect::<Vec<_>>(), ["x", "y"]);
        assert_eq!(
            loads("a.b.c = 1\n[a.b]\n", 999).unwrap_err(),
            Error::Decode("Cannot declare ('a', 'b') twice (at line 2, column 5)".into())
        );
        assert_eq!(
            loads("[t]\na.b = 1\n[t.a]\n", 999).unwrap_err(),
            Error::Decode("Cannot declare ('t', 'a') twice (at line 3, column 5)".into())
        );
        assert_eq!(
            loads("[a.b]\n[a]\nb.c = 1\n", 999).unwrap_err(),
            Error::Decode("Cannot redefine namespace ('a', 'b') (at line 3, column 8)".into())
        );
    }
}

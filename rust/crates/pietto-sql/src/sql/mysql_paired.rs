//! Mirror of `pietto.sql.mysql_paired` (`src/pietto/sql/mysql_paired.py`, 123 lines; Pietto 191f0eed):
//! Phase77 Wave A S25, an asof JOIN beside MySQL's FULL JOIN emulation in a file that is one of
//! seven paired forms, names and layout aside. The three regular expressions are hand
//! scanners (Rust `regex` has no lookaround).

use std::collections::HashMap;

use pyvalue::PyStr;
use sha2::{Digest, Sha256};

use crate::sql::model::SqlResult;
use crate::sql::mysql::emit_mysql_sql;
use crate::sql::render::SqlResultOf;

/// py: `sql/mysql_paired.py:29`
pub const FORMS: &[&[&str]] = &[
    &[
        "164930fe99baca7228f5cb83bf95431168e35f10a1327b7ab7936919da5bcb2f",
        "769a81a47100b22b4f6f37ba2a07fb10e8faedd189f43a6dd5d947c1268a429b",
    ],
    &[
        "292c30f8d523ff7f789456a65cd4fff64bc37399388c8c8418ea0204d7b88827",
        "84ee9a4b384788ab31b1d9018e091d9bbf25a4c8d849d0ce41144d4e534c627a",
    ],
    &[
        "876a2557ca567e1d202944f5b6a1d108be1878690f1598b34aa5bf76b2b131c9",
        "1fba0171760655ac6a1ea3ca2d2afd77b7c63cc1724724a4cb3a0a2f25f643c0",
    ],
    &[
        "66bed0c226ee1842d20f731d15f70d8778791e871cdba9c6ba1d07eb9758a913",
        "2e511d80888719efa598bb8b5e2827caf5843270ef5e9ac057ae15a8121c6ff1",
    ],
    &[
        "c03f777a516e60e09a40637135f5972e9a5a46871662069503cf4966c87e1a72",
        "ccb28b372b595d327f5bbfb819e44a4faceff5d6fa1e68f667018995c3ed9659",
    ],
    &[
        "311a5e6cb8ae8cdeda261c45754283b5da30f56da40d9a51c54deb0c493d80d8",
        "891c05adc4dd2deb62cb3f7e5be0e43ff3386d176c922a9d1e68b8cb86bf876a",
    ],
    &[
        "bb5538303777b5e3a39c04079f8359507764a5a0182817143d5303eddb32fd49",
        "9beb1fbd850d136fe61ecb5c4ef3c6167ee23855b7e0054a73be52e6d8fe4c9f",
    ],
];

/// py: `sql/mysql_paired.py:59`
pub const _FIXED: &[&str] = &[
    "shape",
    "relationship",
    "source",
    "table",
    "query",
    "from",
    "let",
    "select",
    "asof",
    "full",
    "left",
    "inner",
    "join",
    "on",
    "and",
    "unique",
    "mysql",
    "Int",
    "Text",
    "Timestamp",
    "Date",
    "Float",
];

/// py: `sql/mysql_paired.py:63` `_NAME.fullmatch`: an ASCII identifier of at most 63 bytes that
/// does not start with `__pietto`, in any case.
pub fn _name(word: &str) -> bool {
    let bytes = word.as_bytes();
    !(bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"__pietto"))
        && bytes
            .first()
            .is_some_and(|first| first.is_ascii_alphabetic() || *first == b'_')
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        && bytes.len() <= 63
}

/// One `_TOKEN` match (`(?<=mysql\.table\()"([^"\n]*)"|[^\W\d]\w*`): the quoted locator's
/// content, or a word.
enum Token {
    Locator(String),
    Word(String),
}

/// py: `sql/mysql_paired.py:64` `_TOKEN.sub`: each token of `text` through `replace`, the
/// text between tokens kept.
fn substitute_tokens(text: &str, mut replace: impl FnMut(Token) -> String) -> String {
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| pyvalue::unicode::is_re_word(u32::from(c));
    let digit = |c: char| pyvalue::unicode::is_re_digit(u32::from(c));
    let behind: Vec<char> = "mysql.table(".chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '"'
            && index >= behind.len()
            && chars[index - behind.len()..index] == behind[..]
        {
            let end = chars[index + 1..]
                .iter()
                .position(|c| *c == '"' || *c == '\n')
                .map(|offset| index + 1 + offset);
            if let Some(end) = end.filter(|end| chars[*end] == '"') {
                out.push_str(&replace(Token::Locator(
                    chars[index + 1..end].iter().collect(),
                )));
                index = end + 1;
                continue;
            }
        }
        if word(chars[index]) && !digit(chars[index]) {
            let end = chars[index..]
                .iter()
                .position(|c| !word(*c))
                .map_or(chars.len(), |offset| index + offset);
            out.push_str(&replace(Token::Word(chars[index..end].iter().collect())));
            index = end;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn lower(word: &str) -> String {
    pyvalue::unicode::lower(&PyStr::from(word))
        .as_str()
        .expect("the lower case of a str without surrogates has none")
        .to_owned()
}

/// py: `sql/mysql_paired.py:68`: the file without empty lines, each name replaced by its place
/// among the names equal to it ignoring case; None when a name is not one or the file holds a
/// NUL, which could spell a replaced name.
pub fn file_text(source: &str) -> Option<String> {
    if source.contains('\0') {
        return None;
    }
    let mut classes: HashMap<String, (usize, HashMap<String, String>)> = HashMap::new();
    let mut valid = true;
    let mut name = |word: &str| -> String {
        valid = valid && _name(word);
        let count = classes.len();
        let (index, spellings) = classes
            .entry(lower(word))
            .or_insert_with(|| (count, HashMap::new()));
        let next = spellings.len();
        spellings
            .entry(word.to_owned())
            .or_insert_with(|| format!("\0{index}.{next}\0"))
            .clone()
    };
    // Preserve indentation. Quoted lines carry locator bytes that the
    // name check must still see exactly as the author wrote them.
    let mut lines = String::with_capacity(source.len());
    for line in source.strip_prefix('\u{feff}').unwrap_or(source).lines() {
        let line = line.trim_end_matches([' ', '\t']);
        let body = line.trim_start_matches(' ');
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        if body.contains('"') {
            lines.push_str(line);
        } else {
            lines.push_str(&line[..line.len() - body.len()]);
            let mut space = false;
            for c in body.chars() {
                if c != ' ' || !space {
                    lines.push(c);
                }
                space = c == ' ';
            }
        }
        lines.push('\n');
    }
    let text = substitute_tokens(&lines, |token| match token {
        Token::Locator(locator) => format!(
            "\"{}\"",
            locator
                .split('.')
                .map(&mut name)
                .collect::<Vec<_>>()
                .join(".")
        ),
        Token::Word(word) if _FIXED.contains(&word.as_str()) => word,
        Token::Word(word) => name(&word),
    });
    valid.then_some(text)
}

/// py: `sql/mysql_paired.py:94`: the emitted statements with each quoted name numbered by its
/// first use (`_QUOTED` is "`[^`]*`").
pub fn sql_text(result: &SqlResult) -> String {
    let text = result
        .artifacts
        .iter()
        .map(|artifact| artifact.sql.as_str())
        .collect::<Vec<_>>()
        .join("\0");
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('`') {
        let Some(length) = rest[start + 1..].find('`') else {
            break;
        };
        let quoted = &rest[start..start + length + 2];
        out.push_str(&rest[..start]);
        let count = seen.len();
        out.push_str(
            seen.entry(quoted.to_owned())
                .or_insert_with(|| format!("`{count}`")),
        );
        rest = &rest[start + length + 2..];
    }
    out.push_str(rest);
    out
}

/// py: `sql/mysql_paired.py:104`
pub fn _sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// py: `sql/mysql_paired.py:108`: the emission of a file that is a paired form, or None.
pub fn emit_paired(
    script_ir: &pietto_ir::ir::model::ScriptIR,
    source: Option<&str>,
) -> SqlResultOf<Option<SqlResult>> {
    emit_paired_over(script_ir, source, FORMS, emit_mysql_sql)
}

/// `emit_paired` over `forms` and `emit` (`FORMS`, `emit_mysql_sql`), which a test replaces as
/// the Python tests replace the module's names.
pub fn emit_paired_over(
    script_ir: &pietto_ir::ir::model::ScriptIR,
    source: Option<&str>,
    forms: &[&[&str]],
    emit: fn(&pietto_ir::ir::model::ScriptIR, bool) -> SqlResultOf<SqlResult>,
) -> SqlResultOf<Option<SqlResult>> {
    let digest = source.and_then(file_text).map(|text| _sha256(&text));
    let Some(form) = forms.iter().find(|form| digest.as_deref() == Some(form[0])) else {
        return Ok(None);
    };
    let result = emit(script_ir, true)?;
    if !result.diagnostics.is_empty() || _sha256(&sql_text(&result)) != form[1] {
        return Ok(None);
    }
    Ok(Some(result))
}

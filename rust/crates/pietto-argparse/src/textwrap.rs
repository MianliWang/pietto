//! `textwrap.wrap` and `textwrap.fill` of CPython 3.13.13 with the default
//! `TextWrapper` options argparse uses: `expand_tabs`, `replace_whitespace`,
//! `drop_whitespace`, `break_long_words` and `break_on_hyphens` on,
//! `fix_sentence_endings` off, no `max_lines`. Widths count code points.
//! [`Version`] picks the interpreter whose `_handle_long_word` to follow.

use pyvalue::unicode::{is_re_digit, is_re_word, is_space};

use crate::Version;

/// `textwrap._whitespace`.
fn is_ws(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | ' ')
}

fn is_word(c: char) -> bool {
    is_re_word(u32::from(c))
}

/// `[^\d\W]`.
fn is_letter(c: char) -> bool {
    is_word(c) && !is_re_digit(u32::from(c))
}

/// `[\w!"\'&.,?]`.
fn is_word_punct(c: char) -> bool {
    is_word(c) || matches!(c, '!' | '"' | '\'' | '&' | '.' | ',' | '?')
}

/// `s.strip() == ''`.
fn strips_empty(s: &[char]) -> bool {
    s.iter().all(|&c| is_space(u32::from(c)))
}

/// `_munge_whitespace`: `expandtabs(8)`, then each `_whitespace` to a space.
fn munge(text: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut column = 0usize;
    for c in text.chars() {
        match c {
            '\t' => {
                let spaces = 8 - column % 8;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
            '\n' | '\r' => {
                out.push(' ');
                column = 0;
            }
            _ => {
                out.push(if is_ws(c) { ' ' } else { c });
                column += 1;
            }
        }
    }
    out
}

fn letter_at(t: &[char], i: usize) -> bool {
    t.get(i).is_some_and(|&c| is_letter(c))
}

/// `-{2,}\w` at `i` (the hyphen run is greedy, and `-` is not `\w`).
fn dashes_then_word(t: &[char], i: usize) -> bool {
    let run = t[i..].iter().take_while(|&&c| c == '-').count();
    run >= 2 && t.get(i + run).is_some_and(|&c| is_word(c))
}

/// The end of `wordsep_re`'s match at `i`; it matches at every position.
fn match_at(t: &[char], i: usize) -> usize {
    let n = t.len();
    if is_ws(t[i]) {
        return i + t[i..].iter().take_while(|&&c| is_ws(c)).count();
    }
    // (?<=wp) -{2,} (?=\w)
    if i > 0 && is_word_punct(t[i - 1]) && dashes_then_word(t, i) {
        return i + t[i..].iter().take_while(|&&c| c == '-').count();
    }
    // nws+? (?: hyphenated word | end of word | em-dash ), lazily from one char
    let mut j = i + 1;
    loop {
        if j < n && t[j] == '-' {
            let behind = (j >= 2 && letter_at(t, j - 2) && letter_at(t, j - 1))
                || (j >= 3 && letter_at(t, j - 3) && t[j - 2] == '-' && letter_at(t, j - 1));
            let ahead =
                letter_at(t, j + 1) && (letter_at(t, j + 2) || (t.get(j + 2) == Some(&'-') && letter_at(t, j + 3)));
            if behind && ahead {
                return j + 1;
            }
        }
        if j == n || is_ws(t[j]) {
            return j;
        }
        if is_word_punct(t[j - 1]) && dashes_then_word(t, j) {
            return j;
        }
        j += 1;
    }
}

/// `wordsep_re.split(text)` without the empty pieces.
fn split(t: &[char]) -> Vec<Vec<char>> {
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let end = match_at(t, i);
        chunks.push(t[i..end].to_vec());
        i = end;
    }
    chunks
}

fn handle_long_word(
    chunks: &mut Vec<Vec<char>>,
    cur_line: &mut Vec<Vec<char>>,
    cur_len: i64,
    width: i64,
    python: Version,
) {
    let space_left = if width < 1 { 1 } else { width - cur_len };
    if space_left > 0 || !python.breaks_only_with_space_left() {
        let Some(chunk) = chunks.pop() else { return };
        let space_left = usize::try_from(space_left).unwrap_or(usize::MAX);
        let mut end = space_left.min(chunk.len());
        if chunk.len() > space_left
            && let Some(hyphen) = chunk[..space_left].iter().rposition(|&c| c == '-')
            && hyphen > 0
            && chunk[..hyphen].iter().any(|&c| c != '-')
        {
            end = hyphen + 1;
        }
        cur_line.push(chunk[..end].to_vec());
        chunks.push(chunk[end..].to_vec());
    } else if cur_line.is_empty()
        && let Some(chunk) = chunks.pop()
    {
        cur_line.push(chunk);
    }
}

fn len(s: &[char]) -> i64 {
    i64::try_from(s.len()).unwrap_or(i64::MAX)
}

/// `TextWrapper(width, initial_indent=, subsequent_indent=).wrap(text)`.
/// `width` must be positive (CPython raises `ValueError`; argparse never
/// passes less than 11).
#[must_use]
pub fn wrap_indented(
    text: &str,
    width: i64,
    initial_indent: &str,
    subsequent_indent: &str,
    python: Version,
) -> Vec<String> {
    let mut chunks = split(&munge(text));
    chunks.reverse();
    let mut lines: Vec<String> = Vec::new();
    while !chunks.is_empty() {
        let mut cur_line: Vec<Vec<char>> = Vec::new();
        let mut cur_len = 0i64;
        let indent = if lines.is_empty() { initial_indent } else { subsequent_indent };
        let width = width - i64::try_from(indent.chars().count()).unwrap_or(i64::MAX);
        if !lines.is_empty() && chunks.last().is_some_and(|c| strips_empty(c)) {
            chunks.pop();
        }
        while let Some(chunk) = chunks.last() {
            if cur_len + len(chunk) > width {
                break;
            }
            cur_len += len(chunk);
            cur_line.extend(chunks.pop());
        }
        if chunks.last().is_some_and(|c| len(c) > width) {
            handle_long_word(&mut chunks, &mut cur_line, cur_len, width, python);
        }
        if cur_line.last().is_some_and(|c| strips_empty(c)) {
            cur_line.pop();
        }
        if !cur_line.is_empty() {
            let mut line = indent.to_owned();
            line.extend(cur_line.iter().flatten());
            lines.push(line);
        }
    }
    lines
}

/// `textwrap.wrap(text, width)`.
#[must_use]
pub fn wrap(text: &str, width: i64, python: Version) -> Vec<String> {
    wrap_indented(text, width, "", "", python)
}

/// `textwrap.fill(text, width, initial_indent=, subsequent_indent=)`.
#[must_use]
pub fn fill(text: &str, width: i64, initial_indent: &str, subsequent_indent: &str, python: Version) -> String {
    wrap_indented(text, width, initial_indent, subsequent_indent, python).join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks(text: &str) -> Vec<String> {
        split(&munge(text)).into_iter().map(|c| c.into_iter().collect()).collect()
    }

    #[test]
    fn splits_like_wordsep_re() {
        // Values printed by the oracle: TextWrapper().wordsep_re.split(s) without ''.
        assert_eq!(chunks("non-empty single-file"), ["non-", "empty", " ", "single-", "file"]);
        assert_eq!(chunks("--check or --write"), ["--check", " ", "or", " ", "--write"]);
        assert_eq!(chunks("a--b x-y ab-c-d"), ["a", "--", "b", " ", "x-y", " ", "ab-", "c-d"]);
        assert_eq!(chunks("e-mail co-op-er"), ["e-mail", " ", "co-", "op-", "er"]);
    }

    #[test]
    fn wraps_and_breaks_long_words() {
        let anchor = Version::ANCHOR;
        assert_eq!(wrap("write formatted Pietto source", 12, anchor), ["write", "formatted", "Pietto", "source"]);
        assert_eq!(wrap("abcdefghijklmno", 6, anchor), ["abcdef", "ghijkl", "mno"]);
        assert_eq!(wrap("project-relative path", 11, anchor), ["project-", "relative", "path"]);
        assert_eq!(fill("a b c", 3, "  ", "  ", anchor), "  a\n  b\n  c");
    }

    #[test]
    fn t1_keeps_the_space_before_a_long_word_on_a_full_line() {
        // textwrap.wrap("path, e.g. models/queries.pietto", 11) on CPython 3.12.13 and on
        // 3.13.13, 3.14.4, 3.14.5 (3.13.10 and 3.14.1 added `space_left > 0`).
        let text = "path, e.g. models/queries.pietto";
        for old in [Version(3, 12, 13), Version(3, 12, 16), Version(3, 13, 9), Version(3, 14, 0)] {
            assert_eq!(wrap(text, 11, old), ["path, e.g. ", "models/quer", "ies.pietto"], "{old:?}");
        }
        for new in [Version(3, 13, 10), Version::ANCHOR, Version(3, 13, 18), Version(3, 14, 1), Version(3, 14, 5)] {
            assert_eq!(wrap(text, 11, new), ["path, e.g.", "models/quer", "ies.pietto"], "{new:?}");
        }
    }
}

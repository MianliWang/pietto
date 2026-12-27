//! The in-place rewriter of `pietto package repin` (T11): it changes the characters of the named
//! values alone, and refuses every spelling that is not one `key = "value"` line of its table.

use pietto_package::_project::config::_PACKAGE_TABLE_HEADER;
use pietto_package::_project::package_commands::_rewrite_entries;
use pietto_package::_project::package_manifest::_DEPENDENCY_HEADER;

use crate::forge::FRAMES;

const ENTRY: &str = "[[dependencies]]\nname = \"a\"\nversion = \"1.0.0\"\nsha256 = \"old\"\n";

fn rewrite(text: &str, edits: &[(usize, &str, &str)]) -> Result<String, usize> {
    _rewrite_entries(text.as_bytes(), &_DEPENDENCY_HEADER, edits, FRAMES)
        .map(|bytes| String::from_utf8(bytes).expect("text"))
}

#[test]
fn only_the_named_values_change() {
    let text = format!(
        "# sha256 = \"old\"\r\nname = \"p\"\r\nsha256 = \"old\"\r\n{ENTRY}\n  [[ dependencies ]] # b\r\n\tsha256=\t\"old\"  # was \"x\"\r\nversion = '1.0.0'\n[other]\nsha256 = \"old\""
    );
    let expected = |first: &str, second: &str| {
        let head = "# sha256 = \"old\"\r\nname = \"p\"\r\nsha256 = \"old\"\r\n";
        let entry = ENTRY.replace("old", first);
        format!(
            "{head}{entry}\n  [[ dependencies ]] # b\r\n\tsha256=\t\"{second}\"  # was \"x\"\r\nversion = '1.0.0'\n[other]\nsha256 = \"old\""
        )
    };
    assert_eq!(
        rewrite(&text, &[(1, "sha256", "new")]),
        Ok(expected("old", "new"))
    );
    assert_eq!(
        rewrite(&text, &[(1, "sha256", "second"), (0, "sha256", "1")]),
        Ok(expected("1", "second"))
    );
    assert_eq!(
        rewrite(ENTRY, &[(0, "version", "1.10.0"), (0, "sha256", "n")]),
        Ok(ENTRY.replace("1.0.0", "1.10.0").replace("old", "n"))
    );
    let config = "schema_version = 4\n[package]\npath = \".\"\nsha256 = \"old\"\n";
    assert_eq!(
        _rewrite_entries(
            config.as_bytes(),
            &_PACKAGE_TABLE_HEADER,
            &[(0, "sha256", "new")],
            FRAMES
        ),
        Ok(config.replace("old", "new").into_bytes())
    );
}

#[test]
fn every_other_spelling_is_refused() {
    for line in [
        "sha256 = 'old'",
        "sha256 = \"\"\"old\"\"\"",
        "sha256 = '''old'''",
        "sha256 = \"\\u006fld\"",
        "\"sha256\" = \"old\"",
        "name = \"a\"",
        // The line is inside another value, which the parse of the result shows.
        "name = \"\"\"\nsha256 = \"old\"\n\"\"\"",
        "name = \"\"\"\nsha256 = \"old\"\n\"\"\"\nsha256 = 'old'",
        // Two lines, one of them inside another value.
        "name = \"\"\"\nsha256 = \"old\"\n\"\"\"\nsha256 = \"old\"",
    ] {
        let text = format!("[[dependencies]]\n{line}\n");
        assert_eq!(rewrite(&text, &[(0, "sha256", "new")]), Err(0), "{line}");
    }
    // A header inside a value: the entries and the headers no longer correspond.
    let text = format!("name = \"\"\"\n[[dependencies]]\n\"\"\"\n{ENTRY}");
    assert_eq!(rewrite(&text, &[(0, "sha256", "new")]), Err(0));
    assert_eq!(rewrite(ENTRY, &[(1, "sha256", "new")]), Err(1));
}

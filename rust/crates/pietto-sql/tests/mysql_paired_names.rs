//! The paired-file name and token rules of `mysql_paired` at their edges, each value from the
//! 0.2.3 oracle (`pietto.sql.mysql_paired._NAME.fullmatch` and `file_text`): a name of exactly 8
//! bytes spelling `__pietto` in any case, the 63-byte limit, and a quoted run that is a
//! `mysql.table` locator only right after `mysql.table(` (even at the start of a file) and only
//! when its closing quote comes before a newline.

use pietto_sql::sql::mysql_paired::{_name, file_text};

#[test]
fn names_follow_the_oracle() {
    for (word, expected) in [
        ("__pietto".to_owned(), false),
        ("__PIETTO".to_owned(), false),
        ("__pietto_x".to_owned(), false),
        ("__piett".to_owned(), true),
        ("a".repeat(63), true),
        ("a".repeat(64), false),
        ("_x".to_owned(), true),
        ("9a".to_owned(), false),
    ] {
        assert_eq!(_name(&word), expected, "{word}");
    }
}

#[test]
fn locators_follow_the_oracle() {
    // A locator part that is no name makes the file no paired form.
    assert_eq!(file_text("mysql.table(\"x y\")\n"), None);
    // The same quoted run after other text holds two words.
    assert_eq!(
        file_text("abcdefghijkl\"x y\"\n").as_deref(),
        Some("\u{0}0.0\u{0}\"\u{0}1.0\u{0} \u{0}2.0\u{0}\"\n")
    );
    assert_eq!(
        file_text("mysql.table(\"a.b\") Int\n\nx\n").as_deref(),
        Some("mysql.table(\"\u{0}0.0\u{0}.\u{0}1.0\u{0}\") Int\n\u{0}2.0\u{0}\n")
    );
    // A newline before the closing quote: no locator, two words.
    assert_eq!(
        file_text("mysql.table(\"x\ny\")\n").as_deref(),
        Some("mysql.table(\"\u{0}0.0\u{0}\n\u{0}1.0\u{0}\")\n")
    );
}

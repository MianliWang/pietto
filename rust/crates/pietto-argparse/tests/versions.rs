//! One test per row of the interpreter-version table (`stage2/progress/argparsever.md`,
//! lead ruling R-W9-45). The expected texts were printed by CPython 3.12.13, 3.13.13, 3.14.4
//! and 3.14.5 (`tmp/argparsever-py/rows.py`); the other micros follow from the tag sources.

use pietto_argparse::Version;
use pietto_argparse::argparse::{Arg, ArgumentParser, Exit, Nargs, Value};
use pyvalue::PyStr;

const OLD_CHOICES: [Version; 6] =
    [Version(3, 12, 13), Version(3, 12, 16), Version(3, 13, 12), Version::ANCHOR, Version(3, 14, 0), Version(3, 14, 4)];
const QUOTED_CHOICES: [Version; 5] =
    [Version(3, 13, 14), Version(3, 13, 18), Version(3, 14, 5), Version(3, 14, 10), Version(3, 15, 0)];
const BEFORE_314: [Version; 4] = [Version(3, 12, 13), Version(3, 12, 16), Version::ANCHOR, Version(3, 13, 18)];
const FROM_314: [Version; 4] = [Version(3, 14, 0), Version(3, 14, 4), Version(3, 14, 5), Version(3, 14, 10)];

fn parse(arg: Arg, argv: &[&str], python: Version) -> Result<Option<Value>, String> {
    let mut parser = ArgumentParser::new("t");
    parser.add_argument(arg);
    parser.set_python(python);
    let argv: Vec<PyStr> = argv.iter().map(|a| PyStr::from(*a)).collect();
    match parser.parse_args(&argv, 80) {
        Ok(namespace) => Ok(namespace.0.last().map(|(_, value)| value.clone())),
        Err(Exit::Error { message, .. }) => Err(message.as_str().unwrap().to_owned()),
        Err(Exit::Print(text)) => panic!("printed {text}"),
    }
}

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

#[test]
fn a1_choices_are_quoted_from_3_13_14_and_3_14_5() {
    let kind = || Arg::option(&["--kind"]).choices(&["table", "query"]);
    for python in OLD_CHOICES {
        let want = "argument --kind: invalid choice: 'view' (choose from table, query)";
        assert_eq!(parse(kind(), &["--kind", "view"], python), Err(want.to_owned()), "{python:?}");
    }
    for python in QUOTED_CHOICES {
        let want = "argument --kind: invalid choice: 'view' (choose from 'table', 'query')";
        assert_eq!(parse(kind(), &["--kind", "view"], python), Err(want.to_owned()), "{python:?}");
    }
}

#[test]
fn a2_a_dash_digit_prefix_is_a_value_from_3_14() {
    let name = || Arg::option(&["--name"]);
    let path = || Arg::positional("path").nargs(Nargs::Optional);
    for python in BEFORE_314 {
        let expected = Err("argument --name: expected one argument".to_owned());
        assert_eq!(parse(name(), &["--name", "-1x"], python), expected, "{python:?}");
        assert_eq!(parse(path(), &["-1."], python), Err("unrecognized arguments: -1.".to_owned()));
        assert_eq!(parse(path(), &["-.5x"], python), Err("unrecognized arguments: -.5x".to_owned()));
        assert_eq!(parse(path(), &["-1.5"], python), Ok(Some(s("-1.5"))));
    }
    for python in FROM_314 {
        assert_eq!(parse(name(), &["--name", "-1x"], python), Ok(Some(s("-1x"))), "{python:?}");
        assert_eq!(parse(path(), &["-1."], python), Ok(Some(s("-1."))));
        assert_eq!(parse(path(), &["-.5x"], python), Ok(Some(s("-.5x"))));
        assert_eq!(parse(path(), &["-.x"], python), Err("unrecognized arguments: -.x".to_owned()));
    }
}

#[test]
fn a3_defaults_are_not_checked_from_3_14() {
    let mode = || Arg::positional("mode").nargs(Nargs::Optional).choices(&["a", "b"]).default(Some(s("c")));
    let modes = || {
        Arg::positional("modes").nargs(Nargs::ZeroOrMore).choices(&["a", "b"]).default(Some(Value::List(vec![s("c")])))
    };
    for python in BEFORE_314 {
        let choices = if python.quotes_choices() { "'a', 'b'" } else { "a, b" };
        let want = format!("argument mode: invalid choice: 'c' (choose from {choices})");
        assert_eq!(parse(mode(), &[], python), Err(want), "{python:?}");
        let want = format!("argument modes: invalid choice: \"['c']\" (choose from {choices})");
        assert_eq!(parse(modes(), &[], python), Err(want), "{python:?}");
    }
    for python in FROM_314 {
        assert_eq!(parse(mode(), &[], python), Ok(Some(s("c"))), "{python:?}");
        assert_eq!(parse(modes(), &[], python), Ok(Some(Value::List(vec![s("c")]))), "{python:?}");
    }
}

#[test]
fn t1_help_keeps_the_space_before_a_broken_word_before_3_13_10_and_on_3_14_0() {
    let help = |python: Version| {
        let mut parser = ArgumentParser::new("t");
        parser
            .add_argument(Arg::option(&["--module"]).help("project-relative module path, e.g. models/queries.pietto"));
        parser.set_python(python);
        parser.format_help(24)
    };
    for python in [Version(3, 12, 13), Version(3, 13, 9), Version(3, 14, 0)] {
        assert!(
            help(python).contains("    module path, e.g. \n    models/queries.pie\n"),
            "{python:?}: {}",
            help(python)
        );
    }
    for python in [Version::ANCHOR, Version(3, 14, 1), Version(3, 14, 5)] {
        assert!(
            help(python).contains("    module path, e.g.\n    models/queries.pie\n"),
            "{python:?}: {}",
            help(python)
        );
    }
}

#[test]
fn subparsers_follow_the_root() {
    let mut root = ArgumentParser::new("t");
    root.add_subparsers(Some("command"), 80);
    root.add_parser("emit", None).unwrap().add_argument(Arg::option(&["--kind"]).choices(&["table", "query"]));
    root.set_python(Version(3, 14, 5));
    let argv: Vec<PyStr> = ["emit", "--kind", "view"].iter().map(|a| PyStr::from(*a)).collect();
    let Err(Exit::Error { prog, message, .. }) = root.parse_args(&argv, 80) else { panic!("parsed") };
    assert_eq!(prog, "t emit");
    assert_eq!(message.as_str(), Some("argument --kind: invalid choice: 'view' (choose from 'table', 'query')"));
}

#[test]
fn u1_repr_follows_the_unicode_version_of_each_minor() {
    let kind = || Arg::option(&["--kind"]).choices(&["table", "query"]);
    let value = "it's\"\u{10D40}\u{31EF}\\";
    let cases = [
        (Version(3, 12, 13), r#"'it\'s"\U00010d40\u31ef\\' (choose from table, query)"#),
        (Version::ANCHOR, "'it\\'s\"\\U00010d40\u{31EF}\\\\' (choose from table, query)"),
        (Version(3, 14, 4), "'it\\'s\"\u{10D40}\u{31EF}\\\\' (choose from table, query)"),
        (Version(3, 14, 5), "'it\\'s\"\u{10D40}\u{31EF}\\\\' (choose from 'table', 'query')"),
    ];
    for (python, tail) in cases {
        let want = format!("argument --kind: invalid choice: {tail}");
        assert_eq!(parse(kind(), &["--kind", value], python), Err(want), "{python:?}");
    }
    let want = r"argument --kind: invalid choice: '\u31ef\U0002ebf0' (choose from table, query)";
    assert_eq!(parse(kind(), &["--kind", "\u{31EF}\u{2EBF0}"], Version(3, 12, 16)), Err(want.to_owned()));
}

#[test]
fn u2_a_unicode_16_digit_is_a_number_on_3_14() {
    let name = || Arg::option(&["--name"]);
    let expected = Err("argument --name: expected one argument".to_owned());
    assert_eq!(parse(name(), &["--name", "-\u{10D41}"], Version::ANCHOR), expected);
    assert_eq!(parse(name(), &["--name", "-\u{10D41}"], Version(3, 14, 5)), Ok(Some(s("-\u{10D41}"))));
}

/// `pietto fmt`'s two groups (a required one with a positional) beside a required option and a
/// `+` positional, as `tmp/l4cli-n1.py` builds them.
fn grouped() -> ArgumentParser {
    let mut parser = ArgumentParser::new("t");
    let input = parser.add_mutually_exclusive_group(true);
    parser.add_group_argument(input, Arg::positional("path").nargs(Nargs::Optional));
    parser.add_group_argument(input, Arg::option(&["--project"]));
    let mode = parser.add_mutually_exclusive_group(false);
    parser.add_group_argument(mode, Arg::option(&["--check"]).store_true());
    parser.add_group_argument(mode, Arg::option(&["--write"]).store_true());
    parser.add_argument(Arg::option(&["--dialect"]).required().choices(&["postgres", "mysql"]));
    parser.add_argument(Arg::positional("rest").nargs(Nargs::OneOrMore));
    parser
}

#[test]
fn n1_usage_parts_follow_each_branch() {
    let long_312 =
        "usage: t [-h] [--project PROJECT] [--check | --write] --dialect {postgres,mysql} [path] rest [rest ...]\n";
    let long_314 =
        "usage: t [-h] [--check | --write] --dialect {postgres,mysql} (--project PROJECT | path) rest [rest ...]\n";
    let cases = [
        (
            Version(3, 12, 13),
            long_312,
            "usage: t [-h] [--project PROJECT]\n         [--check | --write] --dialect\n         {postgres,mysql}\n         [path] rest [rest ...]\n",
        ),
        (
            Version::ANCHOR,
            long_312,
            "usage: t [-h] [--project PROJECT]\n         [--check | --write]\n         --dialect {postgres,mysql}\n         [path] rest [rest ...]\n",
        ),
        (
            Version(3, 14, 2),
            long_312,
            "usage: t [-h] [--project PROJECT]\n         [--check | --write]\n         --dialect {postgres,mysql}\n         [path] rest [rest ...]\n",
        ),
        (
            Version(3, 14, 4),
            long_314,
            "usage: t [-h] [--check | --write]\n         --dialect {postgres,mysql}\n         (--project PROJECT | path)\n         rest [rest ...]\n",
        ),
        (
            Version(3, 14, 5),
            long_314,
            "usage: t [-h] [--check | --write]\n         --dialect {postgres,mysql}\n         (--project PROJECT | path)\n         rest [rest ...]\n",
        ),
    ];
    for (python, long, narrow) in cases {
        let mut parser = grouped();
        parser.set_python(python);
        assert_eq!(parser.format_usage(200), long, "{python:?}");
        assert_eq!(parser.format_usage(40), narrow, "{python:?}");
    }
}

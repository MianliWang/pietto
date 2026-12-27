//! What a PostgreSQL view may call, over each stable function and each aggregate of the pinned
//! server (`fixtures/postgres_functions.txt`): a release that adds one asks for a new list, and a
//! person decides what a view may do with it.

use pietto_exec::_project::project_postgres_view_admission::{
    Again, Function, Holder, Named, Reason, Refused, read_twice, reads_as_caller, search_name,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::{PyInt, PyStr};

fn text(value: &str) -> PyValue {
    PyValue::Str(PyStr::from(value))
}

fn int(value: &str) -> PyValue {
    PyValue::Int(PyInt::parse(&PyStr::from(value)).expect("an OID"))
}

/// The catalog row of a line: the verdict, the OID, the name, the language, the volatility, the
/// types of the arguments, that of the result, and the signature.
fn row(line: &[&str]) -> Vec<PyValue> {
    let no = || PyValue::Bool(false);
    let arguments = line[5].replace(',', " ").replace('-', "");
    vec![
        int(line[1]),
        text("pg_catalog"),
        text(line[2]),
        text(line[3]),
        text(line[2]),
        PyValue::None,
        text(&arguments),
        int(line[6]),
        text(line[4]),
        no(),
        text("f"),
        no(),
        PyValue::None,
        int("0"),
        no(),
    ]
}

#[test]
fn each_stable_function_of_the_pinned_server_is_judged() {
    let list = include_str!("fixtures/postgres_functions.txt");
    let mut lines = list.lines();
    let release = lines
        .next()
        .and_then(|line| line.strip_prefix("PostgreSQL "));
    let pinned = include_str!("../../pietto-observe/src/release.rs");
    assert!(pinned.contains(&format!("\"{}\"", release.expect("a release"))));
    let mut seen = std::collections::BTreeMap::new();
    for line in lines {
        let line: Vec<&str> = line.split('\t').collect();
        let row = row(&line);
        let function = Function(&row);
        *seen.entry(line[0]).or_insert(0) += 1;
        let refused = match line[0] {
            "server" => Some(Reason::Server),
            "setting" => Some(Reason::Setting),
            // Its value moves from one statement of a transaction to the next.
            "moving" => Some(Reason::Volatile),
            _ => None,
        };
        assert_eq!(function.refused(), refused, "{line:?}");
        if ["ordered", "steady"].contains(&line[0]) {
            assert_eq!(function.follows_order(), line[0] == "ordered", "{line:?}");
        }
    }
    let verdicts = [
        "admitted", "moving", "ordered", "server", "setting", "steady",
    ];
    assert_eq!(seen.keys().copied().collect::<Vec<_>>(), verdicts);
}

/// Each part of a function's row that makes it none of the server's own, or volatile.
#[test]
fn a_function_is_the_servers_own_and_not_volatile() {
    let lower = "admitted\t870\tlower\tinternal\ti\t25\t25\tlower(text)";
    let lower: Vec<&str> = lower.split('\t').collect();
    assert_eq!(Function(&row(&lower)).refused(), None);
    for (at, value, why) in [
        (0, int("12000"), Reason::Foreign),
        (0, int("0"), Reason::Foreign),
        (1, text("app"), Reason::Foreign),
        (3, text("plpgsql"), Reason::Foreign),
        (8, text("v"), Reason::Volatile),
        (9, PyValue::Bool(true), Reason::Foreign),
        (12, text("{search_path=app}"), Reason::Foreign),
        (14, PyValue::Bool(true), Reason::Foreign),
    ] {
        let mut row = row(&lower);
        row[at] = value;
        assert_eq!(Function(&row).refused(), Some(why), "{at}");
    }
    assert_eq!(Function(&[]).refused(), Some(Reason::Foreign));
}

/// A view that divides can fail a statement with the SQLSTATE of the statement's own division; one
/// that only widens an `Int`, compares or writes a text cannot.
#[test]
fn a_function_says_whether_it_can_fail_as_a_number_does() {
    for (line, computes) in [
        ("x\t177\tint4pl\tinternal\ti\t23,23\t23", true),
        ("x\t154\tint4div\tinternal\ti\t23,23\t23", true),
        ("x\t1767\tnumeric_mul\tinternal\ti\t1700,1700\t1700", true),
        (
            "x\t4006\tjsonb_path_query\tinternal\ti\t3802,4072\t3802",
            true,
        ),
        ("x\t481\tint48\tinternal\ti\t23\t20", false),
        ("x\t65\tint4eq\tinternal\ti\t23,23\t16", false),
        ("x\t870\tlower\tinternal\ti\t25\t25", false),
    ] {
        let line: Vec<&str> = line.split('\t').collect();
        assert_eq!(Function(&row(&line)).computes(), computes, "{line:?}");
    }
}

/// `'english'::regconfig` and `'simple'::regconfig` of the pinned server, and a configuration of the
/// user.
#[test]
fn a_text_search_configuration_is_the_servers_own() {
    let own = |of: &str, bytes: [i128; 8]| search_name(&int(of), &bytes);
    assert_eq!(own("3734", [-128, 51, 0, 0, 0, 0, 0, 0]), Some(true));
    assert_eq!(own("3734", [-92, 14, 0, 0, 0, 0, 0, 0]), Some(true));
    assert_eq!(own("3769", [-1, 63, 0, 0, 0, 0, 0, 0]), Some(true));
    assert_eq!(own("3769", [0, 64, 0, 0, 0, 0, 0, 0]), Some(false));
    assert_eq!(own("3734", [1, 0, 1, 0, 0, 0, 0, 0]), Some(false));
    assert_eq!(own("23", [0, 64, 0, 0, 0, 0, 0, 0]), None);
}

#[test]
fn a_refusal_names_the_view_the_call_and_the_way() {
    let view = Holder {
        relation: ("app".to_owned(), "v".to_owned()),
        column: None,
        policy: None,
    };
    let column = Holder {
        column: Some("total".to_owned()),
        ..view.clone()
    };
    let said = |holder: &Holder, of: Named, why, name: &str| {
        let holder = holder.clone();
        Refused { holder, of, why }.explanation(name)
    };
    let call = || Named::Function(16_400);
    for (holder, of, why, name, expected) in [
        (
            &view,
            call(),
            Reason::Foreign,
            "app.twice(integer)",
            "view app.v calls app.twice(integer), which is not PostgreSQL's own, so Pietto cannot tell \
             what it does: read the tables below the view, or write the calculation in Pietto",
        ),
        (
            &view,
            Named::Type(16_401),
            Reason::Foreign,
            "app.email",
            "view app.v computes with a value of the type app.email, which is not PostgreSQL's own, so \
             Pietto cannot tell what it does: read the tables below the view, or write the calculation \
             in Pietto",
        ),
        (
            &view,
            Named::Word("a text search configuration or dictionary of yours".to_owned()),
            Reason::Foreign,
            "a text search configuration or dictionary of yours",
            "view app.v uses a text search configuration or dictionary of yours, which is not \
             PostgreSQL's own, so Pietto cannot tell what it does: read the tables below the view, or \
             write the calculation in Pietto",
        ),
        (
            &view,
            call(),
            Reason::Volatile,
            "random()",
            "view app.v calls random(), which may give another value at each call: read the tables below \
             the view, or store its rows in a table or a materialized view",
        ),
        (
            &view,
            call(),
            Reason::Setting,
            "to_tsvector(text)",
            "view app.v calls to_tsvector(text), which follows the server's setting: name the \
             configuration, as in to_tsvector('english', body)",
        ),
        (
            &view,
            Named::Word("TABLESAMPLE".to_owned()),
            Reason::Form,
            "TABLESAMPLE",
            "view app.v holds a form that this release does not read, TABLESAMPLE: read the tables below \
             the view",
        ),
        (
            &view,
            call(),
            Reason::Form,
            "jsonb_array_elements(jsonb)",
            "view app.v calls jsonb_array_elements(jsonb), which gives several rows, and of such \
             functions this release reads only generate_series and unnest: read the tables below the \
             view",
        ),
        (
            &column,
            call(),
            Reason::Server,
            "current_setting(text)",
            "the generated column total of app.v calls current_setting(text), which reads the server and \
             not the rows of the view: leave the column out of the query",
        ),
        (
            &view,
            Named::Relation(16_402),
            Reason::Empty,
            "app.\"Daily Orders\"",
            "materialized view app.\"Daily Orders\" holds no rows yet: run REFRESH MATERIALIZED VIEW \
             app.\"Daily Orders\" first",
        ),
        (
            &view,
            Named::Word("the collation app.coll".to_owned()),
            Reason::Foreign,
            "the collation app.coll",
            "view app.v uses the collation app.coll, which is not PostgreSQL's own, so Pietto cannot tell \
             what it does: read the tables below the view, or write the calculation in Pietto",
        ),
    ] {
        assert_eq!(said(holder, of, why, name), expected);
    }
    // A name stands in quotes where PostgreSQL needs them, and gives a terminal no command.
    let odd = Holder {
        relation: ("app".to_owned(), "Daily \"X\"\u{1b}[31m\n".to_owned()),
        ..view.clone()
    };
    let text = said(&odd, call(), Reason::Volatile, "app.\"f\n\"()");
    let written = r#"view app."Daily ""X""\u{1b}[31m\n" calls app."f\n"(), which may give"#;
    assert!(text.starts_with(written), "{text}");
    let below = Holder {
        relation: ("app".to_owned(), "inner".to_owned()),
        column: None,
        policy: None,
    };
    let limit = |holder: &Holder| (holder.clone(), Named::Word("LIMIT".to_owned()));
    let way = "read app.v once, in a query of its own, and read that query";
    assert_eq!(
        read_twice(&view.relation, Again::Statement(2), &limit(&view), "LIMIT"),
        format!(
            "the statement reads view app.v twice, and its LIMIT may choose other rows each time: {way}"
        )
    );
    assert_eq!(
        read_twice(&view.relation, Again::Statement(3), &limit(&below), "LIMIT"),
        format!(
            "the statement reads app.v 3 times, and the LIMIT of view app.inner may choose other \
             rows each time: {way}"
        )
    );
    assert_eq!(
        read_twice(&view.relation, Again::Check, &limit(&view), "LIMIT"),
        "verify=\"data\" reads view app.v before the statement does, and its LIMIT may choose other rows \
         each time: store its rows in a table or a materialized view, and read that"
    );
    let numbered = (view.clone(), call());
    assert_eq!(
        read_twice(&view.relation, Again::Pages, &numbered, "row_number()"),
        "each page of a recoverable save reads view app.v again, and its row_number() may give other \
         values each time: store its rows in a table, and read that"
    );
    let store = "store its rows in a table or a materialized view, and read that";
    assert_eq!(
        read_twice(&view.relation, Again::Subquery, &limit(&view), "LIMIT"),
        format!(
            "the statement reads view app.v in a subquery (`any`, `in`, `exists`, `scalar` or a rule \
             `references`), which PostgreSQL may run more than once, and its LIMIT may choose other \
             rows each time: join it, or {store}"
        )
    );
    assert_eq!(
        read_twice(&view.relation, Again::Output, &limit(&below), "LIMIT"),
        format!(
            "PostgreSQL may run a subquery of app.v more than once, for each place that names its value \
             or by two plans, and the LIMIT of view app.inner may choose other rows each time: {store}"
        )
    );
    let first = ("app".to_owned(), "a".to_owned());
    assert_eq!(
        read_twice(
            &view.relation,
            Again::Through(&first),
            &limit(&below),
            "LIMIT"
        ),
        "the statement reads app.inner through app.a and through app.v, and the LIMIT of view app.inner \
         may choose other rows each time: store the rows of app.inner in a table or a materialized \
         view, and read that"
    );
}

#[test]
fn a_refusal_names_the_policy_and_its_two_ways() {
    let view = ("app".to_owned(), "v".to_owned());
    let holder = Holder {
        relation: ("app".to_owned(), "orders".to_owned()),
        policy: Some("mine".to_owned()),
        ..Holder::default()
    };
    let refused = |of: Named, why| Refused {
        holder: holder.clone(),
        of,
        why,
    };
    let ways = "read the table as a role that the policy does not bind, or write the policy with \
                current_user";
    let own = refused(Named::Function(20_000), Reason::Foreign);
    assert_eq!(own.label(), "POSTGRES_SOURCE_POLICY_CALL_NOT_QUALIFIED");
    assert_eq!(
        own.explanation("auth.uid()"),
        format!(
            "policy mine of app.orders calls auth.uid(), which is not PostgreSQL's own, so Pietto \
             cannot tell which rows it hides: {ways}"
        )
    );
    let setting = refused(Named::Function(2077), Reason::Server);
    assert_eq!(
        setting.explanation("current_setting(text)"),
        format!(
            "policy mine of app.orders calls current_setting(text), which reads the server and not \
             the rows of the table: {ways}"
        )
    );
    let row = refused(Named::Word("a row as a whole".to_owned()), Reason::Form);
    assert_eq!(row.label(), "POSTGRES_SOURCE_POLICY_NODE_NOT_QUALIFIED");
    assert!(row.explanation("a row as a whole").ends_with(ways));
    let shut = refused(Named::Word("app_reader".to_owned()), Reason::Shut);
    assert_eq!(
        shut.explanation("app_reader"),
        "app.orders has row security and no permissive policy for SELECT that holds for app_reader, \
         so the server shows this role no row at all: write a policy for app_reader, or read the \
         table as a role that has one"
    );
    let limit = (holder.clone(), Named::Word("LIMIT".to_owned()));
    assert!(
        read_twice(&holder.relation, Again::Statement(2), &limit, "LIMIT").starts_with(
            "the statement reads app.orders twice, and the LIMIT of policy mine of app.orders may \
             choose other rows each time"
        )
    );
    // Nobody can store the rows of a policy's table for the policy: its text has to change.
    for again in [
        Again::Output,
        Again::Pages,
        Again::Check,
        Again::Subquery,
        Again::Through(&view),
    ] {
        let said = read_twice(&holder.relation, again, &limit, "LIMIT");
        let way =
            "write the policy without it, or let the policy read a table that stores the choice";
        assert!(said.ends_with(way), "{said}");
    }
}

/// A name with a control character starts no line of its own and no escape sequence.
#[test]
fn a_refusal_writes_the_names_of_a_policy_and_of_a_role_escaped() {
    let forged = "a\nPIE-R0000 forged \u{1b}[31m";
    let holder = Holder {
        relation: ("app".to_owned(), "orders".to_owned()),
        policy: Some(forged.to_owned()),
        ..Holder::default()
    };
    let refused = |of: Named, why| Refused {
        holder: holder.clone(),
        of,
        why,
    };
    let limit = (holder.clone(), Named::Word("LIMIT".to_owned()));
    for said in [
        refused(Named::Function(20_000), Reason::Foreign).explanation("auth.uid()"),
        refused(Named::Word(forged.to_owned()), Reason::Shut).explanation(forged),
        read_twice(&holder.relation, Again::Statement(2), &limit, "LIMIT"),
    ] {
        assert!(!said.contains(char::is_control), "{said:?}");
        let escaped = r"a\nPIE-R0000 forged \u{1b}[31m";
        assert!(said.contains(escaped), "{said:?}");
    }
}

/// PostgreSQL keeps the text of an option as it was written.
#[test]
fn a_view_reads_as_its_caller_in_each_spelling() {
    for (options, caller) in [
        ("", Some(false)),
        ("{security_invoker=true}", Some(true)),
        ("{security_invoker=on}", Some(true)),
        ("{security_barrier=true,security_invoker=1}", Some(true)),
        ("{security_invoker=Yes,check_option=local}", Some(true)),
        ("{security_invoker=off}", Some(false)),
        ("{security_invoker=o}", None),
        ("{security_invoker}", None),
        ("{check_option=all}", None),
        ("{later=true}", None),
    ] {
        assert_eq!(reads_as_caller(options), caller, "{options}");
    }
}

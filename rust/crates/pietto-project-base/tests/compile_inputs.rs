//! Q17: a query bundle's bytes are one canonical JSON text of its compile inputs. The text and its
//! two digests below were written by Python's `json` and `hashlib`.

use pietto_project_base::_project::project_compiled_schema::{
    CompileInputs, MAX_BYTES, QueryBundle,
};
use pyvalue::PyStr;

const COMPATIBILITY: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const TEXT: &str = concat!(
    r#"{"compatibility":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc","#,
    r#""contract":{"format":"pietto.emission-contract.v1","n":1},"dialect":"postgres","#,
    r#""format":"pietto.compiled-execution.v3","literal_policy":"preserve","#,
    r#""modules":[{"path":"a.pietto","source":"x\n"},{"path":"b.pietto","source":"é \"q\"\n"}],"#,
    r#""query":{"kind":"query","module":"b.pietto","name":"totals"}}"#,
);

fn inputs() -> CompileInputs {
    CompileInputs {
        modules: vec![
            (PyStr::from("a.pietto"), "x\n".to_owned()),
            (PyStr::from("b.pietto"), "é \"q\"\n".to_owned()),
        ],
        constants: Vec::new(),
        contract: br#"{"format":"pietto.emission-contract.v1","n":1}"#.to_vec(),
        module: PyStr::from("b.pietto"),
        kind: "query".to_owned(),
        name: PyStr::from("totals"),
        dialect: "postgres".to_owned(),
        literal_policy: "preserve".to_owned(),
        rewrite_rules: "v2".to_owned(),
    }
}

#[test]
fn a_bundle_is_the_canonical_text_of_its_inputs_and_two_digests_of_it() {
    let bundle = QueryBundle::new(&inputs(), COMPATIBILITY).expect("encodes");
    assert_eq!(std::str::from_utf8(&bundle.payload), Ok(TEXT));
    assert_eq!(
        bundle.pin,
        "67ee9c51059e3d95af5350ca132e129070fe0fe5d47a83bf81c8371c4eaa7842"
    );
    assert_eq!(
        bundle.producer,
        "07a378cab7a374425c85c516794978b0eaf0dcccbfd518d62f3fe7464407c5ca"
    );
    assert_eq!(bundle.compatibility, COMPATIBILITY);
    assert_eq!(
        CompileInputs::decode(&bundle.payload),
        Ok((inputs(), COMPATIBILITY.to_owned()))
    );
}

#[test]
fn only_the_one_text_of_the_inputs_decodes() {
    let edits: &[(&str, &str)] = &[
        // Another marker, also the two earlier formats'.
        ("execution.v3", "execution.v1"),
        ("execution.v3", "execution.v2"),
        ("execution.v3", "execution.v4"),
        // A closed value.
        (r#""kind":"query""#, r#""kind":"source""#),
        (r#""dialect":"postgres""#, r#""dialect":"oracle""#),
        (r#""preserve""#, r#""inline""#),
        // A member missing, renamed, added, repeated or of another type.
        (r#""dialect":"postgres","#, ""),
        (r#""name":"totals""#, r#""names":"totals""#),
        (r#""name":"totals""#, r#""name":"totals","selector":"x""#),
        (r#"{"compatibility""#, r#"{"a":1,"compatibility""#),
        (r#""name":"totals""#, r#""name":"totals","name":"totals""#),
        (r#""name":"totals""#, r#""name":null"#),
        (r#""source":"x\n""#, r#""source":1"#),
        (
            r#"{"path":"a.pietto","source":"x\n"}"#,
            r#"["a.pietto","x\n"]"#,
        ),
        (r#"{"format":"pietto.emission-contract.v1","n":1}"#, "[]"),
        (r#""n":1"#, r#""n":1.5"#),
        // Modules out of path order or twice.
        (r#""path":"a.pietto""#, r#""path":"c.pietto""#),
        (r#""path":"a.pietto""#, r#""path":"b.pietto""#),
        // The same JSON value in another text.
        ("é", r"\u00e9"),
        (r#""n":1"#, r#""n": 1"#),
        (r#""x\n""#, r#""\u0078\n""#),
        (
            r#"{"kind":"query","module":"b.pietto""#,
            r#"{"module":"b.pietto","kind":"query""#,
        ),
        ("}}", "}}\n"),
        ("}}", "}"),
        (r#""x\n""#, r#""\ud800""#),
    ];
    for (from, to) in edits {
        let edited = TEXT.replacen(from, to, 1);
        assert_ne!(edited, TEXT, "{from}");
        let error = CompileInputs::decode(edited.as_bytes()).expect_err(to);
        assert_eq!(error.0, "bundle_format_mismatch", "{from} -> {to}");
    }
    let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
    for raw in [&b""[..], b"\xff", b"null", deep.as_bytes()] {
        assert!(CompileInputs::decode(raw).is_err());
    }
}

fn inputs_with_constants() -> CompileInputs {
    let set = |module: &str, name: &str, value: &str| {
        (PyStr::from(module), name.to_owned(), value.to_owned())
    };
    CompileInputs {
        constants: vec![
            set("a.pietto", "cutoff", "2024-02-29"),
            set("a.pietto", "label", "é \"q\""),
            set("b.pietto", "size", "7"),
        ],
        ..inputs()
    }
}

/// The values that `--set` gave are inputs of the compile: a module names its own ones, by name,
/// and a module without one is written as before.
#[test]
fn the_constants_that_were_set_are_in_the_text_of_their_module() {
    let payload = inputs_with_constants()
        .encode(COMPATIBILITY)
        .expect("encodes");
    let text = String::from_utf8(payload.clone()).expect("UTF-8");
    let set = concat!(
        r#"{"constants":[{"name":"cutoff","value":"2024-02-29"},"#,
        r#"{"name":"label","value":"é \"q\""}],"path":"a.pietto","source":"x\n"}"#,
    );
    assert_eq!(
        text.replace(set, r#"{"path":"a.pietto","source":"x\n"}"#)
            .replace(r#"{"constants":[{"name":"size","value":"7"}],"#, "{"),
        TEXT
    );
    assert_eq!(
        CompileInputs::decode(&payload),
        Ok((inputs_with_constants(), COMPATIBILITY.to_owned()))
    );
    for (from, to) in [
        // No constant, one out of order, one twice, one without a member and one with another type.
        (r#"[{"name":"size","value":"7"}]"#, "[]"),
        (r#""name":"cutoff""#, r#""name":"zone""#),
        (r#""name":"cutoff""#, r#""name":"label""#),
        (r#"{"name":"size","value":"7"}"#, r#"{"name":"size"}"#),
        (r#""value":"7""#, r#""value":7"#),
        (r#"[{"name":"size","value":"7"}]"#, r#"{"size":"7"}"#),
        // The member in another place.
        (
            r#""path":"a.pietto","source":"x\n"}"#,
            r#""path":"a.pietto","source":"x\n","constants":[]}"#,
        ),
    ] {
        let edited = text.replacen(from, to, 1);
        assert_ne!(edited, text, "{from}");
        let error = CompileInputs::decode(edited.as_bytes()).expect_err(to);
        assert_eq!(error.0, "bundle_format_mismatch", "{from} -> {to}");
    }
}

/// The authored form is an input too; the text without the member has the default rule set.
#[test]
fn a_rule_set_other_than_the_default_is_in_the_text() {
    let authored = CompileInputs {
        rewrite_rules: "off".to_owned(),
        ..inputs()
    };
    let payload = authored.encode(COMPATIBILITY).expect("encodes");
    let text = String::from_utf8(payload.clone()).expect("UTF-8");
    assert_eq!(text.replace(r#","rewrite_rules":"off"}"#, "}"), TEXT);
    let read = CompileInputs::decode(&payload);
    assert_eq!(read, Ok((authored, COMPATIBILITY.to_owned())));
    for other in ["v1", "v2", "none"] {
        let edited = text.replace(r#":"off""#, &format!(r#":"{other}""#));
        assert!(CompileInputs::decode(edited.as_bytes()).is_err(), "{other}");
    }
}

#[test]
fn inputs_that_no_text_holds_are_refused_at_the_export() {
    let refused = |edit: fn(&mut CompileInputs)| {
        let mut inputs = inputs();
        edit(&mut inputs);
        let error = inputs.encode(COMPATIBILITY).expect_err("refused");
        assert_eq!(error.0, "bundle_inputs_unrepresentable");
    };
    refused(|inputs| inputs.modules.reverse());
    refused(|inputs| inputs.contract = b"[]".to_vec());
    refused(|inputs| inputs.contract = br#"{"n":1.5}"#.to_vec());
    refused(|inputs| inputs.contract = br#"{"n": 1}"#.to_vec());
    refused(|inputs| inputs.kind = "source".to_owned());
    // A constant of a module that is not there, and constants out of order.
    refused(|inputs| {
        inputs.constants = vec![(PyStr::from("c.pietto"), "n".to_owned(), "1".to_owned())];
    });
    refused(|inputs| {
        inputs.constants = inputs_with_constants().constants;
        inputs.constants.reverse();
    });
    // One text longer than 1 MiB, and all of them longer than the bundle's limit.
    refused(|inputs| inputs.modules[0].1 = "x".repeat((1 << 20) + 1));
    refused(|inputs| {
        inputs.modules = (0..33)
            .map(|n| (PyStr::from(format!("{n:02}")), "x".repeat(1 << 20)))
            .collect();
    });
    let mut largest = inputs();
    largest.modules[0].1 = "x".repeat(1 << 20);
    assert!(largest.encode(COMPATIBILITY).expect("encodes").len() < MAX_BYTES);
}

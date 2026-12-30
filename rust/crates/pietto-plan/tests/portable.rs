//! Differential test of `build_project_sql_plan_portable` against the oracle (lane plan2r).
//!
//! `PIETTO_PORTABLE=<dump.jsonl>` (from `tools/plan/dump_portable.py`) and
//! `PIETTO_PORTABLE_CORPUS=<corpus dir>` (the dump's corpus) run every case: each project
//! (`<corpus>/inputs/<name>`, or the dump's `.synth` roots) is parsed with the Rust
//! `check_project_parse_only`, each literal policy's plan is built and verified, and a verified
//! plan's portable canonical bytes are compared (FNV-1a 64 and length) with the oracle's; every
//! policy cell must be equal. Without them `portable_matches_oracle` runs the in-tree stratified
//! sample of the 0.2.3 dump and `portable_fixture_matches_oracle` its in-tree feature subset.
//! A case marked `inspection` (`tools/plan/dump_traced.py`) also carries, as its last entry, the
//! FNV-1a 64 and length of the project's canonical query-block IR inspection bytes.
//! `PIETTO_PORTABLE_OUT=<dir>` also writes there the bytes of each Rust document that differs.

use crate::vectors;

use std::path::PathBuf;

use pietto_ast::ast_nodes::Ast;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_portable::{
    PortableRaise, build_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_inspection::{
    build_project_query_block_ir_inspection, serialize_project_query_block_ir_inspection,
};
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some(name)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no field {name}"))
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str")
    };
    s.as_str().expect("utf-8").to_owned()
}

fn count(value: &Value) -> Option<usize> {
    match value {
        Value::Null => None,
        Value::Int(i) => Some(i.decimal_unlimited().parse().expect("a count")),
        _ => panic!("a count"),
    }
}

fn list(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("a list")
    };
    items
}

fn fnv64(data: &[u8]) -> String {
    let mut value: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in data {
        value = (value ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
    }
    format!("{value:016x} {}", data.len())
}

/// The project root of a case: `<corpus>/inputs/<name>`, or the dump's `.synth/<name>`.
fn case_root(case: &Value, corpus: &str, dump: &str) -> PathBuf {
    let id = text(field(case, "id"));
    let name = id.rsplit_once('#').expect("an owner suffix").0;
    match name.strip_prefix("synth/") {
        Some(synth) => PathBuf::from(dump).with_extension("synth").join(synth),
        None => PathBuf::from(corpus).join("inputs").join(name),
    }
}

/// The case's `expected` entries from the Rust chain on its own parse of the project at `root`.
fn run(case: &Value, root: PathBuf) -> Vec<String> {
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root),
        None,
        &std::collections::BTreeSet::new(),
    );
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantics");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        return vec!["non-concrete".to_owned()];
    };
    let ir = build_project_query_block_ir(&completed, &ast).expect("query-block IR");
    let verification = verify_project_query_block_ir(&ir, &ast).expect("IR verification");
    let bundle = build_project_query_block_ir_analysis_bundle(&verification).expect("bundle");
    let owner = &ir.owners[count(field(case, "owner_index")).expect("an owner index")];
    let mut out = Vec::new();
    for &policy in ProjectSQLLiteralPolicy::ALL {
        let checked = match build_project_sql_plan(&ast, &completed, &bundle, owner, policy)
            .and_then(|plan| {
                verify_project_sql_plan(&ast, &plan, &completed, &bundle, owner, policy, None)
            }) {
            Ok(checked) => checked,
            Err(raised) => {
                out.push(format!("plan {}: {}", raised.class, raised.message));
                continue;
            }
        };
        if !checked.verified() {
            out.push("unverified".to_owned());
            continue;
        }
        out.push(
            match build_project_sql_plan_portable(&ast, &checked, None, None, None) {
                Ok(product) => {
                    let got = format!("ok {}", fnv64(&product.canonical_bytes));
                    let want = list(field(case, "expected")).get(out.len()).map(text);
                    if let Some(dir) = std::env::var_os("PIETTO_PORTABLE_OUT")
                        && want.as_ref() != Some(&got)
                    {
                        let name = format!("{}-{}.bin", text(field(case, "id")), out.len());
                        std::fs::write(
                            PathBuf::from(dir).join(name.replace('/', "_")),
                            &product.canonical_bytes,
                        )
                        .expect("the bytes file");
                    }
                    got
                }
                Err(PortableRaise::Transport(error)) => format!("error {}", error.issue.value()),
                Err(PortableRaise::Other(raised)) => {
                    format!("raise {}: {}", raised.class, raised.message)
                }
            },
        );
    }
    // `tools/plan/dump_traced.py`'s cases also pin the project's query-block IR inspection bytes.
    if let Value::Object(pairs) = case
        && pairs
            .iter()
            .any(|(key, _)| matches!(key, Key::Str(s) if s.as_str() == Some("inspection")))
    {
        let product = build_project_query_block_ir_inspection(&bundle, &ast).expect("inspection");
        let bytes = serialize_project_query_block_ir_inspection(&product.inspection, &ast)
            .expect("inspection bytes");
        out.push(format!("inspection {}", fnv64(&bytes)));
    }
    out
}

/// Cases whose cells differ from the 0.2.3 oracle's by a recorded change, as (id, oracle, now).
/// The source dumps stay intact.
const CHANGED: &[(&str, &[&str], &[&str])] = &[
    // `id in pairs` over a JOIN with two columns: `check` now knows them, and refuses the test.
    (
        "harvest-project/49835b628bc2e655#1",
        &["ok d162b1cab2690d12 699336", "ok 3c2afcacc1f05952 699376"],
        &["unverified", "unverified"],
    ),
    // The oracle could not resolve ORDER BY renamed after SELECT renamed = id. Both policies now
    // refer to that same select fact.
    (
        "l5harness/84b4bfccacac3225#0",
        &[
            "unverified",
            "unverified",
            "inspection e125a99868517aaf 5597",
        ],
        &[
            "ok 4299847727cf0c69 189275",
            "ok 371c9884b2e7e2fb 189297",
            "inspection e125a99868517aaf 5597",
        ],
    ),
    // The oracle did not fold a number constant that an operator reads, which has no slot.
    (
        "l5harness/35104c71fc4ed8c7#0",
        &[
            "ok aa65831dad354f5d 322050",
            "ok 5f889653c2b6a093 404478",
            "inspection eaf4079b0d82b007 5644",
        ],
        &[
            "ok 90ff96e1c3b44ded 276041",
            "ok ee3ee3175be3e85d 303572",
            "inspection fb8c206d2c7e4cb7 5646",
        ],
    ),
    // The oracle did not complete a group over a set or a VALUES relation. The set's two projects
    // now have a plan of each table; the VALUES holds a Text literal, which the portable form
    // refuses in every query.
    (
        "l5harness/7ad16bc560b94358#0",
        &[
            "unverified",
            "unverified",
            "inspection 13614bee2ccec192 10060",
        ],
        &[
            "ok c6176ab2e406e5c1 200438",
            "ok 7b76d163c872b6a1 200478",
            "inspection de25723fd9d25a1d 16786",
        ],
    ),
    (
        "l5harness/7ad16bc560b94358#1",
        &[
            "unverified",
            "unverified",
            "inspection 13614bee2ccec192 10060",
        ],
        &[
            "ok 3ef437761449df09 360018",
            "ok 96360436e33264c3 360058",
            "inspection de25723fd9d25a1d 16786",
        ],
    ),
    (
        "l5harness/a0755bfe26f393e0#0",
        &[
            "unverified",
            "unverified",
            "inspection b758376119f3a9dc 10060",
        ],
        &[
            "ok c6176ab2e406e5c1 200438",
            "ok 7b76d163c872b6a1 200478",
            "inspection b3bf4963cf7f4f9e 16081",
        ],
    ),
    (
        "l5harness/a0755bfe26f393e0#1",
        &[
            "unverified",
            "unverified",
            "inspection b758376119f3a9dc 10060",
        ],
        &[
            "ok 84d6c51583d421ad 328722",
            "ok 0019091a554ca8bb 328762",
            "inspection b3bf4963cf7f4f9e 16081",
        ],
    ),
    // The oracle refused an aggregate window over a computed argument in a project.
    (
        "harvest-project/69b99a67b304d405#3",
        &["unverified", "unverified"],
        &["ok 2128d1e02d38284c 557454", "ok e216ca8d101b6a55 570877"],
    ),
    (
        "harvest-project/46aad70ca9d798c1#1",
        &["unverified", "unverified"],
        &[
            "error unsupported_transport_value",
            "error unsupported_transport_value",
        ],
    ),
    // In `None not in tag_ids`, the verified plan preserves a nullable Int.
    // The oracle's transport omitted its contextual_typed_null reason.
    (
        "harvest-project/728f879e916c7e5f#3",
        &[
            "error unsupported_transport_value",
            "error unsupported_transport_value",
        ],
        &["ok 1fc669d1efdc6596 836869", "ok f1cbdd9b0309b9c3 863827"],
    ),
    // The project check now warns of an `Int` division (PIE-S2106) and of a window that skips
    // None or counts from its last row (PIE-S2385), and the document lists the warning.
    (
        "harvest-project/074acb74273552fc#0",
        &["ok d9d256f2d446dd73 3032063", "ok 873533b41151c57c 3086193"],
        &["ok bac65842875dfef4 3032693", "ok cfd57143623042d5 3086823"],
    ),
    (
        "harvest-project/a152dadba7140bec#0",
        &["ok 4a0c8c55f4d9f14c 384581", "ok 152bc39647d99050 384603"],
        &["ok bdd6163bb6ed91cc 385223", "ok 56939cfa4fc4e444 385245"],
    ),
    (
        "l5harness/4b4a767b7192fce5#0",
        &[
            "ok e1a42362c8b16136 368276",
            "ok d44a6f686e47d96a 368298",
            "inspection dbd053b4b3a06c7f 7062",
        ],
        &[
            "ok b460daabb51199d8 368918",
            "ok 13ccde2b3373f1d8 368940",
            "inspection dbd053b4b3a06c7f 7062",
        ],
    ),
    (
        "l5harness/c4217aa1e5f0e9fb#0",
        &[
            "ok 9c688268834537d2 760035",
            "ok 33be8b196e856922 760075",
            "inspection 91f6f399acdad522 10407",
        ],
        &[
            "ok 7ce5512559ea4ed7 761330",
            "ok 5da4039a9d79aeef 761370",
            "inspection 91f6f399acdad522 10407",
        ],
    ),
    (
        "project/V_window_blocked/from_last/postgres#0",
        &["ok f0a5ac072fac0739 551541", "ok f95936b0fecd86df 551599"],
        &["ok a9b1ac085452da60 552181", "ok 4144c8227a6a8016 552239"],
    ),
    (
        "project/V_window_blocked/ignore_nulls/postgres#0",
        &["ok f5f392d74ae39246 541428", "ok 71ade30215390ea6 541486"],
        &["ok 8418be13396df466 542071", "ok 3f797875311b461e 542129"],
    ),
];

/// The inspections of one project that 33 cases select from, as (oracle, now): its PIE-S2333 is
/// the cause alone, at the first aggregate concerned. Then those of three programs with a window,
/// whose step gave a SELECT item the key that the source has at its place. The last project
/// selects two Json columns in UNION DISTINCT. PIE-S2344 now names UNION ALL as the alternative.
const INSPECTIONS: &[(&str, &str)] = &[
    (
        "inspection dbd053b4b3a06c7f 7062",
        "inspection 23dade2c15c25666 6931",
    ),
    (
        "inspection 91f6f399acdad522 10407",
        "inspection 55924956f4eea711 10238",
    ),
    (
        "inspection 8d672fd9ab6d98a2 13711",
        "inspection 9f7bfe07ee33f8eb 13542",
    ),
    (
        "inspection 234366d543f2dd2f 386556",
        "inspection 9e017d746935baa2 386532",
    ),
    (
        "inspection bcd0322d0da035ca 405013",
        "inspection 3a3fc9f0eeb8fb7f 404989",
    ),
    (
        "inspection d94a52d0ac5bb773 405013",
        "inspection 4135e5721f218411 404989",
    ),
    (
        "inspection eec90a9d9cea2fe4 5125",
        "inspection ad1d2086d0f79d33 5180",
    ),
];

/// The documents of plans with several aggregates over JOINs, as (before, now). The oracle proved
/// what two aggregates have in common for each two of them, and the document held every proof; now the
/// pairs with the same input rows name one. Read with the records that they name, the records of both
/// say the same.
const SHARED: &[(&str, &str)] = &[
    ("ok 0ca4f6ca13d161a5 868227", "ok e3a82ad166f5ee0a 867962"),
    ("ok 1037218454aef70c 528537", "ok ad336b1126d34b49 528272"),
    ("ok 128d9625318183af 1161155", "ok 83ccd28eb7785eca 1161220"),
    ("ok 16cb95919a0aae8b 718658", "ok 87d471503a66e9b2 718393"),
    ("ok 1d4ecd3c48b55f6f 1519469", "ok dbffb499d4503707 1498853"),
    ("ok 1e7511193044fe43 1214713", "ok 8998b3609b53ddc3 1214178"),
    ("ok 208229d144d91739 1109538", "ok ed782cd89bee9844 1109595"),
    ("ok 23073736c2e8ab94 676216", "ok 737a78c7ff1db0dc 675956"),
    ("ok 2928b6296a5982e3 750423", "ok 0f5c127be56c716f 750159"),
    ("ok 2fa00003861244e0 881061", "ok 59bcbeb8a3760921 875963"),
    ("ok 35b3371ec86141a0 1389022", "ok abfbfe3d2de99f44 1383921"),
    ("ok 38560d17a702e8c1 970592", "ok 40b03871d30eb272 970327"),
    ("ok 3a997352e08e9c75 1905520", "ok 0ff3fd7f6bb6d45b 1885025"),
    ("ok 3ec2132d62362d13 1022721", "ok 24df6cb41dbec39c 1022456"),
    ("ok 40529ddb44002743 1161115", "ok 0fed20311fbf5e1e 1161180"),
    ("ok 44113fbb2c45e588 559505", "ok d7bce13f31f9c543 559240"),
    ("ok 46b103d6b37f9b4c 1254354", "ok 72a4065685c5fc92 1253819"),
    ("ok 47bca20732955c96 705020", "ok bd17015752dae2d5 704755"),
    ("ok 47cc88cdc2f9fba9 1109578", "ok b0152ee395683814 1109635"),
    ("ok 4e0ccb5d396c76d5 1022761", "ok c2b7a6b02594a54e 1022496"),
    ("ok 54e05c4af1691a87 822802", "ok 98ab71f12b55d71d 822542"),
    ("ok 62ff194e58dd696f 676280", "ok 44f00c3008ca2efd 676020"),
    ("ok 64b8b0c341a82877 849792", "ok 9693f6de3d13e091 849532"),
    ("ok 66fad895362285ea 549411", "ok d7b4a4a77accba02 549145"),
    ("ok 6d3f470877483167 1366249", "ok e24a1b438dbf30ab 1365714"),
    ("ok 7152b77f58889669 855029", "ok 59de005acb26f5c6 854764"),
    ("ok 742e83aa98bef667 970650", "ok f4d3187c378f5840 970385"),
    ("ok 7c816cdd62c69796 528577", "ok ab91e443c52ad437 528312"),
    ("ok 7cb8419750f19a0e 880961", "ok 606a7bbd7868c86f 875863"),
    ("ok 7f8052e32758afb2 559465", "ok af5c805ebf2989a1 559200"),
    ("ok 82a53b49bcd25035 2508236", "ok 7158fa37865e8659 2296917"),
    ("ok 82e7615e9a982d9c 704980", "ok d1c4fabb67c6c53f 704715"),
    ("ok 86ff010ad140afe7 982719", "ok 5474ea8b348637d1 977620"),
    ("ok 8e09295e0cd11ac8 1375796", "ok a2bf126e4184fb12 1370695"),
    ("ok cfd57143623042d5 3086823", "ok aad0aecce7f0d6e2 2876454"),
    ("ok 98ecc1e572302623 1326560", "ok 0d1223f2f9788d3f 1326025"),
    ("ok 9b26b192795e5475 676240", "ok e4308be2befef2ab 675980"),
    ("ok 9c1fec88e32e87a0 743379", "ok a5b40187e68c8822 738278"),
    ("ok 9e4753b4c529d7b4 766700", "ok 338803ef247e70ab 746408"),
    ("ok a1e89185f31eeeed 2480847", "ok b3ff5e0bb2b742e8 2269563"),
    ("ok a388e8556417d133 851660", "ok d061ce69a22420c2 851395"),
    ("ok a447f87b583baebd 851620", "ok 48ba19e4c797f4ac 851355"),
    ("ok ab0730b44b92b3a2 977905", "ok 509c6d22bc734719 977593"),
    ("ok b119932b673feff6 217222", "ok e7c755016a7513ea 216956"),
    ("ok b3742cb75854d014 569884", "ok ff3b5f134a5f6f65 569619"),
    ("ok c6823afc968d8c6e 743339", "ok 3a03d31d7e8fcfc8 738238"),
    ("ok ca003660b0c9a0af 1190379", "ok f16813e4f88b896d 1185278"),
    ("ok cde9ae007d4da2d1 1519527", "ok d65530155d8c5119 1498911"),
    ("ok cf57e31893502785 982679", "ok a3f0575f3d3d376b 977580"),
    ("ok bac65842875dfef4 3032693", "ok 77a1cf61da602262 2822324"),
    ("ok d7e748d9ead9f428 766746", "ok 6c17eed38b84b8af 746454"),
    ("ok d8c85b292505699e 676256", "ok 1906c2ef022b4cb6 675996"),
    ("ok db357ebf6b3f88f5 718698", "ok 2f685016895156f0 718433"),
    ("ok ddfd82d61d1d13a1 757341", "ok ebf96ff6a78e80ff 757083"),
    ("ok e176ffe302053c20 715640", "ok e0ff98ab3103d4ca 715382"),
    ("ok e47d2e449b96b43a 964040", "ok 91d75dcb12871159 963728"),
    ("ok ed8aa744649326f6 217182", "ok d37f56a9374292ea 216916"),
    ("ok f0ea7019179a997c 1934158", "ok 5ff74863348737fc 1913663"),
    ("ok f2b8995f51db5815 750365", "ok f6ee0a6986681539 750101"),
    ("ok f3e00660e4b36b71 536234", "ok 309f1bc8409dac65 535968"),
    ("ok f6c4349d5b6e66d0 569924", "ok d6e915b560950e79 569659"),
    ("ok f6ec332e716b840d 1190491", "ok d4fe75c1df8fa85f 1185390"),
];

/// The documents of plans that compute with an operator, as (oracle, now): the oracle left the
/// nullability of each such value unknown.
const TYPED: &[(&str, &str)] = &[
    (
        "inspection 046371b69e0a5760 8221",
        "inspection d58ab0c5cab678cc 8221",
    ),
    (
        "inspection 0be23b8bdfbcb9bd 20211",
        "inspection c5a5fed89896b7a1 20213",
    ),
    (
        "inspection 22a48daafb593357 18197",
        "inspection 1f420d16ec86e193 18199",
    ),
    (
        "inspection 298645638408fc8d 754834",
        "inspection 83f851bbaba425c2 754835",
    ),
    (
        "inspection 2f2f59460de60812 34198",
        "inspection 962957cce483fc0e 34198",
    ),
    (
        "inspection 3d710bd33a289865 8699",
        "inspection 423c217b4305b566 8700",
    ),
    (
        "inspection 6b2069c415ba089a 13772",
        "inspection ed8582b460299712 13772",
    ),
    (
        "inspection 71cc3397fb5460dd 7240",
        "inspection dbdc9b79e851be9a 7241",
    ),
    (
        "inspection 763e55a168c11abb 556115",
        "inspection 5ac143cfb312af74 556116",
    ),
    (
        "inspection 8095c30835bed02d 7925",
        "inspection da84050013060e05 7925",
    ),
    (
        "inspection cd0e3aa3e4e7335c 5023",
        "inspection 0d1f6a40a6041153 5024",
    ),
    (
        "inspection dca782cd5da9f3d6 39976",
        "inspection 17d6cfa180c8f016 39976",
    ),
    ("ok 01f956e2e87c3891 705139", "ok 55798f5f2fd19567 705141"),
    ("ok 0382cdd0ef8f2748 587348", "ok 022e80f2a2798f9b 587351"),
    ("ok 038a8d40e5637e72 771848", "ok 4e179b273c720a48 771850"),
    ("ok 03add1285835e56b 1124087", "ok 3e570887cf337bf0 1124088"),
    ("ok 04c1cccdd2097e3a 912500", "ok 3c71d3ead3deece6 912514"),
    ("ok 05445c3a1604dc55 530226", "ok 5deba8c11838afff 530228"),
    ("ok 05b0a77bdedc6377 1608939", "ok 530bfabf77332ae4 1608974"),
    ("ok 06bc723b702a734d 718845", "ok 089df888c16dd04a 718846"),
    ("ok 0741e3c4e7d69c40 1139244", "ok 5dec5c0ab16eda64 1139246"),
    ("ok 074ca196c3ac6d95 465740", "ok 6e26574e1ea7beef 465752"),
    ("ok 08a72fdb49b7be01 662994", "ok 994c7420d92cccaa 662999"),
    ("ok 08c88be3ec74bb6f 1096284", "ok b76d102d44126140 1096285"),
    ("ok 099e91bbd7e8536e 566215", "ok 50c68981117e7881 566216"),
    ("ok 0a04a4e486fae67f 445144", "ok 5cc09db81ea09dc4 445147"),
    ("ok 0ac1ac4b3fe8b6b2 862355", "ok ccdf213ff02abbba 862357"),
    ("ok 0af7c83bbc49b623 294091", "ok 74412d48def110ec 294092"),
    ("ok 0d7778a2d923d9eb 1827698", "ok c1193a92a7d83440 1827699"),
    ("ok 1020dd4e2af320ca 1298158", "ok 47653e64672b8fed 1298159"),
    ("ok 10692299f3090649 233452", "ok 8a2e3fcc75c1788a 233453"),
    ("ok 109e8d9e7275635a 755232", "ok 956e5fedc9640459 755239"),
    ("ok 123e3a62c924c3d5 1292145", "ok d7059e01feeb59aa 1292166"),
    ("ok 127a13dfaded76e1 297779", "ok bfd1522e98dc6cbc 297780"),
    ("ok 12ebfb4b2ab73027 563283", "ok a1896e10e7752254 563284"),
    ("ok 1343486854cf2afd 673563", "ok 7c6fd07c75025fe9 673573"),
    ("ok 14ea105aee4c771a 575822", "ok ca35e56820bd51c8 575826"),
    ("ok 152a32aa3e06e32f 674960", "ok 2c997c86d8918c24 674961"),
    ("ok 16294582210167a5 465718", "ok f5818b08b0d77adf 465730"),
    ("ok 167e71143db66c04 575711", "ok 93fc7ce49182903e 575713"),
    ("ok 1822637b75ce3ae8 310877", "ok e56e02c7bd6a63e6 310881"),
    ("ok 192d4d5b4ac61667 1027515", "ok 73c0df0187c88505 1027517"),
    ("ok 1a7b3c2ca4b2b70d 477380", "ok ffead333f1a42f93 477384"),
    ("ok 1a7ca76c2469a6dd 570298", "ok 0939f06dcc06eed2 570303"),
    ("ok 1aa5cd7aa3446a76 448311", "ok b9368b52cbcff126 448311"),
    ("ok 1aa65ac451791ec0 513334", "ok 87cae91fed91f9bf 513335"),
    ("ok 1b46b75c19676c62 585786", "ok eae709c15498dd21 585789"),
    ("ok 1d075ec4023ff1a2 857431", "ok 2b7e6b34710d8263 857432"),
    ("ok 1e4b480c66e24da8 1069165", "ok 44bd5872c35e76ee 1069167"),
    ("ok 1ea90f9a55b5009b 1105505", "ok e987be0c01355029 1105509"),
    ("ok 1f3d4b889212c6a0 1558419", "ok 8a94612762b906db 1558424"),
    ("ok 1f512bbd9f18cc1b 1827604", "ok 665fdad1ace71910 1827605"),
    ("ok 1ff2b62253cbea89 343127", "ok ec7a8db1b548f1bc 343128"),
    ("ok 20c399b4a8cae998 1069089", "ok 54290721dc07a01e 1069091"),
    ("ok 210c6bd9bc4fee75 694602", "ok c4d71ebf9d885bf3 694610"),
    ("ok 215f99a902447b4b 907658", "ok c639631b195f419f 907986"),
    ("ok 21c35f9ed3400373 435594", "ok b57b66c0d91cb6a2 435595"),
    ("ok 23b445e29c6260e9 858491", "ok 106d64e1f11cf51f 858505"),
    ("ok 249074bae78e9298 1486560", "ok 6a0952141d11c8d4 1486578"),
    ("ok 24bbf7bd88313f50 462259", "ok 8056ffbcd3e7b2ed 462260"),
    ("ok 24d1394ad991193d 1329288", "ok cc759e404cb833fe 1329291"),
    ("ok 252d74033a898307 457572", "ok ad3d61e73b3aed5a 457573"),
    ("ok 25629a04fe3ec626 411164", "ok ecc80284959f94bc 411170"),
    ("ok 26610d4ffad0180b 915118", "ok f80f421be936707f 915122"),
    ("ok 26d891005bf341cd 179959", "ok fb99571da41e77d2 179964"),
    ("ok 27bdf345b2b468ae 518174", "ok 3b0ff218a9009bc1 518175"),
    ("ok 28db2a3af7b0a4b4 516277", "ok 400bc0bd70cb9493 516290"),
    ("ok 29831d4d02353442 707273", "ok 9d9aea9a927dc804 707281"),
    ("ok 29fced5b5d2bc1a9 626304", "ok add38bfc54eb3d76 626307"),
    ("ok 2b70f8b206508287 334287", "ok c54942e75fa303ac 334288"),
    ("ok 2c5fd25244d37885 595504", "ok c339346e039142d8 595507"),
    ("ok 2cadd8e239ffcb8f 368084", "ok 87a261a18c7b28c8 368089"),
    ("ok 2d7e7eb27b159701 887659", "ok 0f47073423ab0add 887968"),
    ("ok 2d9d2ac0b1096ced 1119630", "ok 83fe9e529242048c 1119631"),
    ("ok 2e6a80c0da0387e6 516274", "ok dd70f1c662711f63 516287"),
    ("ok 2f76f0cc1c5481e4 670701", "ok cd0072d13500b10f 670704"),
    ("ok 2ffe23239a64189e 823062", "ok 59431100e8deec9d 823063"),
    ("ok 30084ab3fecd90ee 513374", "ok 87934bad197f5e0d 513375"),
    ("ok 310232b4467919e1 1096396", "ok 22f4f028eb3e5c2e 1096397"),
    ("ok 3138cf33b37a13e1 546585", "ok 04190ff11a81b12a 546590"),
    ("ok 320bc86d7669723f 369398", "ok a334412bdbdfafe1 369402"),
    ("ok 32c0c26c9ab795dd 1184139", "ok 8f45a6736e4c40f9 1184149"),
    ("ok 344759382adc2167 326375", "ok 09c09661bc548d89 326379"),
    ("ok 3467c6123c87fa95 1124181", "ok 34fccc729ff711e2 1124182"),
    ("ok 3502cf8f8fdbfd30 760000", "ok 28b9568faedd47bd 760327"),
    ("ok 35db4ea328de8437 513673", "ok 9248d8111b36a83d 513677"),
    ("ok 3682c7569d625ccc 459892", "ok 9e1931c93d2f79ed 459893"),
    ("ok 3769f3e8609cf36d 724082", "ok 84f481c5e5cf9091 724090"),
    ("ok 37d4d8fdef4c222e 2165536", "ok 1a47c71e76847f00 2165538"),
    ("ok 37f77e41df5c066b 457532", "ok 9a0636115d8922d6 457533"),
    ("ok 3808f017cced0145 447935", "ok 9851b716423cc8f9 447935"),
    ("ok 38665349e4021181 280938", "ok d43068ff35348f69 280942"),
    ("ok 38b7bad1e9ce9658 1298216", "ok 056954da7c59bc63 1298217"),
    ("ok 393457be63809694 536387", "ok d069b893ccb7727f 536388"),
    ("ok 3b0076a0c92be775 456733", "ok 240e52115a9a6f3f 456737"),
    ("ok 3d3352a53ac5afd3 319063", "ok b4960ebbb3fc491c 319068"),
    ("ok 3f34de4956cc3683 424042", "ok 021a0045420bac48 424043"),
    ("ok 3f824f69bae76b14 801613", "ok 56e31bfa799cc479 801616"),
    ("ok 409c47542b3ddcf0 660111", "ok 7a59fa8675fd6b5e 660121"),
    ("ok 41dc1d2fa25a00eb 1184081", "ok 9274b7d1ec34b1d7 1184091"),
    ("ok 41e4266c6281a000 409520", "ok f2ebb1ec56e12a9f 409523"),
    ("ok 424b27873f545cde 706656", "ok 3e2c0c40b856f40e 706658"),
    ("ok 4335cd269636b643 718805", "ok 34a72e39ff3fadf4 718806"),
    ("ok 43ad285be00c6cb1 447957", "ok 3372fabb558e6655 447957"),
    ("ok 44be9d8fb047540e 513962", "ok 69611888927b97fb 513963"),
    ("ok 45231ba5b541bf93 601787", "ok 446f0f329ddaf55a 601788"),
    ("ok 456500f10d7021c9 289133", "ok 0829a1407b1f82cc 289447"),
    ("ok 459eec27cdbdf769 915060", "ok f90958213247dc49 915064"),
    ("ok 479b4d987d0d4364 934535", "ok a08a646561454478 934863"),
    ("ok 486bf55f21ace13b 433112", "ok 112fb7ff11a8f686 433113"),
    ("ok 4abfeac66b4cb2f3 351724", "ok 9085e7c0daa3c41b 351728"),
    ("ok 4b2efaa497c94212 575782", "ok 26e180152c3b1b30 575786"),
    ("ok 4bf41aecb306a34a 462219", "ok 7e3be74def657cc7 462220"),
    ("ok 4c35e9b73ce4e2a0 232946", "ok 1cfe90f1901f670f 232947"),
    ("ok 4d21e6948c1d5e8f 424002", "ok 45a1b3b4c689e28c 424003"),
    ("ok 4e27d89c031a4773 294113", "ok 1b7aca9ed76e853c 294114"),
    ("ok 4ebd043e8236fce9 1119005", "ok 7f2d911a0a9e65c1 1119009"),
    ("ok 5006ab580a0895ed 294110", "ok 52c804d824aec5b0 294111"),
    ("ok 50761123b6729b2d 422145", "ok 29435b04c97b6c24 422146"),
    ("ok 5078650ea723a9a9 534468", "ok 34881c3cb3a4bca0 534471"),
    ("ok 518ee361034c1e5a 945648", "ok da2eacda226a210d 945669"),
    ("ok 53546efa301f90da 573259", "ok b14fc21717ddb9c7 573260"),
    ("ok 53aaf8e8484e6cc6 311959", "ok d1e1a1df33ea3e0f 312269"),
    ("ok 544a60f9786586d6 562506", "ok c7d127e6f8129bb4 562508"),
    ("ok 54f4df45c7a5247d 397794", "ok ba33d900524fc897 397800"),
    ("ok 55d261fc45ddf83d 514283", "ok fe58fee9c8cef2d7 514285"),
    ("ok 56116c968e8960e1 294188", "ok 3e10d69f9dc36e74 294189"),
    ("ok 5806cf083ee71ed4 1568294", "ok da5020daa208e68f 1568299"),
    ("ok 586b5fca70dd88ef 690321", "ok 30017a24a9725e18 690322"),
    ("ok 5be82ba7e3ce5b64 865308", "ok 3f575a10a26bfd43 865329"),
    ("ok 5cfaac4272ac8308 591437", "ok 5bea586470b27d9b 591438"),
    ("ok 5e2cf06bab24ab5a 771626", "ok f30247e7ba2a9394 771630"),
    ("ok 600ee700b54c3b04 779587", "ok ba2ee3b7b8c0aabd 779588"),
    ("ok 610e3c5c0ec9e9a9 321657", "ok 9abaf756e95e8368 321658"),
    ("ok 61f28ba241e2daa8 602203", "ok e9bcb563de37db44 602207"),
    ("ok 624e4a48dbb3542f 887699", "ok 25c8e4ef8066d173 888008"),
    ("ok 62ee01c9d205a217 513615", "ok 0f8b5269611d061d 513619"),
    ("ok 630de2947e0fc074 310935", "ok c9656b4639959f82 310939"),
    ("ok 63538276e7443603 626246", "ok 836af31b54f1a850 626249"),
    ("ok 66834d0c8214d98e 1359559", "ok 7010586c3322a72c 1359561"),
    ("ok 66af736521ffc631 1816732", "ok f26b656d3b0e5b26 1816735"),
    ("ok 683cdea1e6380304 954818", "ok 4c72c6d32e49f77b 954819"),
    ("ok 687404a94c388e34 365068", "ok 5897fea18aab1462 365072"),
    ("ok 6a5eeb99d217af3c 1809376", "ok 2d22dcc77341fa34 1809400"),
    ("ok 6a931c0cadea863d 962152", "ok 6cf7ec901a5619fa 962153"),
    ("ok 6ae4773aa5cdfbe7 1212774", "ok b408987f9af6e0ae 1212775"),
    ("ok 6ccf768dded634d9 912498", "ok 7bb859a1a61627af 912512"),
    ("ok 6cd9b032bcd7474d 690379", "ok e36befd4d453ee3e 690380"),
    ("ok 6d62a87406de568a 792708", "ok 132e9b2ad2f6986f 792709"),
    ("ok 6d880613fc00b6c5 293651", "ok 8dbfcd3cc21f43f2 293658"),
    ("ok 6e234cb24245cd34 573237", "ok 5fc9667d9f715951 573238"),
    ("ok 702e33d3d18a45d6 2215815", "ok 85cd34e7637de87a 2215847"),
    ("ok 72aa7d40dc54a7e2 592408", "ok f93e361b84ff168f 592411"),
    ("ok 73eae5626621bdd2 2324150", "ok e36b8b99002e5190 2324182"),
    ("ok 73ef786f21adc55e 566255", "ok 448ca3bd2fd372d1 566256"),
    ("ok 743dc2c52cd1947b 547619", "ok 847e79b3d8c495e4 547622"),
    ("ok 74eacc7991afe4a1 563243", "ok 1b11500e06702086 563244"),
    ("ok 76df5d169db1870c 612390", "ok b801bf0ddeb842dc 612390"),
    ("ok 76fd60bc5a3d2195 456711", "ok 6919a12ff431fadf 456715"),
    ("ok 7bf30892135f2588 1135478", "ok 0700f556dc964908 1135484"),
    ("ok 7d83d209b80aa5a1 1043363", "ok 8a5ddb160feaf00a 1043364"),
    ("ok 7e5e5a91d3534262 494506", "ok d49df30d54e79fd2 494510"),
    ("ok 7ea714fd0d64061d 293611", "ok 4fe51793dfbfecda 293618"),
    ("ok 81571d83158f3498 349775", "ok 066f4c395c030274 349779"),
    ("ok 8222e56f9c7dd7cd 1819533", "ok 3bac66196c53f7b2 1819566"),
    ("ok 822c9aabebfebdde 350025", "ok 5fd5696ebe837eec 350029"),
    ("ok 8442e19204ea29d0 1541427", "ok af46de3d5357c585 1541462"),
    ("ok 852af2c28d90a6a9 297801", "ok d60a9e135a38e664 297802"),
    ("ok 88a06a9c39fba58d 434465", "ok 7a9f20fcbe49e8b8 434466"),
    ("ok 88c74028fc1309c6 744034", "ok 401301f9d77b0662 744038"),
    ("ok 88e56949b840881c 352464", "ok 30f8607696f88fe3 352465"),
    ("ok 8bbddc4d059363fa 601194", "ok 71d01c0d30b561bf 601197"),
    ("ok 8c3c5cac14bd722d 705179", "ok 560f090cfd45ab93 705181"),
    ("ok 8d2058f27577bfc1 843653", "ok 30b00e125752e908 843654"),
    ("ok 909a13eb5f3f5bd5 310862", "ok dec81ba4acebd6b5 310866"),
    ("ok 944469d2fb3a582c 1755778", "ok 1c2c247b3678671c 1755794"),
    ("ok 94c9f2a47ddffac5 1366522", "ok d921509e92faaa89 1366528"),
    ("ok 95076b69856a7934 543546", "ok 532e887d458d5433 543547"),
    ("ok 95193a1f563e7d9d 1212922", "ok 5378215db5198460 1212923"),
    ("ok 95c3f3e2ca9dadb8 585826", "ok 5f23775b792582d7 585829"),
    ("ok 9724673e9fe7ebd4 601741", "ok a57348ecac729bed 601742"),
    ("ok 973558174ea93e73 1714254", "ok a32993422857cc07 1714270"),
    ("ok 977324a9229869ea 174601", "ok f86f14d43dba6be2 174605"),
    ("ok 97f25b703aa2483d 956210", "ok dbd36a7d30287602 956211"),
    ("ok 9898e7ac392470c7 514243", "ok 80f805d27256e261 514245"),
    ("ok 99d6d41514030089 310920", "ok eb2292d023f38059 310924"),
    ("ok 99dfe5f7e8f764a6 329793", "ok 621219643515f909 329794"),
    ("ok 9a7c6b6ff70d3bc1 1819530", "ok 08bf67fb0a7c6c00 1819563"),
    ("ok 9aaaa30ecc7a2dfd 294088", "ok db78e2259a8bb080 294089"),
    ("ok 9aba219b6cb2e919 719368", "ok 350ed42bbc2af9ac 719371"),
    ("ok 9b0550a9acedd835 332452", "ok 1a1609beff123e52 332457"),
    ("ok 9c2ebf4c4e2d9eb6 706598", "ok 11c4967a469b4386 706600"),
    ("ok 9e7c86b26459153e 409480", "ok 819c17974494d5bd 409483"),
    ("ok a0467e5c25c9117d 771682", "ok d12679510fb0ac54 771689"),
    ("ok a10b5b0ba3985c28 862297", "ok 86543d9ec7ae8db0 862299"),
    ("ok a1bd7bfa6a5a9dcc 588183", "ok 99d9143e18427e8b 588192"),
    ("ok a1c312d0a78ccae8 528136", "ok 105e5c0fa3ad3c43 528139"),
    ("ok a1d0adab496359b6 514002", "ok 88cbae5890d45bf3 514003"),
    ("ok a2942b6be4af811f 1054611", "ok 3b961a7e937ea7ef 1054613"),
    ("ok a613823d9c92e0e1 549698", "ok 12bf45fd130647c0 549699"),
    ("ok a6712153a5e8fd3d 289111", "ok 7c051f9df7f0e490 289425"),
    ("ok aac47ffd5cee42fc 614861", "ok 60ce193fe5c6d19f 614862"),
    ("ok ab2eec9681d0012f 809819", "ok a1c5ae7adbf6b836 809820"),
    ("ok acb960cf15d6b2c2 670759", "ok 56ee0b06da16efdd 670762"),
    ("ok acf2ea5ab3b585bb 785574", "ok 68626fe3b39ffe42 785575"),
    ("ok ad3650e28cdb1c68 602285", "ok a975580bf721a0f7 602286"),
    ("ok adb885bc5f0655ee 657041", "ok fcdf4192ef8c2b35 657050"),
    ("ok b019ab8a709889b6 612368", "ok 2cce55458b8d91a2 612368"),
    ("ok b10afbbb3be6f6dd 3842015", "ok cad1609fc2689760 3842114"),
    ("ok b2e67300777eb4fa 602279", "ok 1bb670f869bb6f12 602283"),
    ("ok b3f12e6983ac6cf9 530266", "ok 4ff45a2196dc7dd3 530268"),
    ("ok b588e60276cde9d6 350003", "ok 4c40bfeb3f23cb24 350007"),
    ("ok b7d21c7a2ff8835e 1568236", "ok b03b2b16536dbaf1 1568241"),
    ("ok b8f43e3b771bfc75 636349", "ok e29428519b14f9a0 636352"),
    ("ok b9ea9c1e09c1f0c1 1514020", "ok 297fcb9a3bf51bf9 1514038"),
    ("ok ba0d2c4c6cb1a6a4 2078884", "ok 8c35033a16608abb 2078889"),
    ("ok bab4049bbf3cddda 273401", "ok 5d12f0bbe7968a1d 273402"),
    ("ok bbafd00240a54316 421009", "ok 1a1b6063f2728575 421010"),
    ("ok bbcfa8af56eb5d8f 588122", "ok f7e4a789ad9bbadc 588125"),
    ("ok bc9b79be251c2351 2745647", "ok 53ab4761e27c9cd2 2745652"),
    ("ok bd48759f1cf044ad 1056861", "ok 59110e69578d02a2 1056862"),
    ("ok bf865750bddcbc66 473030", "ok 47ad5c7ea7738519 473031"),
    ("ok c26708c3295a23ed 615762", "ok e68ff6b27d04bbcc 615763"),
    ("ok c4c599c652817297 233306", "ok e93d408dd6e844a6 233311"),
    ("ok c6471b5b7f395278 1558361", "ok 0f421ac775c0ed83 1558366"),
    ("ok c7a7c1a7c37c500c 311987", "ok b8960381565cdd61 312297"),
    ("ok c89c3f789654d614 481030", "ok d8a0506b7bea536a 481034"),
    ("ok c8f31596cf6960a2 352442", "ok a67af0e81dd63eb5 352443"),
    ("ok ca95d76e42af353c 495798", "ok 02c7de537031eeda 495800"),
    ("ok caa38e6e613119eb 347631", "ok 5604c606ad814904 347632"),
    ("ok cbeaa8bbd931f286 913884", "ok 324591d32d230ae7 913885"),
    ("ok cc65cc94d75aea9d 675000", "ok a1e6895521b46d36 675001"),
    ("ok ccc8db35a8feaaf4 722876", "ok aa9d237aeb08b7b1 722881"),
    ("ok cd8be6a354681c40 280842", "ok 4bc83b0da6ef5b45 280843"),
    ("ok cfd42f03e7197950 1315471", "ok b6d512c52977f48f 1315474"),
    ("ok d0185944af5f3a6f 161308", "ok dfaf6b427a01cf4d 161312"),
    ("ok d0ef3a974daee4ee 772068", "ok 7dc5eb6e3c3be993 772069"),
    ("ok d2656aeb2494a55d 2720390", "ok 7642b5961e6fa32a 2720489"),
    ("ok d309650168fcc49e 592466", "ok 104cf9ff84b5f353 592469"),
    ("ok d3a2a527d38bdbce 439425", "ok 3d31b9fcdeaaf8c6 439433"),
    ("ok d52d0588a3a2adea 1220481", "ok 3bdd7382aa1a0f1c 1220483"),
    ("ok d68943c9163f9cc8 890946", "ok 0e72b4759e2dcf67 890949"),
    ("ok d70215a283b7b484 528096", "ok cf5f5cdb3dedccb7 528099"),
    ("ok d79c428352434026 462051", "ok 97ad9688ba6a5bd5 462064"),
    ("ok dda0f1a062dae6d4 248698", "ok ad009bce55386005 248699"),
    ("ok dddb8c907d3251c3 531952", "ok 8665a5a8dfa6f66d 531954"),
    ("ok de34fe338a217fc8 2165424", "ok 078b7ac376cd48f2 2165426"),
    ("ok dff7f2ee5a774fd8 462054", "ok c308fc655ced91e5 462067"),
    ("ok e1fcfacd787aa577 433152", "ok 567fd544cd786a9a 433153"),
    ("ok e29031047d3fb1ba 513630", "ok 50a1a39cf3fca672 513630"),
    ("ok e29d5bd13a63e520 543506", "ok 4e63c4b209b27a37 543507"),
    ("ok e2a50275bc4c13c8 771924", "ok 9d05a59a0193412e 771926"),
    ("ok e2a9ccc5385fcf14 349797", "ok 3d2c7a9c24553030 349801"),
    ("ok e2d609c544ef0952 448289", "ok 5d73a0bd293046a2 448289"),
    ("ok e57f532fb6eeb518 760112", "ok 9ec82acf4cd252c5 760439"),
    ("ok e692b1f01ad7f3d3 601747", "ok d75d032a6e35129a 601748"),
    ("ok e73bba881cca49bb 1119482", "ok 2f4d37c498ef5856 1119483"),
    ("ok e74e3d2dcb982295 2745589", "ok 06276683ed6f876e 2745594"),
    ("ok e7662a8626a56e82 858489", "ok 80eaa2bae2fb06d6 858503"),
    ("ok e832a39d5a47e699 653292", "ok 21f74aa801558b1b 653300"),
    ("ok e8c45d67e7117b52 722836", "ok c9b41207af411f97 722841"),
    ("ok e935b1d827c0e299 413143", "ok d43aa4024f3de891 413461"),
    ("ok e936eff5bc62c85a 1332419", "ok 3920774a052a349e 1332421"),
    ("ok e9482ea20469d6a1 421006", "ok 8225c32f4f3abe7c 421007"),
    ("ok e98b45e4fbb9f4c1 413121", "ok a085670b6f0988e9 413439"),
    ("ok e9a9a173e09133c6 574273", "ok 3be462b6cbf9a345 574276"),
    ("ok e9c6d008864c39b2 312984", "ok 7955034993305462 312988"),
    ("ok e9fda07f7a044ff9 2745592", "ok 3ff2b90995b0fbf8 2745597"),
    ("ok ebc223d04826c3b2 343137", "ok e52a7049540fc0cd 343138"),
    ("ok ebe2a2f98bccdadb 962004", "ok 90e545c364d01dd4 962005"),
    ("ok ecc29794d54563f3 307712", "ok e64e23538aace173 307716"),
    ("ok ed983fc760b2a670 890986", "ok d2325d11ea68fc8f 890989"),
    ("ok edceff1f5fc75f15 2745650", "ok dddfe441dd28be9c 2745655"),
    ("ok f06645b184fc93c8 439447", "ok 2818f047e7ce8f98 439455"),
    ("ok f12e0da68a8bd4b7 369492", "ok d135cc7bb39cbfd9 369496"),
    ("ok f276468ec907e34a 1689858", "ok 41623f30742073a4 1689862"),
    ("ok f2f21fc2d50f931d 841977", "ok 952e93efb2aa3ce4 841980"),
    ("ok f332ee5d0207af57 526721", "ok c0f5cc52cb50b7df 526721"),
    ("ok f483e049730fb6ab 719310", "ok 7cdd7f4f2c34be56 719313"),
    ("ok f4c0fcb7529db93a 495838", "ok ec5a60fde8871278 495840"),
    ("ok f4cb322a9529f345 519297", "ok 0f85ab04a7a0f5ee 519302"),
    ("ok f51b710160936076 329781", "ok a90277219072cb3d 329782"),
    ("ok f77b8d0921f9406d 477358", "ok 1a76666c93469ff3 477362"),
    ("ok f7f7bab4da6396c4 381485", "ok 1e6c9f5cd2b47e0f 381490"),
    ("ok f83f877002c64152 518214", "ok 1281b69ea0fe1a1d 518215"),
    ("ok f92410f52350d134 1857402", "ok 8e6b45357bcd55db 1857405"),
    ("ok fb6c29d6f3605df0 434468", "ok df4c1fffdc5de2bb 434469"),
    ("ok fc279b85683e716c 335058", "ok 6479377dfa7f0093 335059"),
    ("ok fc81ffc7431c6be7 445202", "ok 70618bb437e4ae3c 445205"),
    ("ok fcd6121ce8db050c 2078906", "ok b4d0f5a88fe42f33 2078911"),
    ("ok fdaf4aca2d750bc8 577833", "ok 535f7b72616f2c2f 577834"),
    ("ok fde8e95118c13d60 969637", "ok 14b0245856326687 969638"),
    ("ok fe175403623ea45d 531912", "ok 1e9f4c797141ab6f 531914"),
];

/// Every case of `dump` (`tools/plan/dump_portable.py`'s lines): each policy cell must equal the
/// oracle's. `root` gives a case's project root.
fn compare(dump: &str, root: &dyn Fn(&Value) -> PathBuf) {
    static WHERE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let hook = crate::thread_hook::thread_panic_hook(|info| {
        if let Some(at) = info.location() {
            *WHERE.lock().unwrap() = format!("{}:{}", at.file(), at.line());
        }
    });
    let verbose = std::env::var_os("PIETTO_PORTABLE_IDS").is_some();
    let (mut equal, mut total, mut cells, mut cells_equal) = (0, 0, 0, 0);
    let mut classes = std::collections::BTreeMap::<String, usize>::new();
    for line in dump.lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        total += 1;
        let mut expected: Vec<String> = list(field(&case, "expected")).iter().map(text).collect();
        let id = text(field(&case, "id"));
        if let Some((_, oracle, now)) = CHANGED.iter().find(|(changed, ..)| *changed == id)
            && expected == *oracle
        {
            expected = now.iter().map(|&cell| cell.to_owned()).collect();
        }
        for cell in &mut expected {
            let mut changed = INSPECTIONS.iter().chain(SHARED).chain(TYPED);
            if let Some((_, now)) = changed.find(|(before, _)| before == cell) {
                *cell = (*now).to_owned();
            }
        }
        let root = root(&case);
        let actual = match std::panic::catch_unwind(|| run(&case, root)) {
            Ok(actual) => actual,
            Err(_) => vec![format!("panic {}", WHERE.lock().unwrap())],
        };
        for (index, want) in expected.iter().enumerate() {
            cells += 1;
            let got = actual.get(index).cloned().unwrap_or_default();
            if verbose {
                eprintln!("CELL {id}[{index}] oracle {want} / rust {got}");
            }
            if *want == got {
                cells_equal += 1;
            } else {
                let key = format!("oracle {:.40} / rust {:.60}", want, got);
                *classes.entry(key).or_default() += 1;
                if verbose {
                    eprintln!("DIFF {id}[{index}] oracle {want} / rust {got}");
                }
            }
        }
        if actual == expected {
            equal += 1;
        }
    }
    drop(hook);
    eprintln!("portable: {equal}/{total} cases, {cells_equal}/{cells} policy cells equal");
    for (class, n) in &classes {
        eprintln!("  x{n}: {class}");
    }
    assert!(total > 0, "no cases");
    assert_eq!(cells_equal, cells, "portable policy cells differ");
}

/// The full dump with `PIETTO_PORTABLE`, else the in-tree sample `tests/vectors/portable.pack.zst`
/// (`stage2/prep/l5vecport/`: its `portable.jsonl` and the projects of its cases, unpacked under
/// `CARGO_TARGET_TMPDIR`).
#[test]
fn portable_matches_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    if let Ok(path) = std::env::var("PIETTO_PORTABLE") {
        let dump = std::fs::read_to_string(&path).expect("the dump");
        let corpus = std::env::var("PIETTO_PORTABLE_CORPUS").expect("PIETTO_PORTABLE_CORPUS");
        return compare(&dump, &|case| case_root(case, &corpus, &path));
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("portable-sample");
    let _ = std::fs::remove_dir_all(&dir);
    let files = vectors::pack_files("portable.pack.zst");
    // Paths another file of the pack already took in another letter case.
    let mut folded = Vec::new();
    for (name, body) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the project dir");
        if path.exists() {
            folded.push(path.clone());
        }
        std::fs::write(&path, body).expect("the project file");
    }
    // macOS's and Windows's default file systems fold letter case: a project holding two names
    // that differ only in it cannot be laid out there, so its cases run where names keep case.
    assert!(
        folded.is_empty() || cfg!(any(target_os = "macos", windows)),
        "{folded:?}"
    );
    let (corpus, dump) = (dir.to_str().expect("utf-8"), dir.join("portable.jsonl"));
    let root = |case: &Value| case_root(case, corpus, dump.to_str().expect("utf-8"));
    let laid: String = (files["portable.jsonl"].lines())
        .filter(|line| {
            let case = loads(&PyStr::from(*line), &mut Hooks::default()).expect("JSON");
            !folded.iter().any(|path| path.starts_with(root(&case)))
        })
        .map(|line| format!("{line}\n"))
        .collect();
    compare(&laid, &root);
}

/// The in-tree subset of the 0.2.3 dump (`tools/l2tests/pick_subsets.py`) and the projects of
/// 0.2.3's harness plan and IR tests (`l5harness/`, `tools/plan/dump_traced.py`), each case parsed
/// from its project tree under `fixtures/portable/`.
#[test]
fn portable_fixture_matches_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dump = crate::vectors::stored("portable.jsonl.zst");
    compare(&dump, &|case| {
        let id = text(field(case, "id"));
        let name = id.rsplit_once('#').expect("an owner suffix").0;
        fixtures.join("portable").join(name)
    });
}

/// An order item with an authored place of None is its own record; one without keeps the record
/// that it had.
#[test]
fn an_authored_place_of_none_is_in_the_plan_document() {
    use pietto_observe::_project::project_sql_plan_portable_schema::Data;
    use pietto_observe::_project::project_sql_plan_pure_boundary::{
        Status, evaluate_project_sql_plan_document,
    };

    let source = "shape Row:\n    id: Int\n    id_key = unique(id)\n    v: Int | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n        r = rank() window(order by v nulls first, id nulls last)\n    order by v desc nulls first, id\n";
    let roots = crate::forge::roots("portable_null_order", source);
    let built = roots.build(crate::forge::PRESERVE).expect("plan");
    let verification = (roots.verify(&built, crate::forge::PRESERVE)).expect("verification");
    let product = build_project_sql_plan_portable(&roots.ast, &verification, None, None, None)
        .expect("the document");
    let document = &product.document;
    assert_eq!(
        evaluate_project_sql_plan_document(document).status,
        Status::Ok
    );
    let mut places: Vec<(&str, Option<&str>)> = (document.records.iter())
        .filter_map(|record| {
            let kind = (record.kind.as_str()).filter(|kind| kind.ends_with("order_item"))?;
            let nulls = record
                .fields
                .iter()
                .find(|f| f.name.as_str() == Some("nulls"));
            let place = nulls.and_then(|field| match &field.value.data {
                Data::Text(text) => text.as_str(),
                _ => None,
            });
            ["order_item", "placed_order_item"]
                .contains(&kind)
                .then_some((kind, place))
        })
        .collect();
    places.sort_unstable();
    assert_eq!(
        places,
        [
            ("order_item", None),
            ("placed_order_item", Some("first")),
            ("placed_order_item", Some("first")),
            ("placed_order_item", Some("last")),
        ]
    );
}

//! One project written for PostgreSQL, DuckDB and SQLite, with only its source spellings and
//! contracts changed, relies on the same keys and columns on each route: `postgres_rows` proves
//! what `relied_premises` reads from the compiled request, and the local routes check the keys of
//! their `execution_facts` and the fields that those hold; no I/O.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_duckdb_emission;
use pietto_exec::_project::project_execution::{
    ExecutionLimits, PIN_CHECK, PostgresAccess, Verify,
};
use pietto_exec::_project::project_premise_verification::relied_premises;
use pietto_exec::_project::project_public_execution::prepare_attempt;
use pietto_execution::execution::_query::{Template, compile_query};
use pietto_execution::execution::_sqlite;
use pietto_execution::py::Value;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pyvalue::PyStr;

const SHAPES: &str = "shape Order:
    id: Int
    region: Text
    code: Text | None
    cid: Int
    amount: Int
    o_id = unique(id)
    o_id_region = unique(id, region)
    o_code = unique(code)

shape Customer:
    cid: Int
    name: Text
    tier: Int
    c_cid = unique(cid)
    c_tier_name = unique(tier, name)
";

/// (source, shape, fields (name, type, nullable)); the relation has the source's name.
type Source = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str, bool)],
);

const SOURCES: &[Source] = &[
    (
        "orders",
        "Order",
        &[
            ("id", "Int", false),
            ("region", "Text", false),
            ("code", "Text", true),
            ("cid", "Int", false),
            ("amount", "Int", false),
        ],
    ),
    (
        "customers",
        "Customer",
        &[
            ("cid", "Int", false),
            ("name", "Text", false),
            ("tier", "Int", false),
        ],
    ),
];

struct Target {
    family: &'static str,
    source: &'static str,
    release: &'static str,
    namespace: &'static str,
    scan: &'static str,
    int: &'static str,
    text: &'static str,
    encoding: &'static str,
    collation: &'static str,
    environment: &'static str,
}

const TARGETS: [Target; 3] = [
    Target {
        family: "postgres",
        source: "postgres.table",
        release: "18.6",
        namespace: "shop",
        scan: "relation_rows",
        int: "pg_int8",
        text: "pg_text",
        encoding: "UTF8",
        collation: "C",
        environment: r#","environment":[{"key":"client_encoding","scope":"statement","value":"UTF8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"},{"key":"identifier_case","scope":"statement","value":"quoted_exact"}]"#,
    },
    Target {
        family: "duckdb",
        source: "duckdb.arrow",
        release: "2.0.1",
        namespace: "arrow",
        scan: "arrow_registration",
        int: "arrow_int64",
        text: "arrow_string",
        encoding: "UTF8",
        collation: "C",
        environment: r#","environment":[{"key":"client_encoding","scope":"statement","value":"UTF8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"},{"key":"parameter_protocol","scope":"statement","value":"duckdb_prepared"}]"#,
    },
    Target {
        family: "sqlite",
        source: "sqlite.table",
        release: "3.53.2",
        namespace: "main",
        scan: "relation_rows",
        int: "sqlite_integer",
        text: "sqlite_text",
        encoding: "UTF-8",
        collation: "BINARY",
        environment: r#","environment":[{"key":"client_encoding","scope":"statement","value":"UTF-8"},{"key":"operator_environment","scope":"statement","value":"builtin_only"},{"key":"parameter_protocol","scope":"statement","value":"sqlite_prepared"}]"#,
    },
];

fn supported() -> Vec<CompiledValue> {
    let mut values: Vec<CompiledValue> = VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    values.push(CompiledValue::str(&"5c".repeat(32)));
    values
}

impl Target {
    fn representation(&self, ty: &str, nullable: bool) -> String {
        let body = if ty == "Int" {
            format!(
                r#""storage":{{"kind":"{}"}},"domain":{{"kind":"int_range","min":"-9223372036854775808","max":"9223372036854775807"}}"#,
                self.int
            )
        } else {
            format!(
                r#""storage":{{"kind":"{}"}},"domain":{{"kind":"text","max_characters":64,"encoding":"{}","collation":"{}","padding":"NO PAD"}}"#,
                self.text, self.encoding, self.collation
            )
        };
        format!(r#"{{{body},"nullable":{nullable}}}"#)
    }

    /// The project whose `result` query is `query`, compiled for this target.
    fn compiled(&self, case: &str, query: &str) -> Template {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("relied_premises")
            .join(case)
            .join(self.family);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let toml = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";
        std::fs::write(dir.join("pietto.toml"), toml).expect("toml");
        let mut main = SHAPES.to_owned();
        let mut contracts = Vec::new();
        for (source, shape, fields) in SOURCES {
            let _ = writeln!(
                main,
                "source {source}: {shape} = {}(\"{source}\")",
                self.source
            );
            let fields: Vec<String> = (fields.iter().enumerate())
                .map(|(i, (name, ty, nullable))| {
                    let representation = self.representation(ty, *nullable);
                    format!(
                        r#"{{"ordinal":{i},"name":"{name}","column":"{name}","representation":{representation}}}"#
                    )
                })
                .collect();
            contracts.push(format!(
                r#"{{"selector":{{"module":"main.pietto","kind":"source","name":"{source}"}},"relation":{{"namespace":"{}","name":"{source}"}},"scan":"{}","fields":[{}],"premises":[{{"key":"row_domain_matches","scope":"source","value":true}},{{"key":"read_only_object","scope":"source","value":true}}]}}"#,
                self.namespace,
                self.scan,
                fields.join(",")
            ));
        }
        std::fs::write(
            dir.join("main.pietto"),
            format!("{main}\nquery result:\n{query}"),
        )
        .expect("main");
        let contract = format!(
            r#"{{"format":"pietto.emission-contract.v1","target":{{"family":"{}","release":"{}"}},"sources":[{}]{}}}"#,
            self.family,
            self.release,
            contracts.join(","),
            self.environment
        );
        std::fs::write(dir.join("contract.json"), contract).expect("contract");
        let s = |v: &str| Value::Str(PyStr::from(v));
        compile_query(
            &s(dir.to_str().expect("UTF-8")),
            &s("main.pietto"),
            &s("query"),
            &s("result"),
            &s(self.family),
            &s("contract.json"),
            &s("preserve"),
            &supported(),
        )
        .unwrap_or_else(|_| panic!("{case} compiles for {}", self.family))
        ._template
        .clone()
    }
}

/// What a route checks of each relation: `name: columns | (key columns) ...`, each list in the
/// order of the declarations.
type Checked = Vec<(String, Vec<String>, Vec<Vec<String>>)>;

fn checked(template: &Template) -> Checked {
    match template {
        Template::Live(template) => {
            let _ = PIN_CHECK.set(|_, _, _| Ok(()));
            let access = Arc::new(PostgresAccess {
                host: "127.0.0.1".to_owned(),
                port: 5432,
                database: "shop".to_owned(),
                user: "reader".to_owned(),
                password: "unused".to_owned(),
                sslmode: "disable".to_owned(),
                ca_file: None,
            });
            let owner = prepare_attempt(
                template,
                access,
                "postgres_rows",
                vec!["shop".to_owned(), "pg_catalog".to_owned()],
                Verify::Catalog,
                Arc::new(ExecutionLimits::default()),
                "stable",
                None,
                None,
                &supported(),
            )
            .unwrap_or_else(|_| panic!("a request owner"));
            (relied_premises(&owner.request.artifact)
                .expect("premises")
                .into_iter())
            .map(|relation| {
                let keys = (relation.keys.into_iter())
                    .map(|key| key.into_iter().map(|field| field.column).collect())
                    .collect();
                (relation.name, relation.non_null, keys)
            })
            .collect()
        }
        Template::DuckDB(template, ast) => {
            let facts = project_duckdb_emission::execution_facts(ast, template).expect("facts");
            (facts.sources.iter())
                .map(|source| {
                    let column = |number: &i64| {
                        let field = source.fields.iter().find(|f| f.number == *number);
                        field.expect("a held field").column.clone()
                    };
                    let columns = (source.fields.iter().filter(|f| !f.nullable))
                        .map(|f| f.column.clone())
                        .collect();
                    let keys = (source.unique.iter())
                        .map(|key| key.iter().map(column).collect())
                        .collect();
                    (source.key.clone(), columns, keys)
                })
                .collect()
        }
        Template::SQLite(_) => {
            let facts = _sqlite::execution_facts(template).expect("facts");
            (facts.sources.iter())
                .map(|source| {
                    let columns = (source.fields.iter().filter(|f| !f.nullable))
                        .map(|f| f.column.clone())
                        .collect();
                    let keys = (source.keys.iter())
                        .map(|key| {
                            key.iter()
                                .map(|i| source.fields[*i].column.clone())
                                .collect()
                        })
                        .collect();
                    (source.name.clone(), columns, keys)
                })
                .collect()
        }
    }
}

const MODELS: &str = "
model orders:
    customer = customers on orders.cid == customer.cid
    order_count = count()

model customers:
    customer_count = count()
";

/// One relation of [`Checked`].
type Relation = (
    &'static str,
    &'static [&'static str],
    &'static [&'static [&'static str]],
);

#[test]
fn each_route_checks_the_same_keys_and_columns_of_one_statement() {
    let join = "    from orders\n    inner join customers on orders.cid == customers.cid\n";
    let named = "    from orders\n    inner join customers on orders.amount == customers.tier and orders.region == customers.name\n";
    let cases: [(&str, String, &[Relation]); 12] = [
        // The key proves that the JOIN repeats no order.
        (
            "aggregated_join",
            format!("{join}    group by orders.region\n    select:\n        r = orders.region\n        n = max(orders.amount)\n        t = count(orders.id)\n"),
            &[
                ("orders", &["id", "region", "cid", "amount"], &[]),
                ("customers", &["cid"], &[&["cid"]]),
            ],
        ),
        (
            "two_column_key",
            format!("{named}    select n = count(orders.id)\n"),
            &[
                ("orders", &["id", "region", "amount"], &[]),
                ("customers", &["name", "tier"], &[&["tier", "name"]]),
            ],
        ),
        // `count()` counts the joined rows themselves.
        (
            "counted_rows",
            format!("{join}    select n = count()\n"),
            &[("orders", &["cid"], &[]), ("customers", &["cid"], &[])],
        ),
        (
            "joined_rows",
            format!("{join}    select:\n        id = orders.id\n        c = orders.code\n"),
            &[("orders", &["id", "cid"], &[]), ("customers", &["cid"], &[])],
        ),
        // Without a JOIN: the key decides which row is the last one.
        (
            "ordered_value",
            "    from orders\n    group by region\n    select:\n        region\n        latest = last(amount, order by id)\n".to_owned(),
            &[("orders", &["id", "region", "amount"], &[&["id"]])],
        ),
        // The key decides which rows the limit keeps among those of one amount.
        (
            "limited_rows",
            "    from largest\n    select region\n\ntable largest:\n    from orders\n    select region\n    order by amount desc, id\n    limit 2\n".to_owned(),
            &[("orders", &["id", "region", "amount"], &[&["id"]])],
        ),
        // A row before another one: both keys make the order of the joined rows total.
        (
            "ordered_window",
            format!("{join}    select:\n        id = orders.id\n        p = lag(orders.amount) window(order by orders.id)\n"),
            &[
                ("orders", &["id", "cid", "amount"], &[&["id"]]),
                ("customers", &["cid"], &[&["cid"]]),
            ],
        ),
        // A lower definition relies on its keys, whatever reads it.
        (
            "lower_definition",
            "    from totals\n    where t > 1\n    select:\n        region\n\ntable totals:\n    from orders\n    inner join customers on orders.cid == customers.cid\n    group by orders.region\n    select:\n        region = orders.region\n        t = count(orders.amount)\n".to_owned(),
            &[
                ("orders", &["region", "cid", "amount"], &[]),
                ("customers", &["cid"], &[&["cid"]]),
            ],
        ),
        // The same query over a path relies on the key that proves the path: a customer is one row.
        (
            "path_of_a_model",
            format!("    from orders\n    group by customer.name\n    select:\n        name = customer.name\n        order_count\n{MODELS}"),
            &[
                ("orders", &["cid"], &[]),
                ("customers", &["cid", "name"], &[&["cid"]]),
            ],
        ),
        // The plan of the second measure finds each customer again by its key.
        (
            "plan_of_two_measures",
            format!("    from orders\n    group by region\n    select:\n        region\n        order_count\n        customer.customer_count\n{MODELS}"),
            &[
                ("orders", &["region", "cid"], &[]),
                ("customers", &["cid"], &[&["cid"]]),
            ],
        ),
        (
            "subtotals_of_two_measures",
            format!("    from orders\n    group by rollup(region)\n    select:\n        region\n        order_count\n        customer.customer_count\n{MODELS}"),
            &[
                ("orders", &["region", "cid"], &[]),
                ("customers", &["cid"], &[&["cid"]]),
            ],
        ),
        (
            "one_table",
            "    from orders\n    group by region\n    select:\n        region\n        t = max(amount)\n".to_owned(),
            &[("orders", &["region", "amount"], &[])],
        ),
    ];
    for (case, query, want) in cases {
        let want: Checked = (want.iter())
            .map(|(name, columns, keys)| {
                let owned = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
                let keys = keys.iter().map(|key| owned(key)).collect();
                ((*name).to_owned(), owned(columns), keys)
            })
            .collect();
        for target in &TARGETS {
            let got = checked(&target.compiled(case, &query));
            assert_eq!(got, want, "{case} on {}", target.family);
        }
    }
}

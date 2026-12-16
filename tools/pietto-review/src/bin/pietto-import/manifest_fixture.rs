//! Small synthetic dbt manifest shared by parser and binary tests.
//! The checksum covers whitespace-normalized SQL, as in dbt-core 1.12.8.
use serde_json::{Value, json};

pub(super) const ID: &str = "model.trial.report";
pub(super) const UP: &str = "source.trial.shop.lines";
pub(super) const REL: &str = r#""warehouse"."app"."lines""#;

pub(super) fn sample() -> Value {
    json!({
        "metadata": {
            "dbt_schema_version": "https://schemas.getdbt.com/dbt/manifest/v12.json",
            "dbt_version": "1.12.8", "adapter_type":"postgres", "project_name":"trial",
            "quoting":{"database":true,"schema":true,"identifier":true}
        },
        "nodes": { (ID):{
            "unique_id":ID,"resource_type":"model","package_name":"trial","name":"report",
            "path":"report.sql","original_file_path":"models/report.sql","language":"sql",
            "database":"warehouse","schema":"reports","alias":"report",
            "relation_name":r#""warehouse"."reports"."report""#,
            "config":{"materialized":"view","enabled":true,"pre-hook":[],"post-hook":[],
                "grants":{},"contract":{"enforced":false}},
            "checksum":{"name":"sha256","checksum":"b49578a981e90c6c35d6fa607fb83dc477ffc48a2d3ac87fab3c49b7708fff68"},
            "contract":{"enforced":false},"constraints":[],
            "references":[], "extra_ctes":[],"extra_ctes_injected":true,
            "sources":[["shop","lines"]],"refs":[],"metrics":[],"functions":[],
            "depends_on":{"macros":[],"nodes":[UP]},
            "raw_code":"SELECT  order_id\nFROM {{ source('shop', \"lines\") }}",
            "compiled":true,"compiled_code":format!("SELECT  order_id\nFROM {REL}")
        }},
        "sources":{ (UP):{
            "resource_type":"source","unique_id":UP,"package_name":"trial",
            "name":"lines","source_name":"shop","identifier":"lines",
            "database":"warehouse","schema":"app","relation_name":REL,"config":{"enabled":true}
        }},
        "parent_map":{(ID):[UP],(UP):[]}, "child_map":{(ID):[],(UP):[ID]},
        "disabled":{}, "macros":{}
    })
}

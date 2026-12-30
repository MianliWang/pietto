//! The catalog describes the public adapter result, including recoverable
//! tool errors. It never opens a project to discover a schema.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use serde_json::{Value, json};

pub(super) fn tool(
    name: &str,
    title: &str,
    description: &str,
    input: Value,
    details: bool,
) -> Value {
    json!({
        "name":name, "title":title, "description":description,
        "inputSchema":input, "outputSchema":output(name, details),
        "annotations":{"readOnlyHint":true,"openWorldHint":false}
    })
}

fn output(name: &str, details: bool) -> Value {
    let ok = if matches!(name, "check" | "describe" | "lineage") {
        "CHECKED"
    } else {
        "VERIFIED"
    };
    let count = json!({"type":"integer","minimum":0});
    let position = json!({"type":"integer","minimum":1});
    let messages = json!({"type":"array","items":{"$ref":"#/$defs/message"}});
    let unavailable = json!({"type":"object","properties":{"limitation":{"const":"unknown"}},
        "required":["limitation"],"additionalProperties":false});
    let mut fields = json!({
        "status":{"enum":[ok,"BLOCKED","INPUT_REJECTED","UNKNOWN","INVALID_ARGUMENTS","RATE_LIMITED"]},
        "execution":unavailable, "result_reading":unavailable,
        "argument":{"enum":["arguments","dimensions","measures","where","having","order_by","limit","after"]},
        "hint":{"type":"string"},"retry_after_seconds":{"type":"integer","minimum":1,"maximum":60},
        "exit":{"enum":[0,1,2]}, "truncated":{"type":"boolean"},
        "diagnostic_count":count,"diagnostics":messages,"blocker_count":count,"blockers":messages,
        "cli_error_count":count,"cli_errors":{"type":"array","items":{"type":"object",
            "properties":{"kind":{"type":["string","null"]}},"required":["kind"],"additionalProperties":false}}
    });
    let mut completed = vec![
        "exit",
        "diagnostic_count",
        "diagnostics",
        "blocker_count",
        "blockers",
        "cli_error_count",
        "truncated",
    ];
    if name == "capabilities" {
        fields["check"] = json!({"type":"object","properties":{"ok":{"type":["boolean","null"]}},
            "required":["ok"],"additionalProperties":false});
        fields["sql_emission"] = json!({"type":"object","properties":{
            "status":{"enum":["VERIFIED","BLOCKED","INPUT_REJECTED"]},
            "limitation":{"enum":[null,"unsupported","unknown"]}},
            "required":["status","limitation"],"additionalProperties":false});
        completed.extend(["check", "sql_emission"]);
    }
    let mut success = Vec::new();
    if matches!(name, "describe" | "compile_request") {
        fields["model"] = json!({"type":"string"});
        fields["dimensions"] = json!({"type":"array","uniqueItems":true,"items":{"type":"string"}});
        success.extend(["model", "dimensions", "measures"]);
        if name == "describe" {
            fields["measures"] =
                json!({"type":"array","uniqueItems":true,"minItems":1,"items":{"type":"string"}});
            fields["columns"] = columns();
            success.push("columns");
        } else {
            fields["measures"] = measures();
            if details {
                fields["sql"] = json!({"type":"string","minLength":1});
                success.push("sql");
            }
        }
    } else if name == "lineage" {
        fields["argument"] = json!({"enum":["arguments","output"]});
        fields["lineage"] = lineage();
        success.push("lineage");
    } else if details {
        fields["document"] = json!({"type":"object"});
        completed.push("document");
    }
    success.extend(&completed);
    json!({
        "type":"object","properties":fields,"additionalProperties":false,
        "required":["status","execution","result_reading"],
        "oneOf":[
            {"properties":{"status":{"const":ok},"exit":{"const":0}},"required":success},
            {"properties":{"status":{"enum":["BLOCKED","INPUT_REJECTED"]},"exit":{"enum":[1,2]}},"required":completed},
            {"properties":{"status":{"const":"INVALID_ARGUMENTS"}},"required":["argument","hint"]},
            {"properties":{"status":{"const":"RATE_LIMITED"}},"required":["retry_after_seconds"]},
            {"properties":{"status":{"const":"UNKNOWN"}}}
        ],
        "$defs":{
            "location":{"type":"object","properties":{
                "line":position,"column":position,"end_line":position,"end_column":position
            },"additionalProperties":false},
            "message":{"type":"object","properties":{
                "code":{"type":["string","null"]},"location":{"$ref":"#/$defs/location"},
                "severity":{"enum":["info","warning","error"]},"detail":{"type":"string"},
                "related_locations":{"type":"array","items":{"$ref":"#/$defs/location"}}
            },"required":["code","location"],"additionalProperties":false}
        }
    })
}

fn lineage() -> Value {
    let text = json!({"type":"string"});
    let nullable = json!({"type":["string","null"]});
    let leaf = json!({"type":"object","properties":{
        "module":text,"source":text,"field":text,
        "package":{"type":["object","null"],"properties":{
            "namespace":text,"name":text,"version":text
        },"required":["namespace","name","version"],"additionalProperties":false}
    },"required":["module","source","field","package"],"additionalProperties":false});
    let rows = json!({"type":"array","items":{
        "type":"object","properties":{"role":text,"join_kind":text,"leaf":leaf},
        "required":["role","leaf"],"additionalProperties":false
    }});
    let values = json!({"type":"array","items":{
        "type":"object","properties":{
            "transform":text,"function":nullable,"leaf":{"anyOf":[leaf,{"type":"null"}]}
        },"required":["transform","function","leaf"],"additionalProperties":false
    }});
    json!({"type":"object","properties":{
        "outputs":{"type":"array","minItems":1,"items":{
            "type":"object","properties":{
                "position":{"type":"integer","minimum":0},"name":nullable,"values":values,"rows":rows
            },"required":["position","name","values","rows"],"additionalProperties":false
        }},
        "rows":rows,"direct_unknown_reads":{"type":"array","items":text}
    },"required":["outputs","rows","direct_unknown_reads"],"additionalProperties":false})
}

fn columns() -> Value {
    json!({"type":"array","minItems":1,"items":{
        "type":"object","properties":{
            "label":{"type":"string"},"nullable":{"enum":[true,false,"unknown"]},
            "logical_type":{"type":"object","properties":{
                "kind":{"const":"builtin"},"name":{"type":"string"},
                "parameters":{"type":["object","null"],"properties":{
                    "precision":{"type":"integer","minimum":1,"maximum":65},
                    "scale":{"type":"integer","minimum":0,"maximum":65}
                },"required":["precision","scale"],"additionalProperties":false}
            },"required":["kind","name","parameters"],"additionalProperties":false}
        },"required":["label","nullable","logical_type"],"additionalProperties":false
    }})
}

fn measures() -> Value {
    let keys = json!({"type":"array","items":{"type":"string"},"uniqueItems":true});
    let components = json!({"type":"array","minItems":1,"items":{
        "type":"object","properties":{
            "contribution":{"type":"integer","minimum":0},
            "role":{"enum":["value","numerator","denominator","input"]},
            "aggregate":{"enum":["sum","count","other"]},
            "scope":{"enum":["group","global_total"]},"overlap_keys":keys
        },"required":["contribution","role","aggregate","scope","overlap_keys"],"additionalProperties":false
    }});
    json!({"type":"object","properties":{
        "outputs":{"type":"array","minItems":1,"items":{
            "type":"object","properties":{
                "output":{"type":"string"},"scope":{"enum":["group","global_total","unknown"]},
                "additive":{"type":"boolean"},"overlap_keys":keys
            },"required":["output","scope","additive","overlap_keys"],"additionalProperties":false
        }},
        "rollups":{"type":"array","minItems":1,"items":{
            "type":"object","properties":{
                "output":{"type":"string"},"rollup":{"enum":["sum","recompute"]},
                "reason":{"enum":["disjoint","overlap","ratio","global_total","aggregate","expression","precision"]},
                "components":components
            },"required":["output","rollup","reason","components"],"additionalProperties":false
        }}
    },"required":["outputs","rollups"],"additionalProperties":false})
}

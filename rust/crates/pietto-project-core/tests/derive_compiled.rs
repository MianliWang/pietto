//! Differential test of `project_completed_semantics.derive_compiled_semantics` against the
//! oracle dump `tools/oracle-dumps/dump_derive_compiled.py` over the golden payloads: the outcome
//! and the logical half of every fact (address, value type, value, operator, operands, origin,
//! decimal parameters, introduction, nulling, nested, whether a realization exists) and the
//! retained rows. The port is a stub: emission's physical answers are dummies (the oracle derived
//! every payload), JOIN rejections come from the dump, and payloads with a window are skipped
//! (their result type is plan's). Feature-gated, so a port change elsewhere never breaks the
//! workspace build:
//!
//!     cargo test -p pietto-project-core --features oracle-derive --test derive_compiled
//!     PIETTO_DERIVE_FACTS=<facts.jsonl> cargo test -p pietto-project-core \
//!         --features oracle-derive --test derive_compiled -- --ignored
//!
//! The stub impl below is generated from the trait (`tmp/pcore5-w/gen_stub.py` in the lane
//! history; regenerate or edit by hand when the trait changes).
#![cfg(feature = "oracle-derive")]
#![allow(unused_variables, clippy::too_many_arguments, clippy::type_complexity)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, Record, Records, SchemaError, Value, content_pin, decode, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::project_completed_semantics::{
    _Compiled, _CompiledRecords, CompiledCompletedSemanticResult, CompiledScalarFact,
    derive_compiled_semantics, verify_compiled_semantics,
};
use pietto_project_core::ports::{
    Cell, CompletionPort, DescriptionCheck, PyValue, Realization, RealizationDict, RowResolved,
    WindowStatic,
};
use pietto_project_core::py::BoolOrStr;
use pietto_semantic::semantic::model::EffectiveNullability;
use pyvalue::PyStr;
use pyvalue::json::{DumpsOptions, Key, Value as Json};

struct Check;
impl DescriptionCheck for Check {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        Ok(())
    }
}

/// `project_sql_emission_aggregation.SPELLING`.
const SPELLING: &[(&str, &str)] = &[
    ("count", "COUNT"),
    ("count_distinct", "COUNT"),
    ("sum", "SUM"),
    ("avg", "AVG"),
    ("min", "MIN"),
    ("max", "MAX"),
    ("string_agg", "string_agg"),
    ("stddev", "VAR_SAMP"),
    ("variance", "VAR_SAMP"),
    ("pvariance", "VAR_POP"),
    ("pstdev", "VAR_POP"),
    ("median", "PERCENTILE_CONT"),
    ("quantile", "PERCENTILE_CONT"),
    ("filtered_count", "COUNT"),
    ("filtered_sum", "SUM"),
    ("count_distinct_tuple", "COUNT"),
    ("group_any", "COUNT"),
    ("group_all", "COUNT"),
    ("first", "ARRAY_AGG"),
    ("last", "ARRAY_AGG"),
];

fn dummy() -> Arc<Realization> {
    Arc::new(Realization::new(
        "x",
        RealizationDict::new(),
        BoolOrStr::Bool(false),
        RealizationDict::new(),
        None,
    ))
}

fn text(value: &str) -> Json {
    Json::Str(PyStr::from(value))
}

fn object(items: Vec<(&str, Json)>) -> Json {
    Json::Object(
        items
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// A realization dict of str values.
fn kinds(items: &[(&str, &str)]) -> RealizationDict {
    items
        .iter()
        .map(|(key, value)| ((*key).to_owned(), text(value)))
        .collect()
}

/// A `literal_representation` dict.
fn described() -> Json {
    object(vec![
        ("storage", object(vec![("kind", text("x"))])),
        ("nullable", Json::Bool(false)),
        ("domain", object(vec![("kind", text("x"))])),
    ])
}

/// Emission answers for the derive route; JOIN rejections from the oracle dump.
struct Stub {
    rejections: HashMap<Address, HashSet<(Address, Address)>>,
}

impl CompletionPort for Stub {
    fn mysql_compiled_spread_cell(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        Option<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        Ok(None)
    }
    fn ranked_records(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
        only: Option<&pietto_project_base::_project::project_compiled_schema::Address>,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        Option<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        Ok(None)
    }
    fn resolved_argument_problem(
        &self,
        function: &str,
        direct_reference: bool,
        realization: Option<&Realization>,
        family: &str,
        mysql_sum: bool,
        cell: bool,
        ranked: bool,
        mysql_s03: bool,
        paired: bool,
    ) -> Option<(String, String)> {
        None
    }
    fn resolved_filtered_problem(
        &self,
        function: &str,
        inputs: &[(String, Option<Arc<Realization>>)],
        family: &str,
        paired: bool,
        mysql_s03: bool,
        mysql_sum: bool,
    ) -> Option<(String, String)> {
        None
    }
    fn result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Realization>,
        retained: &(String, BoolOrStr),
        window: bool,
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        (Some(dummy()), None)
    }
    fn signature_arity(&self, function: &str, count: i64) -> bool {
        true
    }
    fn string_agg_argument_problem(&self, argument: &Realization) -> Option<(String, String)> {
        None
    }
    fn compiled_joined_sited(
        &self,
        records: &_CompiledRecords,
        executable: &HashSet<Address>,
    ) -> _Compiled<bool> {
        Ok(false)
    }
    fn compiled_sited_problem(
        &self,
        records: &_CompiledRecords,
        executable: &HashSet<Address>,
    ) -> _Compiled<Option<String>> {
        Ok(None)
    }
    fn resolved_port_realization(
        &self,
        tag: &str,
        nullable: &BoolOrStr,
        carrier: Option<&Realization>,
        outer: bool,
        proved: bool,
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        (Some(dummy()), None)
    }
    fn compiled_form(&self, records: &Records) -> Option<usize> {
        None
    }
    fn literal_representation(
        &self,
        tag: &str,
        result: &PyValue,
        family: &str,
    ) -> _Compiled<pyvalue::json::Value> {
        Ok(described())
    }
    fn parameter_valid(
        &self,
        tag: &str,
        value: &PyValue,
        family: &str,
        decimal: Option<(i64, i64)>,
    ) -> bool {
        true
    }
    fn same_value(&self, left: &PyValue, right: &PyValue) -> _Compiled<bool> {
        // Exact type and value (a float by its bits), as the verifier needs.
        Ok(dumps(&python_value(left)) == dumps(&python_value(right)))
    }
    fn value_valid(&self, tag: &str, value: &PyValue, family: &str) -> bool {
        true
    }
    fn _bool(&self, family: &str, nullable: &BoolOrStr) -> Arc<Realization> {
        Arc::new(Realization::new(
            "Bool",
            kinds(&[("kind", "pg_bool")]),
            nullable.clone(),
            kinds(&[("kind", "bool01")]),
            None,
        ))
    }
    fn _checked_int(
        &self,
        storage: Option<&RealizationDict>,
        low: i64,
        high: i64,
        nullable: BoolOrStr,
    ) -> Option<Arc<Realization>> {
        Some(Arc::new(Realization::new(
            "Int",
            storage.cloned().unwrap_or_default(),
            nullable,
            kinds(&[
                ("kind", "int_range"),
                ("min", &low.to_string()),
                ("max", &high.to_string()),
            ]),
            Some((low, high)),
        )))
    }
    fn _decimal_parameters(
        &self,
        family: &str,
        value: &std::sync::Arc<Realization>,
    ) -> Option<(i64, i64)> {
        Some((1, 0))
    }
    fn _unary_int(
        &self,
        family: &str,
        inner: &Arc<Realization>,
        low: i128,
        high: i128,
        nullable: &BoolOrStr,
        mysql_checked: bool,
    ) -> Option<Arc<Realization>> {
        Some(dummy())
    }
    fn float_carrier(
        &self,
        realization: &Realization,
        family: Option<&str>,
        distribution: bool,
    ) -> bool {
        false
    }
    fn float_sign(
        &self,
        family: &str,
        inner: &Arc<Realization>,
        nullable: &BoolOrStr,
        mysql_float: bool,
    ) -> Option<Arc<Realization>> {
        Some(dummy())
    }
    fn mysql_compiled_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<(
        BTreeSet<Address>,
        BTreeSet<Address>,
        BTreeSet<Address>,
        BTreeSet<Address>,
        BTreeSet<Address>,
    )> {
        Ok(Default::default())
    }
    fn mysql_compiled_float_join_statement(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        std::collections::BTreeSet<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        Ok(BTreeSet::new())
    }
    fn mysql_compiled_float_statement(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        std::collections::BTreeSet<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        Ok(BTreeSet::new())
    }
    fn mysql_compiled_scalar_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<indexmap::IndexMap<Address, Cell>> {
        Ok(indexmap::IndexMap::new())
    }
    fn mysql_compiled_typed_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<bool> {
        Ok(true)
    }
    fn mysql_float_cell_carrier(&self, representation: &str) -> Option<Cell> {
        None
    }
    fn mysql_float_cell_items(&self, cell: &Cell) -> Vec<Cell> {
        Vec::new()
    }
    fn mysql_float_key_carrier(&self, tag: &str, representation: &str) -> Option<String> {
        None
    }
    fn mysql_s03_compiled(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<BTreeSet<Address>> {
        Ok(BTreeSet::new())
    }
    fn nullsafe_join_fields(
        &self,
        family: &str,
        structure: &str,
        carrier: &str,
    ) -> Vec<pyvalue::json::Value> {
        Vec::new()
    }
    fn parameter_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: bool,
        bound: bool,
        value: &PyValue,
        decimal: Option<(i64, i64)>,
    ) -> _Compiled<Arc<Realization>> {
        Ok(dummy())
    }
    fn proven_int_bounds(&self, realization: &std::sync::Arc<Realization>) -> Option<(i64, i64)> {
        Some((0, 0))
    }
    fn resolved_between_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_binary_realization(
        &self,
        family: &str,
        operator: &str,
        tag: &str,
        nullable: &BoolOrStr,
        left: &Arc<Realization>,
        right: &Arc<Realization>,
        direct_decimal_sources: bool,
        decimal_operand_origins: Option<&[Option<String>]>,
        float_values: Option<&(f64, f64)>,
        mysql_checked: bool,
        mysql_remainder: bool,
        mysql_division: bool,
        mysql_float: bool,
        paired: bool,
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_cast_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        value: &Realization,
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_comparison_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        left: &Realization,
        right: &Realization,
        operator: Option<&str>,
        rows_both_sides: bool,
        float_cell: Option<&Cell>,
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_conditional_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_like_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        left: &Realization,
        right: &Realization,
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_membership_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
        row_option_pair: bool,
    ) -> RowResolved {
        Ok(dummy())
    }
    fn resolved_scalar_call_realization(
        &self,
        family: &str,
        callable: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
        static_values: Option<&[Option<(String, PyValue)>]>,
        rows_both_sides: bool,
        float_cell: Option<&Cell>,
        cell: Option<&Cell>,
        mysql_checked: bool,
    ) -> RowResolved {
        Ok(dummy())
    }
    fn scalar_read_realization(
        &self,
        read: &std::sync::Arc<Realization>,
    ) -> std::sync::Arc<Realization> {
        Arc::new(Realization::new(
            &read.tag,
            read.storage.clone(),
            BoolOrStr::Bool(true),
            read.domain.clone(),
            read.proven_int_range,
        ))
    }
    fn source_realization(
        &self,
        realization: &std::sync::Arc<Realization>,
    ) -> Option<std::sync::Arc<Realization>> {
        Some(Arc::clone(realization))
    }
    fn resolved_column_realization(
        &self,
        kind: pietto_ast::ast_nodes::SetOperationKind,
        quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
        expected_nullability: &BoolOrStr,
        inputs: &[Option<Arc<Realization>>],
        equivalence_reasons: &[Option<
            pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceReason,
        >],
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        (Some(dummy()), None)
    }
    fn count_lower(&self) -> &'static [(&'static str, i64)] {
        &[("offset", 0), ("bucket", 1), ("position", 1)]
    }
    fn count_upper(&self) -> &'static [(&'static str, i64)] {
        &[("postgres", (1 << 31) - 1), ("mysql", i64::MAX)]
    }
    fn count_storage(&self) -> &'static [(&'static str, &'static str)] {
        &[("postgres", "pg_int4"), ("mysql", "my_signed_int")]
    }
    fn _aggregate_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Realization>,
        retained: &(String, BoolOrStr),
        window: bool,
    ) -> Result<Arc<Realization>, &'static str> {
        // `result_realization`'s dummy, so the verifier sees what derive built.
        Ok(dummy())
    }
    fn _window_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
        retained: &(String, BoolOrStr),
    ) -> Result<Arc<Realization>, &'static str> {
        unreachable!("_window_result_realization: windows are skipped")
    }
    fn resolved_row_realization(
        &self,
        family: &str,
        kind: &str,
        operator: &str,
        tag: &str,
        nullable: &BoolOrStr,
        operands: &[Option<Arc<Realization>>],
        direct_decimal_sources: bool,
        decimal_operand_origins: Option<&[Option<String>]>,
        float_values: Option<&[f64]>,
        rows_both_sides: Option<bool>,
        float_cell: Option<&Cell>,
        mysql_checked: bool,
        mysql_remainder: bool,
        mysql_division: bool,
        mysql_float: bool,
        paired: bool,
    ) -> Result<Arc<Realization>, &'static str> {
        // What the stub's derive-route answers give for the same operation.
        Ok(match (kind, tag, operands) {
            ("null_test", _, _) => self._bool(family, nullable),
            ("unary", "Decimal", [Some(inner)]) => Arc::new(Realization::new(
                "Decimal",
                inner.storage.clone(),
                nullable.clone(),
                inner.domain.clone(),
                None,
            )),
            _ => dummy(),
        })
    }
    fn resolved_set_column_realization(
        &self,
        kind: pietto_ast::ast_nodes::SetOperationKind,
        quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
        expected_nullability: &BoolOrStr,
        reads: &[&Realization],
        equivalence_reasons: &[Option<
            pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceReason,
        >],
    ) -> Result<Arc<Realization>, &'static str> {
        Ok(dummy())
    }
    fn resolved_window_value_result(
        &self,
        family: &str,
        carrier: &Realization,
        origin: &str,
        default: Option<&str>,
        retained: &(String, BoolOrStr),
    ) -> Result<Arc<Realization>, &'static str> {
        unreachable!("resolved_window_value_result: windows are skipped")
    }
    fn _text_literal(&self, value: &str, family: &str) -> Option<String> {
        Some(value.to_owned())
    }
    fn aggregate_argument_problem(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
    ) -> Option<(String, String)> {
        None
    }
    fn count_realization(
        &self,
        family: &str,
        role: &str,
        bound: bool,
        value: Option<i64>,
    ) -> Option<Arc<Realization>> {
        Some(dummy())
    }
    fn resolved_arguments(
        &self,
        function: &str,
        arguments: &Value,
        records: &_CompiledRecords,
        family: &str,
    ) -> _Compiled<Vec<(String, WindowStatic)>> {
        unreachable!("resolved_arguments: not on the derive route")
    }
    fn resolved_value_result(
        &self,
        family: &str,
        carrier: &Realization,
        origin: &str,
        default: Option<&str>,
        retained: &(String, BoolOrStr),
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        unreachable!("resolved_value_result: not on the derive route")
    }
    fn project_sql_emission_windows_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
        retained: &(String, BoolOrStr),
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        unreachable!("project_sql_emission_windows_result_realization: not on the derive route")
    }
    fn filtered_functions(&self) -> &'static [&'static str] {
        &["filtered_count", "filtered_sum", "group_any", "group_all"]
    }
    fn mysql_float_cell_table(&self, kind: &str) -> Option<Vec<Cell>> {
        None
    }
    fn mysql_float_cell_key_widths(&self) -> &'static [i64] {
        &[]
    }
    fn mysql_float_key_cell(&self, cell: &Cell) -> bool {
        false
    }
    fn nullsafe_join_structure(&self, signature: &Cell) -> Option<String> {
        None
    }
    fn nullsafe_join_carriers(&self, family: &str) -> Vec<String> {
        Vec::new()
    }
    fn nullsafe_join_cell(&self, cell: &Cell) -> bool {
        false
    }
    fn compiled_join_rejections(
        &self,
        records: &_CompiledRecords,
        join: &Record,
    ) -> _Compiled<HashSet<(Address, Address)>> {
        Ok(self
            .rejections
            .get(&join.address)
            .cloned()
            .unwrap_or_default())
    }
    fn resolved_result_type(
        &self,
        function: &str,
        value_type: Option<&pietto_semantic::semantic::model::ValueType>,
        arguments: &[(String, WindowStatic)],
    ) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>> {
        unreachable!("resolved_result_type: not on the derive route")
    }
    fn aggregate_spelling(&self) -> &'static [(&'static str, &'static str)] {
        SPELLING
    }
    fn physical(&self, family: &str, tag: &str) -> Option<&'static str> {
        Some("x")
    }
    fn nullability(
        &self,
        nullability: pietto_semantic::semantic::model::EffectiveNullability,
    ) -> BoolOrStr {
        BoolOrStr::Bool(nullability != EffectiveNullability::NonNull)
    }
    fn signed64(&self) -> (i64, i64) {
        (i64::MIN, i64::MAX)
    }
    fn window_aggregate_functions(&self) -> &'static [&'static str] {
        &["sum", "count", "avg", "min", "max"]
    }
    fn window_binding_default(&self) -> &'static str {
        "binding"
    }
    fn window_count_roles(&self) -> &'static [&'static str] {
        &["offset", "bucket", "position"]
    }
}

fn int(value: i64) -> Json {
    Json::Int(pyvalue::PyInt::from(value))
}

fn address_json(address: &Address) -> Json {
    Json::Array(vec![text(&address.kind), int(address.position)])
}

fn address_of(value: &Json) -> Address {
    match value {
        Json::Array(items) => match &items[..] {
            [Json::Str(kind), Json::Int(position)] => Address::new(
                kind.as_str().expect("kind"),
                position.decimal_unlimited().parse().expect("position"),
            ),
            _ => panic!("not an address: {value:?}"),
        },
        _ => panic!("not an address: {value:?}"),
    }
}

fn item<'a>(value: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(name, _)| *name == Key::Str(PyStr::from(key)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn python_value(value: &PyValue) -> Json {
    match value {
        PyValue::None => Json::Array(vec![text("NoneType"), Json::Null]),
        PyValue::Bool(flag) => Json::Array(vec![text("bool"), Json::Bool(*flag)]),
        PyValue::Int(number) => Json::Array(vec![text("int"), Json::Int(number.clone())]),
        PyValue::Str(value) => Json::Array(vec![text("str"), Json::Str(value.clone())]),
        PyValue::Float(number) => {
            Json::Array(vec![text("float"), text(&pyvalue::float::hex(*number))])
        }
        other => Json::Array(vec![text("other"), text(&format!("{other:?}"))]),
    }
}

fn fact_json(fact: &CompiledScalarFact) -> Json {
    let addresses =
        |items: &[Arc<Address>]| Json::Array(items.iter().map(|a| address_json(a)).collect());
    let value_type = &fact.value_type;
    object(vec![
        ("address", address_json(&fact.address)),
        (
            "type",
            Json::Array(vec![
                text(&value_type.resolved_type.name),
                text(value_type.resolved_type.kind.value()),
                text(value_type.nullability.value()),
                text(value_type.kind.value()),
            ]),
        ),
        ("value", python_value(&fact.value)),
        (
            "operator",
            match &fact.operator {
                None => Json::Null,
                Some((role, token)) => Json::Array(vec![text(role), text(token)]),
            },
        ),
        ("operands", addresses(&fact.operands)),
        ("origin", text(&fact.origin)),
        (
            "parameters",
            match fact.parameters {
                None => Json::Null,
                Some((precision, scale)) => Json::Array(vec![int(precision), int(scale)]),
            },
        ),
        (
            "introduction",
            fact.introduction
                .as_deref()
                .map_or(Json::Null, address_json),
        ),
        ("nulling", addresses(&fact.nulling)),
        ("nested", Json::Bool(fact.nested.is_some())),
        ("realized", Json::Bool(fact.realization.is_some())),
    ])
}

fn dumps(value: &Json) -> String {
    let options = DumpsOptions {
        sort_keys: true,
        ..DumpsOptions::default()
    };
    pyvalue::json::dumps(value, &options)
        .expect("dumps")
        .as_str()
        .expect("str")
        .to_owned()
}

/// One dump line: Some(first difference) when Rust disagrees; None when equal or skipped.
fn compare(line: &str) -> Option<String> {
    let case = pyvalue::json_read::loads(
        &PyStr::from(line),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("json line");
    let Json::Str(raw) = item(&case, "raw") else {
        panic!("raw")
    };
    let raw = raw.as_str().expect("raw").to_owned();
    if raw.contains("\"window_value\"") {
        return None;
    }
    let description = Arc::new(decode(raw.as_bytes()).expect("decodes"));
    let pin = content_pin(&encode(&description).expect("encodes")).expect("pins");
    let root = CompiledProjectInput::new(
        Arc::clone(&description),
        pin,
        description.producer.clone(),
        description.compatibility.clone(),
        Arc::new(Check),
    )
    .expect("loads");
    let mut rejections = HashMap::new();
    let Json::Array(joins) = item(&case, "rejections") else {
        panic!("rejections")
    };
    for join in joins {
        let Json::Array(pair) = join else { panic!() };
        let Json::Array(rejected) = &pair[1] else {
            panic!()
        };
        let set: HashSet<(Address, Address)> = rejected
            .iter()
            .map(|pair| match pair {
                Json::Array(items) => (address_of(&items[0]), address_of(&items[1])),
                _ => panic!(),
            })
            .collect();
        rejections.insert(address_of(&pair[0]), set);
    }
    let values: Vec<PyValue> = root
        .records
        .values()
        .filter(|record| record.address.kind == "slot")
        .map(|slot| {
            let literal = root
                .records
                .get(slot.get("literal").unwrap().address().unwrap())
                .unwrap();
            match literal.get("value").unwrap() {
                Value::Scalar(scalar) => {
                    use pietto_project_base::_project::project_compiled_schema::ScalarValue as S;
                    match &scalar.value {
                        S::Bool(flag) => PyValue::Bool(*flag),
                        S::Int(number) => PyValue::Int(pyvalue::PyInt::from(*number)),
                        S::Float(number) => PyValue::Float(*number),
                        S::Str(value) => PyValue::Str(PyStr::from(value.as_str())),
                    }
                }
                _ => panic!("slot literal"),
            }
        })
        .collect();
    let stub = Stub { rejections };
    let derived = derive_compiled_semantics(&stub, &root, &values, None);
    let Json::Str(outcome) = item(&case, "outcome") else {
        panic!("outcome")
    };
    let outcome = outcome.as_str().expect("outcome");
    let result = match (outcome, derived) {
        ("ok", Ok(result)) => result,
        // A JOIN `on` `same_value` reads emission's null-safe and Float cell tables, which the
        // stub does not hold: its physical refusal is the stub's, not a difference.
        ("ok", Err(_)) if raw.contains("\"same_value\"") => return Some(LIMITED.to_owned()),
        (expected, Err(error)) => return Some(format!("{expected} vs Err({error:?})")),
        (expected, Ok(_)) => return Some(format!("{expected} vs ok")),
    };
    let ours = Json::Array(result.facts.iter().map(|fact| fact_json(fact)).collect());
    let theirs = item(&case, "facts");
    if dumps(&ours) != dumps(theirs) {
        let (Json::Array(ours), Json::Array(theirs)) = (&ours, theirs) else {
            unreachable!()
        };
        if ours.len() != theirs.len() {
            return Some(format!("{} facts vs {}", ours.len(), theirs.len()));
        }
        let (mine, oracle) = ours
            .iter()
            .zip(theirs)
            .find(|(a, b)| dumps(a) != dumps(b))
            .expect("a differing fact");
        return Some(format!(
            "fact\n  rust   {}\n  oracle {}",
            dumps(mine),
            dumps(oracle)
        ));
    }
    let retained = Json::Array(
        result
            .retention
            .iter()
            .map(|(address, _)| address_json(address))
            .collect(),
    );
    if dumps(&retained) != dumps(item(&case, "retention")) {
        return Some("retention".to_owned());
    }
    // The independent verifier accepts what derive built (the oracle's verdict on its own facts)
    // and refuses a planted logical and a planted physical difference.
    let Json::Str(verdict) = item(&case, "verify") else {
        panic!("verify")
    };
    match (
        verdict.as_str().expect("verify"),
        verify_compiled_semantics(&stub, &result),
    ) {
        ("ok", Ok(())) => {}
        (expected, outcome) => return Some(format!("verify: {expected} vs {outcome:?}")),
    }
    let last = result.facts.len() - 1;
    let planted = mutant(&result, last, |fact| fact.origin = "planted".to_owned());
    let refused = verify_compiled_semantics(&stub, &planted);
    if !format!("{refused:?}").contains("COMPILED_SEMANTIC_DERIVATION") {
        return Some(format!("logical mutant: {refused:?}"));
    }
    if let Some(position) = result
        .facts
        .iter()
        .position(|fact| fact.realization.is_some())
    {
        let planted = mutant(&result, position, |fact| {
            let mut realization = (**fact.realization.as_ref().unwrap()).clone();
            realization.tag.push('!');
            fact.realization = Some(Arc::new(realization));
        });
        let refused = verify_compiled_semantics(&stub, &planted);
        if !format!("{refused:?}").contains("COMPILED_SEMANTIC_REALIZATION") {
            return Some(format!("physical mutant: {refused:?}"));
        }
    }
    None
}

/// `result` with fact `position` rebuilt and changed by `change`.
fn mutant(
    result: &Arc<CompiledCompletedSemanticResult>,
    position: usize,
    change: impl FnOnce(&mut CompiledScalarFact),
) -> Arc<CompiledCompletedSemanticResult> {
    let fact = &result.facts[position];
    let mut changed = CompiledScalarFact {
        root: Arc::clone(&fact.root),
        address: Arc::clone(&fact.address),
        value_type: Arc::clone(&fact.value_type),
        value: fact.value.clone(),
        operator: fact.operator.clone(),
        operands: fact.operands.clone(),
        realization: fact.realization.clone(),
        origin: fact.origin.clone(),
        parameters: fact.parameters,
        introduction: fact.introduction.clone(),
        nulling: fact.nulling.clone(),
        nested: fact.nested.clone(),
    };
    change(&mut changed);
    let mut facts = result.facts.clone();
    facts[position] = Arc::new(changed);
    Arc::new(CompiledCompletedSemanticResult {
        root: Arc::clone(&result.root),
        values: result.values.clone(),
        declarations: result.declarations.clone(),
        facts,
        retention: result.retention.clone(),
        single_match_requests: result.single_match_requests.clone(),
        parameters: result.parameters.clone(),
    })
}

/// `compare`'s answer for a payload whose physical half the stub cannot answer.
const LIMITED: &str = "stub-limited";

fn run(text: &str) -> (usize, usize, Vec<String>) {
    let (mut compared, mut skipped, mut failures) = (0, 0, Vec::new());
    for (number, line) in text.lines().enumerate() {
        if line.contains("\\\"window_value\\\"") {
            skipped += 1;
            continue;
        }
        match compare(line) {
            Some(limited) if limited == LIMITED => skipped += 1,
            Some(difference) => failures.push(format!("line {}: {difference}", number + 1)),
            None => compared += 1,
        }
    }
    (compared, skipped, failures)
}

#[test]
fn derive_matches_the_oracle_sample() {
    let (compared, _, failures) = run(include_str!("fixtures/derive_compiled.jsonl"));
    assert!(compared > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs PIETTO_DERIVE_FACTS (tools/oracle-dumps/dump_derive_compiled.py)"]
fn derive_matches_the_oracle_dump() {
    let path = std::env::var("PIETTO_DERIVE_FACTS").expect("PIETTO_DERIVE_FACTS");
    let text = std::fs::read_to_string(path).expect("facts");
    let (compared, skipped, failures) = run(&text);
    eprintln!(
        "equal {compared}, skipped (windows, stub-limited) {skipped}, differ {}",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{}",
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

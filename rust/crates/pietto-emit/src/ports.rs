//! Port traits defined in `pietto-emit` (crate-dag section 4): a lower crate calls an upper one through a trait the upper crate implements; the composition root passes the implementation in the per-call context (no globals).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Records, SchemaError, Value,
};
use pietto_project_core::_project::project_completed_semantics::{
    _Compiled, _CompiledRecords, CompiledScalarFact,
};
use pietto_project_core::ports::{
    Cell, PyValue, Realization, RealizationDict, RowResolved, WindowStatic,
};
use pietto_project_core::py::BoolOrStr;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// Port `CompiledEmissionCheck`: implemented in `pietto-compiled`.
pub trait CompiledEmissionCheck: Send + Sync {
    /// `pietto._project.project_compiled_verification.verify_compiled_emission` (called from `project_sql_emission_verification:1151`)
    /// `Err` is the `CompiledError` category or the exception class.
    fn verify_compiled_emission(
        &self,
        artifact: &std::sync::Arc<
            crate::_project::project_sql_emission::CompiledEmissionArtifactBase,
        >,
        request: &std::sync::Arc<
            crate::_project::project_sql_emission_contract::CompiledPreparedEmission,
        >,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError>;
}

/// `(WindowArgument(0, "value", argument),)`, or `()` without an argument. Python passes the
/// fact itself as the argument's read, and the window laws read only its `.realization`; the
/// stand-in column's terminal is a placeholder no law reads.
fn fact_arguments(
    argument: Option<&Arc<CompiledScalarFact>>,
) -> Vec<Arc<crate::_project::project_sql_emission_windows::WindowArgument>> {
    argument
        .map(|fact| {
            let terminal = crate::_project::project_sql_emission_rows::PlanRef::Compiled(Arc::new(
                pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference {
                    scope: pietto_project_core::py::Object,
                    kind: "fact".to_owned(),
                    position: 0,
                },
            ));
            let read = crate::_project::project_sql_emission_rows::StageColumn {
                position: 0,
                name: String::new(),
                terminal,
                realization: fact.realization.clone(),
                field: None,
                source_port: None,
                literal: None,
                scope: None,
                aggregate: None,
                window: None,
            };
            Arc::new(
                crate::_project::project_sql_emission_windows::WindowArgument {
                    position: 0,
                    role: "value".to_owned(),
                    read: Some(Arc::new(read)),
                    literal: None,
                    parameter: None,
                },
            )
        })
        .into_iter()
        .collect()
}

/// Implements `pietto_project_core::ports::CompletionPort`.
pub struct CompletionPortImpl;
impl pietto_project_core::ports::CompletionPort for CompletionPortImpl {
    fn mysql_compiled_spread_cell(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        Option<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        crate::_project::project_sql_emission_aggregation::mysql_compiled_spread_cell(
            records, entry,
        )
    }
    fn ranked_records(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
        only: Option<&pietto_project_base::_project::project_compiled_schema::Address>,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        Option<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        crate::_project::project_sql_emission_aggregation::ranked_records(records, entry, only)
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
        crate::_project::project_sql_emission_aggregation::resolved_argument_problem(
            function,
            direct_reference,
            realization,
            family,
            mysql_sum,
            cell,
            ranked,
            mysql_s03,
            paired,
        )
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
        crate::_project::project_sql_emission_aggregation::resolved_filtered_problem(
            function, inputs, family, paired, mysql_s03, mysql_sum,
        )
    }
    fn result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Realization>,
        retained: &(String, BoolOrStr),
        window: bool,
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        crate::_project::project_sql_emission_aggregation::result_realization(
            family, function, argument, retained, window,
        )
    }
    fn signature_arity(&self, function: &str, count: i64) -> bool {
        crate::_project::project_sql_emission_aggregation::signature_arity(function, count)
    }
    fn string_agg_argument_problem(&self, argument: &Realization) -> Option<(String, String)> {
        crate::_project::project_sql_emission_aggregation::string_agg_argument_problem(argument)
    }
    fn compiled_joined_sited(
        &self,
        records: &_CompiledRecords,
        executable: &HashSet<Address>,
    ) -> _Compiled<bool> {
        crate::_project::project_sql_emission_joins::compiled_joined_sited(records, executable)
    }
    fn compiled_sited_problem(
        &self,
        records: &_CompiledRecords,
        executable: &HashSet<Address>,
    ) -> _Compiled<Option<String>> {
        crate::_project::project_sql_emission_joins::compiled_sited_problem(records, executable)
    }
    fn resolved_port_realization(
        &self,
        tag: &str,
        nullable: &BoolOrStr,
        carrier: Option<&Realization>,
        outer: bool,
        proved: bool,
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        // shortcut: no carrier (Python's AttributeError on `None.tag`) reads as no realization;
        // an executable port's input is executable, so it has one.
        let Some(carrier) = carrier else {
            return (None, None);
        };
        match crate::_project::project_sql_emission_joins::resolved_port_realization(
            tag, nullable, carrier, outer, proved,
        ) {
            Ok(realized) => (Some(realized), None),
            Err((code, detail)) => (None, Some((code.to_owned(), detail.to_owned()))),
        }
    }
    fn compiled_form(&self, records: &Records) -> Option<usize> {
        crate::_project::project_sql_emission_paired::compiled_form(records)
    }
    fn literal_representation(
        &self,
        tag: &str,
        result: &PyValue,
        family: &str,
    ) -> _Compiled<pyvalue::json::Value> {
        pietto_plan::_project::project_sql_emission_parameters::literal_representation(
            tag, result, family,
        )
        .map_err(|raised| SchemaError::Python(raised.class))
    }
    fn parameter_valid(
        &self,
        tag: &str,
        value: &PyValue,
        family: &str,
        decimal: Option<(i64, i64)>,
    ) -> bool {
        pietto_plan::_project::project_sql_emission_parameters::parameter_valid(
            tag, value, family, decimal,
        )
    }
    fn same_value(&self, left: &PyValue, right: &PyValue) -> _Compiled<bool> {
        pietto_plan::_project::project_sql_emission_parameters::same_value(left, right)
            .map_err(|raised| SchemaError::Python(raised.class))
    }
    fn value_valid(&self, tag: &str, value: &PyValue, family: &str) -> bool {
        pietto_plan::_project::project_sql_emission_parameters::value_valid(tag, value, family)
    }
    fn _bool(&self, family: &str, nullable: &BoolOrStr) -> Arc<Realization> {
        crate::_project::project_sql_emission_rows::_bool(family, nullable)
    }
    fn _checked_int(
        &self,
        storage: Option<&RealizationDict>,
        low: i64,
        high: i64,
        nullable: BoolOrStr,
    ) -> Option<Arc<Realization>> {
        crate::_project::project_sql_emission_rows::_checked_int(storage, low, high, nullable)
    }
    fn _decimal_parameters(
        &self,
        family: &str,
        value: &std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    ) -> Option<(i64, i64)> {
        crate::_project::project_sql_emission_rows::_decimal_parameters(family, value)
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
        crate::_project::project_sql_emission_rows::_unary_int(
            family,
            inner,
            low,
            high,
            nullable,
            mysql_checked,
        )
    }
    fn float_carrier(
        &self,
        realization: &pietto_project_core::ports::Realization,
        family: Option<&str>,
        distribution: bool,
    ) -> bool {
        crate::_project::project_sql_emission_rows::float_carrier(realization, family, distribution)
    }
    fn float_sign(
        &self,
        family: &str,
        inner: &Arc<Realization>,
        nullable: &BoolOrStr,
        mysql_float: bool,
    ) -> Option<Arc<Realization>> {
        crate::_project::project_sql_emission_rows::float_sign(family, inner, nullable, mysql_float)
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
        crate::_project::project_sql_emission_rows::mysql_compiled_cells(records, entry)
    }
    fn mysql_compiled_float_join_statement(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        std::collections::BTreeSet<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        crate::_project::project_sql_emission_rows::mysql_compiled_float_join_statement(
            records, entry,
        )
    }
    fn mysql_compiled_float_statement(
        &self,
        records: &pietto_project_core::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> pietto_project_core::_project::project_completed_semantics::_Compiled<
        std::collections::BTreeSet<pietto_project_base::_project::project_compiled_schema::Address>,
    > {
        crate::_project::project_sql_emission_rows::mysql_compiled_float_statement(records, entry)
    }
    fn mysql_compiled_scalar_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<indexmap::IndexMap<Address, Cell>> {
        crate::_project::project_sql_emission_rows::mysql_compiled_scalar_cells(records, entry)
    }
    fn mysql_compiled_typed_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<bool> {
        crate::_project::project_sql_emission_rows::mysql_compiled_typed_cells(records, entry)
    }
    fn mysql_float_cell_carrier(
        &self,
        representation: &str,
    ) -> Option<pietto_project_core::ports::Cell> {
        crate::_project::project_sql_emission_rows::mysql_float_cell_carrier(representation).map(
            |carrier| match carrier {
                crate::py::StrOrInt::Str(text) => pietto_project_core::ports::Cell::Str(text),
                crate::py::StrOrInt::Int(width) => pietto_project_core::ports::Cell::Int(width),
            },
        )
    }
    fn mysql_float_cell_items(
        &self,
        cell: &pietto_project_core::ports::Cell,
    ) -> Vec<pietto_project_core::ports::Cell> {
        crate::_project::project_sql_emission_rows::mysql_float_cell_items(cell)
            .iter()
            .map(|carrier| pietto_project_core::ports::Cell::s(carrier))
            .collect()
    }
    fn mysql_float_key_carrier(&self, tag: &str, representation: &str) -> Option<String> {
        crate::_project::project_sql_emission_rows::mysql_float_key_carrier(tag, representation)
            .map(str::to_owned)
    }
    fn mysql_s03_compiled(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<BTreeSet<Address>> {
        crate::_project::project_sql_emission_rows::mysql_s03_compiled(records, entry)
    }
    fn nullsafe_join_fields(
        &self,
        family: &str,
        structure: &str,
        carrier: &str,
    ) -> Vec<pyvalue::json::Value> {
        crate::_project::project_sql_emission_rows::nullsafe_join_fields(family, structure, carrier)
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
        crate::_project::project_sql_emission_rows::parameter_realization(
            family, tag, nullable, bound, value, decimal,
        )
        .map_err(|raised| SchemaError::Python(raised.class))
    }
    fn proven_int_bounds(
        &self,
        realization: &std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    ) -> Option<(i64, i64)> {
        crate::_project::project_sql_emission_rows::proven_int_bounds(realization)
    }
    fn resolved_between_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
    ) -> RowResolved {
        crate::_project::project_sql_emission_rows::resolved_between_realization(
            family, tag, nullable, values,
        )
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
        crate::_project::project_sql_emission_rows::resolved_binary_realization(
            family,
            operator,
            tag,
            nullable,
            left,
            right,
            direct_decimal_sources,
            decimal_operand_origins,
            float_values,
            mysql_checked,
            mysql_remainder,
            mysql_division,
            mysql_float,
            paired,
        )
    }
    fn resolved_cast_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        value: &Realization,
    ) -> RowResolved {
        crate::_project::project_sql_emission_rows::resolved_cast_realization(
            family, tag, nullable, value,
        )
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
        crate::_project::project_sql_emission_rows::resolved_comparison_realization(
            family,
            tag,
            nullable,
            left,
            right,
            operator,
            rows_both_sides,
            float_cell,
        )
    }
    fn resolved_conditional_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
    ) -> RowResolved {
        crate::_project::project_sql_emission_rows::resolved_conditional_realization(
            family, tag, nullable, values,
        )
    }
    fn resolved_like_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        left: &Realization,
        right: &Realization,
    ) -> RowResolved {
        crate::_project::project_sql_emission_rows::resolved_like_realization(
            family, tag, nullable, left, right,
        )
    }
    fn resolved_membership_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
        row_option_pair: bool,
    ) -> RowResolved {
        crate::_project::project_sql_emission_rows::resolved_membership_realization(
            family,
            tag,
            nullable,
            values,
            row_option_pair,
        )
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
        let symbol = pietto_ir::ir::model::SymbolId {
            namespace: pietto_ir::ir::model::SymbolNamespace::Callable,
            name: callable.to_owned(),
        };
        crate::_project::project_sql_emission_rows::resolved_scalar_call_realization(
            family,
            &symbol,
            tag,
            nullable,
            values,
            static_values,
            rows_both_sides,
            float_cell,
            cell,
            mysql_checked,
        )
    }
    fn scalar_read_realization(
        &self,
        read: &std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    ) -> std::sync::Arc<crate::_project::project_sql_emission_rows::Realization> {
        crate::_project::project_sql_emission_rows::scalar_read_realization(read)
    }
    fn source_realization(
        &self,
        realization: &std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    ) -> Option<std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>> {
        crate::_project::project_sql_emission_rows::source_realization(realization)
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
        // shortcut: an operand without a realization (Python's AttributeError) reads as no
        // realization; an executable set column's operands are executable, so each has one.
        let Some(inputs) = inputs
            .iter()
            .map(|item| item.as_deref())
            .collect::<Option<Vec<&Realization>>>()
        else {
            return (None, None);
        };
        match crate::_project::project_sql_emission_sets::resolved_column_realization(
            kind,
            quantifier,
            expected_nullability,
            &inputs,
            equivalence_reasons,
        ) {
            Ok(realized) => (Some(realized), None),
            Err((code, detail)) => (None, Some((code.to_owned(), detail.to_owned()))),
        }
    }
    fn count_lower(&self) -> &'static [(&'static str, i64)] {
        crate::_project::project_sql_emission_verification::_COUNT_LOWER
    }
    fn count_upper(&self) -> &'static [(&'static str, i64)] {
        crate::_project::project_sql_emission_verification::_COUNT_UPPER
    }
    fn count_storage(&self) -> &'static [(&'static str, &'static str)] {
        crate::_project::project_sql_emission_verification::_COUNT_STORAGE
    }
    fn _aggregate_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Realization>,
        retained: &(String, BoolOrStr),
        window: bool,
    ) -> Result<Arc<Realization>, &'static str> {
        crate::_project::project_sql_emission_verification::_aggregate_result_realization(
            family, function, argument, retained, window,
        )
        .map(Arc::new)
    }
    fn _window_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
        retained: &(String, BoolOrStr),
    ) -> Result<Arc<Realization>, &'static str> {
        crate::_project::project_sql_emission_verification::_window_result_realization(
            family,
            function,
            &fact_arguments(argument),
            retained,
        )
        .map(Arc::new)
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
        float_cell: Option<&pietto_project_core::ports::Cell>,
        mysql_checked: bool,
        mysql_remainder: bool,
        mysql_division: bool,
        mysql_float: bool,
        paired: bool,
    ) -> Result<Arc<Realization>, &'static str> {
        // An input fact without a realization: Python's AttributeError on its `.tag`.
        let operands = operands
            .iter()
            .map(|item| item.as_deref())
            .collect::<Option<Vec<&Realization>>>()
            .ok_or("AttributeError")?;
        // A unary passes its one value, which the law reads as no pair.
        let float_values = match float_values {
            Some(&[left, right]) => Some((left, right)),
            _ => None,
        };
        crate::_project::project_sql_emission_verification::resolved_row_realization(
            family,
            kind,
            Some(operator),
            tag,
            nullable,
            &operands,
            direct_decimal_sources,
            decimal_operand_origins,
            float_values,
            rows_both_sides,
            float_cell,
            mysql_checked,
            mysql_remainder,
            mysql_division,
            mysql_float,
            paired,
        )
        .map(Arc::new)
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
        crate::_project::project_sql_emission_verification::resolved_set_column_realization(
            kind,
            quantifier,
            expected_nullability,
            reads,
            equivalence_reasons,
        )
        .map(Arc::new)
    }
    fn resolved_window_value_result(
        &self,
        family: &str,
        carrier: &Realization,
        origin: &str,
        default: Option<&str>,
        retained: &(String, BoolOrStr),
    ) -> Result<Arc<Realization>, &'static str> {
        crate::_project::project_sql_emission_verification::resolved_window_value_result(
            family, carrier, origin, default, retained,
        )
        .map(Arc::new)
    }
    fn _text_literal(&self, value: &str, family: &str) -> Option<String> {
        crate::_project::project_sql_emission_windows::_text_literal(
            Some(
                &pietto_plan::_project::project_sql_emission_parameters::PyValue::Str(value.into()),
            ),
            Some(family),
        )
    }
    fn aggregate_argument_problem(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
    ) -> Option<(String, String)> {
        crate::_project::project_sql_emission_windows::aggregate_argument_problem(
            family,
            function,
            &fact_arguments(argument),
        )
    }
    fn count_realization(
        &self,
        family: &str,
        role: &str,
        bound: bool,
        value: Option<i64>,
    ) -> Option<Arc<Realization>> {
        crate::_project::project_sql_emission_windows::count_realization(family, role, bound, value)
    }
    fn resolved_arguments(
        &self,
        function: &str,
        arguments: &Value,
        records: &_CompiledRecords,
        family: &str,
    ) -> _Compiled<Vec<(String, WindowStatic)>> {
        crate::_project::project_sql_emission_windows::resolved_arguments(
            function, arguments, records, family,
        )
    }
    fn resolved_value_result(
        &self,
        family: &str,
        carrier: &Realization,
        origin: &str,
        default: Option<&str>,
        retained: &(String, BoolOrStr),
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        crate::_project::project_sql_emission_windows::resolved_value_result(
            family, carrier, origin, default, retained,
        )
    }
    fn project_sql_emission_windows_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
        retained: &(String, BoolOrStr),
    ) -> (Option<Arc<Realization>>, Option<(String, String)>) {
        crate::_project::project_sql_emission_windows::result_realization(
            family,
            function,
            &fact_arguments(argument),
            retained,
        )
    }
    fn compiled_join_rejections(
        &self,
        records: &_CompiledRecords,
        join: &Record,
    ) -> _Compiled<HashSet<(Address, Address)>> {
        // The core only tests `(use, port) in rejections` with addresses: a pair holding
        // another value can never match, so it is left out.
        let rejected = pietto_plan::_project::project_sql_plan_joins::compiled_join_rejections(
            &EmissionPortImpl,
            records,
            join,
        )?;
        Ok(rejected
            .into_iter()
            .filter_map(|(r#use, port)| match (r#use, port) {
                (Value::Address(r#use), Value::Address(port)) => Some((r#use, port)),
                _ => None,
            })
            .collect())
    }
    fn resolved_result_type(
        &self,
        function: &str,
        value_type: Option<&pietto_semantic::semantic::model::ValueType>,
        arguments: &[(String, WindowStatic)],
    ) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>> {
        pietto_plan::_project::project_sql_plan_windows::resolved_result_type(
            function, value_type, arguments,
        )
        .map_err(|raised| SchemaError::Python(raised.class))
    }
    fn filtered_functions(&self) -> &'static [&'static str] {
        crate::_project::project_sql_emission_aggregation::FILTERED_FUNCTIONS
    }
    fn mysql_float_cell_table(&self, kind: &str) -> Option<Vec<pietto_project_core::ports::Cell>> {
        crate::_project::project_sql_emission_rows::MYSQL_FLOAT_CELL_TABLES
            .get(kind)
            .map(|carriers| {
                carriers
                    .iter()
                    .map(|carrier| match carrier {
                        crate::py::StrOrInt::Str(text) => {
                            pietto_project_core::ports::Cell::Str(text.clone())
                        }
                        crate::py::StrOrInt::Int(width) => {
                            pietto_project_core::ports::Cell::Int(*width)
                        }
                    })
                    .collect()
            })
    }
    fn mysql_float_cell_key_widths(&self) -> &'static [i64] {
        crate::_project::project_sql_emission_rows::MYSQL_FLOAT_CELL_KEY_WIDTHS
    }
    fn mysql_float_key_cell(&self, cell: &pietto_project_core::ports::Cell) -> bool {
        crate::_project::project_sql_emission_rows::MYSQL_FLOAT_KEY_CELLS.contains(cell)
    }
    fn nullsafe_join_structure(
        &self,
        signature: &pietto_project_core::ports::Cell,
    ) -> Option<String> {
        crate::_project::project_sql_emission_rows::NULLSAFE_JOIN_STRUCTURES
            .iter()
            .find(|(key, _)| key == signature)
            .map(|(_, structure)| (*structure).to_owned())
    }
    fn nullsafe_join_carriers(&self, family: &str) -> Vec<String> {
        crate::_project::project_sql_emission_rows::NULLSAFE_JOIN_CARRIERS
            .get(family)
            .map(|carriers| carriers.keys().map(|name| (*name).to_owned()).collect())
            .unwrap_or_default()
    }
    fn nullsafe_join_cell(&self, cell: &pietto_project_core::ports::Cell) -> bool {
        crate::_project::project_sql_emission_rows::NULLSAFE_JOIN_CELLS.contains(cell)
    }
    fn aggregate_spelling(&self) -> &'static [(&'static str, &'static str)] {
        crate::_project::project_sql_emission_aggregation::SPELLING
    }
    fn physical(&self, family: &str, tag: &str) -> Option<&'static str> {
        pietto_plan::_project::project_sql_emission_parameters::physical(family, tag)
    }
    fn nullability(
        &self,
        nullability: pietto_semantic::semantic::model::EffectiveNullability,
    ) -> BoolOrStr {
        crate::_project::project_sql_emission_rows::nullability(nullability)
    }
    fn signed64(&self) -> (i64, i64) {
        crate::_project::project_sql_emission_rows::SIGNED64
    }
    fn window_aggregate_functions(&self) -> &'static [&'static str] {
        crate::_project::project_sql_emission_windows::AGGREGATE
    }
    fn window_binding_default(&self) -> &'static str {
        crate::_project::project_sql_emission_windows::BINDING_DEFAULT
    }
    fn window_count_roles(&self) -> &'static [&'static str] {
        crate::_project::project_sql_emission_windows::COUNT_ROLES
    }
}

/// Implements `pietto_plan::ports::EmissionPort`.
pub struct EmissionPortImpl;
impl pietto_plan::ports::EmissionPort for EmissionPortImpl {
    type ParameterStatic =
        std::sync::Arc<crate::_project::project_sql_emission_windows::ParameterStatic>;
    fn resolved_null_rejected_ports(
        &self,
        kind: pietto_ast::ast_nodes::AuthoredJoinKind,
        equalities: &[(
            pietto_plan::_project::project_sql_plan_joins::ReadPort,
            pietto_plan::_project::project_sql_plan_joins::ReadPort,
        )],
        predicate: Option<usize>,
        nodes: &std::collections::HashMap<
            usize,
            pietto_plan::_project::project_sql_plan_joins::ConditionNode,
        >,
    ) -> std::collections::HashSet<pietto_plan::_project::project_sql_plan_joins::ReadPort> {
        crate::_project::project_sql_emission_joins::resolved_null_rejected_ports(
            kind, equalities, predicate, nodes,
        )
    }
    fn aggregation_demand_rules(&self) -> &'static [(&'static str, &'static str)] {
        crate::_project::project_sql_emission_aggregation::DEMAND_RULES
    }
    fn window_demand_rules(&self) -> &'static [(&'static str, &'static str)] {
        crate::_project::project_sql_emission_windows::DEMAND_RULES
    }
    fn result_demand_rules(&self) -> &'static [(&'static str, &'static str)] {
        crate::_project::project_sql_emission_results::DEMAND_RULES
    }
    fn row_logical(&self) -> &'static [&'static str] {
        crate::_project::project_sql_emission_rows::LOGICAL
    }
    fn row_r05_operation_roles(&self) -> &'static [&'static str] {
        // `R05_OPERATIONS.values()`, as `project_sql_emission_rows::r05_operation` maps them.
        &[
            "comparison",
            "between",
            "null_test",
            "conditional",
            "membership",
            "cast",
        ]
    }
    fn row_requirement_rules(&self) -> &'static [(&'static str, &'static str)] {
        crate::_project::project_sql_emission_rows::REQUIREMENT_RULES
    }
}

/// Port `GuardPort`: implemented in `pietto-exec` by its pending guard scope, which guard
/// preparation passes as `guarded` itself (caller-supplied, crate-dag 4.1). Its `verify_scope`
/// reaches `emission_blockers` as the `guarded` callback; exec accepts its own `GuardedArtifact`
/// and checks that artifact's fields through `_verify_base_structure`.
pub trait GuardPort {
    /// `pietto._project.project_guard_preparation.structural_blockers(self, request)` (called from
    /// `project_sql_emission_verification:266`); `Err`: its `GuardPreparationError` (a
    /// `ValueError`) category.
    fn structural_blockers(
        &self,
        ast: &pietto_ast::ast_nodes::Ast,
        request: &Arc<crate::_project::project_sql_emission_contract::PreparedEmission>,
    ) -> Result<Vec<Arc<crate::_project::project_sql_emission_contract::Blocker>>, String>;
}

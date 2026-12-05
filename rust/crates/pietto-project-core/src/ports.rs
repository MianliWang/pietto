//! Port traits defined in `pietto-project-core` (crate-dag section 4): a lower crate calls an upper one through a trait the upper crate implements; the composition root passes the implementation in the per-call context (no globals).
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

use crate::_project::project_completed_semantics::{
    _Compiled, _CompiledRecords, CompiledScalarFact,
};
use crate::py::BoolOrStr;
use pietto_project_base::_project::project_compiled_schema::{Address, Record, Records, Value};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// The `(realization, problem)` of a `project_sql_emission_rows` resolver: Ok, or `(code, detail)`.
pub type RowResolved = Result<Arc<Realization>, (&'static str, &'static str)>;

/// The `storage` and `domain` dicts of a `Realization`: str keys, JSON scalar values.
pub type RealizationDict = indexmap::IndexMap<String, pyvalue::json::Value>;

/// py: `_project/project_sql_emission_rows.py:124`, moved down from `pietto-emit` (which re-exports
/// it) so `CompiledScalarFact` holds it and the port stays dyn-compatible (`storage` and `domain` are the Python dicts: str keys, JSON scalar values)
#[derive(Debug, Clone)]
pub struct Realization {
    pub tag: String,
    pub storage: RealizationDict,
    pub nullable: crate::py::BoolOrStr,
    pub domain: RealizationDict,
    pub proven_int_range: Option<(i64, i64)>,
    pub binding: bool,
    pub obligation: Option<String>,
}
impl PartialEq for Realization {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Realization {}
impl std::hash::Hash for Realization {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Realization {
    /// `Realization(tag, storage, nullable, domain, proven_int_range)`, no binding or obligation.
    pub fn new(
        tag: &str,
        storage: RealizationDict,
        nullable: crate::py::BoolOrStr,
        domain: RealizationDict,
        proven_int_range: Option<(i64, i64)>,
    ) -> Self {
        Self {
            tag: tag.to_owned(),
            storage,
            nullable,
            domain,
            proven_int_range,
            binding: false,
            obligation: None,
        }
    }
    /// `nullable is True`
    pub fn nullable_true(&self) -> bool {
        matches!(self.nullable, crate::py::BoolOrStr::Bool(true))
    }
    /// `nullable is False`
    pub fn nullable_false(&self) -> bool {
        matches!(self.nullable, crate::py::BoolOrStr::Bool(false))
    }
}

/// A MySQL cell (moved down from `pietto-emit`, which re-exports it): the Python tuple of strs (and nested tuples or ints) a cell reader returns,
/// compared by value as tuples are.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Cell {
    Str(String),
    Int(i64),
    Tuple(Vec<Cell>),
}
impl Cell {
    pub fn s(text: &str) -> Cell {
        Cell::Str(text.to_owned())
    }
    /// A tuple of strs.
    pub fn strs(items: &[&str]) -> Cell {
        Cell::Tuple(items.iter().map(|item| Cell::s(item)).collect())
    }
}

/// Port `CompletionPort`: implemented in `pietto-emit`.
pub trait CompletionPort: Send + Sync {
    // `pietto._project.project_sql_emission_aggregation.FILTERED_FUNCTIONS` (a value; called from `project_completed_semantics:3451`, `project_completed_semantics:3998`, `project_completed_semantics:5516`)
    // `pietto._project.project_sql_emission_aggregation.SPELLING` (a value; called from `project_completed_semantics:3998`, `project_completed_semantics:5516`)
    /// `pietto._project.project_sql_emission_aggregation.mysql_compiled_spread_cell` (called from `project_completed_semantics:3568`)
    fn mysql_compiled_spread_cell(
        &self,
        records: &crate::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> crate::_project::project_completed_semantics::_Compiled<
        Option<pietto_project_base::_project::project_compiled_schema::Address>,
    >;
    /// `pietto._project.project_sql_emission_aggregation.ranked_records` (called from `project_completed_semantics:3016`)
    fn ranked_records(
        &self,
        records: &crate::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
        only: Option<&pietto_project_base::_project::project_compiled_schema::Address>,
    ) -> crate::_project::project_completed_semantics::_Compiled<
        Option<pietto_project_base::_project::project_compiled_schema::Address>,
    >;
    /// `pietto._project.project_sql_emission_aggregation.resolved_argument_problem` (called from `project_completed_semantics:3998`, `project_completed_semantics:5516`)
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
    ) -> Option<(String, String)>;
    /// `pietto._project.project_sql_emission_aggregation.resolved_filtered_problem` (called from `project_completed_semantics:3998`, `project_completed_semantics:5516`)
    fn resolved_filtered_problem(
        &self,
        function: &str,
        inputs: &[(String, Option<Arc<Realization>>)],
        family: &str,
        paired: bool,
        mysql_s03: bool,
        mysql_sum: bool,
    ) -> Option<(String, String)>;
    /// `pietto._project.project_sql_emission_aggregation.result_realization` (called from `project_completed_semantics:3998`); `argument` is the argument fact's realization
    fn result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Realization>,
        retained: &(String, BoolOrStr),
        window: bool,
    ) -> (Option<Arc<Realization>>, Option<(String, String)>);
    /// `pietto._project.project_sql_emission_aggregation.signature_arity` (called from `project_completed_semantics:3998`, `project_completed_semantics:5516`)
    fn signature_arity(&self, function: &str, count: i64) -> bool;
    /// `pietto._project.project_sql_emission_aggregation.string_agg_argument_problem` (called from `project_completed_semantics:3998`, `project_completed_semantics:5516`)
    fn string_agg_argument_problem(&self, argument: &Realization) -> Option<(String, String)>;
    /// `pietto._project.project_sql_emission_joins.compiled_joined_sited` (called from `project_completed_semantics:3646`)
    fn compiled_joined_sited(
        &self,
        records: &_CompiledRecords,
        executable: &HashSet<Address>,
    ) -> _Compiled<bool>;
    /// `pietto._project.project_sql_emission_joins.compiled_sited_problem` (called from `project_completed_semantics:3646`): a `CompiledError` category or None
    fn compiled_sited_problem(
        &self,
        records: &_CompiledRecords,
        executable: &HashSet<Address>,
    ) -> _Compiled<Option<String>>;
    /// `pietto._project.project_sql_emission_joins.resolved_port_realization` (called from `project_completed_semantics:4143`, `project_completed_semantics:5648`)
    fn resolved_port_realization(
        &self,
        tag: &str,
        nullable: &BoolOrStr,
        carrier: Option<&Realization>,
        outer: bool,
        proved: bool,
    ) -> (Option<Arc<Realization>>, Option<(String, String)>);
    /// `pietto._project.project_sql_emission_paired.compiled_form` (called from `project_completed_semantics:3583`, `project_completed_semantics:4995`)
    fn compiled_form(&self, records: &Records) -> Option<usize>;
    // `pietto._project.project_sql_emission_parameters.PHYSICAL` (a value; called from `project_completed_semantics:4278`)
    /// `pietto._project.project_sql_emission_parameters.literal_representation` (called from `project_completed_semantics:3585`, `project_completed_semantics:4999`): the `{storage, nullable, domain}` dict
    fn literal_representation(
        &self,
        tag: &str,
        result: &PyValue,
        family: &str,
    ) -> _Compiled<pyvalue::json::Value>;
    /// `pietto._project.project_sql_emission_parameters.parameter_valid` (called from `project_completed_semantics:2618`)
    fn parameter_valid(
        &self,
        tag: &str,
        value: &PyValue,
        family: &str,
        decimal: Option<(i64, i64)>,
    ) -> bool;
    /// `pietto._project.project_sql_emission_parameters.same_value` (called from `project_completed_semantics:4999`)
    fn same_value(&self, left: &PyValue, right: &PyValue) -> _Compiled<bool>;
    /// `pietto._project.project_sql_emission_parameters.value_valid` (called from `project_completed_semantics:3594`, `project_completed_semantics:4999`)
    fn value_valid(&self, tag: &str, value: &PyValue, family: &str) -> bool;
    // `pietto._project.project_sql_emission_rows.MYSQL_FLOAT_CELL_KEY_WIDTHS` (a value; called from `project_completed_semantics:2785`)
    // `pietto._project.project_sql_emission_rows.MYSQL_FLOAT_CELL_TABLES` (a value; called from `project_completed_semantics:2785`)
    // `pietto._project.project_sql_emission_rows.MYSQL_FLOAT_KEY_CELLS` (a value; called from `project_completed_semantics:3069`)
    // `pietto._project.project_sql_emission_rows.NULLABILITY` (a value; called from `project_completed_semantics:3584`, `project_completed_semantics:5004`)
    // `pietto._project.project_sql_emission_rows.NULLSAFE_JOIN_CARRIERS` (a value; called from `project_completed_semantics:3244`)
    // `pietto._project.project_sql_emission_rows.NULLSAFE_JOIN_CELLS` (a value; called from `project_completed_semantics:3244`)
    // `pietto._project.project_sql_emission_rows.NULLSAFE_JOIN_STRUCTURES` (a value; called from `project_completed_semantics:3244`)
    // `pietto._project.project_sql_emission_rows.SIGNED64` (a value; called from `project_completed_semantics:3584`)
    /// `pietto._project.project_sql_emission_rows._bool` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn _bool(&self, family: &str, nullable: &BoolOrStr) -> Arc<Realization>;
    /// `pietto._project.project_sql_emission_rows._checked_int` (called from `project_completed_semantics:3584`)
    fn _checked_int(
        &self,
        storage: Option<&RealizationDict>,
        low: i64,
        high: i64,
        nullable: BoolOrStr,
    ) -> Option<Arc<Realization>>;
    /// `pietto._project.project_sql_emission_rows._decimal_parameters` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`, `project_completed_semantics:6199`, `project_completed_semantics:6240`, `project_completed_semantics:6257`, `project_completed_semantics:6280`, `project_completed_semantics:6295`, `project_completed_semantics:6310`, `project_completed_semantics:6344`)
    fn _decimal_parameters(
        &self,
        family: &str,
        value: &std::sync::Arc<Realization>,
    ) -> Option<(i64, i64)>;
    /// `pietto._project.project_sql_emission_rows._unary_int` (called from `project_completed_semantics:3584`)
    fn _unary_int(
        &self,
        family: &str,
        inner: &Arc<Realization>,
        low: i128,
        high: i128,
        nullable: &BoolOrStr,
        mysql_checked: bool,
    ) -> Option<Arc<Realization>>;
    /// `pietto._project.project_sql_emission_rows.float_carrier` (called from `project_completed_semantics:3197`)
    fn float_carrier(
        &self,
        realization: &Realization,
        family: Option<&str>,
        distribution: bool,
    ) -> bool;
    /// `pietto._project.project_sql_emission_rows.float_sign` (called from `project_completed_semantics:3584`)
    fn float_sign(
        &self,
        family: &str,
        inner: &Arc<Realization>,
        nullable: &BoolOrStr,
        mysql_float: bool,
    ) -> Option<Arc<Realization>>;
    /// `pietto._project.project_sql_emission_rows.mysql_compiled_cells` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`): checked, sums, remainders, divisions, floats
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
    )>;
    /// `pietto._project.project_sql_emission_rows.mysql_compiled_float_join_statement` (called from `project_completed_semantics:2785`, `project_completed_semantics:3584`, `project_completed_semantics:4996`, `project_completed_semantics:6199`, `project_completed_semantics:6240`, `project_completed_semantics:6257`, `project_completed_semantics:6280`, `project_completed_semantics:6295`, `project_completed_semantics:6310`, `project_completed_semantics:6344`)
    fn mysql_compiled_float_join_statement(
        &self,
        records: &crate::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> crate::_project::project_completed_semantics::_Compiled<
        std::collections::BTreeSet<pietto_project_base::_project::project_compiled_schema::Address>,
    >;
    /// `pietto._project.project_sql_emission_rows.mysql_compiled_float_statement` (called from `project_completed_semantics:3069`, `project_completed_semantics:3584`, `project_completed_semantics:4996`, `project_completed_semantics:6199`, `project_completed_semantics:6240`, `project_completed_semantics:6257`, `project_completed_semantics:6280`, `project_completed_semantics:6295`, `project_completed_semantics:6310`, `project_completed_semantics:6344`)
    fn mysql_compiled_float_statement(
        &self,
        records: &crate::_project::project_completed_semantics::_CompiledRecords,
        entry: &pietto_project_base::_project::project_compiled_schema::Record,
    ) -> crate::_project::project_completed_semantics::_Compiled<
        std::collections::BTreeSet<pietto_project_base::_project::project_compiled_schema::Address>,
    >;
    /// `pietto._project.project_sql_emission_rows.mysql_compiled_scalar_cells` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn mysql_compiled_scalar_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<indexmap::IndexMap<Address, Cell>>;
    /// `pietto._project.project_sql_emission_rows.mysql_compiled_typed_cells` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn mysql_compiled_typed_cells(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<bool>;
    /// `pietto._project.project_sql_emission_rows.mysql_float_cell_carrier` (called from `project_completed_semantics:2785`)
    fn mysql_float_cell_carrier(&self, representation: &str) -> Option<Cell>;
    /// `pietto._project.project_sql_emission_rows.mysql_float_cell_items` (called from `project_completed_semantics:2785`)
    fn mysql_float_cell_items(&self, cell: &Cell) -> Vec<Cell>;
    /// `pietto._project.project_sql_emission_rows.mysql_float_key_carrier` (called from `project_completed_semantics:3069`)
    fn mysql_float_key_carrier(&self, tag: &str, representation: &str) -> Option<String>;
    /// `pietto._project.project_sql_emission_rows.mysql_s03_compiled` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn mysql_s03_compiled(
        &self,
        records: &_CompiledRecords,
        entry: &Record,
    ) -> _Compiled<BTreeSet<Address>>;
    /// `pietto._project.project_sql_emission_rows.nullsafe_join_fields` (called from `project_completed_semantics:3244`)
    fn nullsafe_join_fields(
        &self,
        family: &str,
        structure: &str,
        carrier: &str,
    ) -> Vec<pyvalue::json::Value>;
    /// `pietto._project.project_sql_emission_rows.parameter_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn parameter_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: bool,
        bound: bool,
        value: &PyValue,
        decimal: Option<(i64, i64)>,
    ) -> _Compiled<Arc<Realization>>;
    /// `pietto._project.project_sql_emission_rows.proven_int_bounds` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`, `project_completed_semantics:6199`, `project_completed_semantics:6240`, `project_completed_semantics:6257`, `project_completed_semantics:6280`, `project_completed_semantics:6295`, `project_completed_semantics:6310`, `project_completed_semantics:6344`)
    fn proven_int_bounds(&self, realization: &std::sync::Arc<Realization>) -> Option<(i64, i64)>;
    /// `pietto._project.project_sql_emission_rows.resolved_between_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn resolved_between_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_binary_realization` (called from `project_completed_semantics:3584`)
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
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_cast_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn resolved_cast_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        value: &Realization,
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_comparison_realization` (called from `project_completed_semantics:3584`)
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
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_conditional_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn resolved_conditional_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_like_realization` (called from `project_completed_semantics:3584`)
    fn resolved_like_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        left: &Realization,
        right: &Realization,
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_membership_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`)
    fn resolved_membership_realization(
        &self,
        family: &str,
        tag: &str,
        nullable: &BoolOrStr,
        values: &[Arc<Realization>],
        row_option_pair: bool,
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.resolved_scalar_call_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`); `callable` is the name of `SymbolId(CALLABLE, callable)`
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
    ) -> RowResolved;
    /// `pietto._project.project_sql_emission_rows.scalar_read_realization` (called from `project_completed_semantics:3584`)
    fn scalar_read_realization(
        &self,
        read: &std::sync::Arc<Realization>,
    ) -> std::sync::Arc<Realization>;
    /// `pietto._project.project_sql_emission_rows.source_realization` (called from `project_completed_semantics:3584`, `project_completed_semantics:4996`, `project_completed_semantics:6199`, `project_completed_semantics:6240`, `project_completed_semantics:6257`, `project_completed_semantics:6280`, `project_completed_semantics:6295`, `project_completed_semantics:6310`, `project_completed_semantics:6344`)
    fn source_realization(
        &self,
        realization: &std::sync::Arc<Realization>,
    ) -> Option<std::sync::Arc<Realization>>;
    /// `pietto._project.project_sql_emission_sets.resolved_column_realization` (called from `project_completed_semantics:4230`); `inputs` are the input facts' realizations
    fn resolved_column_realization(
        &self,
        kind: pietto_ast::ast_nodes::SetOperationKind,
        quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
        expected_nullability: &BoolOrStr,
        inputs: &[Option<Arc<Realization>>],
        equivalence_reasons: &[Option<
            crate::_project::project_row_equivalence::ProjectRowEquivalenceReason,
        >],
    ) -> (Option<Arc<Realization>>, Option<(String, String)>);
    /// `pietto._project.project_sql_emission_verification._COUNT_LOWER` (role -> lower bound)
    fn count_lower(&self) -> &'static [(&'static str, i64)];
    /// `pietto._project.project_sql_emission_verification._COUNT_UPPER` (family -> upper bound)
    fn count_upper(&self) -> &'static [(&'static str, i64)];
    /// `pietto._project.project_sql_emission_verification._COUNT_STORAGE` (family -> storage kind)
    fn count_storage(&self) -> &'static [(&'static str, &'static str)];
    /// `pietto._project.project_sql_emission_verification._aggregate_result_realization` (called from `project_completed_semantics:5513`); `argument` is the argument fact's realization. Err (here and in the four below): a raised ValueError's message, or the raised exception's class name (`KeyError`, `TypeError`, ...)
    fn _aggregate_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Realization>,
        retained: &(String, BoolOrStr),
        window: bool,
    ) -> Result<Arc<Realization>, &'static str>;
    /// `pietto._project.project_sql_emission_verification._window_result_realization` (called from `project_completed_semantics:5786`); `argument` is the one value argument, `WindowArgument(0, "value", argument)`
    fn _window_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
        retained: &(String, BoolOrStr),
    ) -> Result<Arc<Realization>, &'static str>;
    /// `pietto._project.project_sql_emission_verification.resolved_row_realization` (called from `project_completed_semantics:5005`); `operands` are the input facts' realizations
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
    ) -> Result<Arc<Realization>, &'static str>;
    /// `pietto._project.project_sql_emission_verification.resolved_set_column_realization` (called from `project_completed_semantics:5735`); `reads` are the input facts' realizations
    fn resolved_set_column_realization(
        &self,
        kind: pietto_ast::ast_nodes::SetOperationKind,
        quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
        expected_nullability: &BoolOrStr,
        reads: &[&Realization],
        equivalence_reasons: &[Option<
            crate::_project::project_row_equivalence::ProjectRowEquivalenceReason,
        >],
    ) -> Result<Arc<Realization>, &'static str>;
    /// `pietto._project.project_sql_emission_verification.resolved_window_value_result` (called from `project_completed_semantics:5786`)
    fn resolved_window_value_result(
        &self,
        family: &str,
        carrier: &Realization,
        origin: &str,
        default: Option<&str>,
        retained: &(String, BoolOrStr),
    ) -> Result<Arc<Realization>, &'static str>;
    // `pietto._project.project_sql_emission_windows.AGGREGATE` (a value; called from `project_completed_semantics:4277`, `project_completed_semantics:5782`)
    // `pietto._project.project_sql_emission_windows.BINDING_DEFAULT` (a value; called from `project_completed_semantics:4277`, `project_completed_semantics:5782`)
    // `pietto._project.project_sql_emission_windows.COUNT_ROLES` (a value; called from `project_completed_semantics:3663`)
    /// `pietto._project.project_sql_emission_windows._text_literal` (called from `project_completed_semantics:4277`, `project_completed_semantics:5782`)
    fn _text_literal(&self, value: &str, family: &str) -> Option<String>;
    /// `pietto._project.project_sql_emission_windows.aggregate_argument_problem` (called from `project_completed_semantics:4277`, `project_completed_semantics:5782`); `argument` is the one value argument, `WindowArgument(0, "value", argument)`
    fn aggregate_argument_problem(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
    ) -> Option<(String, String)>;
    /// `pietto._project.project_sql_emission_windows.count_realization` (called from `project_completed_semantics:3663`); `value` is None unless bound to an int
    fn count_realization(
        &self,
        family: &str,
        role: &str,
        bound: bool,
        value: Option<i64>,
    ) -> Option<Arc<Realization>>;
    /// `pietto._project.project_sql_emission_windows.resolved_arguments` (called from `project_completed_semantics:4277`, `project_completed_semantics:5782`)
    fn resolved_arguments(
        &self,
        function: &str,
        arguments: &Value,
        records: &_CompiledRecords,
        family: &str,
    ) -> _Compiled<Vec<(String, WindowStatic)>>;
    /// `pietto._project.project_sql_emission_windows.resolved_value_result` (called from `project_completed_semantics:4277`)
    fn resolved_value_result(
        &self,
        family: &str,
        carrier: &Realization,
        origin: &str,
        default: Option<&str>,
        retained: &(String, BoolOrStr),
    ) -> (Option<Arc<Realization>>, Option<(String, String)>);
    /// `pietto._project.project_sql_emission_windows.result_realization` (called from `project_completed_semantics:4277`); `argument` as in `aggregate_argument_problem`
    fn project_sql_emission_windows_result_realization(
        &self,
        family: &str,
        function: &str,
        argument: Option<&Arc<CompiledScalarFact>>,
        retained: &(String, BoolOrStr),
    ) -> (Option<Arc<Realization>>, Option<(String, String)>);
    /// `pietto._project.project_sql_emission_aggregation.FILTERED_FUNCTIONS`
    fn filtered_functions(&self) -> &'static [&'static str];
    /// `pietto._project.project_sql_emission_rows.MYSQL_FLOAT_CELL_TABLES[kind]` (None: a KeyError)
    fn mysql_float_cell_table(&self, kind: &str) -> Option<Vec<Cell>>;
    /// `pietto._project.project_sql_emission_rows.MYSQL_FLOAT_CELL_KEY_WIDTHS`
    fn mysql_float_cell_key_widths(&self) -> &'static [i64];
    /// `cell in pietto._project.project_sql_emission_rows.MYSQL_FLOAT_KEY_CELLS`
    fn mysql_float_key_cell(&self, cell: &Cell) -> bool;
    /// `pietto._project.project_sql_emission_rows.NULLSAFE_JOIN_STRUCTURES.get(signature)`
    fn nullsafe_join_structure(&self, signature: &Cell) -> Option<String>;
    /// The carriers of `pietto._project.project_sql_emission_rows.NULLSAFE_JOIN_CARRIERS.get(family, {})`, in order
    fn nullsafe_join_carriers(&self, family: &str) -> Vec<String>;
    /// `cell in pietto._project.project_sql_emission_rows.NULLSAFE_JOIN_CELLS`
    fn nullsafe_join_cell(&self, cell: &Cell) -> bool;
    /// `pietto._project.project_sql_plan_joins.compiled_join_rejections` (called from `project_completed_semantics:4140`, `project_completed_semantics:5645`): (use, port) address pairs
    fn compiled_join_rejections(
        &self,
        records: &_CompiledRecords,
        join: &Record,
    ) -> _Compiled<HashSet<(Address, Address)>>;
    /// `pietto._project.project_sql_plan_windows.resolved_result_type` (called from `project_completed_semantics:4281`, `project_completed_semantics:5783`)
    fn resolved_result_type(
        &self,
        function: &str,
        value_type: Option<&pietto_semantic::semantic::model::ValueType>,
        arguments: &[(String, WindowStatic)],
    ) -> _Compiled<Arc<pietto_semantic::semantic::model::ValueType>>;
    /// `pietto._project.project_sql_emission_aggregation.SPELLING`
    fn aggregate_spelling(&self) -> &'static [(&'static str, &'static str)];
    /// `pietto._project.project_sql_emission_parameters.PHYSICAL[family][tag]` (None: a KeyError)
    fn physical(&self, family: &str, tag: &str) -> Option<&'static str>;
    /// `pietto._project.project_sql_emission_rows.NULLABILITY[nullability]`
    fn nullability(
        &self,
        nullability: pietto_semantic::semantic::model::EffectiveNullability,
    ) -> BoolOrStr;
    /// `pietto._project.project_sql_emission_rows.SIGNED64`
    fn signed64(&self) -> (i64, i64);
    /// `pietto._project.project_sql_emission_windows.AGGREGATE`
    fn window_aggregate_functions(&self) -> &'static [&'static str];
    /// `pietto._project.project_sql_emission_windows.BINDING_DEFAULT`
    fn window_binding_default(&self) -> &'static str;
    /// `pietto._project.project_sql_emission_windows.COUNT_ROLES`
    fn window_count_roles(&self) -> &'static [&'static str];
}

/// Port `DescriptionCheck`: implemented in `pietto-compiled`.
pub trait DescriptionCheck: Send + Sync {
    /// `pietto._project.project_compiled_verification.verify_description` (called from `model:4244`, `model:4277`)
    /// Raises a `CompiledError` category, or the class of the exception a malformed record
    /// graph raises.
    fn verify_description(
        &self,
        value: &pietto_project_base::_project::project_compiled_schema::Description,
    ) -> Result<(), pietto_project_base::_project::project_compiled_schema::SchemaError>;
}

/// Handle `CompiledIr` (crate-dag section 4.2): `project_multifact` holds qb-IR objects of
/// `pietto-qbir` through this trait; `kind()` is Python's exact `type(x) is C` check.
pub trait CompiledIr: Send + Sync {
    fn kind(&self) -> CompiledIrKind;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompiledIrKind {
    CompiledIROperator,
    CompiledIRRowOutput,
    CompiledQueryBlockIR,
}

/// The `CompiledQueryBlockIR` fields project-core reads (handle `CompiledIr`): the compiled
/// grain region of `project_multifact` and the compiled evidence of `project_joined_aggregation`.
/// `pietto-qbir` implements it; `Arc` identity is Python's `is`.
pub trait CompiledIrBlock: Send + Sync + std::any::Any {
    /// `ir.completed`.
    fn completed(
        &self,
    ) -> &std::sync::Arc<
        crate::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >;
    /// `ir.references`.
    fn references(
        &self,
    ) -> &indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<crate::moved::_project::project_query_block_ir::CompiledIRReference>,
    >;
    /// `ir.operators`, in IR order (the same `Arc`s on every call).
    fn operators(&self) -> Vec<std::sync::Arc<dyn CompiledIrOperator>>;
}

/// The `CompiledIROperator` fields project-core reads (handle `CompiledIr`).
pub trait CompiledIrOperator: Send + Sync + std::any::Any {
    /// `operator.ref`.
    fn r#ref(
        &self,
    ) -> &std::sync::Arc<crate::moved::_project::project_query_block_ir::CompiledIRReference>;
    /// `operator.owner`.
    fn owner(
        &self,
    ) -> &std::sync::Arc<crate::_project::module_attribution::CompiledDeclarationOccurrence>;
    /// `operator.kind`.
    fn kind(&self) -> &str;
    /// `operator.record`.
    fn record(
        &self,
    ) -> &std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Record>;
    /// `operator.fields`: each `CompiledIRField`'s `ref` and `effective_nullability`.
    fn fields(
        &self,
    ) -> Vec<(
        std::sync::Arc<crate::moved::_project::project_query_block_ir::CompiledIRReference>,
        crate::_project::model::ProjectRowFieldNullability,
    )>;
    /// `operator.properties.relational`.
    fn relational(
        &self,
    ) -> &std::sync::Arc<
        crate::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    >;
}

// Moved down from `pietto-plan` (`project_sql_emission_parameters`, which re-exports them) so the
// compiled route of `project_completed_semantics` holds binding and header values typed.

/// A Python value of the literal and header-parameter domains: the `Any` these functions take.
/// `Other` is any other Python object (never in a domain).
/// `Default` is Python's `None` (a fact's `value` field default).
#[derive(Clone, Debug, Default)]
pub enum PyValue {
    #[default]
    None,
    Bool(bool),
    Int(pyvalue::PyInt),
    Float(f64),
    Str(pyvalue::PyStr),
    Decimal(DecimalValue),
    Date(Date),
    Datetime(Datetime),
    Uuid(u128),
    Other,
}

/// `decimal.Decimal`, the non-finite values included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecimalValue {
    Finite(pyvalue::decimal::PyDecimal),
    Infinite {
        negative: bool,
    },
    NaN {
        negative: bool,
        signaling: bool,
        payload: String,
    },
}

/// `datetime.date` (1..=9999).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// `datetime.datetime`; `utcoffset` (seconds) is `None` for a naive one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Datetime {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub microsecond: u32,
    pub utcoffset: Option<i64>,
}

impl Date {
    /// `date(year, month, day)`'s validity.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        ((1..=9999).contains(&year) && (1..=12).contains(&month) && day >= 1)
            .then(|| days[month as usize - 1])
            .filter(|&last| day <= last)
            .map(|_| Self { year, month, day })
    }

    /// `date.isoformat()`.
    pub fn isoformat(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Days since 0001-01-01 (`toordinal() - 1`).
    pub fn ordinal(&self) -> i64 {
        let y = i64::from(self.year) - 1;
        let leap = |y: i32| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
        let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334]
            [self.month as usize - 1]
            + i64::from(self.month > 2 && leap(self.year));
        y * 365 + y / 4 - y / 100 + y / 400 + before + i64::from(self.day) - 1
    }
}

impl Datetime {
    /// Microseconds since 0001-01-01 00:00 of the naive fields.
    pub fn naive_micros(&self) -> i128 {
        let seconds = self.date.ordinal() * 86_400
            + i64::from(self.hour) * 3_600
            + i64::from(self.minute) * 60
            + i64::from(self.second);
        i128::from(seconds) * 1_000_000 + i128::from(self.microsecond)
    }

    /// `isoformat(sep=" ", timespec="microseconds")`.
    pub fn isoformat_micro(&self) -> String {
        let mut text = format!(
            "{} {:02}:{:02}:{:02}.{:06}",
            self.date.isoformat(),
            self.hour,
            self.minute,
            self.second,
            self.microsecond
        );
        if let Some(offset) = self.utcoffset {
            let sign = if offset < 0 { '-' } else { '+' };
            let (h, rest) = (offset.abs() / 3_600, offset.abs() % 3_600);
            text += &format!("{sign}{h:02}:{:02}", rest / 60);
            if rest % 60 != 0 {
                text += &format!(":{:02}", rest % 60);
            }
        }
        text
    }
}

impl DecimalValue {
    /// `Decimal.is_finite()`.
    pub fn is_finite(&self) -> bool {
        matches!(self, Self::Finite(_))
    }
}

/// Moved down from `pietto-plan` with `PyValue` (an impl of a foreign trait lives with its type).
impl From<&pietto_ast::ast_nodes::LiteralValue> for PyValue {
    /// A source literal's value as the SQL layer holds it.
    fn from(value: &pietto_ast::ast_nodes::LiteralValue) -> Self {
        let date = |d: &pietto_ast::ast_nodes::Date| Date {
            year: i32::from(d.year),
            month: u32::from(d.month),
            day: u32::from(d.day),
        };
        match value {
            pietto_ast::ast_nodes::LiteralValue::None => PyValue::None,
            pietto_ast::ast_nodes::LiteralValue::Bool(flag) => PyValue::Bool(*flag),
            pietto_ast::ast_nodes::LiteralValue::Int(int) => PyValue::Int(int.clone()),
            pietto_ast::ast_nodes::LiteralValue::Float(float) => PyValue::Float(*float),
            pietto_ast::ast_nodes::LiteralValue::Str(text) => {
                PyValue::Str(pyvalue::PyStr::from(text.as_str()))
            }
            pietto_ast::ast_nodes::LiteralValue::Date(d) => PyValue::Date(date(d)),
            pietto_ast::ast_nodes::LiteralValue::DateTime(t) => PyValue::Datetime(Datetime {
                date: date(&t.date),
                hour: u32::from(t.hour),
                minute: u32::from(t.minute),
                second: u32::from(t.second),
                microsecond: t.microsecond,
                utcoffset: None,
            }),
        }
    }
}

/// Moved down from `pietto-plan` (`project_sql_plan_windows`, which re-exports it): a static window
/// argument as `project_sql_emission_windows.resolved_arguments` returns it: a literal `None`,
/// `int` or `str`, or a header parameter's `ParameterStatic(nullable)`.
#[derive(Clone, Debug)]
pub enum WindowStatic {
    Literal(pietto_ast::ast_nodes::LiteralValue),
    Parameter { nullable: bool },
}

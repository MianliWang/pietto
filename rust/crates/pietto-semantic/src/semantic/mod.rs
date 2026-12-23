//! Mirror of `pietto.semantic` (`src/pietto/semantic/__init__.py`, 29 lines; Pietto 191f0eed).

pub mod aggregates;
pub mod analyzer;
pub mod any_values;
pub mod callables;
pub mod capability_aggregates;
pub mod capability_composition;
pub mod capability_contexts;
pub mod capability_facts;
pub mod capability_inventory;
pub mod capability_lookup;
pub mod capability_profiles;
pub mod capability_providers;
pub mod capability_signatures;
pub mod capability_windows;
pub mod catalog;
pub mod constants;
pub mod constructor_calls;
pub mod data_rules;
pub mod decimal_types;
pub mod emission_warnings;
pub mod existence_generators;
pub mod expressions;
pub mod extension_catalog;
pub mod extension_signature_requirements;
pub mod field_derive_cycles;
pub mod generators;
pub mod generic_compatibility;
pub mod group_by;
pub mod habit_warnings;
pub mod inline_functions;
pub mod join_fanout;
pub mod join_rows;
pub mod joins;
pub mod let_bindings;
pub mod model;
pub mod modern_inputs;
pub mod null_warnings;
pub mod nullability_formulas;
pub mod ordered_values;
pub mod predicate_checks;
pub mod relation_cycles;
pub mod relation_limits;
pub mod relation_schemas;
pub mod relations;
pub mod relationship_composition;
pub mod relationship_predicates;
pub mod row_lookup;
pub mod satisfying;
pub mod shapes;
pub mod source_connectors;
pub mod sources;
pub mod type_aliases;
pub mod window_analysis;
pub mod window_input_analysis;
pub mod window_navigation_analysis;
pub mod window_order_analysis;
pub mod window_partition_analysis;
pub mod window_semantics;

// py: `__all__` of `pietto/semantic/__init__.py`, the public semantic analysis API.
pub use self::analyzer::analyze;
pub use self::model::{
    CheckMode, EffectiveNullability, ResolvedType, RowField, RowSchema, SemanticModel,
    SemanticResult, TypeKind, ValueType, ValueTypeKind,
};

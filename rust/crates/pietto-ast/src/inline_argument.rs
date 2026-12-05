//! `pietto/_inline_argument.py`: the parameter an argument of an inlined
//! `def` call must fit.

use crate::ast_nodes::Span;

/// One argument position of one inlined call: semantic inlining writes it on
/// the argument expression, and typing checks the argument against it (a
/// plain frozen dataclass: compared by value).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InlinedArgument {
    /// The span of the inlined call.
    pub call: Span,
    /// The called `def`.
    pub function: String,
    /// The argument position.
    pub position: u32,
    /// The parameter name.
    pub parameter: String,
    /// The parameter's declared type name.
    pub type_name: String,
    /// Whether the parameter type is `T | None`.
    pub nullable: bool,
}

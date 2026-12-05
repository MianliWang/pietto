//! Port traits defined in `pietto-project-base` (crate-dag section 4).
//!
//! None today: `project_compiled_schema` calls `value_valid` only over a `Scalar`'s
//! `bool | int | float | str` payload, whose closed answer lives beside it (`scalar_valid`), so the
//! `ParameterDomain` port has no caller.

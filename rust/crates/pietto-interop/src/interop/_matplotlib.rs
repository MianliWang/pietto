//! Mirror of `pietto.interop._matplotlib` (25 lines; Pietto 191f0eed): two admitted fields as
//! float64 on the caller's Axes. The drawing (`ax.plot`, `ax.scatter` of each column's
//! `to_numpy(zero_copy_only=False).astype("float64")`) is the shell's
//! [`Conversion::Line`](crate::interop::_common::Conversion::Line) and
//! [`Conversion::Scatter`](crate::interop::_common::Conversion::Scatter).

use crate::interop::_common::Kind;

/// The kinds plot_line and plot_scatter admit, and those they admit nullable too (D80.03,
/// PL.47).
pub const ADMITS: &[Kind] = &[Kind::Int, Kind::Float];
pub const NULLABLE: &[Kind] = &[Kind::Int, Kind::Float];

//! `tomllib._types`: the parser's type aliases (`ParseFloat` is not ported:
//! Pietto only ever passes the default `float`).

/// `Key = Tuple[str, ...]`.
pub type Key = Vec<String>;
/// `Pos = int`: a code-point index into the source.
pub type Pos = usize;

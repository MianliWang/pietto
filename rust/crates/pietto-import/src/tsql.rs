//! Offline migration of a single read-only SQL Server report into a checked target project.
use sqlparser::tokenizer::Span;

use crate::convert::Source;
use crate::refusal::{Located, Refusal};

mod review;
mod scan;
mod translate;

pub use review::review;
pub use scan::scan;

pub struct Scan {
    pub status: &'static str,
    pub queries: Option<usize>,
    pub batches: Vec<Batch>,
    pub refusal: Option<Refusal>,
}

pub struct Batch {
    pub start_line: usize,
    pub end_line: usize,
    pub status: &'static str,
    pub queries: Option<usize>,
    pub construct: Option<&'static str>,
}

pub struct Translation {
    pub sql: String,
    pub changes: Vec<Change>,
}

pub struct Change {
    pub rule: &'static str,
    pub construct: &'static str,
    pub span: Span,
}

pub fn prepare(
    sql: &str,
    target: &str,
    database: &str,
    sources: &[Source],
) -> Located<Translation> {
    let single = scan::single(sql)?;
    translate::translate(single, target, database, sources)
}

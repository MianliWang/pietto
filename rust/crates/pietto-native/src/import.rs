//! `pietto import compare-results`: `cli_main`'s arm for `ShellEnd::ImportCompare`. The readers
//! live in runtime crates that no compile crate reaches, so this file compares the two results
//! and the command runs again with what it found.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use pietto_cli_core::cli::{CompareFailure, CompareRequest, Compared, ResultFormat, SampleRow};
use pietto_results::compare::{Comparison, Refused, whole};

fn read(comparison: &mut Comparison<'_>, path: &str, format: &ResultFormat) -> Result<(), Refused> {
    let path = Path::new(path);
    match format {
        ResultFormat::Arrow => comparison.arrow(whole(path)?),
        ResultFormat::Csv(domains) => comparison.csv(whole(path)?, domains),
        #[cfg(feature = "duckdb")]
        ResultFormat::Parquet => {
            let read = pietto_drivers::duckdb::parquet_rows(path);
            let (columns, schema, batches) = read.map_err(|message| ("file_read", message))?;
            comparison.parquet(columns, schema, batches)
        }
        #[cfg(not(feature = "duckdb"))]
        ResultFormat::Parquet => Err((
            "file_read",
            "This build has no DuckDB to read a Parquet file with.".to_owned(),
        )),
    }
}

/// The two files compared, or what refuses one of them. `interrupted` ends the comparison.
pub(crate) fn compared(
    request: CompareRequest,
    interrupted: &dyn Fn() -> bool,
) -> Result<Compared, CompareFailure> {
    let mut comparison = Comparison::new(request.rounded, interrupted);
    for (path, format) in &request.files {
        read(&mut comparison, path, format).map_err(|(kind, message)| CompareFailure {
            kind,
            message,
            path: Some(path.clone()),
        })?;
    }
    let found = comparison.finish(request.samples);
    Ok(Compared {
        columns: found.columns,
        rows: found.rows,
        only: found.only,
        samples: found
            .samples
            .into_iter()
            .map(|sample| SampleRow {
                first: sample.first,
                count: sample.count,
                values: sample.values,
            })
            .collect(),
    })
}

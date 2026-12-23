//! `pietto contract draft --from` an Arrow or Parquet file: `cli_main`'s arm for
//! `ShellEnd::Contract`. The readers live in runtime crates that no compile crate reaches, so
//! this file reads the schemas and the command runs again with them.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_cli_core::cli::{ColumnSchema, FileSchema, Format};

fn read(path: &str, format: Format) -> Result<Vec<(String, String, bool)>, String> {
    match format {
        Format::Arrow => {
            let mut file = std::fs::File::open(path)
                .map_err(|_| "The file could not be opened.".to_owned())?;
            pietto_results::arrow_ipc_schema::ipc_columns(&mut file)
        }
        #[cfg(feature = "duckdb")]
        Format::Parquet => pietto_drivers::duckdb::parquet_columns(std::path::Path::new(path)),
        #[cfg(not(feature = "duckdb"))]
        Format::Parquet => Err("This build has no DuckDB to read a Parquet file with.".to_owned()),
    }
}

/// The schema of each file, or what refuses it.
pub(crate) fn schemas(files: Vec<(String, Format)>) -> Vec<FileSchema> {
    files
        .into_iter()
        .map(|(path, format)| {
            let columns = read(&path, format).map(|columns| {
                columns
                    .into_iter()
                    .map(|(name, duckdb_type, nullable)| ColumnSchema {
                        name,
                        duckdb_type,
                        nullable,
                    })
                    .collect()
            });
            FileSchema { path, columns }
        })
        .collect()
}

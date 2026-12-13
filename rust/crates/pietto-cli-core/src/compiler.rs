//! Mirror of `pietto.compiler` (`src/pietto/compiler.py`, 96 lines; Pietto 191f0eed): the bytes of
//! `pietto emit-sql --project ... --format json` without a subprocess. Python's `TypeError` for a
//! non-`str` argument is the binding's; here every argument is already a `str` (a `PyStr`, which
//! may hold lone surrogates).

use pietto_emit::_project::project_sql_emission_cli::{EXITS, run_project_emit_sql};
use pyvalue::{PyError, PyStr, pycat};

/// py: `compiler.py:31` — `VERIFIED`, `BLOCKED` or `INPUT_REJECTED`, and the complete JSON
/// document the command prints, final newline included.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SqlEmission {
    pub status: String,
    pub document: Vec<u8>,
}

/// py: `compiler.py:39` — compile one `table` or `query`, as `emit-sql --project` does.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises to the caller.
#[allow(clippy::too_many_arguments)] // Python's keywords, in their order
pub fn compile_sql(
    project: &PyStr,
    module: &PyStr,
    kind: &PyStr,
    name: &PyStr,
    dialect: &PyStr,
    emission_contract: &PyStr,
    literal_policy: &PyStr,
    rewrite_rules: &PyStr,
) -> Result<SqlEmission, PyError> {
    _emit(
        project,
        &[],
        &[
            ("module", module),
            ("kind", kind),
            ("name", name),
            ("dialect", dialect),
            ("emission_contract", emission_contract),
            ("literal_policy", literal_policy),
            ("rewrite_rules", rewrite_rules),
        ],
    )
}

/// py: `compiler.py:61` — compile every module-level table and query, exported or not, that the
/// given exact selectors match, as `emit-sql --project ... --all` does.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises to the caller (a batch owner whose module path is not
/// UTF-8).
#[allow(clippy::too_many_arguments)] // Python's keywords, in their order
pub fn compile_all_sql(
    project: &PyStr,
    dialect: &PyStr,
    emission_contract: &PyStr,
    module: Option<&PyStr>,
    kind: Option<&PyStr>,
    name: Option<&PyStr>,
    literal_policy: &PyStr,
    rewrite_rules: &PyStr,
) -> Result<SqlEmission, PyError> {
    let selectors = [("module", module), ("kind", kind), ("name", name)];
    let mut options: Vec<(&str, &PyStr)> = selectors
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .collect();
    options.extend([
        ("dialect", dialect),
        ("emission_contract", emission_contract),
        ("literal_policy", literal_policy),
        ("rewrite_rules", rewrite_rules),
    ]);
    _emit(project, &["--all"], &options)
}

/// py: `compiler.py:84` — the `--option=value` form keeps a value such as `-h`, `--` or `--all` a
/// value.
///
/// # Errors
/// The `UnicodeEncodeError` Python raises to the caller.
pub fn _emit(
    project: &PyStr,
    flags: &[&str],
    options: &[(&str, &PyStr)],
) -> Result<SqlEmission, PyError> {
    let mut arguments = vec![pycat!("--project=", project)];
    arguments.extend(flags.iter().map(|flag| PyStr::from(*flag)));
    for (key, value) in options {
        arguments.push(pycat!("--", key.replace('_', "-"), "=", value));
    }
    arguments.push(PyStr::from("--format=json"));
    let result = run_project_emit_sql(&arguments)?;
    let status = EXITS
        .iter()
        .find(|(_, code)| *code == result.exit_code)
        .map(|(status, _)| (*status).to_owned())
        .unwrap_or_else(|| panic!("KeyError: {}", result.exit_code));
    Ok(SqlEmission {
        status,
        document: result.stdout.clone(),
    })
}

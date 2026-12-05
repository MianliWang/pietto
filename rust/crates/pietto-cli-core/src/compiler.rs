//! Mirror of `pietto.compiler` (`src/pietto/compiler.py`, 96 lines; Pietto 191f0eed): the bytes of
//! `pietto emit-sql --project ... --format json` without a subprocess. Python's `TypeError` for a
//! non-`str` argument is the binding's; here every argument is already a `str`.

use pietto_emit::_project::project_sql_emission_cli::{EXITS, run_project_emit_sql};

/// py: `compiler.py:31` — `VERIFIED`, `BLOCKED` or `INPUT_REJECTED`, and the complete JSON
/// document the command prints, final newline included.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SqlEmission {
    pub status: String,
    pub document: Vec<u8>,
}

/// py: `compiler.py:39` — compile one `table` or `query`, as `emit-sql --project` does.
pub fn compile_sql(
    project: &str,
    module: &str,
    kind: &str,
    name: &str,
    dialect: &str,
    emission_contract: &str,
    literal_policy: &str,
) -> SqlEmission {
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
        ],
    )
}

/// py: `compiler.py:61` — compile every public table and query the given exact selectors match,
/// as `emit-sql --project ... --all` does.
pub fn compile_all_sql(
    project: &str,
    dialect: &str,
    emission_contract: &str,
    module: Option<&str>,
    kind: Option<&str>,
    name: Option<&str>,
    literal_policy: &str,
) -> SqlEmission {
    let selectors = [("module", module), ("kind", kind), ("name", name)];
    let mut options: Vec<(&str, &str)> = selectors
        .into_iter()
        .filter_map(|(key, value)| value.map(|value| (key, value)))
        .collect();
    options.extend([
        ("dialect", dialect),
        ("emission_contract", emission_contract),
        ("literal_policy", literal_policy),
    ]);
    _emit(project, &["--all"], &options)
}

/// py: `compiler.py:84` — the `--option=value` form keeps a value such as `-h`, `--` or `--all` a
/// value.
pub fn _emit(project: &str, flags: &[&str], options: &[(&str, &str)]) -> SqlEmission {
    let mut arguments = vec![format!("--project={project}")];
    arguments.extend(flags.iter().map(|flag| (*flag).to_owned()));
    for (key, value) in options {
        arguments.push(format!("--{}={value}", key.replace('_', "-")));
    }
    arguments.push("--format=json".to_owned());
    let result = run_project_emit_sql(&arguments);
    let status = EXITS
        .iter()
        .find(|(_, code)| *code == result.exit_code)
        .map(|(status, _)| (*status).to_owned())
        .unwrap_or_else(|| panic!("KeyError: {}", result.exit_code));
    SqlEmission {
        status,
        document: result.stdout.clone(),
    }
}

//! The rows cell tables against the oracle's reprs (CPython 3.13, Pietto 191f0eed:
//! `repr(sorted(MYSQL_FLOAT_KEY_CELLS))`, `repr(MYSQL_FLOAT_CELL_TABLES)`).
use pietto_emit::_project::project_sql_emission_rows::{
    Cell, MYSQL_FLOAT_CELL_TABLES, MYSQL_FLOAT_KEY_CELLS,
};
use pietto_emit::py::StrOrInt;

fn repr(cell: &Cell) -> String {
    match cell {
        Cell::Str(s) => format!("'{s}'"),
        Cell::Int(i) => i.to_string(),
        Cell::Tuple(items) if items.len() == 1 => format!("({},)", repr(&items[0])),
        Cell::Tuple(items) => format!(
            "({})",
            items.iter().map(repr).collect::<Vec<_>>().join(", ")
        ),
    }
}

#[test]
fn tables_match_the_oracle() {
    // A frozenset: compared as sets (the oracle sorted its tuples, here their reprs sort).
    let mut keys: Vec<String> = MYSQL_FLOAT_KEY_CELLS.iter().map(repr).collect();
    keys.sort();
    let mut expected = vec![
        "('group', ('F',))",
        "('group', ('F', 'F'))",
        "('group', ('F', 'N', 'F'))",
        "('group', ('H',))",
        "('group', ('H', 'H'))",
        "('group', ('H', 'N', 'H'))",
    ];
    expected.sort();
    assert_eq!(keys, expected);
    let tables = MYSQL_FLOAT_CELL_TABLES
        .iter()
        .map(|(kind, carriers)| {
            let items: Vec<String> = carriers
                .iter()
                .map(|c| match c {
                    StrOrInt::Str(s) => format!("'{s}'"),
                    StrOrInt::Int(i) => i.to_string(),
                })
                .collect();
            format!("'{kind}': ({})", items.join(", "))
        })
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(
        format!("{{{tables}}}"),
        "{'same_row': ('int', 'float', 'float'), 'inner': ('int', 'float', 64, 1000), 'left': ('int', 'float', 64, 1000), 'anti': ('int', 'float', 64, 1000)}"
    );
}

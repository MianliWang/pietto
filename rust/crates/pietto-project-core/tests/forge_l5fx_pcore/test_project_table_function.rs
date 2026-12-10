//! `tests/test_project_table_function.py`: a table-function input and its reader.

use crate::forge::{Project, SCHEMA_V2};

/// tests/test_project_table_function.py::test_only_the_occurrence_flag_separates_a_function_input_from_its_reader
///
/// `query n` over `as n` shares its nominal identity and positions with its function input; the
/// flag alone keeps both lineages, and only the reader is attributed as a declaration.
#[test]
fn test_only_the_occurrence_flag_separates_a_function_input_from_its_reader() {
    let main = "shape Row:\n    id: Int\nsource lhs: Row = postgres.table(\"lhs\")\n\
                query n:\n    from generate_series(1, 3, 1) as n\n    select:\n        n\n";
    let (_stages, semantic) = Project::new(
        "table_function_flag",
        &[("pietto.toml", SCHEMA_V2), ("main.pietto", main)],
    )
    .semantic();
    let facts = (semantic.module_attribution_facts.as_ref()).expect("attribution facts");
    let mut owners: Vec<_> = (facts.row_lineages.iter())
        .map(|lineage| lineage.owner.clone())
        .filter(|owner| owner.identity.declared_name == "n")
        .collect();
    owners.sort_by_key(|owner| !owner.table_function);
    let [function, reader] = &owners[..] else {
        panic!("two owners named n: {owners:?}")
    };
    assert_eq!(
        (function.table_function, reader.table_function),
        (true, false)
    );
    assert_ne!(function, reader);
    let unflagged = replace!(&**function; table_function = false).expect("a valid occurrence");
    assert_eq!(&unflagged, &**reader);
    assert_eq!(
        (function.block_local(), reader.block_local()),
        (true, false)
    );
    assert_eq!(
        [function, reader].map(|owner| facts.find_row_lineage(owner).len()),
        [1, 1]
    );
    let declared: Vec<_> = (facts.declarations.iter())
        .map(|declaration| declaration.identity.clone())
        .filter(|identity| identity.identity.declared_name == "n")
        .collect();
    assert_eq!(declared, std::slice::from_ref(reader));
}

//! The exact message changes in RG-SYNTAX-1, shared by the reporter and
//! formatter replay tests. Keep the recorded locations and recovery calls.

pub const EMPTY_QUERY: (&str, &str) = (
    "Unexpected ')'; expected a name.",
    "Unexpected ')'; expected a name. Omit the parentheses for a query without parameters, as in `query name:`.",
);
pub const TABLE_PARAMETERS: (&str, &str) = (
    "Unexpected '('; expected ':'.",
    "Unexpected '('; expected ':'. Only an entry query can declare parameters. Write `table name:` for a table.",
);
pub const OTHER_ALIAS: (&str, &str) = (" Name a select output with `name = expression`.", "");

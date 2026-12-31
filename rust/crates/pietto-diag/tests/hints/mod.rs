//! The exact message changes in RG-SYNTAX-1 and those of 0.2.10, shared by the reporter and
//! formatter replay tests. Keep the recorded locations and recovery calls.

use pietto_diag::python_words::CAST;

pub const EMPTY_QUERY: (&str, &str) = (
    "Unexpected ')'; expected a name.",
    "Unexpected ')'; expected a name. Omit the parentheses for a query without parameters, as in `query name:`.",
);

/// A recorded diagnostic with the words that its text has now. `null`, the retired spelling of
/// `None`, stands where `migrate`'s reader of old source stops at a `None`.
pub fn current(recorded: &str) -> String {
    let cast = format!("{CAST}.");
    let mut text = recorded.to_owned();
    // SQL's NULL behind the type of a field.
    for (word, hint) in [("", " Write `None`."), ("Unexpected 'null'; ", "")] {
        let typed = format!("{word}expected 'derive', 'ensure', '@' or end of line.");
        text = text.replace(&(typed.clone() + hint), &(typed + " Write `T | None`."));
    }
    for (old, new) in [
        (
            "the project, `from \"file.pietto\" import (name)`",
            "the project, each with its kind: `from \"file.pietto\" import (source name)`",
        ),
        (
            "Use 'Float(value)' or 'Decimal(value, precision, scale)'; other conversions remain \
             unsupported.",
            cast.as_str(),
        ),
        ("Write `Float(value)`.", cast.as_str()),
        (" of WITH (EXPLICIT_MODULES projects).", " of WITH."),
        ("`from x` (EXPLICIT_MODULES projects).", "`from x`."),
        (
            "line below it (EXPLICIT_MODULES projects).",
            "line below it.",
        ),
        (
            "`scalar x.c` (EXPLICIT_MODULES projects).",
            "`scalar x.c` (EXPLICIT_MODULES projects). A test that also reads the outer row is \
             `any(u.id == o.id for u in users)`, in a single file too.",
        ),
    ] {
        text = text.replace(old, new);
    }
    if text.contains("Unexpected 'None'") {
        return text;
    }
    (text.replace("'not', 'null' or 'None'", "'not' or 'None'"))
        .replace("'null' or 'None'", "'None'")
}

pub const TABLE_PARAMETERS: (&str, &str) = (
    "Unexpected '('; expected ':'.",
    "Unexpected '('; expected ':'. Only an entry query can declare parameters. Write `table name:` for a table.",
);
pub const OTHER_ALIAS: (&str, &str) = (" Name a select output with `name = expression`.", "");

/// What else can stand since 0.2.10 in the place of a recorded diagnostic. The code, the place and
/// the order stay.
pub fn renewed(recorded: &str) -> Option<String> {
    let (head, rest) = recorded.split_once("message=")?;
    let (message, place) = rest.split_once(", location=")?;
    let place = place.rsplit_once(", suggestion=")?.0;
    let message = message.trim_matches(['"', '\'']);
    let first = message.split_once(". ").map_or(message, |(first, _)| first);
    let first = first.trim_end_matches('.');
    let ends = |token: &&str| message.starts_with(&format!("Unexpected {token}"));
    let text = if message.contains("; a relation body lists from, ") {
        // A body without its indentation was read as clauses out of their order.
        "Expected an indented block after ':'.".to_owned()
    } else if message.starts_with("Unexpected '='") {
        // `=` between two values in a call, in parentheses or in the test of a conditional.
        format!(
            "{first}. Compare with `==`; `=` only names a select output, a let binding or a type \
             argument."
        )
    } else if message.contains(" Every `if` has its ") && !["end of", "','", "')'"].iter().any(ends)
    {
        // The `else` is there, or its value is: a value that ends without one keeps the hint.
        format!("{first}.")
    } else {
        return None;
    };
    Some(format!(
        "{head}message=\"{text}\", location={place}, suggestion=None)"
    ))
}

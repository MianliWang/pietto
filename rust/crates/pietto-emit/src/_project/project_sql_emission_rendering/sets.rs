//! Set operations and their numbered operands.

use super::*;
use pietto_semantic::semantic::decimal_types::DecimalType;

/// The collation of the texts of a walk on PostgreSQL. A column that has the collation `default`
/// takes that of the edge key which it is compared with, and an index of the key serves no other.
const WALK_COLLATE: &str = " COLLATE \"default\"";

fn previous_distance(
    w: &mut _Writer<'_>,
    unit: &SetBody,
    reference: &Subject,
    distance: &SetColumn,
) -> Raises<()> {
    let symbol = unit
        .symbol
        .as_ref()
        .ok_or_else(|| unrenderable("recursive name"))?;
    w.identifier(
        &symbol.name,
        "walk_scope",
        &Subject::from(&unit.body.r#ref()),
    )?;
    w.syntax(".", "qualifier", reference)?;
    w.identifier(
        &distance.label,
        "walk_distance",
        &Subject::from(&distance.export.r#ref()),
    )
}

/// py: `_project/project_sql_emission_rendering.py:1869`: one operand, a wrapper SELECT over
/// its producer's complete terminal, labelled with the SET-owned output labels.
pub fn _set_operand_select(
    w: &mut _Writer<'_>,
    unit: &Arc<SetBody>,
    operand: &SetOperandBody,
    numbered: bool,
    tag: Option<usize>,
) -> Raises<()> {
    let reference = Subject::from(&operand.operand.r#ref());
    let alias = operand.symbol.name.as_str();
    let recursive = unit.kind == SetOperationKind::RecursiveUnion;
    let width = unit.columns.len() / 2;
    if !recursive {
        w.syntax("(", "set_operand_open", &reference)?;
    }
    w.syntax("SELECT ", "select", &reference)?;
    if operand.columns.len() != operand.inputs.len() || operand.columns.len() != unit.columns.len()
    {
        return Err(unrenderable("set operand width"));
    }
    for (position, ((column, input), output)) in operand
        .columns
        .iter()
        .zip(&operand.inputs)
        .zip(&unit.columns)
        .enumerate()
    {
        let subject = Subject::from(&input.r#ref());
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        let none = (column.realization.as_deref()).is_some_and(rows::_typed_null);
        if recursive && position == 2 * width && operand.position == 1 {
            previous_distance(w, unit, &reference, output)?;
            w.syntax(" + 1", "walk_increment", &subject)?;
        } else if none || recursive && (width..2 * width).contains(&position) {
            let null = setting::untyped_null(w.family(), &output.realization, unit.r#final)
                .ok_or_else(|| unrenderable("set operand type"))?;
            w.syntax(&null, "set_null", &subject)?;
        } else {
            // Each engine determines the type of the working table from
            // the seed. Widen it before visiting a larger destination.
            if recursive {
                w.syntax("CAST(", "set_cast_open", &subject)?;
            }
            set_operand_value(w, unit, (operand, position), (column, output), &subject)?;
            if recursive {
                let varchar;
                let is_text = output.realization.tag == "Text";
                let close = match w.family() {
                    "postgres" if is_text => " AS pg_catalog.text)",
                    "mysql" if is_text => {
                        // The first arm alone fixes MySQL's working width.
                        // Use the maximum over both validated representations.
                        let width = output
                            .realization
                            .domain
                            .get("max_characters")
                            .and_then(rows::int_wide)
                            .filter(|n| (0..=rows::MYSQL_VARCHAR_CHARACTERS).contains(n))
                            .ok_or_else(|| unrenderable("recursive text width"))?;
                        varchar = format!(" AS CHAR({}) CHARACTER SET utf8mb4)", width.max(1));
                        &varchar
                    }
                    "mysql" => " AS SIGNED)",
                    "postgres" => {
                        match output
                            .realization
                            .storage
                            .get("kind")
                            .and_then(|v| match v {
                                pyvalue::json::Value::Str(s) => s.as_str(),
                                _ => None,
                            }) {
                            Some("pg_int2") => " AS pg_catalog.int2)",
                            Some("pg_int4") => " AS pg_catalog.int4)",
                            Some("pg_int8") => " AS pg_catalog.int8)",
                            _ => return Err(unrenderable("recursive integer carrier")),
                        }
                    }
                    _ => return Err(unrenderable("recursive target")),
                };
                w.syntax(close, "set_cast_close", &subject)?;
                if is_text && w.family() == "postgres" {
                    w.syntax(WALK_COLLATE, "walk_collate", &subject)?;
                } else {
                    w.collate(is_text, &subject)?;
                }
            }
        }
        // PostgreSQL shows the row of one operand. A grouped set adds the zero to its groups.
        w.one_zero(
            !grouped_set(w, unit) && merges_floats(unit) && float_column(output),
            &subject,
        )?;
        w.syntax(" AS ", "alias", &subject)?;
        let label = if numbered_set(w, unit) || grouped_set(w, unit) {
            inner_label(unit, output)
        } else {
            output.label.clone()
        };
        w.identifier(&label, "label", &Subject::from(&output.export.r#ref()))?;
    }
    told_of_set(w, unit, alias, Some(operand), false)?;
    if numbered {
        let reads = operand.columns.iter().zip(&operand.inputs);
        let reads = reads.map(|(column, input)| {
            let terminal = Subject::from(&column.terminal);
            (
                column.name.as_str(),
                Subject::from(&input.r#ref()),
                terminal,
                (column.realization.as_deref()).is_some_and(rows::own_collation),
            )
        });
        set_number(w, unit, &reference, alias, reads)?;
    }
    set_tag(w, &reference, tag)?;
    w.syntax(" FROM ", "from", &reference)?;
    match &operand.producer {
        Producer::Source(bound) => {
            let source = operand
                .source
                .as_ref()
                .ok_or_else(|| unrenderable("set operand source"))?;
            let relation = Subject::from(&source.r#ref());
            w.identifier(&bound.namespace, "set_namespace", &relation)?;
            w.syntax(".", "set_qualifier", &relation)?;
            w.identifier(&bound.name, "set_relation", &relation)?;
        }
        Producer::Unit(producer) => {
            w.unit_read(producer, "set_reference", &unit_subject(producer)?)?;
        }
        Producer::Unnest(_) => return Err(unrenderable("set operand producer")),
    }
    w.syntax(" AS ", "set_alias", &reference)?;
    w.identifier(alias, "set_scope", &reference)?;
    if let Producer::Unit(producer) = &operand.producer {
        w.copy_columns(producer)?;
    }
    if !recursive {
        return w.syntax(")", "set_operand_close", &reference);
    }
    if operand.position == 1 {
        let symbol = unit
            .symbol
            .as_ref()
            .ok_or_else(|| unrenderable("recursive name"))?;
        let relation = Subject::from(&unit.body.r#ref());
        w.syntax(" INNER JOIN ", "walk_join", &reference)?;
        w.identifier(&symbol.name, "walk_input", &relation)?;
        w.syntax(" ON ", "walk_on", &reference)?;
        for (index, key) in operand.columns.iter().skip(width).enumerate() {
            if index > 0 {
                w.syntax(" AND ", "walk_and", &reference)?;
            }
            if index == width {
                let depth = unit
                    .columns
                    .get(2 * width)
                    .ok_or_else(|| unrenderable("recursive depth"))?;
                previous_distance(w, unit, &reference, depth)?;
                w.syntax(" < ", "walk_bound", &reference)?;
            } else {
                let vertex = &unit.columns[index];
                w.identifier(&symbol.name, "walk_scope", &relation)?;
                w.syntax(".", "qualifier", &reference)?;
                w.identifier(
                    &vertex.label,
                    "walk_vertex",
                    &Subject::from(&vertex.export.r#ref()),
                )?;
                let text = vertex.realization.tag == "Text";
                w.collate(text && w.family() == "mysql", &reference)?;
                w.syntax(" = ", "walk_equal", &reference)?;
            }
            w.identifier(alias, "set_input_scope", &reference)?;
            w.syntax(".", "set_input_qualifier", &reference)?;
            w.identifier(&key.name, "set_input_column", &Subject::from(&key.terminal))?;
        }
    }
    Ok(())
}

/// The end of the CAST of a column of an operand to the digits of the set. PostgreSQL gives an
/// INTERSECT or EXCEPT the type of its first operand. A UNION of other digits has a type without
/// any, but where the plan drops the operands that give no row it has the digits of the one left.
fn set_digits(
    w: &_Writer<'_>,
    unit: &SetBody,
    operand: &SetOperandBody,
    column: &StageColumn,
    output: &SetColumn,
    guarded: bool,
) -> Option<String> {
    let first = std::ptr::eq(operand, &**unit.operands.first()?);
    if w.family() != "postgres" || unit.kind != SetOperationKind::Union && !first {
        return None;
    }
    let digits = |of: &rows::Realization| rows::_decimal_parameters("postgres", of);
    let (precision, scale) = digits(&output.realization)?;
    let own = column.realization.as_deref().and_then(digits);
    // The implicit NULL arm of a filter's CASE loses even a checked column's typmod.
    (own != Some((precision, scale)) || guarded && column.open_digits())
        .then(|| rows::decimal_cast("postgres", DecimalType { precision, scale }))
}

/// The value that an operand reads for a set column, in the column's type.
fn set_operand_value(
    w: &mut _Writer<'_>,
    unit: &Arc<SetBody>,
    (operand, position): (&SetOperandBody, usize),
    (column, output): (&StageColumn, &SetColumn),
    subject: &Subject,
) -> Raises<()> {
    let counted = mysql_counted(w, unit);
    // Inside a statement MySQL makes such a set's column NOT NULL when the column of one
    // operand is, and then reads NULL as 0 or ''. IF keeps the type and is nullable.
    // server fault: null-as-a-value-in-a-set
    let nullable = counted && may_be_null(output);
    if nullable {
        w.syntax("IF(TRUE, ", "set_nullable_open", subject)?;
    }
    let own = column.realization.as_deref();
    let conversion = setting::operand_conversion(w.family(), own, &output.realization);
    if let Some([open, _]) = &conversion {
        w.syntax(open, "set_cast_open", subject)?;
    }
    let site = (std::ptr::from_ref(operand) as usize, position);
    let tests = w.guards.checked.get(&site).cloned();
    let digits = set_digits(w, unit, operand, column, output, tests.is_some())
        .filter(|_| conversion.is_none());
    if digits.is_some() {
        w.syntax("CAST(", "set_type_open", subject)?;
    }
    let label = unit.r#final && enums::native(own);
    // Beside a TINYINT, MySQL gives a UNION of a YEAR the smaller type.
    // server fault: year-cut-in-a-union
    let char = (label.then_some(ReadCast::Label)).or(column.char_source());
    guarded(w, tests.as_ref(), "", subject, |w| {
        w.char_open(char, subject)?;
        w.identifier(&operand.symbol.name, "set_input_scope", subject)?;
        w.syntax(".", "set_input_qualifier", subject)?;
        w.identifier(
            &column.name,
            "set_input_column",
            &Subject::from(&column.terminal),
        )?;
        w.char_close(char, subject)
    })?;
    if let Some(digits) = digits {
        w.syntax(&digits, "set_type_close", subject)?;
    }
    let compares =
        unit.kind != SetOperationKind::Union || unit.quantifier == SetOperationQuantifier::Distinct;
    let inputs: Vec<_> = output
        .inputs
        .iter()
        .map(|c| c.realization.as_deref().filter(|r| !rows::_typed_null(r)))
        .collect();
    // `WALK_COLLATE` follows the text of a walk.
    let walk = unit.kind == SetOperationKind::RecursiveUnion && w.family() == "postgres";
    let takes =
        !walk && rows::set_collates(w.family(), compares, column.realization.as_deref(), &inputs);
    w.collate(takes, subject)?;
    if let Some([_, close]) = &conversion {
        w.syntax(close, "set_cast_close", subject)?;
    }
    if nullable {
        w.syntax(", NULL)", "set_nullable_close", subject)?;
    }
    Ok(())
}

/// Whether MySQL computes this set as an INTERSECT or EXCEPT, in a table that keeps the
/// removed rows beside a hidden counter.
pub(super) fn mysql_counted(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql"
        && matches!(
            unit.kind,
            SetOperationKind::Intersect | SetOperationKind::Except
        )
        && !grouped_set(w, unit)
}

/// Whether MySQL SQL numbers the copies of the rows of this set.
// server fault: copies-lost-in-a-spilled-set
fn numbered_set(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql"
        && unit.kind != SetOperationKind::Union
        && unit.quantifier == SetOperationQuantifier::All
}

/// Whether MySQL SQL writes this set as a GROUP BY of the UNION ALL of its operands. MySQL's own
/// UNION DISTINCT, INTERSECT and EXCEPT can keep `-0.0` and `0.0` apart:
/// b-sheet4/r2/engines/sets.txt.
fn grouped_set(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql" && merges_floats(unit)
}

/// Whether a row of this set stands for equal rows of its operands and holds a Float.
pub(super) fn merges_floats(unit: &SetBody) -> bool {
    (unit.kind, unit.quantifier) != (SetOperationKind::Union, SetOperationQuantifier::All)
        && unit.columns.iter().any(|column| float_column(column))
}

fn float_column(column: &SetColumn) -> bool {
    column.realization.tag == "Float"
}

/// The name of a set column inside its derived table: a final set's labels can differ only in
/// case, which MySQL takes for one name there.
fn inner_label(unit: &SetBody, column: &SetColumn) -> String {
    if unit.r#final {
        format!("c{}", column.ordinal)
    } else {
        column.label.clone()
    }
}

/// Whether an operand may give this set column a NULL.
fn may_be_null(column: &SetColumn) -> bool {
    (column.inputs.iter()).any(|read| {
        (read.realization.as_ref()).is_none_or(|r| r.nullable != BoolOrStr::Bool(false))
    })
}

/// Whether the operands that an EXCEPT removes give a column as None alone. MySQL would store it
/// as a binary text in their UNION ALL, and give the column of the whole set that type.
fn removed_none(unit: &SetBody, position: usize) -> bool {
    (unit.operands.iter().skip(1)).all(|operand| {
        (operand.columns.get(position))
            .and_then(|column| column.realization.as_deref())
            .is_some_and(rows::_typed_null)
    })
}

/// A last column, the number of each row among its equals. It has a name in a grouped set alone,
/// where the GROUP BY reads it.
fn set_number<'a>(
    w: &mut _Writer<'_>,
    unit: &SetBody,
    reference: &Subject,
    alias: &str,
    reads: impl Iterator<Item = (&'a str, Subject, Subject, bool)>,
) -> Raises<()> {
    w.syntax(
        ", ROW_NUMBER() OVER (PARTITION BY ",
        "set_number_open",
        reference,
    )?;
    let grouped = grouped_set(w, unit);
    for (position, ((name, subject, terminal, collated), column)) in
        reads.zip(&unit.columns).enumerate()
    {
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        w.identifier(alias, "set_number_scope", &subject)?;
        w.syntax(".", "set_number_qualifier", &subject)?;
        w.identifier(name, "set_number_column", &terminal)?;
        w.collate(collated, &subject)?;
        if grouped && float_column(column) {
            w.syntax(ONE_ZERO, "set_zero", &subject)?;
        }
    }
    w.syntax(")", "set_number_close", reference)?;
    if grouped {
        w.syntax(" AS ", "alias", reference)?;
        w.identifier(SET_NUMBER, "set_number_label", reference)?;
    }
    Ok(())
}

/// The columns of a grouped set beside its own `c0`, `c1`, ...: the operand of each row, and the
/// number of the row among its equals there.
const SET_TAG: &str = "s";
const SET_NUMBER: &str = "n";

/// `, <operand> AS s`, the last column of a grouped INTERSECT or EXCEPT operand.
fn set_tag(w: &mut _Writer<'_>, reference: &Subject, tag: Option<usize>) -> Raises<()> {
    let Some(tag) = tag else { return Ok(()) };
    w.syntax(&format!(", {tag} AS "), "set_tag_open", reference)?;
    w.identifier(SET_TAG, "set_tag_label", reference)
}

/// `GROUP BY` every column of a grouped set, and what the tags of its groups must be.
fn set_group(w: &mut _Writer<'_>, unit: &SetBody, alias: &str) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let read = |w: &mut _Writer<'_>, name: &str, subject: &Subject| {
        w.identifier(alias, "set_group_scope", subject)?;
        w.syntax(".", "set_group_qualifier", subject)?;
        w.identifier(name, "set_group_column", subject)
    };
    w.syntax(" GROUP BY ", "set_group_open", &reference)?;
    for (position, column) in unit.columns.iter().enumerate() {
        let subject = Subject::from(&column.source.r#ref());
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        read(w, &inner_label(unit, column), &subject)?;
        if float_column(column) {
            w.syntax(ONE_ZERO, "set_zero", &subject)?;
        }
    }
    if numbered_set(w, unit) {
        w.syntax(", ", "separator", &reference)?;
        read(w, SET_NUMBER, &reference)?;
    }
    let last = unit.operands.len();
    let tests = match unit.kind {
        SetOperationKind::Union | SetOperationKind::RecursiveUnion => Vec::new(),
        SetOperationKind::Except => vec![("MAX(", ") = 1".to_owned())],
        // A row of every operand: the first tag, each between and the last.
        SetOperationKind::Intersect => (1..=last)
            .map(|tag| match tag {
                1 => ("MIN(", ") = 1".to_owned()),
                _ if tag == last => ("MAX(", format!(") = {last}")),
                _ => ("MAX(", format!(" = {tag}) = 1")),
            })
            .collect(),
    };
    for (position, (open, close)) in tests.iter().enumerate() {
        let word = if position == 0 { " HAVING " } else { " AND " };
        w.syntax(&format!("{word}{open}"), "set_having_open", &reference)?;
        read(w, SET_TAG, &reference)?;
        w.syntax(close, "set_having_close", &reference)?;
    }
    Ok(())
}

/// `SELECT [DISTINCT ]<alias>.<column> AS <label>, ...`: the columns of a set from a derived
/// table, labelled as the set's own (`outer`) or as inside it.
fn set_derived_columns(
    w: &mut _Writer<'_>,
    unit: &Arc<SetBody>,
    alias: &str,
    distinct: bool,
    outer: bool,
) -> Raises<()> {
    w.syntax("SELECT ", "select", &Subject::from(&unit.body.r#ref()))?;
    if distinct {
        w.syntax("DISTINCT ", "distinct", &Subject::from(&unit.body.r#ref()))?;
    }
    for (position, column) in unit.columns.iter().enumerate() {
        let subject = Subject::from(&column.source.r#ref());
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        let inner = inner_label(unit, column);
        // A Float column is no GROUP BY key itself: the group shows one of its values.
        let member = outer && grouped_set(w, unit) && float_column(column);
        if member {
            w.syntax("ANY_VALUE(", "set_member_open", &subject)?;
        }
        if !outer && removed_none(unit, position) {
            w.syntax("NULL", "set_null", &subject)?;
        } else {
            w.identifier(alias, "set_derived_scope", &subject)?;
            w.syntax(".", "set_derived_qualifier", &subject)?;
            w.identifier(&inner, "set_derived_column", &subject)?;
        }
        if member {
            w.syntax(")", "set_member_close", &subject)?;
        }
        w.one_zero(member, &subject)?;
        w.syntax(" AS ", "alias", &subject)?;
        let export = Subject::from(&column.export.r#ref());
        w.identifier(if outer { &column.label } else { &inner }, "label", &export)?;
    }
    let grouped = outer && grouped_set(w, unit);
    told_of_set(w, unit, alias, None, grouped)
}

/// py: `_project/project_sql_emission_rendering.py:1904`: one SET unit, an explicit left fold
/// of operand SELECTs: `((o0) OP (o1)) OP (o2)`.
pub fn _set_select(w: &mut _Writer<'_>, unit: &Arc<SetBody>) -> Raises<()> {
    if unit.kind == SetOperationKind::RecursiveUnion
        && (unit.r#final
            || unit.quantifier != SetOperationQuantifier::Distinct
            || unit.operands.len() != 2
            || pietto_ast::syntax_admission::recursive_width(unit.columns.len()).is_none()
            || unit
                .columns
                .iter()
                .take(unit.columns.len() / 2)
                .zip(unit.columns.iter().skip(unit.columns.len() / 2))
                .any(|(v, k)| {
                    !matches!(v.realization.tag.as_str(), "Int" | "Text")
                        || v.realization.tag != k.realization.tag
                })
            || unit
                .columns
                .get(2 * (unit.columns.len() / 2))
                .is_some_and(|depth| depth.realization.tag != "Int"))
    {
        return Err(unrenderable("recursive set shape"));
    }
    let reference = Subject::from(&unit.body.r#ref());
    let counted = mysql_counted(w, unit);
    // server fault: hashed-set-out-of-memory
    w.needs.sets |= counted;
    // MySQL forgets that a row stood there more than once when the set outgrows its buffer, so
    // ALL numbers equal rows and compares the numbers with DISTINCT.
    let numbered = numbered_set(w, unit);
    let grouped = grouped_set(w, unit);
    // server fault: set-read-more-than-once
    // Only a full scan of that table skips the removed rows; a second reader, an index lookup
    // and a one-row read do not. So a CTE selects from the set as a derived table, and MySQL's
    // largest LIMIT, which keeps every row, makes MySQL give the CTE a plain table of its own.
    // In the table of a MySQL UNION DISTINCT an index lookup finds no NULL, and a semijoin takes
    // different rows for one, so a CTE takes the rows of a UNION ALL with SELECT DISTINCT.
    // server fault: null-missed-in-a-distinct-union, rows-of-a-distinct-union-taken-for-one
    let distinct = w.family() == "mysql"
        && unit.kind == SetOperationKind::Union
        && unit.quantifier == SetOperationQuantifier::Distinct
        && !unit.r#final
        && !grouped;
    let derived = counted && (numbered || !unit.r#final) || distinct || grouped;
    let alias = format!("u{}", unit.index);
    if derived {
        set_derived_columns(w, unit, &alias, distinct, true)?;
        w.syntax(" FROM (", "set_derived_open", &reference)?;
    }
    let (kind, quantifier) = match (numbered, distinct) {
        _ if grouped => (SetOperationKind::Union, SetOperationQuantifier::All),
        (true, _) => (unit.kind, SetOperationQuantifier::Distinct),
        (_, true) => (unit.kind, SetOperationQuantifier::All),
        _ => (unit.kind, unit.quantifier),
    };
    let operator = format!(" {} ", setting::operator_spelling(kind, quantifier));
    // The operands that an EXCEPT takes away share a tag.
    let tag = |position: usize| match unit.kind {
        _ if !grouped => None,
        SetOperationKind::Union | SetOperationKind::RecursiveUnion => None,
        SetOperationKind::Intersect => Some(position),
        SetOperationKind::Except => Some(position.min(2)),
    };
    let (first, others) = (unit.operands.split_first()).ok_or_else(|| unrenderable("empty set"))?;
    if numbered && unit.kind == SetOperationKind::Except && others.len() > 1 {
        // `a - b - c` takes the duplicates of b and those of c away: both are numbered as one.
        _set_operand_select(w, unit, first, true, tag(1))?;
        w.syntax(&operator, "set_operator", &reference)?;
        w.syntax("(", "set_union_open", &reference)?;
        set_derived_columns(w, unit, &alias, false, false)?;
        let names: Vec<String> = (unit.columns.iter())
            .map(|c| inner_label(unit, c))
            .collect();
        let reads = (unit.columns.iter().zip(&names)).map(|(column, name)| {
            let subject = Subject::from(&column.source.r#ref());
            (name.as_str(), subject.clone(), subject, false)
        });
        set_number(w, unit, &reference, &alias, reads)?;
        set_tag(w, &reference, tag(2))?;
        w.syntax(" FROM (", "set_derived_open", &reference)?;
        for (position, operand) in others.iter().enumerate() {
            if position > 0 {
                w.syntax(" UNION ALL ", "set_union_operator", &reference)?;
            }
            _set_operand_select(w, unit, operand, false, None)?;
        }
        w.syntax(") AS ", "set_derived_close", &reference)?;
        w.identifier(&alias, "set_derived_alias", &reference)?;
        w.syntax(")", "set_union_close", &reference)?;
    } else {
        for _ in 1..others.len() {
            w.syntax("(", "set_fold_open", &reference)?;
        }
        _set_operand_select(w, unit, first, numbered, tag(1))?;
        for (position, operand) in others.iter().enumerate() {
            w.syntax(&operator, "set_operator", &reference)?;
            _set_operand_select(w, unit, operand, numbered, tag(position + 2))?;
            if position + 1 < others.len() {
                w.syntax(")", "set_fold_close", &reference)?;
            }
        }
    }
    if derived {
        w.syntax(") AS ", "set_derived_close", &reference)?;
        w.identifier(&alias, "set_derived_alias", &reference)?;
    }
    if grouped {
        set_group(w, unit, &alias)?;
    }
    let checked =
        w.family() == "mysql" && !unit.r#final && setting::converts_checked(w.family(), unit);
    if derived && counted || checked {
        w.syntax(
            " LIMIT 18446744073709551615",
            "set_derived_limit",
            &reference,
        )?;
    }
    Ok(())
}

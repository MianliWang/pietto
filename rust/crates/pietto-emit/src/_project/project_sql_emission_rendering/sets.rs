//! Set operations and their numbered operands.

use super::*;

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
    let counted = mysql_counted(w, unit);
    w.syntax("(", "set_operand_open", &reference)?;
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
        // Inside a statement MySQL makes such a set's column NOT NULL when the column of one
        // operand is, and then reads NULL as 0 or ''. IF keeps the type and is nullable.
        let nullable = counted && may_be_null(output);
        if nullable {
            w.syntax("IF(TRUE, ", "set_nullable_open", &subject)?;
        }
        w.char_open(column.char_source(), &subject)?;
        w.identifier(alias, "set_input_scope", &subject)?;
        w.syntax(".", "set_input_qualifier", &subject)?;
        w.identifier(
            &column.name,
            "set_input_column",
            &Subject::from(&column.terminal),
        )?;
        w.char_close(column.char_source(), &subject)?;
        if nullable {
            w.syntax(", NULL)", "set_nullable_close", &subject)?;
        }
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
    w.syntax(")", "set_operand_close", &reference)
}

/// Whether MySQL computes this set as an INTERSECT or EXCEPT, in a table that keeps the
/// removed rows beside a hidden counter.
pub(super) fn mysql_counted(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql" && unit.kind != SetOperationKind::Union && !grouped_set(w, unit)
}

/// Whether MySQL SQL numbers the copies of the rows of this set.
fn numbered_set(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql"
        && unit.kind != SetOperationKind::Union
        && unit.quantifier == SetOperationQuantifier::All
}

/// Whether MySQL SQL writes this set as a GROUP BY of the UNION ALL of its operands. MySQL's own
/// UNION DISTINCT, INTERSECT and EXCEPT can keep `-0.0` and `0.0` apart, and over `x + 0e0`
/// they show `0.0` for rows that all hold `-0.0`: b-sheet4/r2/engines/sets.txt.
fn grouped_set(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql" && mysql_grouped(unit)
}

/// `grouped_set` in a MySQL statement.
pub(super) fn mysql_grouped(unit: &SetBody) -> bool {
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

/// A last column, the number of each row among its equals. It has a name in a grouped set alone,
/// where the GROUP BY reads it.
fn set_number<'a>(
    w: &mut _Writer<'_>,
    unit: &SetBody,
    reference: &Subject,
    alias: &str,
    reads: impl Iterator<Item = (&'a str, Subject, Subject)>,
) -> Raises<()> {
    w.syntax(
        ", ROW_NUMBER() OVER (PARTITION BY ",
        "set_number_open",
        reference,
    )?;
    let grouped = grouped_set(w, unit);
    for (position, ((name, subject, terminal), column)) in reads.zip(&unit.columns).enumerate() {
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        w.identifier(alias, "set_number_scope", &subject)?;
        w.syntax(".", "set_number_qualifier", &subject)?;
        w.identifier(name, "set_number_column", &terminal)?;
        if grouped && float_column(column) {
            w.syntax(CANONICAL_ZERO, "set_zero", &subject)?;
        }
    }
    w.syntax(")", "set_number_close", reference)?;
    if grouped {
        w.syntax(" AS ", "alias", reference)?;
        w.identifier(SET_NUMBER, "set_number_label", reference)?;
    }
    Ok(())
}

/// What makes `-0.0` and `0.0` one key of a MySQL temporary table or sort.
const CANONICAL_ZERO: &str = " + 0e0";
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
            w.syntax(CANONICAL_ZERO, "set_zero", &subject)?;
        }
    }
    if numbered_set(w, unit) {
        w.syntax(", ", "separator", &reference)?;
        read(w, SET_NUMBER, &reference)?;
    }
    let last = unit.operands.len();
    let tests = match unit.kind {
        SetOperationKind::Union => Vec::new(),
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
        w.identifier(alias, "set_derived_scope", &subject)?;
        w.syntax(".", "set_derived_qualifier", &subject)?;
        w.identifier(&inner, "set_derived_column", &subject)?;
        if member {
            w.syntax(")", "set_member_close", &subject)?;
        }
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
    let reference = Subject::from(&unit.body.r#ref());
    let counted = mysql_counted(w, unit);
    w.needs.sets |= counted;
    // MySQL forgets that a row stood there more than once when the set outgrows its buffer, so
    // ALL numbers equal rows and compares the numbers with DISTINCT.
    let numbered = numbered_set(w, unit);
    let grouped = grouped_set(w, unit);
    // Only a full scan of that table skips the removed rows; a second reader, an index lookup
    // and a one-row read do not. So a CTE selects from the set as a derived table, and MySQL's
    // largest LIMIT, which keeps every row, makes MySQL give the CTE a plain table of its own.
    // An index lookup in the table of a MySQL UNION DISTINCT finds no NULL, so a CTE that may
    // hold one takes the rows of a UNION ALL with SELECT DISTINCT.
    let distinct = w.family() == "mysql"
        && unit.kind == SetOperationKind::Union
        && unit.quantifier == SetOperationQuantifier::Distinct
        && !unit.r#final
        && !grouped
        && unit.columns.iter().any(|column| may_be_null(column));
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
        SetOperationKind::Union => None,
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
            (name.as_str(), subject.clone(), subject)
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
    if derived && counted {
        w.syntax(
            " LIMIT 18446744073709551615",
            "set_derived_limit",
            &reference,
        )?;
    }
    Ok(())
}

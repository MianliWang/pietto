//! Set operations and their numbered operands.

use super::*;

/// py: `_project/project_sql_emission_rendering.py:1869`: one operand, a wrapper SELECT over
/// its producer's complete terminal, labelled with the SET-owned output labels.
pub fn _set_operand_select(
    w: &mut _Writer<'_>,
    unit: &SetBody,
    operand: &SetOperandBody,
    numbered: bool,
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
        w.identifier(alias, "set_input_scope", &subject)?;
        w.syntax(".", "set_input_qualifier", &subject)?;
        w.identifier(
            &column.name,
            "set_input_column",
            &Subject::from(&column.terminal),
        )?;
        if nullable {
            w.syntax(", NULL)", "set_nullable_close", &subject)?;
        }
        w.syntax(" AS ", "alias", &subject)?;
        let label = if numbered_set(w, unit) {
            inner_label(unit, output)
        } else {
            output.label.clone()
        };
        w.identifier(&label, "label", &Subject::from(&output.export.r#ref()))?;
    }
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
        set_number(w, &reference, alias, reads)?;
    }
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
fn mysql_counted(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql" && unit.kind != SetOperationKind::Union
}

/// Whether MySQL SQL numbers the copies of the rows of this set.
fn numbered_set(w: &_Writer<'_>, unit: &SetBody) -> bool {
    mysql_counted(w, unit) && unit.quantifier == SetOperationQuantifier::All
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

/// A last column without a name, which nothing reads: the number of each row among its equals.
fn set_number<'a>(
    w: &mut _Writer<'_>,
    reference: &Subject,
    alias: &str,
    reads: impl Iterator<Item = (&'a str, Subject, Subject)>,
) -> Raises<()> {
    w.syntax(
        ", ROW_NUMBER() OVER (PARTITION BY ",
        "set_number_open",
        reference,
    )?;
    for (position, (name, subject, terminal)) in reads.enumerate() {
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        w.identifier(alias, "set_number_scope", &subject)?;
        w.syntax(".", "set_number_qualifier", &subject)?;
        w.identifier(name, "set_number_column", &terminal)?;
    }
    w.syntax(")", "set_number_close", reference)
}

/// `SELECT [DISTINCT ]<alias>.<column> AS <label>, ...`: the columns of a set from a derived
/// table, labelled as the set's own (`outer`) or as inside it.
fn set_derived_columns(
    w: &mut _Writer<'_>,
    unit: &SetBody,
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
        w.identifier(alias, "set_derived_scope", &subject)?;
        w.syntax(".", "set_derived_qualifier", &subject)?;
        w.identifier(&inner, "set_derived_column", &subject)?;
        w.syntax(" AS ", "alias", &subject)?;
        let export = Subject::from(&column.export.r#ref());
        w.identifier(if outer { &column.label } else { &inner }, "label", &export)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1904`: one SET unit, an explicit left fold
/// of operand SELECTs: `((o0) OP (o1)) OP (o2)`.
pub fn _set_select(w: &mut _Writer<'_>, unit: &SetBody) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let counted = mysql_counted(w, unit);
    // MySQL forgets that a row stood there more than once when the set outgrows its buffer, so
    // ALL numbers equal rows and compares the numbers with DISTINCT.
    let numbered = numbered_set(w, unit);
    // Only a full scan of that table skips the removed rows; a second reader, an index lookup
    // and a one-row read do not. So a CTE selects from the set as a derived table, and MySQL's
    // largest LIMIT, which keeps every row, makes MySQL give the CTE a plain table of its own.
    // An index lookup in the table of a MySQL UNION DISTINCT finds no NULL, so a CTE that may
    // hold one takes the rows of a UNION ALL with SELECT DISTINCT.
    let distinct = w.family() == "mysql"
        && unit.kind == SetOperationKind::Union
        && unit.quantifier == SetOperationQuantifier::Distinct
        && !unit.r#final
        && unit.columns.iter().any(|column| may_be_null(column));
    let derived = counted && (numbered || !unit.r#final) || distinct;
    let alias = format!("u{}", unit.index);
    if derived {
        set_derived_columns(w, unit, &alias, distinct, true)?;
        w.syntax(" FROM (", "set_derived_open", &reference)?;
    }
    let quantifier = match (numbered, distinct) {
        (true, _) => SetOperationQuantifier::Distinct,
        (_, true) => SetOperationQuantifier::All,
        _ => unit.quantifier,
    };
    let operator = format!(" {} ", setting::operator_spelling(unit.kind, quantifier));
    let (first, others) = (unit.operands.split_first()).ok_or_else(|| unrenderable("empty set"))?;
    if numbered && unit.kind == SetOperationKind::Except && others.len() > 1 {
        // `a - b - c` takes the duplicates of b and those of c away: both are numbered as one.
        _set_operand_select(w, unit, first, true)?;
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
        set_number(w, &reference, &alias, reads)?;
        w.syntax(" FROM (", "set_derived_open", &reference)?;
        for (position, operand) in others.iter().enumerate() {
            if position > 0 {
                w.syntax(" UNION ALL ", "set_union_operator", &reference)?;
            }
            _set_operand_select(w, unit, operand, false)?;
        }
        w.syntax(") AS ", "set_derived_close", &reference)?;
        w.identifier(&alias, "set_derived_alias", &reference)?;
        w.syntax(")", "set_union_close", &reference)?;
    } else {
        for _ in 1..others.len() {
            w.syntax("(", "set_fold_open", &reference)?;
        }
        _set_operand_select(w, unit, first, numbered)?;
        for (position, operand) in others.iter().enumerate() {
            w.syntax(&operator, "set_operator", &reference)?;
            _set_operand_select(w, unit, operand, numbered)?;
            if position + 1 < others.len() {
                w.syntax(")", "set_fold_close", &reference)?;
            }
        }
    }
    if derived {
        w.syntax(") AS ", "set_derived_close", &reference)?;
        w.identifier(&alias, "set_derived_alias", &reference)?;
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

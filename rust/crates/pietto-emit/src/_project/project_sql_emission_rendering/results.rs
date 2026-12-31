//! Result bodies: ORDER BY and LIMIT.

use super::*;
use crate::_project::project_sql_emission_results as resulting;
use crate::_project::project_sql_emission_results::{
    LimitValue, ResultOrder, ResultOrderItem, SORTED, grouped_outputs, keyed_rows, sorted_output,
};

/// py: `_project/project_sql_emission_rendering.py:1679`: one result body: DISTINCT, the
/// carried visible tuple, ORDER BY and LIMIT, over the definition's closed projection stage.
pub fn _result_select(w: &mut _Writer<'_>, body: &Arc<RowResultBody>) -> Raises<()> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    let scan = &body.scan;
    let alias = scan.symbol.name.as_str();
    let reference = Subject::from(
        &body
            .boundaries
            .first()
            .ok_or_else(|| unrenderable("result boundary"))?
            .r#ref(),
    );
    // Phase88 88A R3 (`docs/language.md`, Rewrite rules): a DISTINCT over input already
    // distinct, the site of an R3 record of the request's checked rewrite, is a plain SELECT.
    let distinct = (body.distinct.as_ref())
        .filter(|distinct| {
            !w.rewritten(
                pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRule::R3,
                distinct.distinct.as_project().map(|d| &d.r#ref),
            )
        })
        .map(|distinct| Subject::from(&distinct.distinct.r#ref()));
    // A MySQL DISTINCT groups by its columns, as GROUP BY does, where it compares one of them by
    // another value, and so does one that must not come from the keys of an index, or whose rows
    // MySQL must sort (`SORTED`).
    // server fault: distinct-rows-in-the-order-of-a-table
    let family = w.family();
    let unit_of = Unit::Result(body.clone());
    // GROUP BY has another value than such a column, so that MySQL reads the rows for it.
    let compared = (body.columns.iter()).any(
        |c| matches!(c, R::ResultColumn(c) if rows::mysql_shown_key(family, &c.read).is_some()),
    );
    // The labels that the last SELECT shows are no key of its ORDER BY.
    let labels = body.r#final
        && (body.columns.iter())
            .any(|c| matches!(c, R::ResultColumn(c) if enums::ordered(&c.read)));
    let shown = compared || labels;
    let misread = distinct.is_some() && !compared && misread_distinct(w.ast, family, body);
    // MySQL sorts DISTINCT rows only by what their SELECT writes, and drops the equal ones along an
    // index only where it writes the bare column, so the outer SELECT casts them.
    let casts = (body.columns.iter()).any(|c| {
        matches!(c, R::ResultColumn(c) if rows::shown_cast(&unit_of, &c.read, &c.column).is_some())
    });
    let last = w.unhinted && distinct.is_some() && !shown && !misread;
    let sorted = last && body.order.is_some();
    let again = sorted && body.limit.is_some() || last && (sorted || casts) && !keyed_rows(body);
    let grouped = (distinct.as_ref()).filter(|_| shown || misread || sorted && !again);
    let outer_row = distinct.is_some() && grouped.is_none() && w.guards.row_only(&unit_of);
    let again = again || outer_row;
    w.syntax("SELECT ", "select", &reference)?;
    if again {
        for (position, column) in body.columns.iter().enumerate() {
            let R::ResultColumn(c) = column else {
                return Err(unrenderable("sorted nested column"));
            };
            let export = Subject::from(&c.export.plan_ref());
            if position > 0 {
                w.syntax(", ", "separator", &export)?;
            }
            let char = rows::shown_cast(&unit_of, &c.read, &c.column);
            w.char_open(char, &export)?;
            sorted_column(w, position, &export)?;
            w.char_close(char, &export)?;
            w.syntax(" AS ", "alias", &export)?;
            w.identifier(&c.label, "label", &export)?;
        }
        if outer_row {
            told_items(w, &unit_of, SORTED, |w, position| {
                sorted_column(w, position, &reference)
            })?;
        }
        w.syntax(" FROM (", "sorted_open", &reference)?;
        w.syntax("SELECT ", "select", &reference)?;
    }
    if let Some(distinct) = &distinct
        && grouped.is_none()
    {
        w.syntax("DISTINCT ", "distinct", distinct)?;
    }
    let read = |w: &mut _Writer<'_>, position: usize, c: &resulting::ResultColumn| {
        let export = Subject::from(&c.export.plan_ref());
        let scope = Subject::from(&c.projection_port.plan_ref());
        let char = rows::shown_cast(&unit_of, &c.read, &c.column).filter(|_| !again);
        w.char_open(char, &export)?;
        w.identifier(alias, "result_carry_scope", &scope)?;
        w.syntax(".", "result_carry_qualifier", &export)?;
        w.passed(&unit_of, position, &c.read, "result_carry_column")?;
        w.char_close(char, &export)
    };
    for (position, column) in body.columns.iter().enumerate() {
        let (export, projection_port) = match column {
            R::ResultColumn(c) => (&c.export, &c.projection_port),
            R::ResultGroupColumn(c) => (&c.export, &c.projection_port),
        };
        let export = Subject::from(&export.plan_ref());
        let projection_port = Subject::from(&projection_port.plan_ref());
        if position > 0 {
            w.syntax(", ", "separator", &export)?;
        }
        let c = match column {
            R::ResultGroupColumn(c) => {
                _carriers(
                    w,
                    &c.carriers,
                    alias,
                    "result_carry_scope",
                    &projection_port,
                    None,
                )?;
                continue;
            }
            R::ResultColumn(c) => c,
        };
        if grouped.is_some() || body.distinct.is_some() && family == "postgres" {
            w.shown_key(&c.read, false, &export, |w| read(w, position, c))?;
            w.shown_text(&c.read, &export)?;
        } else {
            read(w, position, c)?;
        }
        // Also where R3 writes the DISTINCT as a plain SELECT, whose one row can hold `-0.0`.
        w.one_zero(
            body.distinct.is_some() && rows::float_column(&c.read),
            &export,
        )?;
        w.syntax(" AS ", "alias", &export)?;
        if again {
            w.identifier(&format!("c{position}"), "sorted_name", &export)?;
        } else {
            w.identifier(&c.label, "label", &export)?;
        }
    }
    if let Some(ordinal) = &body.ordinal {
        w.syntax(
            ", ",
            "separator",
            &Subject::from(&ordinal.order.order.r#ref()),
        )?;
        _ordinal(w, ordinal, &scan.body)?;
    }
    if !outer_row {
        told_items(w, &unit_of, alias, |w, position| {
            match body.columns.get(position) {
                Some(R::ResultColumn(c)) => read(w, position, c),
                _ => Err(unrenderable("bare result")),
            }
        })?;
    }
    let stage = Subject::from(&scan.body.block.r#ref());
    w.syntax(" FROM ", "from", &stage)?;
    let unit = Unit::Row(scan.body.clone());
    if inline_body(&unit) {
        // A capturing let's projection is the derived relation it orders.
        w.syntax("(", "inline_open", &stage)?;
        _unit_select(w, &unit)?;
        w.syntax(")", "inline_close", &stage)?;
    } else {
        w.unit_read(&unit, "stage_reference", &stage)?;
    }
    let boundary = Subject::from(&scan.boundary.r#ref());
    w.syntax(" AS ", "alias", &boundary)?;
    w.identifier(alias, "result_scope", &boundary)?;
    w.copy_columns(&unit)?;
    if let Some(distinct) = grouped {
        w.syntax(" GROUP BY ", "distinct_group_by", distinct)?;
        for (position, output) in grouped_outputs(body, sorted).into_iter().enumerate() {
            let Some(R::ResultColumn(c)) = body.columns.get(output) else {
                return Err(unrenderable("grouped nested column"));
            };
            let export = Subject::from(&c.export.plan_ref());
            if position > 0 {
                w.syntax(", ", "distinct_separator", &export)?;
            }
            let port = Subject::from(&c.projection_port.plan_ref());
            w.identifier(alias, "distinct_scope", &port)?;
            w.syntax(".", "distinct_qualifier", &export)?;
            w.identifier(
                &c.read.name,
                "distinct_column",
                &Subject::from(&c.read.terminal),
            )?;
            w.key_mark(&c.read, &export)?;
        }
        kept_keys(w, &unit_of, alias, distinct)?;
        if misread {
            // To count the rows MySQL must read them.
            w.syntax(" HAVING COUNT(*) > 0", "distinct_having", distinct)?;
        }
    }
    if let Some(order) = &body.order {
        sort_rows(w, body, order, &|w, item, reference| {
            let cast = (distinct.as_ref())
                .and_then(|_| resulting::distinct_order_cast(&unit_of, body, item));
            let read = |w: &mut _Writer<'_>| {
                w.char_open(cast, reference)?;
                w.enum_order(&item.read, reference, |w| {
                    w.identifier(alias, "order_scope", &Subject::from(&item.port.plan_ref()))?;
                    w.syntax(".", "order_qualifier", reference)?;
                    w.identifier(
                        &item.read.name,
                        "order_column",
                        &Subject::from(&item.read.terminal),
                    )
                })?;
                w.char_close(cast, reference)
            };
            match grouped {
                // `sort_key` writes the COLLATE of a key that stands as it is.
                Some(_) if rows::mysql_shown_key(family, &item.read).is_none() => read(w),
                Some(_) => w.shown_key(&item.read, false, reference, read),
                None => {
                    read(w)?;
                    // PostgreSQL orders a DISTINCT by its columns as they are written.
                    let shown = distinct.is_some() && rows::float_column(&item.read);
                    w.one_zero(shown, reference)
                }
            }
        })?;
    }
    if let Some(limit) = &body.limit {
        let reference = Subject::from(&limit.limit.r#ref());
        if resulting::settled_limit(body) {
            w.settled.insert(reference.clone());
        }
        w.syntax(" LIMIT ", "limit", &reference)?;
        match &limit.value {
            LimitValue::Static(value) => {
                w.emit(&value.to_string(), "literal", "limit_value", &reference)?;
            }
            LimitValue::Parameter(read) => w.count(read)?,
        }
    }
    if again {
        w.syntax(") AS ", "sorted_close", &reference)?;
        w.identifier(SORTED, "sorted_table", &reference)?;
        if let Some(order) = body.order.as_ref().filter(|_| sorted) {
            sort_rows(w, body, order, &|w, item, reference| {
                let output =
                    sorted_output(body, item).ok_or_else(|| unrenderable("sorted column"))?;
                w.enum_order(&item.read, reference, |w| {
                    sorted_column(w, output, reference)
                })
            })?;
        }
    }
    Ok(())
}

fn sorted_column(w: &mut _Writer<'_>, output: usize, subject: &Subject) -> Raises<()> {
    w.identifier(SORTED, "sorted_scope", subject)?;
    w.syntax(".", "sorted_qualifier", subject)?;
    w.identifier(&format!("c{output}"), "sorted_column", subject)
}

/// The ORDER BY of `body`, whose keys `key` writes.
fn sort_rows(
    w: &mut _Writer<'_>,
    body: &RowResultBody,
    order: &ResultOrder,
    key: &dyn Fn(&mut _Writer<'_>, &ResultOrderItem, &Subject) -> Raises<()>,
) -> Raises<()> {
    let reference = Subject::from(&order.order.r#ref());
    w.syntax(" ORDER BY ", "order_by", &reference)?;
    for item in &order.items {
        let reference = Subject::from(&item.item.r#ref());
        if item.position != 0 {
            w.syntax(", ", "order_separator", &reference)?;
        }
        let start = w.offset;
        let never_none = item.read.realization().nullable_false()
            || body.scan.body.tested_not_none(w.ast, &item.read);
        sort_key(
            w,
            &mut |w| key(w, item, &reference),
            (Some(item.read.realization()), never_none),
            (direction(&item.direction)?, "order_direction"),
            item.nulls.is_first(),
            &reference,
        )?;
        w.enclose("order_item", &reference, start);
    }
    Ok(())
}

/// The SQL of a sort direction.
pub(super) fn direction(direction: &str) -> Raises<&'static str> {
    match direction {
        "asc" => Ok(" ASC"),
        "desc" => Ok(" DESC"),
        _ => Err(unrenderable("order direction")),
    }
}

/// One ORDER BY item: `key`, the binary COLLATE of a Text of a collation of its own, the
/// direction with its role, and what places None on the target where the key is not `never_none`.
pub(super) fn sort_key(
    w: &mut _Writer<'_>,
    key: &mut dyn FnMut(&mut _Writer<'_>) -> Raises<()>,
    (realization, never_none): (Option<&Realization>, bool),
    (direction, role): (&str, &str),
    nulls_first: bool,
    reference: &Subject,
) -> Raises<()> {
    let dialect = if w.family() == "mysql" {
        NullOrderDialect::MySql
    } else {
        NullOrderDialect::PostgreSql
    };
    let (test, place) =
        null_order_sql(dialect, direction == " DESC", nulls_first, !never_none).sql_parts();
    if let Some(test) = test {
        key(w)?;
        w.syntax(&format!("{test}, "), "order_null_prefix", reference)?;
    }
    key(w)?;
    w.collate(realization.is_some_and(rows::own_collation), reference)?;
    w.syntax(direction, role, reference)?;
    if !place.is_empty() {
        w.syntax(place, "order_nulls", reference)?;
    }
    Ok(())
}

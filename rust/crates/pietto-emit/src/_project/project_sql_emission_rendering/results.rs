//! Result bodies: ORDER BY and LIMIT.

use super::*;
use crate::_project::project_sql_emission_results::LimitValue;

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
    w.syntax("SELECT ", "select", &reference)?;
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
    // A MySQL DISTINCT with a Float groups by its columns, as GROUP BY does, and so does one that
    // must not come from the keys of an index.
    let family = w.family();
    let float = (body.columns.iter())
        .any(|c| matches!(c, R::ResultColumn(c) if rows::mysql_float_key(family, &c.read)));
    let grouped = (distinct.as_ref()).filter(|_| float || misread_distinct(w.ast, family, body));
    if let Some(distinct) = &distinct
        && grouped.is_none()
    {
        w.syntax("DISTINCT ", "distinct", distinct)?;
    }
    let unit_of = Unit::Result(body.clone());
    let read = |w: &mut _Writer<'_>, position: usize, c: &resulting::ResultColumn| {
        let export = Subject::from(&c.export.plan_ref());
        let scope = Subject::from(&c.projection_port.plan_ref());
        w.identifier(alias, "result_carry_scope", &scope)?;
        w.syntax(".", "result_carry_qualifier", &export)?;
        w.passed(&unit_of, position, &c.read, "result_carry_column")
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
        match grouped {
            Some(_) => w.shown_key(&c.read, &export, |w| read(w, position, c))?,
            None => read(w, position, c)?,
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(&c.label, "label", &export)?;
    }
    if let Some(ordinal) = &body.ordinal {
        w.syntax(
            ", ",
            "separator",
            &Subject::from(&ordinal.order.order.r#ref()),
        )?;
        _ordinal(w, ordinal)?;
    }
    told_items(w, &unit_of, alias, |w, position| {
        match body.columns.get(position) {
            Some(R::ResultColumn(c)) => read(w, position, c),
            _ => Err(unrenderable("bare result")),
        }
    })?;
    let reference = Subject::from(&scan.body.block.r#ref());
    w.syntax(" FROM ", "from", &reference)?;
    let unit = Unit::Row(scan.body.clone());
    if inline_body(&unit) {
        // A capturing let's projection is the derived relation it orders.
        w.syntax("(", "inline_open", &reference)?;
        _unit_select(w, &unit)?;
        w.syntax(")", "inline_close", &reference)?;
    } else {
        w.unit_read(&unit, "stage_reference", &reference)?;
    }
    let boundary = Subject::from(&scan.boundary.r#ref());
    w.syntax(" AS ", "alias", &boundary)?;
    w.identifier(alias, "result_scope", &boundary)?;
    w.copy_columns(&unit)?;
    if let Some(distinct) = grouped {
        w.syntax(" GROUP BY ", "distinct_group_by", distinct)?;
        for (position, column) in body.columns.iter().enumerate() {
            let R::ResultColumn(c) = column else {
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
            w.key_zero(&c.read, &export)?;
        }
        kept_keys(w, &unit_of, alias, distinct)?;
        if !float {
            // To count the rows MySQL must read them.
            w.syntax(" HAVING COUNT(*) > 0", "distinct_having", distinct)?;
        }
    }
    if let Some(order) = &body.order {
        w.syntax(
            " ORDER BY ",
            "order_by",
            &Subject::from(&order.order.r#ref()),
        )?;
        for item in &order.items {
            let reference = Subject::from(&item.item.r#ref());
            if item.position != 0 {
                w.syntax(", ", "order_separator", &reference)?;
            }
            let start = w.offset;
            let operation = item
                .integer_key
                .map(|op| resulting::key_tokens(op, w.family()));
            if let Some((before, _, _)) = &operation {
                w.syntax(before, "order_math_open", &reference)?;
            }
            let read = |w: &mut _Writer<'_>| {
                w.identifier(alias, "order_scope", &Subject::from(&item.port.plan_ref()))?;
                w.syntax(".", "order_qualifier", &reference)?;
                w.identifier(
                    &item.read.name,
                    "order_column",
                    &Subject::from(&item.read.terminal),
                )
            };
            match grouped {
                Some(_) => w.shown_key(&item.read, &reference, read)?,
                None => read(w)?,
            }
            if let Some((_, literal, after)) = operation {
                if let Some((operator, amount)) = literal {
                    w.syntax(&operator, "order_math_operator", &reference)?;
                    w.emit(
                        &amount.to_string(),
                        "literal",
                        "order_math_value",
                        &reference,
                    )?;
                }
                w.syntax(&after, "order_math_close", &reference)?;
            }
            w.syntax(
                &format!(" {}", direction(&item.direction)?),
                "order_direction",
                &reference,
            )?;
            w.enclose("order_item", &reference, start);
        }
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
    Ok(())
}

/// `resulting.DIRECTIONS[direction]`.
pub(super) fn direction(direction: &str) -> Raises<&'static str> {
    resulting::DIRECTIONS
        .iter()
        .find(|(d, _)| *d == direction)
        .map(|(_, spelling)| *spelling)
        .ok_or_else(|| unrenderable("order direction"))
}

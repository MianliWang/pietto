//! Re-read of result bodies.

use super::*;
use crate::_project::project_sql_emission_results::{LimitValue, settled_limit};

/// `{"asc": " ASC", "desc": " DESC"}[direction]`.
pub(super) fn direction(direction: &str) -> Check<&'static str> {
    match direction {
        "asc" => Ok(" ASC"),
        "desc" => Ok(" DESC"),
        _ => Err("KeyError: direction"),
    }
}

impl RowBytes<'_> {
    fn result_output(
        &mut self,
        body: &Arc<RowResultBody>,
        position: usize,
        alias: &str,
    ) -> Check<()> {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let Some(R::ResultColumn(c)) = body.columns.get(position) else {
            return Err("ValueError: result output");
        };
        self.ident(
            "result_carry_scope",
            &sub(&c.projection_port.plan_ref()),
            alias,
        )?;
        self.syn("result_carry_qualifier", &sub(&c.export.plan_ref()), ".")?;
        self.passed(
            "result_carry_column",
            &Unit::Result(body.clone()),
            position,
            &c.read,
        )
    }

    pub(super) fn result_select(&mut self, body: &Arc<RowResultBody>) -> Check<()> {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let scan = &body.scan;
        let alias = scan.symbol.name.as_str();
        let first = body
            .boundaries
            .first()
            .ok_or("IndexError: result boundary")?;
        self.syn("select", &sub(&first.r#ref()), "SELECT ")?;
        // Phase88 88A R3's form: an R3 site's DISTINCT over input already distinct is a
        // plain SELECT.
        let distinct = (body.distinct.as_ref())
            .filter(|distinct| {
                !(distinct.distinct.as_project()).is_some_and(|d| {
                    self.rewrite.is_some_and(|rewrite| {
                        rewrite.rewrites(ProjectSQLRewriteRule::R3, &d.r#ref)
                    })
                })
            })
            .map(|distinct| sub(&distinct.distinct.r#ref()));
        // MySQL groups a DISTINCT with a Float by all of its columns, and one that must not come
        // from the keys of an index.
        let has_float = (body.columns.iter())
            .any(|column| matches!(column, R::ResultColumn(c) if self.float_key(&c.read)));
        let grouped =
            distinct.is_some() && (has_float || misread_distinct(self.ast, self.family, body));
        if let Some(distinct) = distinct.as_ref().filter(|_| !grouped) {
            self.syn("distinct", distinct, "DISTINCT ")?;
        }
        for (position, column) in body.columns.iter().enumerate() {
            match column {
                R::ResultGroupColumn(c) => {
                    if position > 0 {
                        self.syn("separator", &sub(&c.export.plan_ref()), ", ")?;
                    }
                    if body.distinct.is_some() && !self.pg() {
                        return Err("ValueError: DISTINCT over a nested group");
                    }
                    let subject = sub(&c.projection_port.plan_ref());
                    self.carriers(&c.carriers, alias, "result_carry_scope", &subject, None)?;
                }
                R::ResultColumn(c) => {
                    let export = sub(&c.export.plan_ref());
                    if position > 0 {
                        self.syn("separator", &export, ", ")?;
                    }
                    let float = grouped && self.float_key(&c.read);
                    if float {
                        self.syn("float_key_open", &export, "ANY_VALUE(")?;
                    }
                    self.result_output(body, position, alias)?;
                    if float {
                        self.syn("float_key_close", &export, ")")?;
                    }
                    self.syn("alias", &export, " AS ")?;
                    self.ident("label", &export, &c.label)?;
                }
            }
        }
        if let Some(ordinal) = &body.ordinal {
            // The private ordinal of a collected terminal: never in a DISTINCT SELECT,
            // where it would make every row distinct.
            if body.distinct.is_some()
                || !body
                    .order
                    .as_ref()
                    .is_some_and(|order| Arc::ptr_eq(order, &ordinal.order))
            {
                return Err("ValueError: ordinal placement");
            }
            self.syn("separator", &sub(&ordinal.order.order.r#ref()), ", ")?;
            self.ordinal(ordinal)?;
        }
        self.told_items(&Unit::Result(body.clone()), alias, |r, position| {
            r.result_output(body, position, alias)
        })?;
        let stage = sub(&scan.body.block.r#ref());
        let unit = Unit::Row(scan.body.clone());
        self.syn("from", &stage, " FROM ")?;
        let mut copied = false;
        if _inline_body(&unit) {
            self.syn("inline_open", &stage, "(")?;
            self.unit_select(&unit)?;
            self.syn("inline_close", &stage, ")")?;
        } else {
            copied = self.unit_read(&unit, "stage_reference", &stage)?;
        }
        let boundary = sub(&scan.boundary.r#ref());
        self.syn("alias", &boundary, " AS ")?;
        self.ident("result_scope", &boundary, alias)?;
        self.copy_columns(&unit, copied)?;
        if let Some(distinct) = distinct.as_ref().filter(|_| grouped) {
            self.syn("distinct_group_by", distinct, " GROUP BY ")?;
            for (position, column) in body.columns.iter().enumerate() {
                let R::ResultColumn(c) = column else {
                    return Err("ValueError: DISTINCT over a nested group");
                };
                let export = sub(&c.export.plan_ref());
                if position > 0 {
                    self.syn("distinct_separator", &export, ", ")?;
                }
                self.ident("distinct_scope", &sub(&c.projection_port.plan_ref()), alias)?;
                self.syn("distinct_qualifier", &export, ".")?;
                self.ident("distinct_column", &sub(&c.read.terminal), &c.read.name)?;
                if self.float_key(&c.read) {
                    self.syn("float_key_zero", &export, " + 0e0")?;
                }
            }
            self.kept_keys(&Unit::Result(body.clone()), alias, distinct)?;
            if !has_float {
                self.syn("distinct_having", distinct, " HAVING COUNT(*) > 0")?;
            }
        }
        if let Some(order) = &body.order {
            self.syn("order_by", &sub(&order.order.r#ref()), " ORDER BY ")?;
            for item in &order.items {
                let reference = sub(&item.item.r#ref());
                if item.position != 0 {
                    self.syn("order_separator", &reference, ", ")?;
                }
                let start = self.t.offset;
                // Every key is a quoted carried column of the stage alias: a bare ordinal
                // or an output label cannot pass here.
                let operation = item.integer_key.map(|op| {
                    crate::_project::project_sql_emission_results::key_tokens(op, self.family)
                });
                if let Some((before, _, _)) = &operation {
                    self.syn("order_math_open", &reference, before)?;
                }
                let float = grouped && self.float_key(&item.read);
                if float {
                    self.syn("float_key_open", &reference, "ANY_VALUE(")?;
                }
                self.ident("order_scope", &sub(&item.port.plan_ref()), alias)?;
                self.syn("order_qualifier", &reference, ".")?;
                self.ident("order_column", &sub(&item.read.terminal), &item.read.name)?;
                if float {
                    self.syn("float_key_close", &reference, ")")?;
                }
                if let Some((_, literal, after)) = operation {
                    if let Some((operator, amount)) = literal {
                        self.syn("order_math_operator", &reference, &operator)?;
                        self.t.take(
                            "literal",
                            "order_math_value",
                            &reference,
                            Some(&amount.to_string()),
                            false,
                        )?;
                    }
                    self.syn("order_math_close", &reference, &after)?;
                }
                if item.nulls.is_some() {
                    return Err("ValueError: NULL posture spelling");
                }
                self.syn("order_direction", &reference, direction(&item.direction)?)?;
                self.span("order_item", &reference, start);
            }
        }
        if let Some(limit) = &body.limit {
            let reference = sub(&limit.limit.r#ref());
            self.syn("limit", &reference, " LIMIT ")?;
            if settled_limit(body) {
                self.settled.insert(reference.clone());
            }
            if let Some(read) = limit.parameter() {
                return self.count(read);
            }
            // `limit.limit.value`: a compiled boundary holds its static value too.
            let value = match &limit.limit {
                OrCompiled::Project(l) => l.value.ok_or("TypeError: static limit value")?,
                OrCompiled::Compiled(l) => l.value.ok_or("TypeError: static limit value")?,
            };
            if value < 0 {
                return Err("ValueError: static limit value");
            }
            let expected = value.to_string();
            let (token, ..) =
                self.t
                    .take("literal", "limit_value", &reference, Some(&expected), false)?;
            // `re.fullmatch(r"0|[1-9][0-9]*", token)`.
            let canonical = token == "0"
                || (token.bytes().all(|b| b.is_ascii_digit()) && !token.starts_with('0'));
            if !canonical
                || token.parse::<i64>().ok() != Some(value)
                || !matches!(limit.value, LimitValue::Static(actual) if actual == value)
            {
                return Err("ValueError: static limit spelling");
            }
        }
        Ok(())
    }
}

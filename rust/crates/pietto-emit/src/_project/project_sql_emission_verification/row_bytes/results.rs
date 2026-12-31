//! Re-read of result bodies.

use super::*;
use crate::_project::project_sql_emission_results::{
    LimitValue, ResultLimit, ResultOrder, ResultOrderItem, SORTED, distinct_order_cast,
    grouped_outputs, keyed_rows, settled_limit, sorted_output,
};

/// `{"asc": " ASC", "desc": " DESC"}[direction]`.
pub(super) fn direction(direction: &str) -> Check<&'static str> {
    match direction {
        "asc" => Ok(" ASC"),
        "desc" => Ok(" DESC"),
        _ => Err("KeyError: direction"),
    }
}

impl RowBytes<'_> {
    /// Whether a key that may be None needs a text to put None at the `nulls_first` end.
    /// PostgreSQL sorts NULL as the greatest value and MySQL as the least. A key that the query's
    /// WHERE `tested` is never None whatever its type.
    pub(super) fn placed(
        &self,
        (realization, tested): (Option<&Realization>, bool),
        direction: &str,
        nulls_first: bool,
    ) -> bool {
        let own_first = (direction == " DESC") == self.pg();
        let never_none =
            tested || realization.is_some_and(|r| r.nullable == BoolOrStr::Bool(false));
        !never_none && nulls_first != own_first
    }

    /// One ORDER BY item: the key, its direction, and what the family needs where `placed`.
    pub(super) fn sort_key(
        &mut self,
        key: &mut dyn FnMut(&mut Self) -> Check<()>,
        none: (Option<&Realization>, bool),
        (direction, role): (&str, &str),
        nulls_first: bool,
        reference: &RenderSubject,
    ) -> Check<()> {
        let placed = self.placed(none, direction, nulls_first);
        if placed && !self.pg() {
            key(self)?;
            let test = if nulls_first {
                " IS NULL DESC, "
            } else {
                " IS NULL, "
            };
            self.syn("order_null_prefix", reference, test)?;
        }
        key(self)?;
        self.collate(self.collated_key(none.0), reference)?;
        self.syn(role, reference, direction)?;
        if placed && self.pg() {
            let place = if nulls_first {
                " NULLS FIRST"
            } else {
                " NULLS LAST"
            };
            self.syn("order_nulls", reference, place)?;
        }
        Ok(())
    }

    /// `sorted` tells that an outer SELECT reads the rows of this one, sorts and casts them.
    fn result_output(
        &mut self,
        body: &Arc<RowResultBody>,
        position: usize,
        alias: &str,
        sorted: bool,
    ) -> Check<()> {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let Some(R::ResultColumn(c)) = body.columns.get(position) else {
            return Err("ValueError: result output");
        };
        let (unit, export) = (Unit::Result(body.clone()), sub(&c.export.plan_ref()));
        let char = rows::shown_cast(&unit, &c.read, &c.column).filter(|_| !sorted);
        self.char_open(char, &export)?;
        self.ident(
            "result_carry_scope",
            &sub(&c.projection_port.plan_ref()),
            alias,
        )?;
        self.syn("result_carry_qualifier", &export, ".")?;
        self.passed("result_carry_column", &unit, position, &c.read)?;
        self.char_close(char, &export)
    }

    pub(super) fn result_select(&mut self, body: &Arc<RowResultBody>) -> Check<()> {
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let scan = &body.scan;
        let alias = scan.symbol.name.as_str();
        let first = body
            .boundaries
            .first()
            .ok_or("IndexError: result boundary")?;
        let reference = sub(&first.r#ref());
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
        // MySQL groups a DISTINCT by all of its columns where ANY_VALUE shows one of them, and one
        // that must not come from the keys of an index. It sorts the DISTINCT rows of its last SELECT
        // after it has them: as groups, or outside a derived table, where it also casts a DATETIME.
        let compared = (body.columns.iter()).any(
            |column| matches!(column, R::ResultColumn(c) if self.any_value(&c.read).is_some()),
        );
        let shown = compared
            || (body.columns.iter()).any(|column| {
                matches!(column, R::ResultColumn(c) if body.r#final && enums::ordered(&c.read))
            });
        // One that GROUP BY compares as it stands can still come from the keys of an index.
        let misread =
            distinct.is_some() && !compared && misread_distinct(self.ast, self.family, body);
        let whole = Unit::Result(body.clone());
        let casts = (body.columns.iter())
            .any(|column| matches!(column, R::ResultColumn(c) if rows::shown_cast(&whole, &c.read, &c.column).is_some()));
        let last = self.unhinted && distinct.is_some() && !shown && !misread;
        let sorted = last && body.order.is_some();
        let again =
            sorted && body.limit.is_some() || last && (sorted || casts) && !keyed_rows(body);
        let grouped = distinct.is_some() && shown || misread || sorted && !again;
        let outer_row = distinct.is_some() && !grouped && self.guards.row_only(&whole);
        let again = again || outer_row;
        self.syn("select", &reference, "SELECT ")?;
        if again {
            for (position, column) in body.columns.iter().enumerate() {
                let R::ResultColumn(c) = column else {
                    return Err("ValueError: sorted nested column");
                };
                let export = sub(&c.export.plan_ref());
                if position > 0 {
                    self.syn("separator", &export, ", ")?;
                }
                let char = rows::shown_cast(&whole, &c.read, &c.column);
                self.char_open(char, &export)?;
                self.sorted_column(position, &export)?;
                self.char_close(char, &export)?;
                self.syn("alias", &export, " AS ")?;
                self.ident("label", &export, &c.label)?;
            }
            if outer_row {
                self.told_items(&whole, SORTED, |r, position| {
                    r.sorted_column(position, &reference)
                })?;
            }
            self.syn("sorted_open", &reference, " FROM (")?;
            self.syn("select", &reference, "SELECT ")?;
        }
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
                    let mut carried = |r: &mut Self| r.result_output(body, position, alias, again);
                    if grouped || self.pg() && body.distinct.is_some() {
                        self.shown_key(&c.read, false, &export, &mut carried)?;
                        self.shown_text(&c.read, &export)?;
                    } else {
                        carried(self)?;
                    }
                    // An authored DISTINCT: the plain SELECT of R3 shows what it would.
                    self.one_zero(body.distinct.is_some() && holds_float(&c.read), &export)?;
                    self.syn("alias", &export, " AS ")?;
                    if again {
                        self.ident("sorted_name", &export, &format!("c{position}"))?;
                    } else {
                        self.ident("label", &export, &c.label)?;
                    }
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
            self.ordinal(ordinal, &scan.body)?;
        }
        if !outer_row {
            self.told_items(&whole, alias, |r, position| {
                r.result_output(body, position, alias, again)
            })?;
        }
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
            for (position, output) in grouped_outputs(body, sorted).into_iter().enumerate() {
                let Some(R::ResultColumn(c)) = body.columns.get(output) else {
                    return Err("ValueError: DISTINCT over a nested group");
                };
                let export = sub(&c.export.plan_ref());
                if position > 0 {
                    self.syn("distinct_separator", &export, ", ")?;
                }
                self.ident("distinct_scope", &sub(&c.projection_port.plan_ref()), alias)?;
                self.syn("distinct_qualifier", &export, ".")?;
                self.ident("distinct_column", &sub(&c.read.terminal), &c.read.name)?;
                self.key_mark(&c.read, &export)?;
            }
            self.kept_keys(&Unit::Result(body.clone()), alias, distinct)?;
            if misread {
                self.syn("distinct_having", distinct, " HAVING COUNT(*) > 0")?;
            }
        }
        if let Some(order) = &body.order {
            // Every key is a quoted carried column of the stage alias: a bare ordinal or an output
            // label cannot pass here.
            self.sorted_rows(body, order, &|this, item, reference| {
                let shown = this.any_value(&item.read).filter(|_| grouped);
                if let Some([open, _]) = shown {
                    this.syn(open, reference, "ANY_VALUE(")?;
                }
                let unit = Unit::Result(body.clone());
                let cast = (distinct.as_ref()).and_then(|_| distinct_order_cast(&unit, body, item));
                this.char_open(cast, reference)?;
                this.ordered_column(&item.read, reference, &mut |this| {
                    this.ident("order_scope", &sub(&item.port.plan_ref()), alias)?;
                    this.syn("order_qualifier", reference, ".")?;
                    this.ident("order_column", &sub(&item.read.terminal), &item.read.name)
                })?;
                this.char_close(cast, reference)?;
                if let Some([_, close]) = shown {
                    this.syn(close, reference, ")")?;
                }
                // A SELECT DISTINCT is ordered by what it selects.
                let selected = distinct.is_some() && !grouped;
                this.one_zero(selected && holds_float(&item.read), reference)
            })?;
        }
        if let Some(limit) = &body.limit {
            self.limited(body, limit)?;
        }
        if again {
            self.syn("sorted_close", &reference, ") AS ")?;
            self.ident("sorted_table", &reference, SORTED)?;
            if let Some(order) = body.order.as_ref().filter(|_| sorted) {
                self.sorted_rows(body, order, &|this, item, reference| {
                    let output = sorted_output(body, item).ok_or("IndexError: sorted column")?;
                    this.ordered_column(&item.read, reference, &mut |this| {
                        this.sorted_column(output, reference)
                    })
                })?;
            }
        }
        Ok(())
    }

    fn sorted_column(&mut self, output: usize, subject: &RenderSubject) -> Check<()> {
        self.ident("sorted_scope", subject, SORTED)?;
        self.syn("sorted_qualifier", subject, ".")?;
        self.ident("sorted_column", subject, &format!("c{output}"))
    }

    /// The ORDER BY of `body`, whose keys `key` reads.
    fn sorted_rows(
        &mut self,
        body: &RowResultBody,
        order: &ResultOrder,
        key: &dyn Fn(&mut Self, &ResultOrderItem, &RenderSubject) -> Check<()>,
    ) -> Check<()> {
        self.syn("order_by", &sub(&order.order.r#ref()), " ORDER BY ")?;
        for item in &order.items {
            let reference = sub(&item.item.r#ref());
            if item.position != 0 {
                self.syn("order_separator", &reference, ", ")?;
            }
            let start = self.t.offset;
            self.sort_key(
                &mut |this| key(this, item, &reference),
                (
                    Some(item.read.realization()),
                    body.scan.body.tested_not_none(self.ast, &item.read),
                ),
                (direction(&item.direction)?, "order_direction"),
                item.nulls.is_first(),
                &reference,
            )?;
            self.span("order_item", &reference, start);
        }
        Ok(())
    }

    fn limited(&mut self, body: &RowResultBody, limit: &ResultLimit) -> Check<()> {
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
        let canonical =
            token == "0" || (token.bytes().all(|b| b.is_ascii_digit()) && !token.starts_with('0'));
        if !canonical
            || token.parse::<i64>().ok() != Some(value)
            || !matches!(limit.value, LimitValue::Static(actual) if actual == value)
        {
            return Err("ValueError: static limit spelling");
        }
        Ok(())
    }
}

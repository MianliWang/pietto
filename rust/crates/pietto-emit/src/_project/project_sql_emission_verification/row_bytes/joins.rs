//! Re-read of joins.

use super::*;

impl RowBytes<'_> {
    fn join_output(&mut self, unit: &Unit, c: &JoinColumn, position: usize) -> Check<()> {
        let port = sub(&c.port.r#ref());
        let scope = c.scope.as_ref().ok_or("AttributeError: scope")?;
        let marker = self.markers.get(&c.r#match.r#ref()).cloned();
        if let Some(marker) = &marker {
            let read = sub(&marker.terminal);
            self.syn("null_extension_open", &port, "IF(")?;
            self.ident("null_extension_scope", &port, &scope.name)?;
            self.syn("null_extension_qualifier", &port, ".")?;
            self.ident("null_extension_column", &read, &marker.name)?;
            self.syn("null_extension_then", &port, " IS NULL, NULL, ")?;
        }
        self.char_open(c.read.char_source(), &port)?;
        self.ident("join_column_scope", &sub(&c.r#match.r#ref()), &scope.name)?;
        self.syn("join_column_qualifier", &port, ".")?;
        self.passed("join_column", unit, position, &c.read)?;
        self.char_close(c.read.char_source(), &port)?;
        if marker.is_some() {
            self.syn("null_extension_close", &port, ")")?;
        }
        Ok(())
    }

    fn join_relation(&mut self, item: &JoinInput) -> Check<()> {
        let reference = sub(&item.original.r#ref());
        let mut copied = false;
        match &item.producer {
            Producer::Unnest(_) => return self.unnest_rows(item),
            Producer::Source(bound) => {
                let relation = sub(item.source.as_ref().ok_or("ValueError: relation")?);
                self.ident("join_namespace", &relation, &bound.namespace)?;
                self.syn("join_qualifier", &relation, ".")?;
                self.ident("join_relation", &relation, &bound.name)?;
            }
            Producer::Unit(unit) if _inline_body(unit) => {
                self.syn("lateral_open", &reference, "LATERAL (")?;
                self.inline_select(unit)?;
                self.syn("lateral_close", &reference, ")")?;
            }
            Producer::Unit(unit) => copied = self.unit_read(unit, "join_reference", &reference)?,
        }
        self.syn("join_alias", &reference, " AS ")?;
        self.ident("join_scope", &reference, &item.symbol.name)?;
        match &item.producer {
            Producer::Unit(unit) => self.copy_columns(unit, copied),
            _ => Ok(()),
        }
    }

    fn join_condition(&mut self, unit: &JoinBody) -> Check<()> {
        if self.family == "postgres" {
            self.keyed.extend(unit.null_safe_keys(self.ast));
        }
        let mut written = 0;
        for item in &unit.equalities {
            let reference = sub(&item.original.r#ref());
            if written > 0 {
                self.syn("equality_separator", &reference, " AND ")?;
            }
            let start = self.t.offset;
            let casts = decimals::equality(
                self.family,
                &[item.left.realization(), item.right.realization()],
            )?;
            let sides = [
                (&item.left_scope, &item.left_port, &item.left),
                (&item.right_scope, &item.right_port, &item.right),
            ];
            let float = self.family == "mysql" && item.right.realization().tag == "Float";
            let test = if float && (self.kept_here || self.tested.is_some()) {
                ZeroTest::Zeros
            } else if self.in_order && float {
                zero_test("==", Kept::True, Operand::Field, Operand::Field)
            } else {
                ZeroTest::Plain
            };
            self.syn("equality_open", &reference, "(")?;
            let role = "equality_operator";
            self.float_equality(test, "==", role, &reference, |r, side| {
                let (scope, port, read) = sides[side];
                let scope = scope.as_ref().ok_or("AttributeError: scope")?;
                r.equality_side(casts[side], &reference, |r| {
                    r.char_open(read.char_source(), &reference)?;
                    r.ident("equality_scope", &sub(port), &scope.name)?;
                    r.syn("equality_qualifier", &reference, ".")?;
                    r.ident("equality_column", &sub(&read.terminal), &read.name)?;
                    r.char_close(read.char_source(), &reference)
                })
            })?;
            self.syn("equality_close", &reference, ")")?;
            self.span("relationship_equality", &reference, start);
            written += 1;
        }
        if let Some(predicate) = &unit.predicate {
            if written > 0 {
                let on = unit.join.on.as_ref().ok_or("ValueError: ON")?;
                self.syn("condition_separator", &sub(on), " AND ")?;
            }
            let of = match unit.membership {
                Some(_) => Of::Rerun,
                None => Of::Statement,
            };
            self.condition(predicate, "", of)?;
            written += 1;
        }
        if written == 0 {
            return Err("ValueError: empty rendered JOIN condition");
        }
        Ok(())
    }

    pub(super) fn join_select(&mut self, unit: &Arc<JoinBody>) -> Check<()> {
        if self.family != "mysql" || unit.kind() != AuthoredJoinKind::Full {
            return self.join_arm(unit, unit.kind());
        }
        let reference = sub(&unit.join.r#ref());
        self.join_arm(unit, AuthoredJoinKind::Left)?;
        self.syn("full_union", &reference, " UNION ALL ")?;
        self.join_arm(unit, AuthoredJoinKind::Right)?;
        let Some((port, key)) = unit.mysql_full_left_key() else {
            return self.syn("full_orphan", &reference, " WHERE `m`.`c0` IS NULL");
        };
        let marker = self.markers.get(port).cloned();
        let key = marker.as_deref().unwrap_or(key);
        self.syn("full_orphan", &reference, " WHERE ")?;
        self.ident("full_key_scope", &reference, &unit.inputs.0.symbol.name)?;
        self.syn("full_key_qualifier", &reference, ".")?;
        self.ident("full_key_column", &sub(&key.terminal), &key.name)?;
        self.syn("full_key_null", &reference, " IS NULL")
    }

    /// A CROSS or INNER JOIN reads a column of a LATERAL body that MySQL keeps: else a LIMIT
    /// above the JOIN, which MySQL pushes below it, counts left rows without a pair.
    /// `NULLIF(x, x)` is NULL for every x.
    fn lateral_row(&mut self, unit: &JoinBody) -> Check<()> {
        let right = &unit.inputs.1;
        let kept = match &right.producer {
            Producer::Unit(body) if _inline_body(body) => {
                self.stored.contains(body)
                    || matches!(body, Unit::Result(result) if result.limit.is_some())
            }
            _ => false,
        };
        let pairs = matches!(
            unit.kind(),
            AuthoredJoinKind::Cross | AuthoredJoinKind::Inner
        );
        if self.family != "mysql" || !kept || !pairs {
            return Ok(());
        }
        let Some(ReadColumn::StageColumn(column)) = right.columns.first() else {
            return Err("AttributeError: LATERAL column");
        };
        let reference = sub(&unit.join.r#ref());
        let terminal = sub(&column.terminal);
        self.syn("lateral_row_open", &reference, " WHERE NULLIF(")?;
        self.ident("lateral_row_scope", &reference, &right.symbol.name)?;
        self.syn("lateral_row_qualifier", &reference, ".")?;
        self.ident("lateral_row_column", &terminal, &column.name)?;
        self.syn("lateral_row_separator", &reference, ", ")?;
        self.ident("lateral_row_scope", &reference, &right.symbol.name)?;
        self.syn("lateral_row_qualifier", &reference, ".")?;
        self.ident("lateral_row_column", &terminal, &column.name)?;
        self.syn("lateral_row_close", &reference, ") IS NULL")
    }

    fn join_arm(&mut self, unit: &Arc<JoinBody>, kind: AuthoredJoinKind) -> Check<()> {
        let reference = sub(&unit.join.r#ref());
        let (left, right) = &unit.inputs;
        // An Unnest is only the right input of a CROSS, INNER or LEFT JOIN.
        let unnest = |item: &JoinInput| matches!(item.producer, Producer::Unnest(_));
        if unnest(left)
            || (unnest(right)
                && (!unnesting::KINDS.contains(&unit.kind()) || unit.membership.is_some()))
        {
            return Err("ValueError: Unnest JOIN shape");
        }
        self.syn("select", &reference, "SELECT ")?;
        let joined = Unit::Join(unit.clone());
        let mut written = 0;
        for column in &unit.columns {
            match column {
                // A withheld nested port has no SELECT item.
                JoinOutput::Withheld(_) => {}
                JoinOutput::Group(c) => {
                    if written > 0 {
                        self.syn("separator", &sub(&c.port().plan_ref()), ", ")?;
                    }
                    written += 1;
                    let scope = c.scope().ok_or("AttributeError: scope")?;
                    let subject = sub(&c.projection_port.plan_ref());
                    let role = "join_column_scope";
                    self.carriers(&c.carriers, &scope.name, role, &subject, None)?;
                }
                JoinOutput::Column(c) => {
                    let port = sub(&c.port.r#ref());
                    if written > 0 {
                        self.syn("separator", &port, ", ")?;
                    }
                    written += 1;
                    let tests = self.guards.outputs.get(&(joined.clone(), written - 1));
                    let tests = tests.cloned();
                    self.kept_case(tests.as_ref(), "", &port, |r| {
                        r.join_output(&joined, c, written - 1)
                    })?;
                    self.syn("alias", &port, " AS ")?;
                    self.ident("label", &port, &c.label)?;
                }
            }
        }
        self.told_items(&joined, "", |r, position| {
            let columns = unit.columns.iter();
            let mut columns = columns.filter(|c| !matches!(c, JoinOutput::Withheld(_)));
            match columns.nth(position) {
                Some(JoinOutput::Column(c)) => r.join_output(&joined, c, position),
                _ => Err("ValueError: bare JOIN output"),
            }
        })?;
        self.syn("from", &reference, " FROM ")?;
        self.join_relation(left)?;
        let Some(membership) = unit.membership else {
            // The RIGHT arm of a MySQL FULL JOIN whose keys a pair can leave NULL reads a row
            // that is there with each left row and only then.
            let marked = kind != unit.kind()
                && kind == AuthoredJoinKind::Right
                && unit.mysql_full_left_key().is_none();
            let kind = NATIVE_KINDS(kind).ok_or("KeyError: join kind")?;
            let text = if marked {
                format!(" CROSS JOIN (SELECT 1 AS `c0`) AS `m` {kind} ")
            } else {
                format!(" {kind} ")
            };
            self.syn("join_kind", &reference, &text)?;
            // The WHERE of a LATERAL input becomes part of its LEFT JOIN's ON.
            let inside = self.outer;
            self.outer = inside
                || self.family == "mysql"
                    && matches!(
                        unit.kind(),
                        AuthoredJoinKind::Left | AuthoredJoinKind::Right
                    );
            self.join_relation(right)?;
            if unit.kind() != AuthoredJoinKind::Cross {
                self.syn("join_on", &reference, " ON ")?;
                self.join_condition(unit)?;
            }
            self.outer = inside;
            return self.lateral_row(unit);
        };
        // A semi JOIN that reads no column of the left input compares with 0 as in
        // `condition`.
        let outer = std::mem::take(&mut self.outer);
        let rowless = self.family == "mysql" && reads_no_left(unit);
        let (open, close) = match (membership, outer || membership == "exists" && rowless) {
            ("exists", true) => (" WHERE (EXISTS (", ") <> 0)"),
            ("exists", false) => (" WHERE EXISTS (", ")"),
            (_, true) => (" WHERE NOT (EXISTS (", ") <> 0)"),
            (_, false) => (" WHERE NOT EXISTS (", ")"),
        };
        self.syn("membership_open", &reference, open)?;
        self.syn("membership_select", &reference, "SELECT ")?;
        self.t.take(
            "literal",
            "membership_sentinel",
            &reference,
            Some(SENTINEL),
            false,
        )?;
        self.syn("membership_from", &reference, " FROM ")?;
        self.join_relation(right)?;
        self.syn("correlation", &reference, " WHERE ")?;
        self.tested = Some(Tested::Read(right.symbol.clone()));
        self.join_condition(unit)?;
        self.tested = None;
        self.syn("membership_close", &reference, close)
    }
}

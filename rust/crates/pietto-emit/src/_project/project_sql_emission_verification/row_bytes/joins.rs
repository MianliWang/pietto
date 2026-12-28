//! Re-read of joins.

use super::*;

/// The columns that a JOIN publishes, each with its position among them.
pub(super) fn shown_columns(unit: &JoinBody) -> impl Iterator<Item = (usize, &JoinOutput)> {
    let shown = unit.columns.iter();
    (shown.filter(|c| !matches!(c, JoinOutput::Withheld(_)))).enumerate()
}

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
        let char = rows::shown_cast(unit, &c.read, &c.column);
        self.char_open(char, &port)?;
        self.ident("join_column_scope", &sub(&c.r#match.r#ref()), &scope.name)?;
        self.syn("join_column_qualifier", &port, ".")?;
        self.passed("join_column", unit, position, &c.read)?;
        self.char_close(char, &port)?;
        if marker.is_some() {
            self.syn("null_extension_close", &port, ")")?;
        }
        Ok(())
    }

    pub(super) fn join_relation(&mut self, item: &JoinInput) -> Check<()> {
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
            let names = [&item.left, &item.right]
                .map(|read| Self::collation_of(read.realization.as_deref()));
            let collates = self.collated(true, false, &names);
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
            let exact_keys = holds_exact(&item.left) && holds_exact(&item.right);
            let mut hidden = [false; 2];
            let role = "equality_operator";
            let form = if test == ZeroTest::Plain {
                self.looked.pair(item)
            } else {
                Form::Plain
            };
            let turned = usize::from(form == Form::Turned);
            let bare = rows::whole_sides(&item.left, &item.right);
            let times = rows::time_places(&item.left, &item.right);
            let mut read = |r: &mut Self, side: usize, coalesced: bool| {
                let begin = r.t.offset;
                if coalesced {
                    r.syn("equality_coalesce_open", &reference, "COALESCE(")?;
                }
                let (scope, port, column) = sides[side];
                let scope = scope.as_ref().ok_or("AttributeError: scope")?;
                let exact = form == Form::Twice && rows::holds_other(times, side);
                let whole = std::mem::take(&mut r.whole) || bare[side] || exact;
                let char = column.char_source().filter(|_| !whole);
                let site = (Arc::as_ptr(item) as usize, side);
                let tests = r.guards.checked.get(&site).cloned();
                hidden[side] = r.lookup_key(exact_keys, &reference, &mut |r| {
                    r.equality_side(casts[side], &reference, |r| {
                        r.kept_case(tests.as_ref(), "", &reference, |r| {
                            r.char_open(char, &reference)?;
                            r.ident("equality_scope", &sub(port), &scope.name)?;
                            r.syn("equality_qualifier", &reference, ".")?;
                            r.ident("equality_column", &sub(&column.terminal), &column.name)?;
                            r.char_close(char, &reference)
                        })
                    })
                })?;
                if coalesced {
                    r.syn("equality_coalesce_close", &reference, ")")?;
                    r.span("equality_coalesce", &reference, begin);
                }
                r.collate(collates[side], &reference)
            };
            match times {
                Some(places) if form != Form::Twice => {
                    let places = [places[turned], places[1 - turned]];
                    self.twice(places, role, &reference, |r, at| {
                        read(r, at ^ turned, false)
                    })?;
                }
                _ => {
                    let twice = form == Form::Twice;
                    for half in 0..=usize::from(twice) {
                        if half == 1 {
                            self.syn("float_comparison_bound", &reference, " AND ")?;
                        }
                        self.float_equality(test, "==", role, &reference, |r, at| {
                            read(r, at ^ turned, twice && at == half)
                        })?;
                    }
                }
            }
            if hidden[0] != hidden[1] {
                return Err("ValueError: an equality hides one of its columns");
            }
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
            if self.t.peek() == Some("text_lookup_separator") {
                self.text_lookup(unit, predicate)?;
            }
            for ([column, key], twice) in self.looked.implied_keys(self.ast, unit) {
                let on = unit.join.on.as_ref().ok_or("ValueError: ON")?;
                let subject = sub(on);
                self.syn("condition_separator", &subject, " AND ")?;
                self.syn("comparison_open", &subject, "(")?;
                if twice {
                    self.syn("lookup_key_open", &subject, "COALESCE(")?;
                    self.scalar(column, "")?;
                    self.syn("lookup_key_close", &subject, ")")?;
                    self.syn("comparison_operator", &subject, " = ")?;
                    self.scalar(key, "")?;
                    self.syn("condition_separator", &subject, " AND ")?;
                }
                self.scalar(column, "")?;
                if twice {
                    self.syn("comparison_operator", &subject, " = ")?;
                    self.syn("lookup_key_open", &subject, "COALESCE(")?;
                } else {
                    self.syn("comparison_operator", &subject, " <=> ")?;
                }
                self.scalar(key, "")?;
                if twice {
                    self.syn("lookup_key_close", &subject, ")")?;
                }
                self.syn("comparison_close", &subject, ")")?;
            }
            written += 1;
        }
        if written == 0 {
            return Err("ValueError: empty rendered JOIN condition");
        }
        Ok(())
    }

    // The exact comparison was consumed above. Independently prove that adding
    // equality in the columns' common native collation cannot lose an exact pair.
    // No estimate or claimed index enters this check.
    fn text_lookup(&mut self, unit: &JoinBody, predicate: &RowValue) -> Check<()> {
        use crate::_project::project_sql_emission_contract::str_of;

        let invalid = "ValueError: not an implied text lookup";
        let RowValue::SQLOperation(op) = predicate else {
            return Err(invalid);
        };
        let [left, right] = op.operands.as_slice() else {
            return Err(invalid);
        };
        if self.family != "mysql"
            || unit.kind() != AuthoredJoinKind::Inner
            || unit.narrowed.is_some()
            || unit.membership.is_some()
            || unit.latest.is_some()
            || !unit.equalities.is_empty()
            || op.kind != "comparison"
            || op.original.operator(self.ast) != Some("==")
            || !op.repeats.is_empty()
        {
            return Err(invalid);
        }
        let mut seen = [false; 2];
        for operand in [left, right] {
            let RowValue::SQLStageReference(read) = operand else {
                return Err(invalid);
            };
            let scope = read.scope.as_ref().ok_or(invalid)?;
            let field = read.column.field.as_ref().ok_or(invalid)?;
            let (side, input) = [&unit.inputs.0, &unit.inputs.1]
                .into_iter()
                .enumerate()
                .find(|(_, input)| Arc::ptr_eq(&input.symbol, scope))
                .ok_or(invalid)?;
            let Producer::Source(bound) = &input.producer else {
                return Err(invalid);
            };
            if seen[side]
                || !bound.fields.iter().any(|f| Arc::ptr_eq(field, f))
                || rows::declared_storage(field).as_deref() != Some("my_varchar")
                || rows::text_collation(&read.realization) != Some("utf8mb4_0900_ai_ci")
                || read.realization.domain.get("encoding").and_then(str_of) != Some("utf8mb4")
                || read.realization.domain.get("padding").and_then(str_of) != Some("NO PAD")
            {
                return Err(invalid);
            }
            seen[side] = true;
        }
        let on = unit.join.on.as_ref().ok_or(invalid)?;
        let subject = sub(on);
        self.syn("text_lookup_separator", &subject, " AND ")?;
        self.syn("comparison_open", &subject, "(")?;
        self.scalar(left, "")?;
        self.syn("comparison_operator", &subject, " = ")?;
        self.scalar(right, "")?;
        self.syn("comparison_close", &subject, ")")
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

    /// The SELECT items of a JOIN. Where an asof window holds the rows of the input `earlier`, the
    /// items of that input are read from the window.
    pub(super) fn join_items<'u>(
        &mut self,
        joined: &Unit,
        columns: impl Iterator<Item = (usize, &'u JoinOutput)>,
        earlier: Option<&Arc<SQLSymbol>>,
    ) -> Check<()> {
        let windowed = |scope: &Arc<SQLSymbol>| earlier.is_some_and(|e| Arc::ptr_eq(e, scope));
        for (index, (position, column)) in columns.enumerate() {
            match column {
                // A withheld nested port has no SELECT item.
                JoinOutput::Withheld(_) => {}
                JoinOutput::Group(c) => {
                    if index > 0 {
                        self.syn("separator", &sub(&c.port().plan_ref()), ", ")?;
                    }
                    let scope = c.scope().ok_or("AttributeError: scope")?;
                    let subject = sub(&c.projection_port.plan_ref());
                    if windowed(scope) {
                        return Err("ValueError: asof JOIN columns");
                    }
                    let role = "join_column_scope";
                    self.carriers(&c.carriers, &scope.name, role, &subject, None)?;
                }
                JoinOutput::Column(c) => {
                    let port = sub(&c.port.r#ref());
                    if index > 0 {
                        self.syn("separator", &port, ", ")?;
                    }
                    let scope = c.scope.as_ref().ok_or("AttributeError: scope")?;
                    if windowed(scope) {
                        self.ident("asof_scope", &port, "w")?;
                        self.syn("asof_qualifier", &port, ".")?;
                        self.ident("asof_column", &port, &c.label)?;
                        self.syn("alias", &port, " AS ")?;
                        self.ident("label", &port, &c.label)?;
                        continue;
                    }
                    let tests = self.guards.outputs.get(&(joined.clone(), position));
                    let tests = tests.cloned();
                    self.kept_case(tests.as_ref(), "", &port, |r| {
                        r.join_output(joined, c, position)
                    })?;
                    self.syn("alias", &port, " AS ")?;
                    self.ident("label", &port, &c.label)?;
                }
            }
        }
        Ok(())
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
        // MySQL may keep the latest-row test of an asof JOIN: `reads_hold` counts what each form reads.
        let window = match &unit.latest {
            Some(_) if !self.pg() && !self.asof_windows.contains(&reference) => None,
            Some(_) if !self.pg() && unit.mysql_keeps_test() => {
                return Err("asof window where MySQL keeps the test");
            }
            latest => latest.as_ref(),
        };
        self.syn("select", &reference, "SELECT ")?;
        let joined = Unit::Join(unit.clone());
        self.join_items(&joined, shown_columns(unit), window.map(|_| &left.symbol))?;
        self.told_items(&joined, "", |r, position| {
            match shown_columns(unit).nth(position) {
                Some((_, JoinOutput::Column(c))) => r.join_output(&joined, c, position),
                _ => Err("ValueError: bare JOIN output"),
            }
        })?;
        if let Some(latest) = window {
            self.syn("from", &reference, " FROM ")?;
            let kind = NATIVE_KINDS(kind).ok_or("KeyError: join kind")?;
            return self.latest_rows(unit, latest, kind);
        }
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

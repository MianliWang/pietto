//! Joins: the arms, lateral rows, relations and conditions.

use super::*;

/// py: `_project/project_sql_emission_rendering.py:2100`: one JOIN input relation reference,
/// then its generated alias; a capturing let is its own LATERAL derived relation.
pub fn _join_relation(w: &mut _Writer<'_>, item: &JoinInput) -> Raises<()> {
    let reference = Subject::from(&item.original.r#ref());
    match &item.producer {
        Producer::Unnest(_) => return _unnest_rows(w, item),
        Producer::Source(bound) => {
            let relation = Subject::from(
                item.source
                    .as_ref()
                    .ok_or_else(|| unrenderable("JOIN source"))?,
            );
            w.identifier(&bound.namespace, "join_namespace", &relation)?;
            w.syntax(".", "join_qualifier", &relation)?;
            w.identifier(&bound.name, "join_relation", &relation)?;
        }
        Producer::Unit(unit) if inline_body(unit) => {
            w.syntax("LATERAL (", "lateral_open", &reference)?;
            _unit_select(w, unit)?;
            w.syntax(")", "lateral_close", &reference)?;
        }
        Producer::Unit(unit) => w.unit_read(unit, "join_reference", &reference)?,
    }
    w.syntax(" AS ", "join_alias", &reference)?;
    w.identifier(&item.symbol.name, "join_scope", &reference)?;
    match &item.producer {
        Producer::Unit(unit) if !inline_body(unit) => w.copy_columns(unit),
        _ => Ok(()),
    }
}

/// py: `_project/project_sql_emission_rendering.py:2123`: every effective condition
/// component, each in its own role.
pub fn _join_condition(w: &mut _Writer<'_>, unit: &JoinBody) -> Raises<()> {
    if w.family() == "postgres" {
        w.keyed.extend(unit.null_safe_keys(w.ast));
    }
    let mut written = 0;
    for item in &unit.equalities {
        let reference = Subject::from(&item.original.r#ref());
        if written > 0 {
            w.syntax(" AND ", "equality_separator", &reference)?;
        }
        let start = w.offset;
        let read = |column: &'_ std::sync::Arc<rows::StageColumn>| column.realization.clone();
        let (left, right) = (read(&item.left), read(&item.right));
        let collates = rows::text_collates(
            w.family(),
            rows::TextUse::Equal,
            &[left.as_deref(), right.as_deref()],
        );
        let sides = [
            (&item.left_scope, &item.left_port, &item.left),
            (&item.right_scope, &item.right_port, &item.right),
        ];
        let float = item.left.realization().tag == "Float";
        let test = if float && w.family() == "mysql" && (w.place.read || w.place.over_stored) {
            ZeroTest::Zeros
        } else {
            w.zeros(float, "==", Kept::True, [Operand::Field; 2])
        };
        let casts = rows::equality_types(
            w.family(),
            &[item.left.realization(), item.right.realization()],
        )
        .map_err(|_| unrenderable("JOIN equality types"))?;
        let times = rows::time_places(&item.left, &item.right);
        let form = match test {
            ZeroTest::Plain => w.looked.pair(item),
            _ => Form::Plain,
        };
        let orders = match form {
            Form::Plain => vec![[(0, false), (1, false)]],
            Form::Turned => vec![[(1, false), (0, false)]],
            Form::Twice => vec![[(0, true), (1, false)], [(0, false), (1, true)]],
        };
        w.syntax("(", "equality_open", &reference)?;
        let bare = rows::whole_sides(&item.left, &item.right);
        let role = "equality_operator";
        let mut write = |w: &mut _Writer<'_>, (side, coalesced): (usize, bool)| {
            let begin = w.offset;
            if coalesced {
                w.syntax("COALESCE(", "equality_coalesce_open", &reference)?;
            }
            let (scope, port, read) = sides[side];
            let scope = scope
                .as_ref()
                .ok_or_else(|| unrenderable("JOIN equality scope"))?;
            let hidden = w.hidden.equalities.contains(item);
            let exact = form == Form::Twice && rows::holds_other(times, side);
            let held = std::mem::take(&mut w.held) || bare[side] || exact;
            let char = read.char_source().filter(|_| !held);
            let site = (Arc::as_ptr(item) as usize, side);
            let tests = w.guards.checked.get(&site).cloned();
            w.lookup_key(hidden, &reference, |w| {
                w.equality_side(casts[side], &reference, |w| {
                    guarded(w, tests.as_ref(), "", &reference, |w| {
                        w.char_open(char, &reference)?;
                        w.identifier(&scope.name, "equality_scope", &Subject::from(port))?;
                        w.syntax(".", "equality_qualifier", &reference)?;
                        w.identifier(
                            &read.name,
                            "equality_column",
                            &Subject::from(&read.terminal),
                        )?;
                        w.char_close(char, &reference)
                    })
                })
            })?;
            if coalesced {
                w.syntax(")", "equality_coalesce_close", &reference)?;
                w.enclose("equality_coalesce", &reference, begin);
            }
            w.collate(collates[side], &reference)
        };
        if let Some(places) = times.filter(|_| form != Form::Twice) {
            let first = usize::from(form == Form::Turned);
            w.twice(
                [places[first], places[1 - first]],
                role,
                &reference,
                |w, at| write(w, (at ^ first, false)),
            )?;
        } else {
            for (at, order) in orders.into_iter().enumerate() {
                if at > 0 {
                    w.syntax(" AND ", "float_comparison_bound", &reference)?;
                }
                w.float_equality(test, "==", order, role, &reference, &mut write)?;
            }
        }
        w.syntax(")", "equality_close", &reference)?;
        w.enclose("relationship_equality", &reference, start);
        written += 1;
    }
    if let Some(predicate) = &unit.predicate {
        if written > 0 {
            let on = unit.on().ok_or_else(|| unrenderable("JOIN predicate"))?;
            w.syntax(" AND ", "condition_separator", &Subject::from(&on))?;
        }
        let place = if unit.membership.is_some() {
            Place::Rerun
        } else {
            Place::Once
        };
        w.condition(predicate, "", place)?;
        if w.text_lookup
            .as_deref()
            .is_some_and(|site| std::ptr::eq(site, unit))
        {
            let RowValue::SQLOperation(op) = predicate else {
                return Err(unrenderable("text lookup condition"));
            };
            let [left, right] = op.operands.as_slice() else {
                return Err(unrenderable("text lookup columns"));
            };
            let on = unit.on().ok_or_else(|| unrenderable("JOIN predicate"))?;
            let subject = Subject::from(&on);
            w.syntax(" AND ", "text_lookup_separator", &subject)?;
            w.syntax("(", "comparison_open", &subject)?;
            w.scalar(left, "")?;
            w.syntax(" = ", "comparison_operator", &subject)?;
            w.scalar(right, "")?;
            w.syntax(")", "comparison_close", &subject)?;
        }
        for ([column, key], twice) in w.looked.implied_keys(w.ast, unit) {
            let on = unit.on().ok_or_else(|| unrenderable("JOIN predicate"))?;
            let subject = Subject::from(&on);
            w.syntax(" AND ", "condition_separator", &subject)?;
            w.syntax("(", "comparison_open", &subject)?;
            let operator = if twice { " = " } else { " <=> " };
            for half in 0..=usize::from(twice) {
                if half == 1 {
                    w.syntax(" AND ", "condition_separator", &subject)?;
                }
                w.lookup_key(twice && half == 0, &subject, |w| w.scalar(column, ""))?;
                w.syntax(operator, "comparison_operator", &subject)?;
                w.lookup_key(half == 1, &subject, |w| w.scalar(key, ""))?;
            }
            w.syntax(")", "comparison_close", &subject)?;
        }
        written += 1;
    }
    if written == 0 {
        return Err(Raised::value_error(
            "A rendered JOIN condition requires one component.",
        ));
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:2151`: one JOIN occurrence's own SELECT:
/// explicit ordered published ports; a withheld nested port has no SELECT item.
pub fn _join_select(w: &mut _Writer<'_>, unit: &Arc<JoinBody>) -> Raises<()> {
    if w.family() != "mysql" || unit.kind() != AuthoredJoinKind::Full {
        return join_arm(w, unit, unit.kind());
    }
    // Both arms refer to the same named inputs. No source query or
    // parameter is copied. UNION ALL preserves duplicate pairs and orphans.
    let reference = Subject::from(&unit.join.r#ref());
    join_arm(w, unit, AuthoredJoinKind::Left)?;
    w.syntax(" UNION ALL ", "full_union", &reference)?;
    join_arm(w, unit, AuthoredJoinKind::Right)?;
    let Some((port, key)) = unit.mysql_full_left_key() else {
        return w.syntax(" WHERE `m`.`c0` IS NULL", "full_orphan", &reference);
    };
    let marker = w.markers.get(port).cloned();
    let key = marker.as_deref().unwrap_or(key);
    w.syntax(" WHERE ", "full_orphan", &reference)?;
    w.identifier(&unit.inputs.0.symbol.name, "full_key_scope", &reference)?;
    w.syntax(".", "full_key_qualifier", &reference)?;
    w.identifier(&key.name, "full_key_column", &Subject::from(&key.terminal))?;
    w.syntax(" IS NULL", "full_key_null", &reference)
}

/// MySQL pushes a LIMIT above a CROSS or INNER JOIN into the sort of its left input, and so counts
/// the left rows that the JOIN drops, unless a condition reads the right input. It keeps the
/// conditions of some lets inside: their JOIN tests a column of the let, and each row passes.
fn lateral_row(w: &mut _Writer<'_>, unit: &JoinBody) -> Raises<()> {
    let apart = lateral_body(unit).is_some_and(|body| limited(body) || w.stored.contains(body));
    if w.family() != "mysql" || unit.kind() == AuthoredJoinKind::Left || !apart {
        return Ok(());
    }
    let right = &unit.inputs.1;
    let Some(StageColumnOrNestedRead::StageColumn(column)) = right.columns.first() else {
        return Err(unrenderable("LATERAL column"));
    };
    let reference = Subject::from(&unit.join.r#ref());
    // server fault: limit-before-a-join
    w.syntax(" WHERE NULLIF(", "lateral_row_open", &reference)?;
    for (text, role) in [
        (", ", "lateral_row_separator"),
        (") IS NULL", "lateral_row_close"),
    ] {
        w.identifier(&right.symbol.name, "lateral_row_scope", &reference)?;
        w.syntax(".", "lateral_row_qualifier", &reference)?;
        let terminal = Subject::from(&column.terminal);
        w.identifier(&column.name, "lateral_row_column", &terminal)?;
        w.syntax(text, role, &reference)?;
    }
    Ok(())
}

fn join_output(
    w: &mut _Writer<'_>,
    unit: &Unit,
    column: &JoinColumn,
    position: usize,
) -> Raises<()> {
    let port = Subject::from(&column.port.r#ref());
    let scope = (column.scope.as_ref()).ok_or_else(|| unrenderable("JOIN column scope"))?;
    let marker = w.markers.get(&column.r#match.r#ref()).cloned();
    if let Some(marker) = &marker {
        w.syntax("IF(", "null_extension_open", &port)?;
        w.identifier(&scope.name, "null_extension_scope", &port)?;
        w.syntax(".", "null_extension_qualifier", &port)?;
        w.identifier(
            &marker.name,
            "null_extension_column",
            &Subject::from(&marker.terminal),
        )?;
        w.syntax(" IS NULL, NULL, ", "null_extension_then", &port)?;
    }
    let char = rows::shown_cast(unit, &column.read, &column.column);
    w.char_open(char, &port)?;
    w.identifier(
        &scope.name,
        "join_column_scope",
        &Subject::from(&column.r#match.r#ref()),
    )?;
    w.syntax(".", "join_column_qualifier", &port)?;
    w.passed(unit, position, &column.read, "join_column")?;
    w.char_close(char, &port)?;
    if marker.is_some() {
        w.syntax(")", "null_extension_close", &port)?;
    }
    Ok(())
}

/// The columns that a JOIN publishes, each with its position among them.
pub(super) fn shown_columns(unit: &JoinBody) -> impl Iterator<Item = (usize, &JoinOutput)> {
    let shown = unit.columns.iter();
    (shown.filter(|column| !matches!(column, JoinOutput::Withheld(_)))).enumerate()
}

/// The items that a JOIN's SELECT publishes. Those of `stored`, whose rows an asof window holds, are
/// read from the window under their labels; each is a field, as the language takes no asof JOIN
/// beside a nested value.
pub(super) fn join_items<'u>(
    w: &mut _Writer<'_>,
    joined: &Unit,
    columns: impl Iterator<Item = (usize, &'u JoinOutput)>,
    stored: Option<&Arc<SQLSymbol>>,
) -> Raises<()> {
    let held = |scope: &Arc<SQLSymbol>| stored.is_some_and(|stored| Arc::ptr_eq(stored, scope));
    for (index, (position, column)) in columns.enumerate() {
        let column = match column {
            JoinOutput::Withheld(_) => continue,
            JoinOutput::Group(group) => {
                if index > 0 {
                    w.syntax(", ", "separator", &Subject::from(&group.port().plan_ref()))?;
                }
                let scope = group
                    .scope()
                    .ok_or_else(|| unrenderable("JOIN group scope"))?;
                let subject = Subject::from(&group.projection_port.plan_ref());
                if held(scope) {
                    return Err(unrenderable("asof JOIN columns"));
                }
                let role = "join_column_scope";
                _carriers(w, &group.carriers, &scope.name, role, &subject, None)?;
                continue;
            }
            JoinOutput::Column(column) => column,
        };
        let port = Subject::from(&column.port.r#ref());
        if index > 0 {
            w.syntax(", ", "separator", &port)?;
        }
        let scope = column
            .scope
            .as_ref()
            .ok_or_else(|| unrenderable("JOIN column scope"))?;
        if held(scope) {
            w.identifier("w", "asof_scope", &port)?;
            w.syntax(".", "asof_qualifier", &port)?;
            w.identifier(&column.label, "asof_column", &port)?;
            w.syntax(" AS ", "alias", &port)?;
            w.identifier(&column.label, "label", &port)?;
            continue;
        }
        let tests = w.guards.outputs.get(&(joined.clone(), position)).cloned();
        guarded(w, tests.as_ref(), "", &port, |w| {
            join_output(w, joined, column, position)
        })?;
        w.syntax(" AS ", "alias", &port)?;
        w.identifier(&column.label, "label", &port)?;
    }
    Ok(())
}

fn join_arm(w: &mut _Writer<'_>, unit: &Arc<JoinBody>, kind: AuthoredJoinKind) -> Raises<()> {
    let reference = Subject::from(&unit.join.r#ref());
    let (left, right) = &unit.inputs;
    let joined = Unit::Join(unit.clone());
    let window = unit.latest.as_ref().filter(|_| !w.tested.contains(&joined));
    let lean = w.lean.contains(&joined);
    w.syntax("SELECT ", "select", &reference)?;
    join_items(
        w,
        &joined,
        shown_columns(unit),
        window.map(|_| &left.symbol),
    )?;
    told_items(w, &joined, "", |w, position| {
        match shown_columns(unit).nth(position) {
            Some((_, JoinOutput::Column(column))) => join_output(w, &joined, column, position),
            _ => Err(unrenderable("bare JOIN output")),
        }
    })?;
    w.syntax(" FROM ", "from", &reference)?;
    let native = || {
        crate::_project::project_sql_emission_joins::NATIVE_KINDS(kind)
            .ok_or_else(|| unrenderable("JOIN kind"))
    };
    if let Some(latest) = window {
        return latest_rows(w, unit, latest, native()?, lean);
    }
    _join_relation(w, left)?;
    let Some(membership) = unit.membership else {
        let native = native()?;
        // A pair can leave each key of a `same_value` NULL, so an orphan is told by a column
        // that every left row has.
        let marked = kind == AuthoredJoinKind::Right
            && unit.kind() == AuthoredJoinKind::Full
            && unit.mysql_full_left_key().is_none();
        let marker = if marked {
            " CROSS JOIN (SELECT 1 AS `c0`) AS `m`"
        } else {
            ""
        };
        w.syntax(&format!("{marker} {native} "), "join_kind", &reference)?;
        // MySQL merges the WHERE of a LATERAL input into the ON of its LEFT JOIN.
        let nullable = w.outer;
        w.outer = nullable
            || w.family() == "mysql"
                && matches!(
                    unit.kind(),
                    AuthoredJoinKind::Left | AuthoredJoinKind::Right
                );
        _join_relation(w, right)?;
        if unit.kind() != AuthoredJoinKind::Cross {
            w.syntax(" ON ", "join_on", &reference)?;
            _join_condition(w, unit)?;
        }
        w.outer = nullable;
        return lateral_row(w, unit);
    };
    // The test of a semi or anti JOIN; its own condition stands in the subquery. A semi JOIN
    // that reads no column of the left input is compared too, as `condition` compares such a
    // test.
    let outer = std::mem::take(&mut w.outer);
    let compared = outer || w.family() == "mysql" && membership == "exists" && rowless(unit);
    let open = match membership {
        "exists" if compared => " WHERE (EXISTS (",
        "exists" => " WHERE EXISTS (",
        _ if compared => " WHERE NOT (EXISTS (",
        _ => " WHERE NOT EXISTS (",
    };
    w.syntax(open, "membership_open", &reference)?;
    w.syntax("SELECT ", "membership_select", &reference)?;
    w.emit(SENTINEL, "literal", "membership_sentinel", &reference)?;
    w.syntax(" FROM ", "membership_from", &reference)?;
    _join_relation(w, right)?;
    w.syntax(" WHERE ", "correlation", &reference)?;
    (w.place.read, w.place.own) = (true, Some(right.symbol.clone()));
    _join_condition(w, unit)?;
    (w.place.read, w.place.own) = (false, None);
    let close = if compared { ") <> 0)" } else { ")" };
    w.syntax(close, "membership_close", &reference)
}

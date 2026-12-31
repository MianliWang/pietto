//! Set units and set column realizations.

use super::*;

/// py: `_project/project_sql_emission_verification.py:5408`
/// Independently re-derive one SET output's realization from operand reads (`reasons`: each
/// operand input's `evidence.reason`).
pub fn _set_column_realization(
    kind: SetOperationKind,
    quantifier: SetOperationQuantifier,
    column: &ProjectSQLSetColumn,
    reads: &[Arc<StageColumn>],
    reasons: &[Option<ProjectRowEquivalenceReason>],
) -> Check<Realization> {
    let reads = reads
        .iter()
        .map(|read| read.realization.as_deref().ok_or("AttributeError"))
        .collect::<Check<Vec<&Realization>>>()?;
    resolved_set_column_realization(
        kind,
        quantifier,
        &crate::_project::project_sql_emission_sets::NULLABILITY(column.source.nullability),
        &reads,
        reasons,
    )
}

/// Whether an operand has only None in a column.
pub(super) fn is_none(read: &Realization) -> bool {
    let none = dict(&[("kind", "typed_null")]);
    dict_eq(&read.storage, &none) && dict_eq(&read.domain, &none)
}

/// The digits of one operand's values in a Decimal column.
pub(super) fn set_operand_digits(family: &str, read: &Realization) -> Option<decimals::Digits> {
    match read.tag.as_str() {
        "Int" => Some((19, 0)),
        _ => rows::_decimal_parameters(family, read),
    }
}

/// The target and the digits of a column over Decimals of other places, or over Decimals and
/// Ints: the most places and the most digits before the point, as far as 38 digits go.
fn set_digits(reads: &[&Realization]) -> Option<(&'static str, decimals::Digits)> {
    let family = ["postgres", "mysql"].into_iter().find(|family| {
        (reads.iter()).any(|read| rows::_decimal_parameters(family, read).is_some())
    })?;
    let own: Vec<_> = (reads.iter())
        .map(|read| set_operand_digits(family, read))
        .collect::<Option<_>>()?;
    let one = own.iter().all(|(_, scale)| *scale == own[0].1);
    if one && reads.iter().all(|read| read.tag == "Decimal") {
        return None;
    }
    decimals::branch_digits(&own).map(|(digits, _)| (family, digits))
}

/// py: `_project/project_sql_emission_verification.py:5419`
/// Independent original R22 check over resolved operand evidence (`reads`: each operand read's
/// realization at this position).
pub fn resolved_set_column_realization(
    kind: SetOperationKind,
    quantifier: SetOperationQuantifier,
    expected_nullability: &BoolOrStr,
    reads: &[&Realization],
    equivalence_reasons: &[Option<ProjectRowEquivalenceReason>],
) -> Result<Realization, &'static str> {
    let states: Vec<&BoolOrStr> = reads.iter().map(|r| &r.nullable).collect();
    // A column that an operand has only None in has the type of the other operands.
    let operand_one = reads.first().is_some_and(|read| !is_none(read));
    let unequal = (reads.iter().zip(equivalence_reasons))
        .any(|(read, reason)| reason.is_some() && !is_none(read));
    let typed: Vec<&Realization> = (reads.iter().copied())
        .filter(|read| !is_none(read))
        .collect();
    let reads = typed.as_slice();
    let first = reads.first().ok_or("set column tags")?;
    let digits = set_digits(reads);
    if digits.is_none() && reads.iter().any(|r| r.tag != first.tag) {
        return Err("set column tags");
    }
    let tag = if digits.is_some() {
        "Decimal"
    } else {
        first.tag.as_str()
    };
    let union_all = (kind, quantifier) == (SetOperationKind::Union, SetOperationQuantifier::All);
    let compared = match tag {
        "Int" | "Bool" | "Text" | "Decimal" | "Float" | "Enum" => true,
        "Date" | "Timestamp" | "Instant" | "Duration" | "UUID" => true,
        "Bytes" | "Json" => union_all,
        _ => false,
    };
    if !compared {
        return Err("set comparison domain");
    }
    if tag == "Float" && !union_all && !reads.iter().all(|r| _float_carrier(r, None, true)) {
        return Err("set comparison domain");
    }
    if !union_all && unequal {
        return Err("set equivalence evidence");
    }
    let mut storage = first.storage.clone();
    let mut domain = first.domain.clone();
    let mut proofs = Vec::new();
    if tag == "Int" {
        let mut kinds: Vec<&Value> = Vec::new();
        for r in reads {
            let kind = r.storage.get("kind").ok_or("KeyError")?;
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        // On MySQL a my_signed_int joins SMALLINT, INT or BIGINT operands of one width as
        // itself, in any order; MySQL types the column BIGINT.
        let mysql = ["my_signed_int", "my_smallint", "my_int", "my_bigint"];
        if kinds.iter().any(|k| rows::str_is(k, "my_signed_int"))
            && kinds
                .iter()
                .all(|k| mysql.iter().any(|m| rows::str_is(k, m)))
        {
            kinds.retain(|k| !rows::str_is(k, "my_signed_int"));
            storage = dict(&[("kind", "my_signed_int")]);
        }
        let widths: Vec<Option<i64>> = kinds
            .iter()
            .map(|k| {
                rows::INT_WIDTHS
                    .iter()
                    .find(|(n, _)| rows::str_is(k, n))
                    .map(|(_, w)| *w)
            })
            .collect();
        let bounds: Option<Vec<(i64, i64)>> = reads.iter().map(|r| rows::int_bounds(r)).collect();
        proofs = reads.iter().map(|r| rows::proven_int_bounds(r)).collect();
        let (Some(widths), Some(bounds)) =
            (widths.iter().copied().collect::<Option<Vec<_>>>(), bounds)
        else {
            return Err("set int width");
        };
        // Each target gives the column its widest Int; `my_signed_int` is as wide as any.
        let widest = widths.iter().max();
        if let Some(at) = widths.iter().position(|width| Some(width) == widest)
            && widths[at] > widths[0]
            && !rows::str_is(&storage["kind"], "my_signed_int")
        {
            storage.insert("kind".to_owned(), kinds[at].clone());
        }
        let low = bounds.iter().map(|b| b.0).min().expect("reads");
        let high = bounds.iter().map(|b| b.1).max().expect("reads");
        domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
    } else if let Some((family, (precision, scale))) = digits {
        let sized = |kind: &str| {
            let mut values = dict(&[("kind", kind)]);
            values.insert("precision".to_owned(), rows::int_value(precision));
            values.insert("scale".to_owned(), rows::int_value(scale));
            values
        };
        storage = sized(if family == "postgres" {
            "pg_numeric"
        } else {
            "my_decimal"
        });
        domain = sized("decimal");
    } else if tag == "Decimal" {
        let number = |values: &rows::Dict, name: &str| values.get(name).and_then(rows::int_wide);
        // The rest of two storages, or of two domains, beside their precisions.
        let rest = |values: &rows::Dict| {
            let mut rest = values.clone();
            if let Some(size) = rest.get_mut("precision") {
                *size = Value::Null;
            }
            rest
        };
        if reads
            .iter()
            .any(|r| !dict_eq(&rest(&r.storage), &rest(&storage)))
        {
            return Err("set storage");
        }
        if reads.iter().any(|r| {
            !dict_eq(&rest(&r.domain), &rest(&domain))
                || number(&r.domain, "precision").is_none()
                || number(&r.domain, "scale").is_none()
        }) {
            return Err("set decimal parameters");
        }
        for r in reads {
            for (own, common) in [(&r.storage, &mut storage), (&r.domain, &mut domain)] {
                if number(own, "precision") > number(common, "precision") {
                    common.clone_from(own);
                }
            }
        }
    } else {
        // MySQL keeps texts and bytes of two sizes in the longer type: the wider VARCHAR or
        // VARBINARY, or a TEXT or BLOB.
        let size = |r: &&Realization| match r.storage.get("kind")? {
            kind if rows::str_is(kind, "my_utf8mb4_text") || rows::str_is(kind, "my_blob") => {
                Some(i128::MAX)
            }
            kind if rows::str_is(kind, "my_varchar") || rows::str_is(kind, "my_varbinary") => {
                r.storage.get("length").and_then(rows::int_wide)
            }
            _ => None,
        };
        if let Some(sizes) = reads.iter().map(size).collect::<Option<Vec<_>>>() {
            let widest = sizes.iter().max();
            let at = sizes.iter().position(|size| Some(size) == widest);
            storage.clone_from(&reads[at.expect("reads")].storage);
        } else if reads.iter().any(|r| !dict_eq(&r.storage, &storage)) {
            // A MySQL column of 0 and 1 is a BIGINT beside a computed Bool.
            let bool01 = |r: &&Realization| {
                (r.storage.get("kind")).is_some_and(|kind| {
                    rows::str_is(kind, "my_bool01") || rows::str_is(kind, "my_signed_bool")
                })
            };
            if !reads.iter().all(bool01) {
                return Err("set storage");
            }
            storage = dict(&[("kind", "my_signed_bool")]);
        }
        if tag == "Text" {
            let profile = rows::_text_domain(first);
            if reads.iter().any(|r| rows::_text_domain(r) != profile) {
                return Err("set text domain");
            }
            // A set that compares its rows by another collation than a binary one, or whose operands
            // have two, writes the binary one for each.
            if !union_all && reads.iter().any(|r| rows::own_collation(r))
                || (reads.iter()).any(|r| rows::text_collation(r) != rows::text_collation(first))
            {
                for (key, value) in ["encoding", "collation", "padding"].iter().zip(profile) {
                    if let Some(value) = value {
                        domain.insert((*key).to_owned(), value.clone());
                    }
                }
            }
            // The texts of a walk give way to the collation of the edge key.
            if kind == SetOperationKind::RecursiveUnion && rows::declared_text("postgres", &domain)
            {
                domain.insert("collation".to_owned(), Value::Str("default".into()));
            }
            let mut widest = None;
            let mut unbounded = false;
            for r in reads {
                let width = match r.domain.get("max_characters") {
                    None => PyInt::from(0i64),
                    Some(Value::Null) => {
                        unbounded = true;
                        continue;
                    }
                    Some(Value::Str(text)) => {
                        PyInt::parse(text).map_err(|_| "invalid literal for int()")?
                    }
                    Some(Value::Int(width)) => width.clone(),
                    Some(other) => py_number(other).ok_or("TypeError")?.into(),
                };
                widest = widest.max(Some(width));
            }
            domain.insert(
                "max_characters".to_owned(),
                (widest.filter(|_| !unbounded)).map_or(Value::Null, Value::Int),
            );
            if kind == SetOperationKind::RecursiveUnion
                && operand_one
                && rows::declared_text("mysql", &domain)
                && domain
                    .get("max_characters")
                    .and_then(rows::int_wide)
                    .is_none_or(|n| !(0..=rows::MYSQL_VARCHAR_CHARACTERS).contains(&n))
            {
                return Err("recursive text width");
            }
        } else if reads.iter().any(|r| !dict_eq(&r.domain, &first.domain)) {
            return Err("set domain");
        }
    }
    let is_false = |state: &&BoolOrStr| matches!(state, BoolOrStr::Bool(false));
    let nullable = if kind == SetOperationKind::Except {
        states[0].clone()
    } else if kind == SetOperationKind::Intersect && states.iter().any(is_false)
        || states.iter().all(is_false)
    {
        BoolOrStr::Bool(false)
    } else if states
        .iter()
        .any(|s| matches!(s, BoolOrStr::Str(s) if s == "unknown"))
    {
        BoolOrStr::Str("unknown".to_owned())
    } else {
        BoolOrStr::Bool(true)
    };
    if nullable != *expected_nullability {
        return Err("set nullability");
    }
    let proof = match proofs.iter().copied().collect::<Option<Vec<_>>>() {
        Some(proofs) if tag == "Int" => Some((
            proofs.iter().map(|b| b.0).min().expect("reads"),
            proofs.iter().map(|b| b.1).max().expect("reads"),
        )),
        _ => None,
    };
    // Every Int range contributes to the proof, even for a left-hand row.
    let given = reads.iter().take(match kind {
        SetOperationKind::Union | SetOperationKind::RecursiveUnion => usize::MAX,
        _ if tag == "Int" => usize::MAX,
        _ => usize::from(operand_one),
    });
    Ok(Realization::new(tag, storage, nullable, domain, proof).from_texts(given.map(|r| &**r)))
}

/// py: `_project/project_sql_emission_verification.py:5520`
/// Independent SET correspondence from the retained plan alone: the operand inventory, each
/// operand's complete terminal read, the positional column map, every output's realization and
/// the terminal image are re-derived here from the plan collections.
pub fn _verify_set_unit(
    request: &PreparedEmission,
    unit: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    body: &Arc<ProjectSQLSetBody>,
    position: i64,
    produced: &IndexMap<Arc<Ref>, Unit>,
    last: bool,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::{canonical_is, terminal_ref};
    use crate::_project::project_sql_emission_sets as setting;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    use scopes::Terminal;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let exports = &definition.original.exports;
    let uses_by_ref: IndexMap<&Arc<Ref>, &Arc<scopes::ScopeUse>> = request
        .layout
        .uses
        .iter()
        .map(|u| (&u.original.r#ref, u))
        .collect();
    let source_refs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLSourceBinding>> =
        plan.sources.iter().map(|s| (&s.r#ref, s)).collect();
    let Unit::Set(set) = unit else {
        return Err("set unit placement");
    };
    if !Arc::ptr_eq(&set.definition, definition)
        || !Arc::ptr_eq(&set.body, body)
        || set.index != position
        || set.r#final != last
        || set.r#final
            != Arc::ptr_eq(
                &definition.original.entry.owner(),
                &plan.scope.selected_owner,
            )
        || set.kind != body.kind
        || set.quantifier != body.quantifier
        || body.fold != "source_order_left_fold"
    {
        return Err("set unit placement");
    }
    let mut operands: Vec<&Arc<ProjectSQLSetOperand>> = plan
        .set_operands
        .iter()
        .filter(|o| Arc::ptr_eq(&o.body, &body.r#ref))
        .collect();
    operands.sort_by_key(|o| o.position);
    let inputs: IndexMap<&Arc<Ref>, &Arc<ProjectSQLSetInput>> =
        plan.set_inputs.iter().map(|i| (&i.r#ref, i)).collect();
    let mut columns: Vec<&Arc<ProjectSQLSetColumn>> = plan
        .set_columns
        .iter()
        .filter(|c| Arc::ptr_eq(&c.body, &body.r#ref))
        .collect();
    columns.sort_by_key(|c| c.position);
    if !refs_eq(operands.iter().map(|o| &o.r#ref), &body.operands)
        || !refs_eq(columns.iter().map(|c| &c.r#ref), &body.columns)
        || operands.len() < 2
        || set.operands.len() != operands.len()
        || set.columns.len() != columns.len()
        || columns.len() != exports.len()
    {
        return Err("set inventory");
    }
    let mut reads_by_operand: Vec<Vec<Arc<StageColumn>>> = Vec::new();
    for (realized, operand) in set.operands.iter().zip(&operands) {
        let r#use = *uses_by_ref.get(&operand.r#use.r#ref).ok_or("KeyError")?;
        if !Arc::ptr_eq(&realized.operand, operand)
            || realized.position != operand.position
            || !Arc::ptr_eq(&realized.r#use, r#use)
            || !Arc::ptr_eq(&r#use.original.consumer, &definition.original.r#ref)
            || realized.symbol.position != 0
            || !realized.symbol.binding.is(&operand.r#ref)
            || realized.symbol.name != format!("o{}", operand.r#ref.position)
            || !refs_eq(realized.inputs.iter().map(|f| &f.r#ref), &operand.fields)
            || realized.columns.len() != operand.fields.len()
            || r#use.bindings.len() != operand.fields.len()
        {
            return Err("set operand");
        }
        state.symbols.push(realized.symbol.clone());
        let mut reads = Vec::new();
        if let Some(source) = source_refs.get(&r#use.original.producer) {
            let owner = source.source.owner();
            let bound: Vec<&Arc<BoundSource>> = request
                .sources
                .iter()
                .filter(|item| Arc::ptr_eq(&item.owner, &owner))
                .collect();
            if bound.len() != 1
                || !matches!(&realized.producer, Producer::Source(p) if Arc::ptr_eq(p, bound[0]))
                || !realized
                    .source
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, source))
            {
                return Err("set operand source");
            }
            for (slot, (reference, link)) in operand.fields.iter().zip(&r#use.bindings).enumerate()
            {
                let field = inputs.get(reference).ok_or("KeyError")?;
                let matches: Vec<_> = bound[0]
                    .fields
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.field, &link.canonical.field))
                    .collect();
                if matches.len() != 1
                    || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                    || !scopes::same_terminal(&field.terminal.clone().into(), &link.terminal)
                    || !Arc::ptr_eq(&field.binding, &link.input_port)
                    || !Arc::ptr_eq(&field.operand, &operand.r#ref)
                    || field.position != slot as i64
                {
                    return Err("set operand field");
                }
                let realization =
                    rows::field_realization(matches[0]).ok_or("set operand representation")?;
                let mut column = StageColumn::new(
                    slot as i64,
                    &matches[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(matches[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                reads.push(Arc::new(column));
            }
        } else {
            // `getattr(producer, "final", True)`: a JOIN unit has no `final`.
            let Some(producer) = produced.get(&r#use.original.producer).filter(|producer| {
                matches!(&realized.producer, Producer::Unit(unit) if unit == *producer)
                    && realized.source.is_none()
                    && !matches!(producer, Unit::Join(_))
                    && !producer.r#final()
            }) else {
                return Err("set operand producer");
            };
            for (slot, (reference, link)) in operand.fields.iter().zip(&r#use.bindings).enumerate()
            {
                let field = inputs.get(reference).ok_or("KeyError")?;
                let column = unit_column_at(producer, slot)?;
                if !column.terminal.is(terminal_ref(&link.terminal))
                    || !scopes::same_terminal(&field.terminal.clone().into(), &link.terminal)
                    || !Arc::ptr_eq(&field.binding, &link.input_port)
                    || !Arc::ptr_eq(&field.operand, &operand.r#ref)
                    || field.position != slot as i64
                {
                    return Err("set operand terminal");
                }
                let mut read = (*column).clone();
                read.position = slot as i64;
                read.name = format!("c{slot}");
                reads.push(Arc::new(read));
            }
        }
        if realized
            .columns
            .iter()
            .zip(&reads)
            .any(|(actual, expected)| !_same_read(actual, expected))
        {
            return Err("set operand columns");
        }
        reads_by_operand.push(reads);
    }
    if definition.terminals.len() != columns.len() {
        return Err("ValueError: zip() arguments differ in length");
    }
    for (ordinal, (((realized, column), export), terminal)) in set
        .columns
        .iter()
        .zip(&columns)
        .zip(exports)
        .zip(&definition.terminals)
        .enumerate()
    {
        let reads = reads_by_operand
            .iter()
            .map(|item| item.get(ordinal).cloned().ok_or("IndexError"))
            .collect::<Check<Vec<_>>>()?;
        let reasons = column
            .inputs
            .iter()
            .map(|reference| {
                inputs
                    .get(reference)
                    .map(|i| i.evidence.reason)
                    .ok_or("KeyError")
            })
            .collect::<Check<Vec<_>>>()?;
        let realization =
            _set_column_realization(body.kind, body.quantifier, column, &reads, &reasons)?;
        let expected_inputs = operands
            .iter()
            .map(|o| o.fields.get(ordinal).ok_or("IndexError"))
            .collect::<Check<Vec<_>>>()?;
        let label = if set.r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        let image = StageColumn::new(
            ordinal as i64,
            &label,
            terminal_ref(terminal).clone().into(),
            Arc::new(realization.clone()),
        );
        if !Arc::ptr_eq(&realized.source, column)
            || realized.ordinal != ordinal as i64
            || !Arc::ptr_eq(&realized.export, export)
            || !scopes::same_terminal(&realized.output, terminal)
            || !Arc::ptr_eq(&column.output, terminal_ref(terminal))
            || !canonical_is(terminal, export)
            || column.position != ordinal as i64
            || !refs_eq(column.inputs.iter(), expected_inputs.iter().copied())
            || realized
                .inputs
                .iter()
                .zip(&reads)
                .any(|(actual, expected)| !_same_read(actual, expected))
            || realized.inputs.len() != reads.len()
            || !_same_realization(&realized.realization, &realization)
            || realized.label != label
            || realized.symbol.position != ordinal as i64 + 1
            || !realized.symbol.binding.is(&export.r#ref)
            || realized.symbol.name != label
            || !identifier_valid(&label, family, set.r#final, false)
            || !_same_read(&realized.column, &image)
        {
            return Err("set column");
        }
        state.symbols.push(realized.symbol.clone());
    }
    if !same_terminals(&set.terminals, &definition.terminals) {
        return Err("set terminals");
    }
    _verify_body_scope(unit, position, state, false)?;
    state.nodes += setting::node_count(set);
    Ok(())
}

/// Two sequences of plan refs are the same objects in the same order (`tuple(a) == tuple(b)`).
pub(super) fn refs_eq<'a>(
    actual: impl IntoIterator<Item = &'a Arc<Ref>>,
    expected: impl IntoIterator<Item = &'a Arc<Ref>>,
) -> bool {
    let (actual, expected): (Vec<_>, Vec<_>) =
        (actual.into_iter().collect(), expected.into_iter().collect());
    actual.len() == expected.len() && actual.iter().zip(&expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// `unit.columns[position].column` (IndexError or AttributeError past it, or for a JOIN unit).
pub(super) fn unit_column_at(unit: &Unit, position: usize) -> Check<Arc<StageColumn>> {
    let len = match unit {
        Unit::Row(u) => u.columns.len(),
        Unit::Result(u) => u.columns.len(),
        Unit::Set(u) => u.columns.len(),
        Unit::Values(u) => u.columns.len(),
        Unit::Join(_) => 0,
    };
    if position < len {
        Ok(unit_column(unit, position))
    } else {
        Err("IndexError")
    }
}

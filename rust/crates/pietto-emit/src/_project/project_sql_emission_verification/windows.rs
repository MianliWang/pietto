//! Window realizations, frames and window columns.

use super::*;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLCountRead;
use pietto_semantic::semantic::window_semantics::WindowFrameExclusion as Exclusion;

/// py: `_project/project_sql_emission_verification.py:2329`
/// Independently re-derive one window result's own physical realization.
pub fn _window_result_realization(
    family: &str,
    function: &str,
    arguments: &[Arc<windowing::WindowArgument>],
    retained: &(String, BoolOrStr),
) -> Result<Realization, &'static str> {
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let lookup = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, kind)| *kind)
            .ok_or("KeyError")
    };
    if windowing::AGGREGATE.contains(&function) {
        let reads: Option<Vec<&Arc<StageColumn>>> =
            arguments.iter().map(|item| item.read.as_ref()).collect();
        let Some(reads) = reads.filter(|reads| reads.len() <= 1) else {
            return Err("aggregate window argument");
        };
        let argument = reads.first().map(|read| read.realization().as_ref());
        return _aggregate_result_realization(family, function, argument, None, retained);
    }
    if windowing::RANKING.contains(&function) || function == "ntile" {
        if tag != "Int" || !matches!(nullable, BoolOrStr::Bool(false)) {
            return Err("window rank result domain");
        }
        let (storage, bound) = if function == "ntile" {
            windowing::BUCKET_REALIZATION
                .iter()
                .find(|(f, _)| *f == family)
                .ok_or("KeyError")?
                .1
        } else {
            (lookup(windowing::RANK_STORAGE)?, windowing::RANK_MAX)
        };
        let mut domain = dict(&[("kind", "int_range"), ("min", "0")]);
        domain.insert("max".to_owned(), rows::str_value(&bound.to_string()));
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", storage)]),
            BoolOrStr::Bool(false),
            domain,
            Some((0, bound)),
        ));
    }
    if windowing::DISTRIBUTION.contains(&function) {
        if tag != "Float" {
            return Err("window distribution result domain");
        }
        return Ok(Realization::new(
            "Float",
            dict(&[("kind", lookup(windowing::FLOAT_STORAGE)?)]),
            BoolOrStr::Bool(rows::truthy(nullable)),
            dict(&[("kind", "float64")]),
            None,
        ));
    }
    let values: Vec<&Arc<windowing::WindowArgument>> = arguments
        .iter()
        .filter(|item| item.role == "value")
        .collect();
    let [value] = values[..] else {
        return Err("window value result argument");
    };
    let default = arguments
        .iter()
        .find(|item| item.role == "default")
        .and_then(|item| match &item.parameter {
            Some(leaf) => Some(windowing::parameter_default(leaf)),
            None => item.literal.clone(),
        });
    let default = default.as_deref();
    if let Some(leaf) = &value.parameter {
        // A parameter value is its own anchor: a SIGNED anchor displays 21.
        let origin = if leaf.physical_type == "my_signed_int" {
            "literal"
        } else {
            "unsupported"
        };
        return resolved_window_value_result(family, &leaf.realization, origin, default, retained);
    }
    let read = value.read.as_ref().ok_or("window value result argument")?;
    // Keep the independent width check's own origin projection.
    resolved_window_value_result(
        family,
        read.realization(),
        _window_origin(read),
        default,
        retained,
    )
}

/// The origin class of a window value read: `aggregate`, `literal`, `field`, `window`,
/// `computed` or `unsupported`.
fn _window_origin(read: &StageColumn) -> &'static str {
    use pietto_plan::py::SQLAnchorOrSQLUnary as Signed;
    if let Some(aggregate) = &read.aggregate {
        return if matches!(aggregate.kind.as_str(), "group_key" | "aggregate_result") {
            "aggregate"
        } else {
            "unsupported"
        };
    }
    if let Some(literal) = &read.literal {
        let mut value = match &literal.value {
            Chain::SQLNull(_) => return "unsupported",
            Chain::SQLAnchor(anchor) => Signed::SQLAnchor(anchor.clone()),
            Chain::SQLUnary(unary) => unary.operand.clone(),
        };
        loop {
            match value {
                Signed::SQLUnary(unary) => value = unary.operand.clone(),
                Signed::SQLAnchor(anchor) => {
                    return if anchor.physical_type == "my_signed_int" {
                        "literal"
                    } else {
                        "unsupported"
                    };
                }
            }
        }
    }
    match (&read.field, &read.window) {
        (Some(_), None) => "field",
        (None, Some(_)) => "window",
        (None, None) => "computed",
        _ => "unsupported",
    }
}

/// py: `_project/project_sql_emission_verification.py:2411`
/// Independent original value-result rule on resolved physical evidence. `Err` is the raised
/// exception: a `ValueError`'s message, or `KeyError`/`TypeError`.
pub fn resolved_window_value_result(
    family: &str,
    carrier: &Realization,
    origin: &str,
    default: Option<&str>,
    retained: &(String, BoolOrStr),
) -> Result<Realization, &'static str> {
    let (tag, nullable) = (retained.0.as_str(), retained.1.clone());
    if tag != carrier.tag {
        return Err("window value result logical type");
    }
    if family == "mysql" && tag == "Bool" {
        // A computed Bool, whatever the storage of the value.
        return Ok(Realization::new(
            tag,
            dict(&[("kind", "my_signed_bool")]),
            nullable,
            dict(&[("kind", "bool01")]),
            None,
        ));
    }
    if tag == "Text"
        && let Some(default) = default.filter(|d| d.starts_with(windowing::BINDING_DEFAULT))
    {
        return windowing::binding_default_text(family, carrier, default, &nullable)
            .ok_or("window Text default");
    }
    if tag == "Text" {
        let width = windowing::text_default_width(default, family);
        if default.is_some_and(|d| d != "NULL") && width.is_none() {
            return Err("window Text default");
        }
        let mut storage = carrier.storage.clone();
        if family == "mysql"
            && let Some(token) = default.filter(|d| *d != "NULL")
        {
            let length =
                windowing::mysql_default_length(carrier, token).ok_or("window Text default")?;
            storage.insert("length".to_owned(), rows::int_value(length));
        }
        let mut domain = carrier.domain.clone();
        if let Some(width) = width
            && !matches!(domain.get("max_characters"), Some(Value::Null))
        {
            let current = match domain.get("max_characters") {
                None => return Err("KeyError"),
                Some(Value::Int(current)) => current.clone(),
                Some(value) => py_number(value).ok_or("TypeError")?.into(),
            };
            domain.insert(
                "max_characters".to_owned(),
                Value::Int(current.max(width.into())),
            );
        }
        return Ok(Realization::new(tag, storage, nullable, domain, None).from_texts([carrier]));
    }
    if tag != "Int" {
        return Ok(Realization::new(
            tag,
            carrier.storage.clone(),
            nullable,
            carrier.domain.clone(),
            None,
        ));
    }
    let (storage, domain) = resolved_window_integer_result(family, carrier, origin, default)?;
    let mut proof = rows::proven_int_bounds(carrier).ok_or("window value proof")?;
    if default == Some(windowing::BINDING_DEFAULT) {
        proof = (_I64_MIN, _I64_MAX);
    } else if let Some(default) = default.filter(|d| *d != "NULL") {
        // resolved_window_integer_result admitted it: a signed 64-bit decimal.
        let number: i64 = default.parse().expect("a signed64 default");
        proof = (proof.0.min(number), proof.1.max(number));
    }
    Ok(Realization::new(
        "Int",
        storage,
        nullable,
        domain,
        Some(proof),
    ))
}

/// py: `_project/project_sql_emission_verification.py:2441`
pub const _PG_INT_BITS: &[(&str, i64)] = &[("pg_int2", 16), ("pg_int4", 32), ("pg_int8", 64)];

/// py: `_project/project_sql_emission_verification.py:2442`
pub const _PG_INT_OF_BITS: &[(i64, &str)] = &[(16, "pg_int2"), (32, "pg_int4"), (64, "pg_int8")];

/// py: `_project/project_sql_emission_verification.py:2443`
pub const _MYSQL_FIELD_DISPLAY: &[(&str, i64)] =
    &[("my_smallint", 6), ("my_int", 11), ("my_bigint", 20)];

/// py: `_project/project_sql_emission_verification.py:2446`
/// Re-derive one Int navigation/frame-value result's width and enclosure.
///
/// PostgreSQL's anycompatible lag/lead default joins the width choice through its own literal
/// type; MySQL's is INT below ten display characters of the reviewed carrier column or
/// non-negative default literal, BIGINT from ten.
pub fn _window_integer_result(
    family: &str,
    read: &StageColumn,
    default: Option<&str>,
) -> Result<(rows::Dict, rows::Dict), &'static str> {
    resolved_window_integer_result(family, read.realization(), _window_origin(read), default)
}

/// py: `_project/project_sql_emission_verification.py:2479`
/// Independent original integer-width verifier on resolved origin evidence: the result's
/// `(storage, domain)`.
pub fn resolved_window_integer_result(
    family: &str,
    realization: &Realization,
    origin: &str,
    default: Option<&str>,
) -> Result<(rows::Dict, rows::Dict), &'static str> {
    let kind = realization.storage.get("kind");
    let kind_in = |table: &[(&str, i64)]| {
        table
            .iter()
            .find(|(name, _)| kind.is_some_and(|k| rows::str_is(k, name)))
            .map(|(_, value)| *value)
    };
    let domain = &realization.domain;
    let proof = rows::proven_int_bounds(realization);
    let (false, Some(proof)) = (
        domain
            .get("kind")
            .is_none_or(|k| !rows::str_is(k, "int_range")),
        proof,
    ) else {
        return Err("window value interval");
    };
    let bound_of = |name: &str| match domain.get(name) {
        None => Err("KeyError"),
        Some(Value::Str(text)) => PyInt::parse(text)
            .map(|n| {
                n.decimal_unlimited()
                    .parse::<i128>()
                    .expect("an i128 domain bound")
            })
            .map_err(|_| "invalid literal for int()"),
        Some(other) => py_number(other).ok_or("TypeError"),
    };
    let (mut low, mut high) = (bound_of("min")?, bound_of("max")?);
    let (mut proof_low, mut proof_high) = (i128::from(proof.0), i128::from(proof.1));
    let mut number = None;
    // An Int parameter default may be any signed64 binding: PostgreSQL types its int8 anchor
    // int8 and MySQL displays its SIGNED anchor as 21.
    let bound = default == Some(windowing::BINDING_DEFAULT);
    let (min64, max64) = (i128::from(_I64_MIN), i128::from(_I64_MAX));
    if bound {
        (low, high, proof_low, proof_high) = (min64, max64, min64, max64);
    } else if let Some(default) = default.filter(|d| *d != "NULL") {
        let digits = default.strip_prefix('-').unwrap_or(default);
        if digits.is_empty()
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || (digits.len() > 1 && digits.starts_with('0'))
        {
            return Err("window default literal form");
        }
        let value = default.parse::<i128>().unwrap_or(i128::MAX);
        if !(min64 <= value && value <= max64) {
            return Err("window default outside signed64");
        }
        number = Some(value);
        (low, high) = (low.min(value), high.max(value));
        (proof_low, proof_high) = (proof_low.min(value), proof_high.max(value));
    }
    let storage = if family == "postgres" {
        let Some(mut bits) = kind_in(_PG_INT_BITS) else {
            return Err("PostgreSQL window value width");
        };
        if bound {
            bits = 64;
        } else if let Some(number) = number {
            bits = bits.max(if (-(1i128 << 31)..1i128 << 31).contains(&number) {
                32
            } else {
                64
            });
        }
        _PG_INT_OF_BITS
            .iter()
            .find(|(b, _)| *b == bits)
            .expect("a reviewed width")
            .1
    } else {
        let signed = kind_in(&[("my_signed_int", 20)]);
        let display = match origin {
            "aggregate" | "field" | "window" | "computed" => {
                kind_in(_MYSQL_FIELD_DISPLAY).or(signed)
            }
            "literal" => signed.map(|_| 21),
            _ => None,
        };
        let Some(mut display) = display else {
            return Err("MySQL window value carrier outside the reviewed classes");
        };
        if bound {
            display = display.max(21);
        } else if let Some(number) = number {
            if number < 0 {
                return Err("MySQL window default literal form");
            }
            display = display.max(number.to_string().len() as i64 + 1);
        }
        match origin {
            // The window value of a computed Int, a VALUES column's too, is a computed Int, of a
            // type that MySQL picks.
            "computed" => "my_signed_int",
            "field" | "window" if signed.is_some() => "my_signed_int",
            _ if display < 10 => "my_int",
            _ => "my_bigint",
        }
    };
    let storage = dict(&[("kind", storage)]);
    let limits = rows::signed_range(&storage);
    match limits {
        Some((min, max)) if i128::from(min) <= proof_low && proof_high <= i128::from(max) => {}
        _ => return Err("window value interval outside its storage"),
    }
    let mut domain = dict(&[("kind", "int_range")]);
    domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
    domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
    Ok((storage, domain))
}

/// py: `_project/project_sql_emission_verification.py:3157`
pub const _I64_MIN: i64 = i64::MIN;

/// py: `_project/project_sql_emission_verification.py:3158`
pub const _I64_MAX: i64 = i64::MAX;

/// py: `_project/project_sql_emission_verification.py:3161`
/// The retained frame re-derived from its policy alone.
///
/// Returns the unit, both exact bounds and the exclusion, plus every finite offset in retained
/// order, or None without a frame. A finite offset must be an exact non-negative integer inside
/// signed64 (R15-INT-OFFSET-V1).
pub fn _window_frame_expectation(
    ast: &Ast,
    policy: &ProjectSQLWindowPolicy,
) -> Result<(Option<FrameExpectation>, Vec<(String, i64)>), &'static str> {
    use pietto_ast::ast_nodes::{Expr, LiteralValue};
    use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
    let resolved = match &policy.specification.frame {
        Frame::ValidatedFrame(frame) => &frame.resolved,
        Frame::ValidatedFrameNotApplicable(frame) => &frame.resolved,
    };
    let Some(unit) = resolved.unit else {
        return Ok((None, Vec::new()));
    };
    let (mut bounds, mut offsets) = (Vec::new(), Vec::new());
    for bound in [resolved.start, resolved.end] {
        let bound = ast.get(bound.ok_or("window frame bound evidence")?);
        let kind = bound.kind.value();
        if let Some((_, spelling)) = windowing::BOUND_SPELLING.iter().find(|(k, _)| *k == kind) {
            bounds.push((kind.to_owned(), (*spelling).to_owned()));
            continue;
        }
        let suffix = windowing::OFFSET_BOUNDS.iter().find(|(k, _)| *k == kind);
        if let (Some((_, suffix)), Some(Expr::ParameterRefExpr(_))) = (suffix, bound.offset) {
            // The threshold of a RANGE offset holds for 1 here and for its value at a binding.
            bounds.push((kind.to_owned(), (*suffix).to_owned()));
            offsets.push((kind.to_owned(), 1));
            continue;
        }
        let value = match bound.offset {
            Some(Expr::LiteralExpr(literal)) => match &ast.get(literal).value {
                LiteralValue::Int(value) => value.decimal_unlimited().parse::<i64>().ok(),
                _ => None,
            },
            _ => None,
        };
        let (Some((_, suffix)), Some(value @ 0..)) = (suffix, value) else {
            return Err("window frame offset domain");
        };
        bounds.push((kind.to_owned(), format!("{value} {suffix}")));
        offsets.push((kind.to_owned(), value));
    }
    let end = bounds.pop().expect("two bounds");
    let start = bounds.pop().expect("two bounds");
    Ok((
        Some((unit.value().to_owned(), start, end, resolved.exclusion)),
        offsets,
    ))
}

/// Whether a column has the guard that its retained frame needs. Where the frame leaves out the
/// current row, MySQL first asks whether a row lies there, and the offset of a header parameter,
/// which may be 0, is read again for it.
fn _window_guard(
    family: &str,
    column: &windowing::WindowColumn,
    frame: &Option<FrameExpectation>,
    reads: &[Arc<ProjectSQLCountRead>],
) -> bool {
    use pietto_semantic::semantic::window_semantics::FrameSide;
    let framed = [
        "sum",
        "count",
        "avg",
        "min",
        "max",
        "first_value",
        "last_value",
        "nth_value",
    ];
    let expected = (frame.as_ref())
        .filter(|_| family == "mysql" && framed.contains(&column.function.as_str()))
        .and_then(|(_, start, end, _)| {
            let leaves = |(kind, text): &(String, String), side: &str| {
                kind == side && !text.starts_with("0 ")
            };
            let bare = |text: &str| !text.starts_with(|c: char| c.is_ascii_digit());
            if leaves(end, "offset_preceding") {
                Some((
                    FrameSide::Before,
                    bare(&end.1).then(|| reads.last()).flatten(),
                ))
            } else if leaves(start, "offset_following") {
                Some((
                    FrameSide::After,
                    bare(&start.1).then(|| reads.first()).flatten(),
                ))
            } else {
                None
            }
        });
    match (&column.guard, expected) {
        (None, None) => true,
        (Some(guard), Some((side, read))) => {
            guard.side == side
                && match (&guard.parameter, read) {
                    (None, None) => true,
                    (Some(leaf), Some(read)) => count_leaf(family, leaf, read),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// A frame's unit, both bounds as (kind, spelling) and its exclusion.
pub type FrameExpectation = (
    String,
    (String, String),
    (String, String),
    Option<pietto_semantic::semantic::window_semantics::WindowFrameExclusion>,
);

/// py: `_project/project_sql_emission_verification.py:3193`
/// Each finite RANGE threshold re-checked from the occurrence's own key read.
///
/// The key's retained domain must sit inside its reviewed signed storage, and every endpoint's
/// direction-sensitive translation of that whole domain must stay inside signed64; the
/// threshold itself may be wider than the key.
pub fn _range_thresholds_exact(
    unit: &str,
    offsets: &[(String, i64)],
    orders: &[Arc<windowing::WindowOrderItem>],
) -> bool {
    if unit != "range" || offsets.is_empty() {
        return true;
    }
    let [key] = orders else {
        return false;
    };
    let realization = key.read.realization();
    let bits = realization.storage.get("kind").and_then(|kind| {
        rows::INT_WIDTHS
            .iter()
            .find(|(name, _)| rows::str_is(kind, name))
            .map(|(_, b)| *b)
    });
    let (Some(bits), Some((low, high))) = (bits, rows::proven_int_bounds(realization)) else {
        return false;
    };
    let half = 1i128 << (bits - 1);
    let (low, high) = (i128::from(low), i128::from(high));
    if !(-half <= low && low <= high && high < half) {
        return false;
    }
    offsets.iter().all(|(kind, offset)| {
        let offset = i128::from(*offset);
        let below = (kind == "offset_preceding") == (key.direction == "asc");
        let (lower, upper) = if below {
            (low - offset, high - offset)
        } else {
            (low + offset, high + offset)
        };
        i128::from(_I64_MIN) <= lower && upper <= i128::from(_I64_MAX)
    })
}

/// py: `_project/project_sql_emission_verification.py:3227`
pub const _COUNT_LOWER: &[(&str, i64)] = &[("offset", 0), ("bucket", 1), ("position", 1)];

/// py: `_project/project_sql_emission_verification.py:3228`
pub const _COUNT_UPPER: &[(&str, i64)] = &[("postgres", (1 << 31) - 1), ("mysql", i64::MAX)];

/// py: `_project/project_sql_emission_verification.py:3229`
pub const _COUNT_STORAGE: &[(&str, &str)] = &[("postgres", "pg_int4"), ("mysql", "my_signed_int")];

/// Whether a LIMIT's or a frame offset's placeholder is the one its retained read has.
pub fn count_leaf(
    family: &str,
    leaf: &rows::SQLParameterRead,
    read: &Arc<ProjectSQLCountRead>,
) -> bool {
    use parameters::{Original, Parameter};
    let is_read = |original: &Original| matches!(original, Original::Count(found) if Arc::ptr_eq(found, read));
    let storage = if family == "postgres" {
        "pg_int8"
    } else {
        "my_signed_int"
    };
    let mut domain = dict(&[("kind", "int_range")]);
    domain.insert("min".to_owned(), rows::str_value("0"));
    domain.insert("max".to_owned(), rows::str_value(&_I64_MAX.to_string()));
    let mut expected = Realization::new(
        "Int",
        dict(&[("kind", storage)]),
        BoolOrStr::Bool(false),
        domain,
        Some((0, _I64_MAX)),
    );
    expected.binding = true;
    expected.obligation = Some("structural_count_interval".to_owned());
    is_read(&leaf.original)
        && is_read(&leaf.r#use.original)
        && leaf.r#use.slot.is_none()
        && matches!(&leaf.r#use.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, &read.parameter))
        && parameters::parameter_physical(family, "Int") == Some(leaf.physical_type.as_str())
        && leaf.r#use.physical_type == leaf.physical_type
        && _same_realization(&leaf.realization, &expected)
}

/// py: `_project/project_sql_emission_verification.py:3232`
pub fn _window_parameter_argument(
    request: &PreparedEmission,
    item: &Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowArgument>,
    leaf: &rows::SQLParameterRead,
    control: &rows::SQLParameterRead,
) -> Result<bool, Raised> {
    use parameters::{Original, Parameter};
    let family = request.family.as_str();
    let is_item = |original: &Original| matches!(original, Original::WindowArgument(found) if Arc::ptr_eq(found, item));
    let Some(parameter) = &item.parameter else {
        return Ok(false);
    };
    let physical = || {
        parameters::parameter_physical(family, &parameter.tag)
            .ok_or_else(|| Raised::new("KeyError", &format!("'{}'", parameter.tag)))
    };
    if !matches!(item.expression, Expr::ParameterRefExpr(_)) {
        return Ok(false);
    }
    if !request
        .plan()?
        .parameters
        .iter()
        .any(|p| Arc::ptr_eq(p, parameter))
        || !is_item(&leaf.original)
        || !is_item(&control.original)
        || !Arc::ptr_eq(&leaf.r#use, &control.r#use)
        || !is_item(&leaf.r#use.original)
        || leaf.r#use.slot.is_some()
        || !matches!(&leaf.r#use.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, parameter))
        || leaf.physical_type != physical()?
        || leaf.r#use.physical_type != leaf.physical_type
    {
        return Ok(false);
    }
    let nullable = parameter.value_type.nullability
        == pietto_semantic::semantic::model::EffectiveNullability::Nullable;
    let role = item.role.value();
    let lookup = |table: &[(&str, i64)], key: &str| {
        table
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .ok_or_else(|| Raised::new("KeyError", &format!("'{key}'")))
    };
    let expected = if _COUNT_LOWER.iter().any(|(k, _)| *k == role) {
        let (low, high) = (lookup(_COUNT_LOWER, role)?, lookup(_COUNT_UPPER, family)?);
        let storage = _COUNT_STORAGE
            .iter()
            .find(|(k, _)| *k == family)
            .map(|(_, v)| *v)
            .expect("the families of _COUNT_UPPER");
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
        let mut expected = Realization::new(
            "Int",
            dict(&[("kind", storage)]),
            BoolOrStr::Bool(false),
            domain,
            Some((low, high)),
        );
        expected.binding = true;
        expected.obligation = Some("structural_count_interval".to_owned());
        if parameter.tag != "Int" || nullable {
            return Ok(false);
        }
        Arc::new(expected)
    } else if matches!(
        (role, parameter.tag.as_str()),
        ("value", "Int" | "Float") | ("default", "Int" | "Text")
    ) {
        rows::parameter_realization(
            family,
            &parameter.tag,
            nullable,
            false,
            &PyValue::None,
            None,
        )?
    } else {
        return Ok(false);
    };
    Ok(_same_realization(&leaf.realization, &expected)
        && _same_realization(&control.realization, &expected))
}

/// py: `_project/project_sql_emission_verification.py:3280`
/// Re-derive one window result column from the retained plan alone. `columns` are the stage's
/// input reads by input port; `definitions` the body's generated WINDOW definitions. `Err` is
/// an exception Python raises here (the caller answers False for both).
pub fn _verify_window_column(
    ast: &Ast,
    request: &PreparedEmission,
    column: &crate::_project::project_sql_emission_ast::RowColumn,
    window: &Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow>,
    export: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort,
    columns: &crate::_project::project_sql_emission_ast::Available,
    definitions: &[Arc<windowing::WindowDefinition>],
    state: &mut State,
) -> Check<bool> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification._verify_window_column",
    );
    use crate::_project::project_sql_emission_ast::{RowColumn, scalar_columns};
    use pietto_plan::_project::project_sql_plan_windows::{
        FrameValue, Navigation, ProjectSQLWindowArgumentRole as ArgumentRole,
    };
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as UseRole;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let policies = windowing::window_policies(&plan);
    let uses = windowing::window_uses(&plan);
    let arguments = windowing::window_arguments(&plan);
    let RowColumn::Window(column) = column else {
        return Ok(false);
    };
    if !Arc::ptr_eq(&column.window, window) || !Arc::ptr_eq(&export.source, &window.r#ref) {
        return Ok(false);
    }
    let Some(function) = windowing::function_identity(ast, window)
        .filter(|f| windowing::SPELLING.iter().any(|(k, _)| k == f))
    else {
        return Ok(false);
    };
    let function = function.as_str();
    if column.function != function || column.selected != window.selected.is_some() {
        return Ok(false);
    }
    let aggregate = windowing::AGGREGATE.contains(&function);
    if aggregate && !windowing::aggregate_target(family, function) {
        return Ok(false);
    }
    let Some(policy) = policies.get(&window.r#ref) else {
        return Ok(false);
    };
    if windowing::unsupported_modifier(policy.modifiers.as_deref()).is_some() {
        return Ok(false);
    }
    let items: &[_] = arguments.get(&window.r#ref).map_or(&[], Vec::as_slice);
    let window_uses: &[_] = uses.get(&window.r#ref).map_or(&[], Vec::as_slice);
    let arity = (windowing::ARITY.iter())
        .find(|(name, _)| *name == function)
        .map(|(_, arity)| *arity)
        .ok_or("KeyError")?;
    let (low, high) = (arity[0], arity[1]);
    if !(low..=high).contains(&(items.len() as i64))
        || items.len() != window.arguments.len()
        || column.arguments.len() != items.len()
    {
        return Ok(false);
    }
    // Independently recheck the selected native signature from retained structural facts,
    // before consuming any builder argument reconstruction.
    if family == "postgres" {
        let mut native_value = None;
        let mut minimum = 1;
        if function == "ntile" {
            native_value = policy.bucket_count.clone();
        } else if function == "nth_value" {
            let fact = match policy.frame_value.as_ref().ok_or("AttributeError")? {
                FrameValue::FrameValueWindowSemanticFact(f) => f.position_fact.as_ref(),
                FrameValue::FrameValueWindowComputation(f) => f.position_fact.as_ref(),
            };
            native_value = fact.ok_or("AttributeError")?.effective_value.clone();
        } else if ["lag", "lead"].contains(&function)
            && items.iter().any(|item| item.role == ArgumentRole::Offset)
        {
            native_value = match policy.navigation.as_ref().ok_or("AttributeError")? {
                Navigation::NavigationWindowSemanticFact(n) => {
                    n.offset_fact.effective_value.clone()
                }
                Navigation::NavigationWindowComputation(n) => n.offset_fact.effective_value.clone(),
            };
            minimum = 0;
        }
        if native_value.is_some_and(|value| {
            !(PyInt::from(minimum)..=PyInt::from(2_147_483_647)).contains(&value)
        }) {
            return Ok(false);
        }
    }
    // A placeholder's use (order, index) is checked by verify_row_parameters; here the
    // control takes the same use and re-derives everything else.
    let allocated: Vec<_> = (column.arguments.iter())
        .filter_map(|argument| argument.parameter.as_ref().map(|p| p.r#use.clone()))
        .collect();
    let mut native = parameters::occurrence_uses(&allocated);
    let Ok(expected) = windowing::independent_arguments(
        ast,
        policy,
        items,
        window_uses,
        &scalar_columns(columns),
        Some(family),
        Some(&mut native),
    ) else {
        return Ok(false);
    };
    // An aggregate over a window keeps R13's argument law and casts (Q1).
    let control_read = if aggregate {
        expected.first().and_then(|argument| argument.read.clone())
    } else {
        None
    };
    if aggregate
        && (control_read.is_none() == !expected.is_empty()
            || control_read.is_none() && function != "count"
            || windowing::aggregate_argument_problem(family, function, &expected).is_some())
    {
        return Ok(false);
    }
    let control_realization = control_read
        .as_ref()
        .and_then(|read| read.realization.as_deref());
    let argument_cast = if grouping::float_argument(control_realization) {
        None
    } else if function == "avg" || function == "sum" && family == "postgres" {
        grouping::argument_cast(family, function, control_realization)
    } else {
        None
    };
    // MySQL sends a rank or bucket as BIGINT UNSIGNED; it is cast to SIGNED.
    let result_cast = if family == "mysql"
        && ["row_number", "rank", "dense_rank", "ntile"].contains(&function)
        || grouping::mysql_widened_extremum(family, function, control_realization)
    {
        Some("SIGNED".to_owned())
    } else if function == "sum" {
        match control_realization.map(|argument| argument.tag.as_str()) {
            Some("Int" | "Duration") if family == "postgres" => Some("pg_catalog.int8".to_owned()),
            _ => decimals::total_cast(family, control_realization),
        }
    } else {
        None
    };
    if column.argument_cast != argument_cast || column.result_cast != result_cast {
        return Ok(false);
    }
    // A sum that has a value in each row finds one to add where the frame holds its own row.
    let own_row = (column.specification.frame.as_ref()).is_some_and(|frame| {
        // Require the exact literal on the opposite side. A placeholder
        // carries only the direction, so it cannot witness zero here.
        let start = matches!(
            &*frame.start.0,
            "unbounded_preceding" | "offset_preceding" | "current_row"
        ) || (frame.start.0 == "offset_following" && frame.start.1 == "0 FOLLOWING");
        let end = matches!(
            &*frame.end.0,
            "current_row" | "offset_following" | "unbounded_following"
        ) || (frame.end.0 == "offset_preceding" && frame.end.1 == "0 PRECEDING");
        start
            && end
            && matches!(
                frame.exclusion,
                None | Some(Exclusion::NoOthers | Exclusion::Ties)
            )
    });
    let never_none = control_realization.is_some_and(rows::Realization::nullable_false);
    if column.or_zero != (function == "sum" && !(own_row && never_none)) {
        return Ok(false);
    }
    for ((item, realized), control) in items.iter().zip(&column.arguments).zip(&expected) {
        let reads_ok = match (&realized.read, &control.read) {
            (Some(actual), Some(expected)) => _same_read(actual, expected),
            (None, None) => true,
            _ => false,
        };
        let parameters_ok = match (&realized.parameter, &control.parameter) {
            (Some(leaf), Some(control)) => _window_parameter_argument(request, item, leaf, control)
                .map_err(|_| "ValueError")?,
            (None, None) => true,
            _ => false,
        };
        if realized.position != control.position
            || realized.role != control.role
            || realized.literal != control.literal
            || !reads_ok
            || !parameters_ok
        {
            return Ok(false);
        }
    }
    let specification = &column.specification;
    if specification.parent.is_some() {
        return Ok(false);
    }
    let mut referenced = None;
    // A frame that holds a placeholder is written in place, never shared by name.
    match (policy.named_use.as_ref()).filter(|_| policy.frame_parameters.is_empty()) {
        None => {
            if specification.symbol.is_some() {
                return Ok(false);
            }
        }
        Some(named) => {
            // The occurrence's own complete specification is the authority: the one generated
            // definition its symbol names must be that same specification, not merely a
            // definition of the same declaration.
            let declaration = named.composed.base.target_declaration;
            let Some(symbol) = &specification.symbol else {
                return Ok(false);
            };
            let matches: Vec<_> = (definitions.iter())
                .filter(|item| Arc::ptr_eq(&item.symbol, symbol))
                .collect();
            let [only] = matches.as_slice() else {
                return Ok(false);
            };
            if only.named_use.composed.base.target_declaration != declaration
                || only.specification.symbol.is_some()
                || only.specification.parent.is_some()
            {
                return Ok(false);
            }
            referenced = Some(only.specification.clone());
        }
    }
    let partitions: Vec<_> = (window_uses.iter())
        .filter(|u| u.role == UseRole::WindowPartition)
        .collect();
    let orders: Vec<_> = (window_uses.iter())
        .filter(|u| u.role == UseRole::WindowOrder)
        .collect();
    let Ok((frame_expected, offsets)) = _window_frame_expectation(ast, policy) else {
        return Ok(false);
    };
    // `columns[use.input]` as a scan column (a nested read has no scalar image).
    let input = |reference: &Option<Arc<Ref>>| -> Check<&Arc<StageColumn>> {
        match reference.as_ref().and_then(|r| columns.get(r)) {
            Some(ReadColumn::StageColumn(column)) => Ok(column),
            Some(ReadColumn::NestedRead(_)) => Err("AttributeError"),
            None => Err("KeyError"),
        }
    };
    for candidate in std::iter::once(specification).chain(referenced.as_ref()) {
        let own = Arc::ptr_eq(candidate, specification);
        if candidate.partitions.len() != partitions.len() || candidate.orders.len() != orders.len()
        {
            return Ok(false);
        }
        for ((binding, read), r#use) in candidate.partitions.iter().zip(&partitions) {
            let position = usize::try_from(r#use.role_position).map_err(|_| "IndexError")?;
            if own
                && !Arc::ptr_eq(
                    binding,
                    policy.partitions.get(position).ok_or("IndexError")?,
                )
                || !_same_read(read, input(&r#use.input)?)
                || !read
                    .realization
                    .as_ref()
                    .is_some_and(|r| _order_key(r, family))
            {
                return Ok(false);
            }
        }
        for (item, r#use) in candidate.orders.iter().zip(&orders) {
            let position = usize::try_from(r#use.role_position).map_err(|_| "IndexError")?;
            let binding = policy.orders.get(position).ok_or("IndexError")?;
            if own && !Arc::ptr_eq(&item.binding, binding)
                || item.direction != binding.effective_direction
                || !["asc", "desc"].contains(&item.direction.as_str())
                || item.nulls != ast.get(binding.order_item).null_order()
                || !_same_read(&item.read, input(&r#use.input)?)
                || !item
                    .read
                    .realization
                    .as_ref()
                    .is_some_and(|r| _order_key(r, family))
            {
                return Ok(false);
            }
        }
        let frame = candidate.frame.as_deref();
        match (&frame_expected, frame) {
            (None, None) => {}
            (Some((unit, start, end, exclusion)), Some(frame)) => {
                let leaves: Vec<_> = frame.parameters.iter().flatten().collect();
                if (&frame.unit, &frame.start, &frame.end) != (unit, start, end)
                    || ([start, end].into_iter().zip(&frame.parameters)).any(
                        |((kind, text), leaf)| {
                            let bare = windowing::OFFSET_BOUNDS.contains(&(kind, text));
                            bare != leaf.is_some()
                        },
                    )
                    || leaves.len() != policy.frame_parameters.len()
                    || !(leaves.iter().zip(&policy.frame_parameters))
                        .all(|(leaf, read)| count_leaf(family, leaf, read))
                    || frame.exclusion != *exclusion
                    || windowing::frame_problem(Some(frame), family).is_some()
                    || windowing::excluded_ties_problem(family, function, &expected, Some(frame))
                        .is_some()
                    || windowing::offset_range_problem(Some(frame), &candidate.orders, family)
                        .is_some()
                    || !_range_thresholds_exact(&frame.unit, &offsets, &candidate.orders)
                {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
    }
    if !_window_guard(family, column, &frame_expected, &policy.frame_parameters) {
        return Ok(false);
    }
    if column.column.window.is_none() || !column.column.terminal.is(&export.r#ref) {
        return Ok(false);
    }
    let Some(retained) = windowing::result_value(window) else {
        return Ok(false);
    };
    // The control arguments read the verifier's own stage columns, so a carrier's origin
    // class is never taken from the artifact's own claim.
    let Ok(realization) = _window_result_realization(family, function, &expected, &retained) else {
        return Ok(false);
    };
    if !(column.column.realization.as_ref())
        .is_some_and(|actual| _same_realization(actual, &realization))
    {
        return Ok(false);
    }
    state.nodes += windowing::column_nodes(column);
    Ok(true)
}

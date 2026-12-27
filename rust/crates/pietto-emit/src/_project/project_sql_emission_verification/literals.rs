//! Literals and parameters: decoding, ports and the parameter checks.

use super::*;

/// py: `_project/project_sql_emission_verification.py:563`
/// Every port a fixed literal crosses is a non-null builtin field of the literal's own tag.
pub fn _literal_ports(
    ast: &Ast,
    origin: &parameters::LiteralOrigin,
    ports: &[&pietto_plan::_project::project_sql_plan::ProjectSQLPort],
) -> bool {
    use pietto_project_core::_project::model::{
        ProjectResolvedTypeKind, ProjectRowFieldNullability,
    };
    let original = match &origin.value {
        Chain::SQLNull(node) => &node.original,
        Chain::SQLAnchor(node) => &node.original,
        Chain::SQLUnary(node) => &node.original,
    };
    let tag = parameters::tag_of(ast, original);
    ports.iter().all(|port| {
        let resolved = &port.field.evidence.resolved_type;
        resolved.kind == ProjectResolvedTypeKind::Builtin
            && Some(resolved.name.as_str()) == tag
            && port.field.effective_nullability == ProjectRowFieldNullability::NonNull
    })
}

/// py: `_project/project_sql_emission_verification.py:573`
/// Read actual post-aggregate/window filter uses, not retained fact maps: whether `literal` is
/// an expression beneath a SATISFYING or QUALIFY filter of a block the layout defines.
pub fn _active_specialized_literal(
    plan: &ProjectSQLPlan,
    layout: &scopes::EmissionLayout,
    literal: pietto_ast::ast_nodes::Expr,
) -> Result<bool, &'static str> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as Site;
    let definitions: HashSet<*const Ref> = (layout.definitions.iter())
        .map(|definition| Arc::as_ptr(&definition.original.r#ref))
        .collect();
    let blocks: HashSet<*const Ref> = (plan.blocks.iter())
        .filter(|block| definitions.contains(&Arc::as_ptr(&block.definition)))
        .map(|block| Arc::as_ptr(&block.r#ref))
        .collect();
    let expressions: HashMap<*const Ref, &ProjectSQLExpression> = (plan.expressions.iter())
        .map(|expression| (Arc::as_ptr(expression.r#ref()), expression))
        .collect();
    let children = _operand_children(plan)?;
    let mut pending: Vec<&Arc<Ref>> = Vec::new();
    for item in &plan.filters {
        let (block, role) = match &item.site {
            Site::ProjectSQLExpressionSite(s) => (&s.block, s.role.value()),
            Site::ProjectSQLJoinedSite(s) => (&s.block, s.role.value()),
            Site::ProjectSQLAggregateSite(s) => (&s.block, s.role.value()),
            Site::ProjectSQLQualifySite(s) => (&s.block, s.role.value()),
        };
        if blocks.contains(&Arc::as_ptr(block)) && matches!(role, "satisfying" | "qualify") {
            pending.push(&item.predicate);
        }
    }
    let mut seen = HashSet::new();
    while let Some(reference) = pending.pop() {
        if !seen.insert(Arc::as_ptr(reference)) {
            continue;
        }
        let Some(expression) = expressions.get(&Arc::as_ptr(reference)) else {
            continue;
        };
        if expression.expression() == literal {
            return Ok(true);
        }
        pending.extend(children.get(&Arc::as_ptr(reference)).into_iter().flatten());
    }
    Ok(false)
}

impl<'a> Tokens<'a> {
    /// py: `verify_sql_bytes.scalar`: one fixed-literal chain's tokens, leaf checked by value.
    pub(crate) fn scalar(&mut self, ast: &Ast, family: &str, value: &Chain) -> Check<()> {
        let nodes = parameters::value_nodes(value);
        let (leaf, wrappers) = nodes.split_last().ok_or("IndexError")?;
        let tag = parameters::tag_of(ast, leaf.original()).ok_or("TypeError")?;
        let mut opened = Vec::new();
        for (index, node) in wrappers.iter().enumerate() {
            opened.push((node, self.offset));
            let subject = RenderSubject::from(node.original().r#ref());
            match node {
                ValueNode::SQLUnary(unary) => {
                    let operator = unary.original.operator(ast).ok_or("AttributeError")?;
                    let literal = !matches!(nodes[index + 1], ValueNode::SQLUnary(_));
                    let open = parameters::sign_open(family, tag, operator, literal);
                    self.take("syntax", "unary_open", &subject, Some(open), false)?;
                }
                _ => {
                    self.take("syntax", "anchor_open", &subject, Some("CAST("), false)?;
                }
            }
        }
        match leaf {
            ValueNode::SQLParameter(parameter) => {
                let placeholder = if family == "postgres" {
                    format!("${}", parameter.r#use.server_index)
                } else {
                    "?".to_owned()
                };
                self.take(
                    "parameter",
                    tag,
                    &RenderSubject::from(&parameter.site),
                    Some(&placeholder),
                    false,
                )?;
            }
            ValueNode::SQLNull(null) => {
                let (token, ..) = self.take(
                    "literal",
                    tag,
                    &RenderSubject::from(&null.site),
                    None,
                    false,
                )?;
                if token != "NULL" {
                    return Err("ValueError: typed null token");
                }
                return Ok(());
            }
            ValueNode::SQLLiteral(literal) => {
                let (token, ..) = self.take(
                    "literal",
                    tag,
                    &RenderSubject::from(&literal.site),
                    None,
                    false,
                )?;
                let decoded = decode_literal(&token, tag, family)?;
                if !parameters::same_value(&decoded, &literal.value).map_err(|_| "TypeError")?
                    || decimals::literal_digits(&decoded)
                        != decimals::literal_digits(&literal.value)
                {
                    return Err("ValueError: literal payload mismatch");
                }
            }
            _ => return Err("AssertionError: a literal chain ends in a leaf"),
        }
        for (node, start) in opened.into_iter().rev() {
            let subject = RenderSubject::from(node.original().r#ref());
            let (role, close) = match node {
                ValueNode::SQLUnary(_) => ("unary", ")".to_owned()),
                ValueNode::SQLAnchor(_) if tag == "Decimal" => {
                    let close = decimals::leaf_close(family, leaf);
                    ("anchor", close.ok_or("ValueError: decimal digits")?)
                }
                ValueNode::SQLAnchor(anchor) => {
                    let sql_type = parameters::SQL_TYPES
                        .iter()
                        .chain(parameters::HEADER_SQL_TYPES)
                        .find(|(physical, _)| *physical == anchor.physical_type)
                        .ok_or("KeyError")?
                        .1;
                    let mut close = format!(" AS {sql_type})");
                    if anchor.physical_type == "pg_text" {
                        close.push_str(" COLLATE \"C\"");
                    } else if anchor.physical_type == "my_utf8mb4_text" {
                        close.push_str(" COLLATE utf8mb4_0900_bin");
                    }
                    ("anchor", close)
                }
                _ => return Err("AttributeError"),
            };
            let close_role = if role == "unary" {
                "unary_close"
            } else {
                "anchor_close"
            };
            self.take("syntax", close_role, &subject, Some(&close), false)?;
            self.semantic_ranges
                .push((role, subject, start, self.offset));
        }
        Ok(())
    }
}

/// A literal token's value (Python's per-tag decoding in `scalar`).
fn decode_literal(token: &str, tag: &str, family: &str) -> Check<PyValue> {
    match tag {
        "Bool" => match token {
            "TRUE" => Ok(PyValue::Bool(true)),
            "FALSE" => Ok(PyValue::Bool(false)),
            _ => Err("ValueError: Boolean literal token"),
        },
        "Int" => {
            let digits = token.strip_prefix('-').unwrap_or(token);
            let canonical = !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'));
            if !canonical || token == "-0" {
                return Err("ValueError: integer literal token");
            }
            pyvalue::PyInt::parse(&pyvalue::PyStr::from(token))
                .map(PyValue::Int)
                .map_err(|_| "ValueError")
        }
        "Decimal" => {
            let digits = token.strip_prefix('-').unwrap_or(token);
            let (whole, places) = digits.split_once('.').unwrap_or((digits, "0"));
            let canonical = ([whole, places].iter())
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
                && (whole == "0" || !whole.starts_with('0'));
            pyvalue::decimal::PyDecimal::from_literal(token)
                .filter(|_| canonical)
                .map(|value| PyValue::Decimal(parameters::DecimalValue::Finite(value)))
                .ok_or("ValueError: decimal literal token")
        }
        "Float" => {
            let spelling = if family == "postgres" {
                token
                    .strip_prefix('\'')
                    .and_then(|t| t.strip_suffix('\''))
                    .ok_or("ValueError: double input must be a string token")?
            } else {
                if !token.contains('e') {
                    return Err("ValueError: double requires approximate numeric spelling");
                }
                token.strip_suffix("e0").unwrap_or(token)
            };
            let decoded: f64 = spelling.parse().map_err(|_| "ValueError")?;
            if !decoded.is_finite() || pyvalue::float::repr(decoded) != spelling {
                return Err("ValueError: noncanonical binary64 spelling");
            }
            Ok(PyValue::Float(decoded))
        }
        "Date" | "Timestamp" => {
            let text = token
                .strip_prefix('\'')
                .and_then(|t| t.strip_suffix('\''))
                .ok_or("ValueError: civil literal token")?;
            parameters::parameter_value(tag, &PyValue::Str(pyvalue::PyStr::from(text)))
                .map_err(|_| "ValueError")
        }
        _ if let Some(text) = quoted(token, family) => {
            let text =
                (plain_literal(text).then_some(text)).ok_or("ValueError: plain text literal")?;
            Ok(PyValue::Str(pyvalue::PyStr::from(text)))
        }
        _ if family == "postgres" => {
            let body = token
                .strip_prefix("E'")
                .and_then(|t| t.strip_suffix('\''))
                .ok_or("ValueError: explicit UTF8 string escape")?;
            let bytes = body.as_bytes();
            if bytes.len() % 4 != 0 {
                return Err("ValueError: explicit UTF8 string escape");
            }
            let mut decoded = Vec::with_capacity(bytes.len() / 4);
            for chunk in bytes.chunks(4) {
                let valid = chunk[0] == b'\\'
                    && (b'0'..=b'3').contains(&chunk[1])
                    && (b'0'..=b'7').contains(&chunk[2])
                    && (b'0'..=b'7').contains(&chunk[3]);
                if !valid {
                    return Err("ValueError: explicit UTF8 string escape");
                }
                decoded.push((chunk[1] - b'0') * 64 + (chunk[2] - b'0') * 8 + (chunk[3] - b'0'));
            }
            escaped_text(decoded)
        }
        _ => {
            let body = token
                .strip_prefix("X'")
                .and_then(|t| t.strip_suffix('\''))
                .ok_or("ValueError: UTF8 hexadecimal string")?;
            let bytes = body.as_bytes();
            if bytes.len() % 2 != 0
                || !bytes
                    .iter()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            {
                return Err("ValueError: UTF8 hexadecimal string");
            }
            let decoded: Vec<u8> = bytes
                .chunks(2)
                .map(|pair| {
                    let nibble = |b: u8| {
                        if b.is_ascii_digit() {
                            b - b'0'
                        } else {
                            b - b'a' + 10
                        }
                    };
                    nibble(pair[0]) * 16 + nibble(pair[1])
                })
                .collect();
            escaped_text(decoded)
        }
    }
}

/// What stands between the quotes of a text that is not escaped. A MySQL one that differs from
/// another in case or in the spaces at its end alone is binary: MySQL compares the literals of two
/// expressions of a statement under its connection's collation.
fn quoted<'a>(token: &'a str, family: &str) -> Option<&'a str> {
    let binary = token.strip_prefix("_binary");
    let text = (binary.unwrap_or(token).strip_prefix('\'')?).strip_suffix('\'')?;
    let folds = |c: char| c.is_ascii_lowercase() || c.is_ascii_uppercase();
    let twins = family == "mysql" && (text.contains(folds) || text.ends_with(' '));
    (binary.is_some() == twins).then_some(text)
}

/// Whether every character of a text means itself to all that reads SQL: a letter, a digit, a
/// space or one of `_-.,/+()&#=`.
fn plain_literal(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(c, 'a'..='z' | 'A'..='Z' | '0'..='9' | ' ' | '_' | '-' | '.' | ',' | '/')
            || matches!(c, '+' | '(' | ')' | '&' | '#' | '=')
    })
}

/// The text of a literal that is written by its bytes, which is none that could stand plainly.
fn escaped_text(bytes: Vec<u8>) -> Check<PyValue> {
    let text = String::from_utf8(bytes).map_err(|_| "UnicodeError")?;
    if plain_literal(&text) {
        return Err("ValueError: escaped plain text");
    }
    Ok(PyValue::Str(pyvalue::PyStr::from(text.as_str())))
}

/// `leaf.original.use.slot` of a bound literal leaf, or `leaf.original.parameter` of a
/// header-parameter read (`named`); Python's AttributeError otherwise.
#[derive(Clone)]
enum LeafOwner {
    Slot(parameters::Slot),
    Parameter(parameters::Parameter),
}
impl LeafOwner {
    fn of(original: &Original, named: bool) -> Check<Self> {
        use pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue as CV;
        Ok(match (named, original) {
            (true, Original::Expression(E::ProjectSQLParameterRead(read))) => {
                Self::Parameter(Parameter::Project(read.parameter.clone()))
            }
            (true, Original::WindowArgument(argument)) => Self::Parameter(Parameter::Project(
                argument.parameter.clone().ok_or("AttributeError")?,
            )),
            (true, Original::Count(read)) => {
                Self::Parameter(Parameter::Project(read.parameter.clone()))
            }
            (true, Original::Compiled(CV::CompiledParameterRead(read))) => {
                Self::Parameter(Parameter::Compiled(read.parameter.clone()))
            }
            (false, Original::Expression(E::ProjectSQLBoundLiteral(literal))) => {
                Self::Slot(parameters::Slot::Project(literal.r#use.slot.clone()))
            }
            (false, Original::Compiled(CV::CompiledBoundLiteral(literal))) => {
                Self::Slot(parameters::Slot::Compiled(literal.r#use.slot.clone()))
            }
            _ => return Err("AttributeError"),
        })
    }
    /// Python `is`.
    fn is(&self, other: &Self) -> bool {
        use parameters::Slot as S;
        match (self, other) {
            (Self::Slot(S::Project(a)), Self::Slot(S::Project(b))) => Arc::ptr_eq(a, b),
            (Self::Slot(S::Compiled(a)), Self::Slot(S::Compiled(b))) => Arc::ptr_eq(a, b),
            (Self::Parameter(Parameter::Project(a)), Self::Parameter(Parameter::Project(b))) => {
                Arc::ptr_eq(a, b)
            }
            (Self::Parameter(Parameter::Compiled(a)), Self::Parameter(Parameter::Compiled(b))) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
    /// `use.slot is owner` (or None for a parameter owner).
    fn slot_is(&self, slot: Option<&parameters::Slot>) -> bool {
        match (self, slot) {
            (Self::Slot(_), Some(slot)) => self.is(&Self::Slot(slot.clone())),
            (Self::Parameter(_), None) => true,
            _ => false,
        }
    }
    /// `use.parameter is owner` (or None for a slot owner).
    fn parameter_is(&self, parameter: Option<&Parameter>) -> bool {
        match (self, parameter) {
            (Self::Parameter(_), Some(parameter)) => self.is(&Self::Parameter(parameter.clone())),
            (Self::Slot(_), None) => true,
            _ => false,
        }
    }
}

/// The shared per-leaf law of `verify_parameters` and `verify_row_parameters`: each leaf's use
/// is its own native use, ordinal and server index; one owner keeps one physical type.
fn parameter_leaves_correspond(
    artifact: &EmissionArtifactBase,
    leaves: &[(
        LeafOwner,
        bool,
        &Arc<parameters::NativeUse>,
        &Original,
        PlanRefOrRef,
    )],
) -> Check<Option<Vec<LeafOwner>>> {
    let tokens: Vec<_> = artifact
        .rendered
        .events
        .iter()
        .filter(|event| event.kind == "parameter")
        .collect();
    if artifact.parameter_uses.len() != leaves.len()
        || tokens.len() != leaves.len()
        || i64::try_from(leaves.len()).unwrap_or(i64::MAX)
            > checked_limits(&artifact.request)?.parameters
    {
        return Ok(None);
    }
    let mysql = artifact.request.family == "mysql";
    let mut seen: Vec<(LeafOwner, (i64, String))> = Vec::new();
    for (ordinal, ((use_, (owner, named, leaf_use, original, subject)), token)) in artifact
        .parameter_uses
        .iter()
        .zip(leaves)
        .zip(tokens)
        .enumerate()
    {
        let index = match seen.iter().position(|(seen_owner, _)| seen_owner.is(owner)) {
            Some(at) => at,
            None => {
                seen.push((
                    owner.clone(),
                    (seen.len() as i64 + 1, use_.physical_type.clone()),
                ));
                seen.len() - 1
            }
        };
        let (index, physical) = &seen[index].1;
        let ordinal = ordinal as i64;
        let token_subject = match &token.subject {
            crate::_project::project_sql_emission_rendering::Subject::Ref(reference) => {
                Some(reference)
            }
            crate::_project::project_sql_emission_rendering::Subject::Scope(_)
            | crate::_project::project_sql_emission_rendering::Subject::CompiledScope => None,
        };
        if !Arc::ptr_eq(use_, leaf_use)
            || !same_original(&use_.original, original)
            || !(if *named {
                owner.parameter_is(use_.parameter.as_ref()) && use_.slot.is_none()
            } else {
                owner.slot_is(use_.slot.as_ref()) && use_.parameter.is_none()
            })
            || use_.ordinal != ordinal
            || use_.server_index != (if mysql { ordinal + 1 } else { *index })
            || use_.physical_type != *physical
            || !token_subject.is_some_and(|reference| subject.is(reference))
        {
            return Ok(None);
        }
    }
    Ok(Some(seen.into_iter().map(|(owner, _)| owner).collect()))
}

/// `a is b` of two originals (by their plan refs' identity).
fn same_original(a: &Original, b: &Original) -> bool {
    match (a.r#ref(), b.r#ref()) {
        (parameters::OriginalRef::Project(a), parameters::OriginalRef::Project(b)) => {
            Arc::ptr_eq(&a, &b)
        }
        (parameters::OriginalRef::Compiled(a), parameters::OriginalRef::Compiled(b)) => {
            Arc::ptr_eq(&a, &b)
        }
        _ => false,
    }
}

/// A token's expected subject: a plan ref (`leaf.site.ref`, `leaf.original.ref`).
enum PlanRefOrRef {
    Ref(Arc<Ref>),
    Original(parameters::OriginalRef),
}
impl PlanRefOrRef {
    fn is(&self, reference: &rows::PlanRef) -> bool {
        match (self, reference) {
            (Self::Ref(a), rows::PlanRef::Project(b)) => Arc::ptr_eq(a, b),
            (Self::Original(parameters::OriginalRef::Project(a)), rows::PlanRef::Project(b)) => {
                Arc::ptr_eq(a, b)
            }
            (Self::Original(parameters::OriginalRef::Compiled(a)), rows::PlanRef::Compiled(b)) => {
                Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }
}

/// `leaf.site.ref`.
fn site_ref(site: &parameters::Site) -> PlanRefOrRef {
    match site {
        parameters::Site::Project(site) => PlanRefOrRef::Ref(site.r#ref.clone()),
        parameters::Site::Compiled(site) => {
            PlanRefOrRef::Original(parameters::OriginalRef::Compiled(site.r#ref.clone()))
        }
    }
}

/// py: `_project/project_sql_emission_verification.py:1228`
pub fn verify_parameters(artifact: &EmissionArtifactBase) -> Check<bool> {
    use crate::py::{SQLColumnOrSQLLiteralColumn as C, SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q};
    let plan = artifact.request.plan().map_err(|_| "ValueError")?;
    if !_same(&artifact.fixed_values, &plan.fixed_envelope.values) {
        return Ok(false);
    }
    let Q::SQLSelect(select) = &artifact.ast else {
        return Err("AttributeError");
    };
    let mut leaves = Vec::new();
    for body in select
        .ctes
        .iter()
        .map(|cte| &cte.body)
        .chain(std::iter::once(select))
    {
        for column in &body.columns {
            let C::SQLLiteralColumn(column) = column else {
                continue;
            };
            let Some(value) = &column.value else {
                continue;
            };
            for node in parameters::value_nodes(value) {
                if let ValueNode::SQLParameter(leaf) = node {
                    leaves.push(leaf);
                }
            }
        }
    }
    let described = leaves
        .iter()
        .map(|leaf| {
            Ok((
                LeafOwner::of(&leaf.original, false)?,
                false,
                &leaf.r#use,
                &leaf.original,
                site_ref(&leaf.site),
            ))
        })
        .collect::<Check<Vec<_>>>()?;
    let Some(seen) = parameter_leaves_correspond(artifact, &described)? else {
        return Ok(false);
    };
    Ok(seen.len() == plan.literal_slots.len()
        && plan.literal_slots.iter().all(|slot| {
            seen.iter()
                .any(|owner| owner.is(&LeafOwner::Slot(parameters::Slot::Project(slot.clone()))))
        }))
}

/// py: `_project/project_sql_emission_verification.py:10696`
pub fn verify_row_parameters(artifact: &EmissionArtifactBase) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{
        ParameterLeaf, query_units, row_parameter_leaves,
    };
    let plan = artifact.request.plan().map_err(|_| "ValueError")?;
    if !_same(&artifact.fixed_values, &plan.fixed_envelope.values) {
        return Ok(false);
    }
    let leaves = row_parameter_leaves(query_units(&artifact.ast));
    let described = leaves
        .iter()
        .map(|leaf| {
            Ok(match leaf {
                ParameterLeaf::Read(read) => (
                    LeafOwner::of(&read.original, true)?,
                    true,
                    &read.r#use,
                    &read.original,
                    PlanRefOrRef::Original(read.original.r#ref()),
                ),
                ParameterLeaf::Leaf(leaf) => (
                    LeafOwner::of(&leaf.original, false)?,
                    false,
                    &leaf.r#use,
                    &leaf.original,
                    site_ref(&leaf.site),
                ),
            })
        })
        .collect::<Check<Vec<_>>>()?;
    let Some(seen) = parameter_leaves_correspond(artifact, &described)? else {
        return Ok(false);
    };
    // Every slot is used; a declared parameter may be unread.
    let slot = |slot: &Arc<_>| LeafOwner::Slot(parameters::Slot::Project(Arc::clone(slot)));
    Ok(plan
        .literal_slots
        .iter()
        .all(|item| seen.iter().any(|owner| owner.is(&slot(item))))
        && seen.iter().all(|owner| {
            plan.literal_slots.iter().any(|item| owner.is(&slot(item)))
                || plan.parameters.iter().any(|parameter| {
                    owner.is(&LeafOwner::Parameter(Parameter::Project(parameter.clone())))
                })
        }))
}

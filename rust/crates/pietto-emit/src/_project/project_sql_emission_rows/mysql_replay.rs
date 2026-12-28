//! Prove MySQL arithmetic cells from compiled records without a plan.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// The two cell sets of [`mysql_compiled_cells`]: checked, remainders.
pub type CompiledCells = (BTreeSet<Address>, BTreeSet<Address>);

/// Whether an operation has exactly one use, including repeated references by
/// the same record. Missing and repeated operations admit no cell.
#[derive(Default)]
struct OperationUses<'a> {
    owners: HashMap<&'a Address, Option<&'a Address>>,
    pending: Vec<&'a Value>,
}

impl<'a> OperationUses<'a> {
    fn observe(&mut self, address: &'a Address, record: &'a Record) {
        if matches!(address.kind.as_str(), "requirement" | "port") {
            return;
        }
        self.pending.extend(&record.values);
        while let Some(item) = self.pending.pop() {
            match item {
                Value::Tuple(inner) => self.pending.extend(inner),
                Value::Address(item) if item.kind == "operation" => {
                    self.owners
                        .entry(item)
                        .and_modify(|owner| *owner = None)
                        .or_insert(Some(address));
                }
                _ => {}
            }
        }
    }

    fn alone(&self, value: &Value, holder: &Address) -> bool {
        value.address().and_then(|key| self.owners.get(key)) == Some(&Some(holder))
    }
}

fn address_of(value: &Value) -> _Compiled<&Address> {
    value.address().ok_or(SchemaError::Python("AttributeError"))
}

fn compiled_float_literal(records: &_CompiledRecords, value: &Value) -> _Compiled<bool> {
    let record = rec(records, value)?;
    let literal = if kind_eq(value, "operation")?
        && record.get("operator")?.is_pair("unary", "-")
        && let [operand] = items(record.get("operands")?)?
    {
        operand
    } else {
        value
    };
    Ok(kind_eq(literal, "literal")? && text_is(rec(records, literal)?.get("tag")?, "Float"))
}

/// `value.kind == kind` (an `AttributeError` unless `value` is an address).
fn kind_eq(value: &Value, kind: &str) -> _Compiled<bool> {
    Ok(value.kind()? == kind)
}

/// A record field as a tuple (`len`, indexing and iteration raise `TypeError` for another).
pub(crate) fn items(value: &Value) -> _Compiled<&[Value]> {
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// `value[index]` of a tuple field.
pub(crate) fn item(value: &Value, index: usize) -> _Compiled<&Value> {
    items(value)?
        .get(index)
        .ok_or(SchemaError::Python("IndexError"))
}

/// `value == text`.
fn text_is(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(s) if s == text)
}

/// The text of a str value (None for any other, which equals no str).
fn text_of(value: &Value) -> Option<&str> {
    match value {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

/// Python truthiness of a record value.
fn value_truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// `value in addresses` (only an address equals one).
fn among(value: &Value, addresses: &HashSet<&Address>) -> bool {
    value
        .address()
        .is_some_and(|address| addresses.contains(address))
}

/// `value == address`.
fn names(value: &Value, address: &Address) -> bool {
    value.address() == Some(address)
}

/// `json.loads(record.get("physical"))["storage"]` and `record.get("logical")[0]` of a field
/// record; None where Python raises `KeyError`, `IndexError`, `TypeError` or `ValueError`.
fn field_storage(record: &Record) -> Option<(&Value, pyvalue::json::Value)> {
    let Ok(Value::Str(physical)) = record.get("physical") else {
        return None;
    };
    let storage = object_get(&json_value(physical)?, "storage")?.clone();
    let tag = record.get("logical").ok()?.tuple()?.first()?;
    Some((tag, storage))
}

/// `value == dict(pairs)` of a loaded JSON value.
fn json_dict_is(value: &pyvalue::json::Value, pairs: &[(&str, &str)]) -> bool {
    matches!(value, pyvalue::json::Value::Object(items) if items.len() == pairs.len())
        && pairs
            .iter()
            .all(|(key, text)| object_get(value, key).is_some_and(|item| str_is(item, text)))
}

/// `any(f(x) for x in items)`, raising as Python does.
fn try_any<T>(
    items: impl IntoIterator<Item = T>,
    mut f: impl FnMut(T) -> _Compiled<bool>,
) -> _Compiled<bool> {
    for item in items {
        if f(item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `all(f(x) for x in items)`, raising as Python does.
fn try_all<T>(
    items: impl IntoIterator<Item = T>,
    mut f: impl FnMut(T) -> _Compiled<bool>,
) -> _Compiled<bool> {
    for item in items {
        if !f(item)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The addresses of `values`, as a frozenset of them.
fn address_set<'a>(values: impl IntoIterator<Item = &'a Value>) -> BTreeSet<Address> {
    values
        .into_iter()
        .filter_map(Value::address)
        .cloned()
        .collect()
}

/// The state that `mysql_compiled_cells`'s nested functions close over.
struct CellWalk<'a> {
    records: &'a _CompiledRecords,
    marked: HashSet<&'a Address>,
}

impl<'a> CellWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    fn field(&self, address: &Value) -> _Compiled<bool> {
        Ok(kind_eq(address, "read")? && among(self.at(address)?.get("port")?, &self.marked))
    }

    /// The tag and physical storage of the field a read of a marked port reads.
    fn physical(&self, address: &Value) -> _Compiled<Option<(&'a Value, pyvalue::json::Value)>> {
        if !self.field(address)? {
            return Ok(None);
        }
        let source = self.at(self.at(address)?.get("port")?)?.get("source")?;
        if source.is_none() || !kind_eq(source, "field")? {
            return Ok(None);
        }
        Ok(rec(self.records, source).ok().and_then(field_storage))
    }

    /// S15: the tag of a read of a marked port whose field's storage is its tag's carrier.
    fn carrier(&self, address: &Value) -> _Compiled<Option<&'a str>> {
        Ok(self.physical(address)?.and_then(|(tag, storage)| {
            let tag = text_of(tag)?;
            MYSQL_REMAINDER_CARRIERS
                .iter()
                .find(|(name, _)| *name == tag)
                .is_some_and(|(_, carrier)| json_dict_is(&storage, carrier))
                .then_some(tag)
        }))
    }
}

/// py: `_project/project_sql_emission_rows.py:2138`
/// Compiled replay's S01 operations and S15 `%` in their cells, from the records alone (see
/// the Python docstring). A malformed
/// record graph raises as Python does (`Err`).
pub fn mysql_compiled_cells(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<CompiledCells> {
    let empty = || -> _Compiled<CompiledCells> { Ok(CompiledCells::default()) };
    let owner = entry.get("declaration")?;
    let terminal = rec(records, entry.get("terminal")?)?;
    let row_of = |record: &Record, stage: &str| -> _Compiled<bool> {
        Ok(record.address.kind == "row" && text_is(record.get("stage")?, stage))
    };
    if !row_of(terminal, "projection")? {
        return empty();
    }
    let mut units = vec![terminal];
    let mut current = rec(records, terminal.get("input")?)?;
    // A row that carries a field: the WHERE row.
    let mut r#where = None;
    if row_of(current, "where")? {
        units.push(current);
        r#where = Some(&current.address);
        current = rec(records, current.get("input")?)?;
    }
    if current.address.kind != "source" || try_any(&units, |unit| Ok(unit.get("owner")? != owner))?
    {
        return empty();
    }
    let mut marked: HashSet<&Address> = HashSet::new();
    let mut named = OperationUses::default();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        if matches!(kind, "native_use" | "parameter" | "parameter_read") {
            continue;
        }
        if !_MYSQL_CELL_RECORDS.contains(&kind)
            || matches!(kind, "row" | "aggregate") && !units.iter().any(|u| u.address == *address)
        {
            return empty();
        }
        named.observe(address, record);
        if kind == "port" {
            let (port_owner, port_source) = (record.get("owner")?, record.get("source")?);
            if kind_eq(port_owner, "source")?
                || r#where.is_some_and(|carrier| names(port_owner, carrier))
                    && !port_source.is_none()
                    && kind_eq(port_source, "read")?
                    && among(rec(records, port_source)?.get("port")?, &marked)
            {
                marked.insert(address);
            }
        }
    }
    let walk = CellWalk { records, marked };
    let terminal_values = items(terminal.get("values")?)?;
    let alone = |value: &Value| named.alone(value, &terminal.address);
    let selected: &[Value] = if r#where.is_none() {
        terminal_values
    } else {
        &[]
    };
    let mut remainders: Vec<&Value> = vec![];
    for value in selected {
        let operation = if kind_eq(value, "operation")? {
            Some(walk.at(value)?)
        } else {
            None
        };
        let refused = match operation {
            None => walk.carrier(value)?.is_none(),
            Some(operation) => {
                !alone(value)
                    || !operation.get("operator")?.is_pair("binary", "%")
                    || {
                        let mut carriers: HashSet<Option<&str>> = HashSet::new();
                        for operand in items(operation.get("operands")?)? {
                            carriers.insert(walk.carrier(operand)?);
                        }
                        let tag = item(operation.get("logical")?, 0)?;
                        let expected = match tag {
                            Value::None => Some(None),
                            Value::Str(tag) => Some(Some(tag.as_str())),
                            _ => None,
                        };
                        expected.is_none_or(|expected| {
                            carriers.len() != 1 || !carriers.contains(&expected)
                        })
                    }
                    || items(operation.get("operands")?)?.len() != 2
            }
        };
        if refused {
            remainders.clear();
            break;
        }
        if operation.is_some() {
            remainders.push(value);
        }
    }
    let mut checked: Vec<&Value> = vec![];
    for value in terminal_values {
        if !alone(value) {
            continue;
        }
        let record = walk.at(value)?;
        let operator = record.get("operator")?;
        if !_MYSQL_CHECKED_OPERATORS
            .iter()
            .any(|name| operator.is_pair(name[0], name[1]))
        {
            continue;
        }
        let operands = record.get("operands")?;
        if value_truthy(operands) && try_all(items(operands)?, |item| walk.field(item))? {
            checked.push(value);
        }
    }
    Ok((address_set(checked), address_set(remainders)))
}

/// py: `_project/project_sql_emission_rows.py:3356`
/// Keyed by (`let` rows, WHERE shape, whether items are E4B operations, ORDER BY keys).
#[allow(clippy::type_complexity)] // the Python dict's tuple keys
pub const _E4B_COMPILED_SHAPES: &[((i64, Option<&str>, bool, i64), &str)] = &[
    ((0, None, true, 0), "item"),
    ((1, None, false, 0), "let"),
    ((2, None, false, 0), "let2"),
    ((0, Some("operation"), false, 0), "where"),
    ((1, Some("let"), false, 0), "where-let"),
    ((0, Some("operation"), true, 0), "where-item"),
    ((1, None, false, 1), "order"),
    ((1, Some("let"), false, 1), "order-where"),
    ((2, None, false, 2), "order2"),
];

/// py: `_project/project_sql_emission_rows.py:3367`
pub const _E4B_COMPILED_WIDE_SHAPES: &[&str] = &["item", "let", "where", "order"];

/// py: `_project/project_sql_emission_rows.py:3368`
pub const _E4B_COMPILED_COMPARISONS: &[&str] = &["<", "<=", ">", ">=", "==", "!="];

/// py: `_project/project_sql_emission_rows.py:3373`
pub const _E4B_COMPILED_RECORDS: &[&str] = &["result", "parameter", "parameter_read", "native_use"];

/// The state that `mysql_compiled_float_statement`'s nested functions close over.
struct FloatWalk<'a> {
    records: &'a _CompiledRecords,
    steps: usize,
    units: HashSet<&'a Address>,
    named: OperationUses<'a>,
}

/// What a read carries (`traced`): a source field, a row's computed operation, or an
/// aggregate holder.
#[derive(Clone, Copy)]
enum Traced<'a> {
    Field(&'a Value),
    Operation(&'a Value),
    Aggregate,
}

impl<'a> FloatWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    fn traced(&self, address: &'a Value) -> _Compiled<Option<Traced<'a>>> {
        let mut address = address;
        for _ in 0..=self.steps {
            if !kind_eq(address, "read")? {
                return Ok(None);
            }
            let port = self.at(self.at(address)?.get("port")?)?;
            let (source, holder) = (port.get("source")?, port.get("owner")?);
            if kind_eq(holder, "source")? {
                return Ok(kind_eq(source, "field")?.then_some(Traced::Field(source)));
            }
            if !among(holder, &self.units) || source.is_none() {
                return Ok(None);
            }
            if kind_eq(holder, "aggregate")? {
                return Ok(Some(Traced::Aggregate));
            }
            if !kind_eq(source, "read")? {
                return Ok(kind_eq(source, "operation")?.then_some(Traced::Operation(source)));
            }
            address = source;
        }
        Ok(None)
    }

    /// The field's `logical` and loaded physical storage, for a read that carries a field.
    fn field_logical(
        &self,
        address: &'a Value,
    ) -> _Compiled<Option<(&'a Value, pyvalue::json::Value)>> {
        let Some(Traced::Field(field)) = self.traced(address)? else {
            return Ok(None);
        };
        let Ok(record) = self.at(field) else {
            return Ok(None);
        };
        let Ok(Value::Str(physical)) = record.get("physical") else {
            return Ok(None);
        };
        let Some(storage) =
            json_value(physical).and_then(|loaded| object_get(&loaded, "storage").cloned())
        else {
            return Ok(None);
        };
        Ok(Some((record.get("logical")?, storage)))
    }

    fn double(&self, address: &'a Value) -> _Compiled<bool> {
        let Some((logical, storage)) = self.field_logical(address)? else {
            return Ok(false);
        };
        Ok(text_is(item(logical, 0)?, "Float") && json_dict_is(&storage, &[("kind", "my_double")]))
    }

    /// A read of a Float header parameter.
    fn parameter(&self, address: &Value) -> _Compiled<bool> {
        Ok(kind_eq(address, "parameter_read")?
            && text_is(
                self.at(self.at(address)?.get("parameter")?)?.get("tag")?,
                "Float",
            ))
    }

    /// "narrow", "fields", "nested" or "parameter" for an E4B operation, else None.
    fn operation(
        &self,
        address: &'a Value,
        holder: &Address,
        inner: bool,
    ) -> _Compiled<Option<&'static str>> {
        if !kind_eq(address, "operation")? || !self.named.alone(address, holder) {
            return Ok(None);
        }
        let own = address_of(address)?;
        let record = self.at(address)?;
        let operands = items(record.get("operands")?)?;
        let operator = record.get("operator")?;
        let arity = e4_arity(operator);
        if !text_is(item(record.get("logical")?, 0)?, "Float")
            || arity != Some(operands.len() as i64)
        {
            return Ok(None);
        }
        let mut nested: Vec<&Value> = vec![];
        if !inner {
            for operand in operands {
                if self.operation(operand, own, true)?.is_some() {
                    nested.push(operand);
                }
            }
        }
        let mut others: Vec<&Value> = vec![];
        for operand in operands {
            if !self.double(operand)? && !nested.contains(&operand) {
                others.push(operand);
            }
        }
        if nested.len() > 1
            || nested.is_empty() && !try_any(operands, |operand| self.double(operand))?
            || try_any(&others, |operand| {
                Ok(operator.is_pair("unary", "-")
                    || !compiled_float_literal(self.records, operand)?
                        && !self.parameter(operand)?)
            })?
        {
            return Ok(None);
        }
        if try_any(operands, |operand| self.parameter(operand))? {
            // P7: beside a field only. shortcut: as emission's, `*` beside a parameter stays
            // refused until a parameter's reads may repeat under MC.05's guard.
            if !nested.is_empty() || operator.is_pair("binary", "*") {
                return Ok(None);
            }
            return Ok(Some("parameter"));
        }
        if let Some(first) = nested.first() {
            // P7: an operation beside a parameter nests under a `-` only.
            if !operator.is_pair("unary", "-")
                && self.operation(first, own, true)? == Some("parameter")
            {
                return Ok(None);
            }
            return Ok(Some("nested"));
        }
        let mut doubles = 0;
        for operand in operands {
            doubles += usize::from(self.double(operand)?);
        }
        Ok(Some(if doubles == 2 { "fields" } else { "narrow" }))
    }

    fn leaves(&self, address: &'a Value, found: &mut Vec<&'a Value>) -> _Compiled<()> {
        let own = address.address().ok_or(SchemaError::Python("KeyError"))?;
        for operand in items(self.at(address)?.get("operands")?)? {
            if kind_eq(operand, "operation")? && self.operation(operand, own, true)?.is_some() {
                self.leaves(operand, found)?;
            } else if self.double(operand)? || self.parameter(operand)? {
                found.push(operand);
            }
        }
        Ok(())
    }

    fn nullable(&self, address: &'a Value) -> _Compiled<bool> {
        if kind_eq(address, "parameter_read")? {
            return Ok(matches!(
                self.at(self.at(address)?.get("parameter")?)?
                    .get("nullable")?,
                Value::Bool(true)
            ));
        }
        Ok(match self.field_logical(address)? {
            Some((logical, _)) => text_is(item(logical, 1)?, "nullable"),
            None => false,
        })
    }

    /// `admit(address, holder, counted)`: the operation's kind, its cells and (not `counted`) kind
    /// recorded.
    fn admit(
        &self,
        address: &'a Value,
        holder: &Address,
        cells: &mut HashSet<&'a Value>,
        kinds: &mut HashSet<&'static str>,
        counted: bool,
    ) -> _Compiled<Option<&'static str>> {
        let mut kind = self.operation(address, holder, false)?;
        if kind.is_some() {
            let mut leaves = vec![];
            self.leaves(address, &mut leaves)?;
            let (mut holds, mut any_nullable) = (false, None);
            for leaf in &leaves {
                if kind_eq(leaf, "parameter_read")? {
                    continue;
                }
                let own = self.nullable(leaf)?;
                let any = match any_nullable {
                    Some(any) => any,
                    None => *any_nullable.insert(try_any(&leaves, |leaf| self.nullable(leaf))?),
                };
                if own == any {
                    holds = true;
                    break;
                }
            }
            // No field operand has the value's nullability (the MC E4B law comment above
            // E4B_PLAN_TABLES, (4)).
            if !holds {
                kind = None;
            }
        }
        if let Some(kind) = kind {
            cells.insert(address);
            let own = address_of(address)?;
            for operand in items(self.at(address)?.get("operands")?)? {
                if self.operation(operand, own, true)?.is_some() {
                    cells.insert(operand);
                }
            }
            // A `count` argument of any kind stands in either P6 shape.
            if !counted {
                kinds.insert(kind);
            }
        }
        Ok(kind)
    }

    fn value(&self, address: &'a Value) -> _Compiled<Option<&'a Value>> {
        Ok(match self.traced(address)? {
            Some(Traced::Operation(operation)) => Some(operation),
            _ => None,
        })
    }
}

/// py: `_project/project_sql_emission_rows.py:3378`
/// Compiled replay's MC E4B operations in their cells, inner ones included, from the records
/// alone, as emission derives them from the plan (mysql_float_statement; see the Python
/// docstring).
pub fn mysql_compiled_float_statement(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    let empty = || -> _Compiled<BTreeSet<Address>> { Ok(BTreeSet::new()) };
    let owner = entry.get("declaration")?;
    let mut current = rec(records, entry.get("terminal")?)?;
    let mut order: &[Value] = &[];
    if current.address.kind == "result" {
        if current.get("owner")? != owner
            || !matches!(current.get("distinct")?, Value::Bool(false))
            || !current.get("limit")?.is_none()
            || !current.get("limit_literal")?.is_none()
            || !value_truthy(current.get("ordering")?)
        {
            return empty();
        }
        order = items(current.get("ordering")?)?;
        current = rec(records, current.get("input")?)?;
    }
    let mut chain: Vec<&Record> = vec![];
    while matches!(current.address.kind.as_str(), "row" | "aggregate") && !chain.contains(&current)
    {
        chain.push(current);
        current = rec(records, current.get("input")?)?;
    }
    chain.reverse();
    let mut stages: Vec<&str> = vec![];
    for unit in &chain {
        stages.push(if unit.address.kind == "row" {
            // A stage that is not a str equals none of the expected ones.
            text_of(unit.get("stage")?).unwrap_or("\0")
        } else {
            "aggregate"
        });
    }
    let count = |stage: &str| stages.iter().filter(|item| **item == stage).count();
    let (lets, r#where, grouped) = (count("let"), count("where"), count("aggregate"));
    let mut units: HashSet<&Address> = chain.iter().map(|unit| &unit.address).collect();
    units.extend(entry.get("terminal")?.address());
    let expected = std::iter::repeat_n("let", lets)
        .chain(std::iter::repeat_n("where", r#where))
        .chain(std::iter::repeat_n("aggregate", grouped))
        .chain(["projection"]);
    if current.address.kind != "source"
        || !stages.into_iter().eq(expected)
        || r#where > 1
        || grouped > 1
        || grouped > 0 && !order.is_empty()
        || try_any(&chain, |unit| Ok(unit.get("owner")? != owner))?
    {
        return empty();
    }
    let mut named = OperationUses::default();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        if !_MYSQL_CELL_RECORDS.contains(&kind) && !_E4B_COMPILED_RECORDS.contains(&kind)
            || matches!(kind, "row" | "aggregate" | "result") && !units.contains(address)
        {
            return empty();
        }
        named.observe(address, record);
    }
    let walk = FloatWalk {
        records,
        steps: chain.len(),
        units,
        named,
    };
    let mut cells: HashSet<&Value> = HashSet::new();
    let mut kinds: HashSet<&'static str> = HashSet::new();
    let mut carried: HashSet<&Value> = HashSet::new();
    for unit in &chain[..lets] {
        let mut computed: Vec<&Value> = vec![];
        for value in items(unit.get("values")?)? {
            if !kind_eq(value, "read")? {
                computed.push(value);
            }
        }
        if computed.len() != 1
            || walk
                .admit(computed[0], &unit.address, &mut cells, &mut kinds, false)?
                .is_none()
        {
            return empty();
        }
        carried.insert(computed[0]);
    }
    let (mut read, mut filtered): (HashSet<&Value>, HashSet<&Value>) = Default::default();
    let mut shape: Option<&str> = None;
    for unit in &chain[lets..lets + r#where] {
        let mut predicate = unit.get("predicate")?;
        let mut holder = &unit.address;
        if !predicate.is_none() && kind_eq(predicate, "operation")? {
            let negation = rec(records, predicate)?;
            if negation.get("operator")?.is_pair("not", "not")
                && items(negation.get("operands")?)?.len() == 1
            {
                holder = address_of(predicate)?;
                predicate = item(negation.get("operands")?, 0)?;
            }
        }
        if predicate.is_none()
            || !kind_eq(predicate, "operation")?
            || !walk.named.alone(predicate, holder)
        {
            return empty();
        }
        let compared = rec(records, predicate)?;
        let operator = compared.get("operator")?;
        if !_E4B_COMPILED_COMPARISONS
            .iter()
            .any(|comparison| operator.is_pair("comparison", comparison))
            || items(compared.get("operands")?)?.len() != 2
            || try_any(items(unit.get("values")?)?, |value| {
                Ok(!kind_eq(value, "read")?)
            })?
        {
            return empty();
        }
        let mut others: Vec<&Value> = vec![];
        for operand in items(rec(records, predicate)?.get("operands")?)? {
            if !compiled_float_literal(records, operand)? {
                others.push(operand);
            }
        }
        if others.len() != 1 {
            return empty();
        }
        if let Some(value) = walk
            .value(others[0])?
            .filter(|value| carried.contains(value))
        {
            filtered.insert(value);
            shape = Some("let");
        } else if walk
            .admit(
                others[0],
                address_of(predicate)?,
                &mut cells,
                &mut kinds,
                false,
            )?
            .is_some()
        {
            shape = Some("operation");
        } else {
            return empty();
        }
    }
    let mut selected_items = false;
    let Some(last) = chain.last() else {
        return empty();
    };
    for value in items(last.get("values")?)? {
        let found = walk.traced(value)?;
        if grouped > 0 {
            if !matches!(found, Some(Traced::Aggregate)) {
                return empty();
            }
        } else if let Some(carry) = walk.value(value)?.filter(|carry| carried.contains(carry)) {
            read.insert(carry);
        } else if walk
            .admit(value, &last.address, &mut cells, &mut kinds, false)?
            .is_some()
        {
            selected_items = true;
        } else if !matches!(found, Some(Traced::Field(_))) {
            return empty();
        }
    }
    for unit in &chain[lets + r#where..lets + r#where + grouped] {
        let mut keyed: HashSet<&Value> = HashSet::new();
        for key in items(unit.get("keys")?)? {
            keyed.extend(walk.value(key)?);
        }
        if !unit.get("risk_law")?.is_none()
            || !keyed.is_subset(&carried)
            || !try_all(items(unit.get("keys")?)?, |key| {
                Ok(matches!(
                    walk.traced(key)?,
                    Some(Traced::Field(_) | Traced::Operation(_))
                ))
            })?
        {
            return empty();
        }
        if lets > 0 {
            // P8: computed `let` keys of narrow operations.
            if r#where > 0
                || keyed != carried
                || kinds.iter().any(|kind| *kind != "narrow")
                || try_any(items(unit.get("values")?)?, |value| {
                    let aggregate = rec(records, value)?;
                    Ok(!text_is(aggregate.get("function")?, "count")
                        || value_truthy(aggregate.get("arguments")?))
                })?
            {
                return empty();
            }
            read.extend(keyed);
            continue;
        }
        for value in items(unit.get("values")?)? {
            let aggregate = rec(records, value)?;
            let arguments = aggregate.get("arguments")?;
            // P6, as emission's: such an operation, of a nullable value or not; a parameter
            // beside it stays refused (P7, below).
            if !text_is(aggregate.get("function")?, "count")
                || !matches!(aggregate.get("order_by")?, Value::Tuple(items) if items.is_empty())
                || !kind_eq(value, "aggregate_value")?
                || items(arguments)?.len() != 1
                || walk
                    .admit(
                        item(arguments, 0)?,
                        address_of(value)?,
                        &mut cells,
                        &mut kinds,
                        true,
                    )?
                    .is_none()
            {
                return empty();
            }
            selected_items = true;
        }
    }
    for entry in order {
        let [key, _, _] = items(entry)? else {
            return Err(SchemaError::Python("ValueError"));
        };
        let Some(carry) = walk.value(key)?.filter(|carry| carried.contains(carry)) else {
            return empty();
        };
        read.insert(carry);
    }
    let reads: Vec<&Address> = records
        .keys()
        .map(|address| &**address)
        .filter(|address| address.kind == "parameter_read")
        .collect();
    let headers = records
        .keys()
        .filter(|address| address.kind == "parameter")
        .count();
    let mut refused = false;
    for record in records.values() {
        if record.address.kind == "native_use" && !kind_eq(record.get("slot")?, "parameter_read")? {
            refused = true;
            break;
        }
    }
    if refused
        || !reads.is_empty() && grouped > 0
        || !try_all(&reads, |read| {
            let read = Value::Address((*read).clone());
            if !walk.parameter(&read)? {
                return Ok(false);
            }
            let mut uses = 0;
            for cell in &cells {
                uses += items(rec(records, cell)?.get("operands")?)?
                    .iter()
                    .filter(|operand| **operand == read)
                    .count();
            }
            // P7: the read is one operand of one operation, its one use.
            Ok(uses == 1)
        })?
        || headers > 0 && reads.is_empty()
        // P7: the one header parameter, read once.
        || reads.len() > 1
        || headers > 1
    {
        return empty();
    }
    let name = _E4B_COMPILED_SHAPES
        .iter()
        .find(|(key, _)| *key == (lets as i64, shape, selected_items, order.len() as i64))
        .map(|(_, name)| *name);
    let Some(name) = name else {
        return empty();
    };
    if !carried
        .iter()
        .all(|value| read.contains(value) || filtered.contains(value))
        || r#where > 0 && filtered != carried
        || kinds.iter().any(|kind| *kind != "narrow") && !_E4B_COMPILED_WIDE_SHAPES.contains(&name)
    {
        return empty();
    }
    Ok(address_set(cells))
}

/// The state that `mysql_compiled_float_join_statement`'s nested functions close over.
struct FloatJoinWalk<'a> {
    records: &'a _CompiledRecords,
    join: &'a Record,
    units: HashSet<&'a Address>,
}

impl<'a> FloatJoinWalk<'a> {
    fn at(&self, value: &Value) -> _Compiled<&'a Record> {
        rec(self.records, value)
    }

    /// A comparison by `operator` of reads of a field of each JOIN input, both of one tag in
    /// `tags`.
    fn pair(&self, address: Option<&Value>, operator: &str, tags: &[&str]) -> _Compiled<bool> {
        let Some(address) = address.filter(|address| !address.is_none()) else {
            return Ok(false);
        };
        if !kind_eq(address, "operation")?
            || !self
                .at(address)?
                .get("operator")?
                .is_pair("comparison", operator)
        {
            return Ok(false);
        }
        let operands = items(self.at(address)?.get("operands")?)?;
        if operands.len() != 2 || try_any(operands, |item| Ok(!kind_eq(item, "read")?))? {
            return Ok(false);
        }
        let mut uses = vec![];
        let mut tags_of = vec![];
        for operand in operands {
            uses.push(self.at(operand)?.get("use")?);
        }
        for operand in operands {
            tags_of.push(item(
                self.at(self.at(operand)?.get("port")?)?.get("logical")?,
                0,
            )?);
        }
        let inputs: HashSet<&Value> = items(self.join.get("inputs")?)?.iter().collect();
        let used: HashSet<&Value> = uses.iter().copied().collect();
        Ok(used == inputs
            && uses[0] != uses[1]
            && tags_of[0] == tags_of[1]
            && text_of(tags_of[0]).is_some_and(|tag| tags.contains(&tag)))
    }

    fn float_key(&self, address: Option<&Value>) -> _Compiled<bool> {
        if let Some(address) = address.filter(|address| !address.is_none())
            && kind_eq(address, "operation")?
        {
            let negation = self.at(address)?;
            if negation.get("operator")?.is_pair("not", "not")
                && items(negation.get("operands")?)?.len() == 1
            {
                return Ok(text_is(self.join.get("kind")?, "inner")
                    && self.pair(Some(item(negation.get("operands")?, 0)?), "!=", &["Float"])?);
            }
        }
        self.pair(address, "==", &["Float"])
    }

    /// The source field a read carries through the WHERE row's and the JOIN's ports.
    fn field(&self, address: &'a Value) -> _Compiled<Option<&'a Value>> {
        let mut address = address;
        for _ in 0..3 {
            if !kind_eq(address, "read")? {
                return Ok(None);
            }
            let port = self.at(self.at(address)?.get("port")?)?;
            let (holder, source) = (port.get("owner")?, port.get("source")?);
            if kind_eq(holder, "source")? {
                return Ok(kind_eq(source, "field")?.then_some(source));
            }
            if !among(holder, &self.units) || source.is_none() {
                return Ok(None);
            }
            address = if kind_eq(source, "join_value")? {
                self.at(source)?.get("input")?
            } else {
                source
            };
        }
        Ok(None)
    }

    fn double(&self, address: &'a Value) -> _Compiled<bool> {
        let Some(source) = self.field(address)? else {
            return Ok(false);
        };
        let storage = (|| {
            let Value::Str(physical) = self.at(source).ok()?.get("physical").ok()? else {
                return None;
            };
            object_get(&json_value(physical)?, "storage").cloned()
        })();
        let Some(storage) = storage else {
            return Ok(false);
        };
        Ok(text_is(item(self.at(source)?.get("logical")?, 0)?, "Float")
            && json_dict_is(&storage, &[("kind", "my_double")]))
    }

    fn arithmetic(&self, address: &Value) -> _Compiled<bool> {
        let record = self.at(address)?;
        Ok(text_is(item(record.get("logical")?, 0)?, "Float")
            && e4_arity(record.get("operator")?).is_some()
            && !compiled_float_literal(self.records, address)?)
    }
}

/// `_E4_COMPILED.get(operator)`.
fn e4_arity(operator: &Value) -> Option<i64> {
    _E4_COMPILED
        .iter()
        .find(|(name, _)| operator.is_pair(name[0], name[1]))
        .map(|(_, arity)| *arity)
}

/// py: `_project/project_sql_emission_rows.py:3737`
/// Compiled replay's MC E4B P9 operations, from the records alone, as emission derives them
/// (_mysql_float_join_statement; see the Python docstring).
pub fn mysql_compiled_float_join_statement(
    records: &_CompiledRecords,
    entry: &Record,
) -> _Compiled<BTreeSet<Address>> {
    let empty = || -> _Compiled<BTreeSet<Address>> { Ok(BTreeSet::new()) };
    let owner = entry.get("declaration")?;
    let terminal = rec(records, entry.get("terminal")?)?;
    let mut chain = vec![terminal];
    if terminal.address.kind != "row" || !text_is(terminal.get("stage")?, "projection") {
        return empty();
    }
    let mut current = rec(records, terminal.get("input")?)?;
    if current.address.kind == "row" && text_is(current.get("stage")?, "where") {
        chain.push(current);
        current = rec(records, current.get("input")?)?;
    }
    if current.address.kind != "join"
        || !matches!(text_of(current.get("kind")?), Some("inner" | "left"))
        || try_any(&chain, |unit| Ok(unit.get("owner")? != owner))?
        || {
            let mut producers: HashSet<&Value> = HashSet::new();
            for r#use in items(current.get("inputs")?)? {
                producers.insert(rec(records, r#use)?.get("producer")?);
            }
            producers.len() != 2
        }
    {
        return empty();
    }
    let mut walk = FloatJoinWalk {
        records,
        join: current,
        units: HashSet::new(),
    };
    let on = walk.join.get("predicate")?;
    let both: &[Value] = if !on.is_none()
        && kind_eq(on, "operation")?
        && rec(records, on)?.get("operator")?.is_pair("binary", "and")
    {
        items(rec(records, on)?.get("operands")?)?
    } else {
        &[]
    };
    if value_truthy(walk.join.get("equalities")?)
        || !(walk.pair(Some(on), "==", &["Int", "Text"])?
            || chain.len() == 1
                && (walk.float_key(Some(on))?
                    || both.len() == 2
                        && walk.float_key(Some(&both[0]))?
                        && walk.pair(Some(&both[1]), "==", &["Text"])?))
    {
        return empty();
    }
    walk.units = chain.iter().map(|unit| &unit.address).collect();
    walk.units.insert(&current.address);
    let mut named = OperationUses::default();
    for (address, record) in records {
        let (address, record) = (&**address, &**record);
        let kind = address.kind.as_str();
        if !_MYSQL_CELL_RECORDS.contains(&kind) && !matches!(kind, "join" | "join_value")
            || matches!(kind, "row" | "aggregate" | "join") && !walk.units.contains(address)
        {
            return empty();
        }
        named.observe(address, record);
    }
    let mut cells: Vec<&Value> = vec![];
    let values = items(terminal.get("values")?)?;
    for value in values {
        if walk.field(value)?.is_some() {
            continue;
        }
        if !kind_eq(value, "operation")? {
            return empty();
        }
        let record = rec(records, value)?;
        let operands = items(record.get("operands")?)?;
        let mut reads = 0;
        for operand in operands {
            reads += usize::from(walk.double(operand)?);
        }
        let operator = record.get("operator")?;
        let alone = named.alone(value, &terminal.address);
        if !(alone
            && walk.arithmetic(value)?
            && e4_arity(operator) == Some(operands.len() as i64)
            && try_all(operands, |operand| {
                Ok(walk.double(operand)? || compiled_float_literal(records, operand)?)
            })?
            && (reads == 1
                || reads == 2
                    && (operator.is_pair("binary", "+") || operator.is_pair("binary", "*"))
                    && chain.len() == 1))
        {
            return empty();
        }
        cells.push(value);
    }
    if cells.is_empty() {
        return empty();
    }
    for address in records.keys() {
        if address.kind != "operation" {
            continue;
        }
        let address = Value::Address((**address).clone());
        if walk.arithmetic(&address)? && !cells.contains(&&address) {
            return empty();
        }
    }
    Ok(address_set(cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_referencing_the_same_operation_twice_is_not_a_single_use() {
        let single = Value::Address(Address::new("operation", 0));
        let repeated = Value::Address(Address::new("operation", 1));
        let port = Record {
            address: Address::new("port", 0),
            values: vec![single.clone()],
        };
        let row = Record {
            address: Address::new("row", 0),
            values: vec![
                repeated.clone(),
                Value::Tuple(vec![single.clone(), Value::Tuple(vec![repeated.clone()])]),
            ],
        };
        let mut uses = OperationUses::default();
        uses.observe(&port.address, &port);
        uses.observe(&row.address, &row);
        assert!(uses.alone(&single, &row.address));
        assert!(!uses.alone(&single, &port.address));
        assert!(!uses.alone(&repeated, &row.address));
        assert!(!uses.alone(&Value::Address(Address::new("operation", 2)), &row.address));
    }
}

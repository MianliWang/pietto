//! Physical storage, bounds and collations for fields and combined row values.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::sync::Arc;

/// py: `_project/project_sql_emission_rows.py:6685`
/// `domain.get(key)` for encoding, collation and padding (`None` for a missing key or None):
/// the profile that SQL compares the value in. For a column whose contract declares another
/// collation of its character set that is the binary one, which `text_collates` writes.
pub fn _text_domain(realization: &Realization) -> [Option<&pyvalue::json::Value>; 3] {
    static PROFILES: std::sync::LazyLock<Vec<[pyvalue::json::Value; 3]>> =
        std::sync::LazyLock::new(|| {
            let profile = |(_, p): &(&str, &[&str])| [p[0], p[1], p[2]].map(str_value);
            TEXT_PROFILE.iter().map(profile).collect()
        });
    let declared = ["encoding", "collation", "padding"].map(|key| get(&realization.domain, key));
    match text_family(&realization.domain) {
        Some(family) => PROFILES[family].each_ref().map(Some),
        None => declared,
    }
}

/// The collations of PostgreSQL and of MySQL that compare and order Text by its code points
/// (`docs/project-package.md`).
pub const BINARY_COLLATIONS: [&[&str]; 2] = [
    &["C", "POSIX", "ucs_basic", "pg_c_utf8"],
    &["utf8mb4_0900_bin"],
];

/// Those of them under which PostgreSQL's `lower` and `upper` change ASCII letters alone.
pub(super) const ASCII_CASE: &[&str] = &["C", "POSIX", "ucs_basic"];

/// Whether PostgreSQL's `lower` and `upper` of this Text can write up to three characters for one, as
/// `SS` for `ß`: under a collation of ICU, `pg_unicode_fast` or `default`, which can be either.
pub(super) fn grows_in_case(family: &str, value: &Realization) -> bool {
    let origin = value.origins.first().filter(|_| family == "postgres");
    origin.is_some_and(|name| {
        name.ends_with("-x-icu") || matches!(&**name, "unicode" | "pg_unicode_fast" | "default")
    })
}

/// The collation that PostgreSQL's `lower` and `upper` of this Text have to name: the one of the
/// column that it comes from, where its own SQL no longer has it.
pub fn case_collation<'a>(family: &str, value: &'a Realization) -> Option<&'a str> {
    let origin = value.origins.first().filter(|_| family == "postgres")?;
    (origin != "C" && text_collation(value) != Some(origin)).then_some(origin)
}

/// The position in `TEXT_PROFILE` of the family whose Text column this domain describes.
fn text_family(domain: &Dict) -> Option<usize> {
    let [encoding, collation, padding] =
        ["encoding", "collation", "padding"].map(|key| get(domain, key));
    let (encoding, collation, padding) = (encoding?, collation?, padding?);
    let family = (TEXT_PROFILE.iter()).position(|(_, p)| str_is(encoding, p[0]))?;
    let pyvalue::json::Value::Str(name) = collation else {
        return None;
    };
    let name = name.as_str()?;
    let binary = BINARY_COLLATIONS[family].contains(&name);
    // As the catalog spells it: the check statement compares it without letter case and trailing
    // blanks on MySQL, the execution route byte for byte.
    let known = if family == 0 {
        !name.is_empty()
    } else {
        name.starts_with("utf8mb4_")
            && (name.bytes()).all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'))
    };
    // Only a MySQL collation pads.
    let padded =
        str_is(padding, "NO PAD") || family == 1 && !binary && str_is(padding, "PAD SPACE");
    (known && padded).then_some(family)
}

/// Whether a contract's Text domain names a collation of the family's character set.
pub fn declared_text(family: &str, domain: &Dict) -> bool {
    text_family(domain).is_some_and(|position| TEXT_PROFILE[position].0 == family)
}

/// The collation that a Text value's own SQL has.
pub fn text_collation(realization: &Realization) -> Option<&str> {
    match get(&realization.domain, "collation") {
        Some(pyvalue::json::Value::Str(name)) if realization.tag == "Text" => name.as_str(),
        _ => None,
    }
}

/// Whether a key of this value needs a COLLATE to compare or order by code points.
pub fn own_collation(realization: &Realization) -> bool {
    text_collation(realization)
        .zip(text_family(&realization.domain))
        .is_some_and(|(name, family)| !BINARY_COLLATIONS[family].contains(&name))
}

/// The COLLATE that makes a target compare Text by its code points.
pub fn binary_collate(family: &str) -> &'static str {
    if family == "mysql" {
        " COLLATE utf8mb4_0900_bin"
    } else {
        " COLLATE \"C\""
    }
}

/// What an operation does with its Text operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextUse {
    /// `==`, `!=`, `in`, JOIN keys and what tests a part of a Text for equality.
    Equal,
    /// `<`, `<=`, `>`, `>=`, `between`, `like` and `matches`.
    Order,
    /// One result of several values, such as `concat` or a conditional.
    Mix,
    /// The result of `string_agg`, which has the binary collation.
    Join,
}

/// Which Text operands take `binary_collate`. `None` is an operand that has one in its SQL
/// already, a literal or a parameter, or is no Text; where only one operand has none, the
/// others' decides. A MySQL equality compares by the collation of its operands, as an order does,
/// and one that both have needs no COLLATE: under it a column joins no key of a relation that MySQL
/// stores, and no other equality of the same value. PostgreSQL's deterministic collations agree
/// about equality, but it refuses (42P22) to choose between two.
pub fn text_collates(family: &str, r#use: TextUse, operands: &[Option<&Realization>]) -> Vec<bool> {
    let mut names = operands
        .iter()
        .flatten()
        .filter_map(|value| text_collation(value));
    let (Some(first), Some(second)) = (names.next(), names.next()) else {
        return vec![false; operands.len()];
    };
    let mixed = first != second || names.any(|name| name != first);
    let canonical = if family == "mysql" {
        "utf8mb4_0900_bin"
    } else {
        "C"
    };
    let takes = |r: &Realization| match (family, r#use) {
        ("mysql", TextUse::Equal) | (_, TextUse::Order) if own_collation(r) => true,
        (_, TextUse::Join) => text_collation(r) != Some(canonical),
        _ => mixed && text_collation(r) != Some(canonical),
    };
    operands
        .iter()
        .map(|operand| operand.is_some_and(|r| text_collation(r).is_some() && takes(r)))
        .collect()
}

/// Whether the column of one operand of a set takes `binary_collate`: where the set compares its
/// rows (`compares`), a column of another collation, and one that differs from the other `inputs`.
pub fn set_collates(
    family: &str,
    compares: bool,
    column: Option<&Realization>,
    inputs: &[Option<&Realization>],
) -> bool {
    let canonical = if family == "mysql" {
        "utf8mb4_0900_bin"
    } else {
        "C"
    };
    column.is_some_and(|column| {
        let name = text_collation(column);
        compares && own_collation(column)
            || name.is_some_and(|name| name != canonical)
                && inputs
                    .iter()
                    .flatten()
                    .any(|input| text_collation(input) != name)
    })
}

/// The operands of one operation, as `text_collates` reads them.
pub fn text_operands(
    ast: &Ast,
    family: &str,
    operands: &[RowValue],
) -> Vec<Option<Arc<Realization>>> {
    let written = |value: &RowValue| {
        matches!(
            value,
            RowValue::SQLNull(_)
                | RowValue::SQLAnchor(_)
                | RowValue::SQLUnary(_)
                | RowValue::SQLParameterRead(_)
        )
    };
    operands
        .iter()
        .map(|value| (!written(value)).then(|| realization_of(ast, value, family)))
        .collect()
}

/// Whether the literal or parameter at `position` stands without the binary COLLATE on PostgreSQL,
/// which would shut out an index of the column beside it: every other value of the comparison has a
/// collation of its own SQL, and an order is by code points under it. Equality is so under each.
pub fn plain_text(ast: &Ast, family: &str, operation: &SQLOperation, position: usize) -> bool {
    let ordered = match (operation.kind.as_str(), operation.original.operator(ast)) {
        ("membership", _) | ("comparison", Some("==" | "!=")) => false,
        ("between", _) | ("comparison", Some("<" | "<=" | ">" | ">=")) => true,
        _ => return false,
    };
    if family != "postgres" {
        return false;
    }
    let operands = text_operands(ast, family, &operation.operands);
    let gives = |value: &Arc<Realization>| {
        text_collation(value).is_some() && !(ordered && own_collation(value))
    };
    // PostgreSQL compares each bound of a `between` with the tested value alone.
    let beside_constant =
        operation.kind == "between" && position > 0 && matches!(operands.first(), Some(None));
    operands.get(position).is_some_and(Option::is_none)
        && !beside_constant
        && operands.iter().any(Option::is_some)
        && operands.iter().flatten().all(gives)
}

/// The close of a constant, without its COLLATE where it is a `plain_text`.
pub fn uncollated(suffix: &str, plain: bool) -> &str {
    let bare = suffix.strip_suffix(binary_collate("postgres"));
    bare.filter(|_| plain).unwrap_or(suffix)
}

/// `text_collates` of the operands of one operation.
pub fn operand_collates(
    ast: &Ast,
    family: &str,
    r#use: TextUse,
    operands: &[RowValue],
) -> Vec<bool> {
    let realizations = text_operands(ast, family, operands);
    let realizations: Vec<_> = realizations.iter().map(Option::as_deref).collect();
    text_collates(family, r#use, &realizations)
}

/// A Text result of these values with the collation that its SQL has: the one of the values that
/// have a collation, or the binary one where they differ or a literal decides.
pub(super) fn collated_result(
    result: Arc<Realization>,
    values: &[Arc<Realization>],
) -> Arc<Realization> {
    let origins = values.iter().map(|value| &**value);
    let mut result = (*result).clone().from_texts(origins);
    let mut texts = values
        .iter()
        .filter(|value| text_collation(value).is_some());
    if let Some(first) = texts.next()
        && texts.all(|value| text_collation(value) == text_collation(first))
    {
        for key in ["collation", "padding"] {
            if let Some(value) = get(&first.domain, key) {
                result.domain.insert(key.to_owned(), value.clone());
            }
        }
    }
    Arc::new(result)
}

/// py: `_project/project_sql_emission_rows.py:6691`
pub fn _decimal_domain(realization: &Realization) -> [Option<&pyvalue::json::Value>; 2] {
    ["precision", "scale"].map(|key| get(&realization.domain, key))
}

/// Match the entire one-field profile, including the absence of extra metadata.
fn only_kind(profile: &Dict, kind: &str) -> bool {
    profile.len() == 1 && kind_is(profile, kind)
}

/// py: `_project/project_sql_emission_rows.py:6695`
pub fn _typed_null(realization: &Realization) -> bool {
    realization.nullable_true()
        && only_kind(&realization.storage, "typed_null")
        && only_kind(&realization.domain, "typed_null")
}

/// py: `_project/project_sql_emission_rows.py:6703`
pub fn typed_null_decimal(realization: &Realization) -> bool {
    realization.tag == "Decimal" && _typed_null(realization)
}

/// py: `_project/project_sql_emission_rows.py:6708`
pub fn _concrete_values(values: &[Arc<Realization>]) -> Option<Arc<Realization>> {
    let first = values.iter().find(|value| !_typed_null(value))?;
    values
        .iter()
        .all(|value| value.tag == first.tag)
        .then(|| first.clone())
}

/// py: `_project/project_sql_emission_rows.py:6719`
pub fn _membership_carrier_matches(first: &Realization, value: &Realization) -> bool {
    if _typed_null(value) {
        return value.tag == first.tag;
    }
    if value.tag != first.tag {
        return false;
    }
    let kind = |r: &Realization| r.storage.get("kind").and_then(int_width).is_some();
    match first.tag.as_str() {
        "Int" => {
            kind(first) && kind(value) && int_bounds(first).is_some() && int_bounds(value).is_some()
        }
        "Text" => ["postgres", "mysql"].iter().any(|family| {
            let fits = |r: &Realization| {
                _text_result(family, r, &r.nullable, get(&r.domain, "max_characters")).is_some()
            };
            fits(first) && fits(value) && opts_eq(&_text_domain(first), &_text_domain(value))
        }),
        "Bool" => ["postgres", "mysql"]
            .iter()
            .any(|family| bool_carrier(family, first) && bool_carrier(family, value)),
        "Float" => {
            dict_eq(&first.storage, &value.storage)
                && dict_eq(&first.domain, &value.domain)
                && dict_eq(&value.domain, &dict(FINITE_FLOAT))
        }
        _ => dict_eq(&first.storage, &value.storage) && dict_eq(&first.domain, &value.domain),
    }
}

/// The longest `VARCHAR` of utf8mb4 characters; a longer computed text is `my_utf8mb4_text`.
pub(crate) const MYSQL_VARCHAR_CHARACTERS: i128 = 16383;

/// The utf8mb4 characters that the default `max_allowed_packet` of 64 MiB holds, past which
/// MySQL's `lower`, `upper`, `replace` and `concat` can give NULL.
pub const MYSQL_PACKET_CHARACTERS: i128 = 16_777_216;

/// py: `_project/project_sql_emission_rows.py:6779`
/// `maximum` is the Python value (`None` for None or a missing key).
pub fn _text_result(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
    maximum: Option<&pyvalue::json::Value>,
) -> Option<Arc<Realization>> {
    let maximum = maximum.filter(|m| !matches!(m, pyvalue::json::Value::Null));
    let expected: &[&str] = if family == "postgres" {
        &["UTF8", "C", "NO PAD"]
    } else {
        &["utf8mb4", "utf8mb4_0900_bin", "NO PAD"]
    };
    let domain = &value.domain;
    if value.binding && maximum.is_none() {
        return _binding_text_result(family, value, nullable, Some(expected));
    }
    let maximum = maximum?;
    let width = int_wide(maximum)?;
    let characters = int_wide(domain.get("max_characters")?)?;
    if value.tag != "Text"
        || width < 0
        || !text_profile_keys(domain)
        || !str_is(domain.get("kind")?, "text")
        || characters < 0
        || !text_domain_is(value, expected)
    {
        return None;
    }
    let storage = match family {
        "postgres" => {
            let text = dict(&[("kind", "pg_text")]);
            if !dict_eq(&value.storage, &text) {
                return None;
            }
            text
        }
        "mysql" => {
            let varchar = value
                .storage
                .get("kind")
                .is_some_and(|kind| str_is(kind, "my_varchar"))
                && value.storage.len() == 2
                && value
                    .storage
                    .get("length")
                    .and_then(int_wide)
                    .is_some_and(|length| {
                        characters <= length && length <= MYSQL_VARCHAR_CHARACTERS
                    });
            let text = dict(&[("kind", "my_utf8mb4_text")]);
            if !(dict_eq(&value.storage, &text) || varchar)
                || width > MYSQL_VARCHAR_CHARACTERS && !extended_expressions(family)
            {
                return None;
            }
            if width > MYSQL_VARCHAR_CHARACTERS {
                text
            } else {
                let mut storage = dict(&[("kind", "my_varchar")]);
                storage.insert("length".to_owned(), maximum.clone());
                storage
            }
        }
        _ => return None,
    };
    let mut result = dict(&[("kind", "text")]);
    result.insert("max_characters".to_owned(), maximum.clone());
    for (key, text) in ["encoding", "collation", "padding"].iter().zip(expected) {
        result.insert((*key).to_owned(), str_value(text));
    }
    Some(Arc::new(Realization::new(
        "Text",
        storage,
        nullable.clone(),
        result,
        None,
    )))
}

/// py: `_project/project_sql_emission_rows.py:6832`
/// `expected` is `TEXT_PROFILE.get(family)` (None for another family).
pub fn _binding_text_result(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
    expected: Option<&[&str]>,
) -> Option<Arc<Realization>> {
    let domain = &value.domain;
    let expected = expected?;
    if value.tag != "Text"
        || !text_profile_keys(domain)
        || !str_is(domain.get("kind")?, "text")
        || !matches!(domain.get("max_characters")?, pyvalue::json::Value::Null)
        || !text_domain_is(value, expected)
    {
        return None;
    }
    let storage = if family == "postgres" {
        dict(&[("kind", "pg_text")])
    } else {
        let mut varchar = dict(&[("kind", "my_varchar")]);
        varchar.insert("length".to_owned(), pyvalue::json::Value::Null);
        varchar
    };
    if !dict_eq(&value.storage, &storage)
        && !(family != "postgres" && only_kind(&value.storage, "my_utf8mb4_text"))
    {
        return None;
    }
    let mut domain = domain.clone();
    for (key, text) in ["collation", "padding"].iter().zip(expected.get(1..)?) {
        domain.insert((*key).to_owned(), str_value(text));
    }
    let mut realization = Realization::new("Text", storage, nullable.clone(), domain, None);
    realization.binding = true;
    realization.obligation = Some(TEXT_WIDTH_OBLIGATION.to_owned());
    Some(waiting(realization, value.proven_most))
}

/// `text`, whose width waits for a binding and is at least `most`: past a `VARCHAR` it is a `TEXT`.
fn waiting(mut text: Realization, most: Option<i128>) -> Arc<Realization> {
    text.proven_most = most;
    if most > Some(MYSQL_VARCHAR_CHARACTERS) && text.storage.contains_key("length") {
        text.storage = dict(&[("kind", "my_utf8mb4_text")]);
    }
    Arc::new(text)
}

/// The most characters of a Text or the greatest number of an Int in the query itself, where a
/// header parameter has no characters and is no number.
pub fn written_most(value: &Realization) -> Option<i128> {
    value.proven_most.or_else(|| match value.tag.as_str() {
        _ if value.binding => Some(0),
        "Int" => proven_int_bounds(value).map(|(_, most)| most.into()),
        _ => get(&value.domain, "max_characters").and_then(int_wide),
    })
}

/// `result`, one of the Texts `branches`: while its width waits for a binding, it can still be as
/// wide as the widest branch that waits for none.
pub(super) fn _of_branches(
    result: Option<Arc<Realization>>,
    branches: &[Arc<Realization>],
) -> Option<Arc<Realization>> {
    let result = result?;
    if !result.binding {
        return Some(result);
    }
    let most = (branches.iter()).filter_map(|branch| written_most(branch));
    Some(waiting((*result).clone(), most.max()))
}

/// The Text result of a call whose width the binding of a header parameter fixes: at least `most`
/// characters.
pub(in crate::_project) fn deferred_text(
    family: &str,
    value: &Realization,
    nullable: &crate::py::BoolOrStr,
    most: Option<i128>,
) -> Option<Arc<Realization>> {
    let mut open = value.clone();
    open.binding = true;
    open.proven_most = most;
    for map in [&mut open.domain, &mut open.storage] {
        for key in ["max_characters", "length"] {
            if let Some(width) = map.get_mut(key) {
                *width = pyvalue::json::Value::Null;
            }
        }
    }
    let profile = TEXT_PROFILE.iter().find(|(f, _)| *f == family)?.1;
    _binding_text_result(family, &open, nullable, Some(profile))
}

/// py: `_project/project_sql_emission_rows.py:6864`
pub fn _text_carrier_result(
    family: &str,
    values: &[Arc<Realization>],
    nullable: &crate::py::BoolOrStr,
    maximum: Option<&pyvalue::json::Value>,
) -> Option<Arc<Realization>> {
    let maximum = maximum.filter(|m| !matches!(m, pyvalue::json::Value::Null));
    let carrier = _concrete_values(values)?;
    if carrier.tag != "Text" {
        return None;
    }
    let binding = values
        .iter()
        .find(|value| maximum.is_none() && value.binding);
    let profile = _text_domain(&carrier);
    let mut widest = None;
    for value in values.iter().filter(|value| !_typed_null(value)) {
        let width = if binding.is_some() && value.binding {
            None
        } else {
            get(&value.domain, "max_characters")
        };
        if !opts_eq(&_text_domain(value), &profile) {
            return None;
        }
        _text_result(family, value, &value.nullable, width)?;
        if maximum.is_none() && binding.is_none() {
            let width = width?;
            if widest.is_none_or(|old| int_wide(width) > int_wide(old)) {
                widest = Some(width);
            }
        }
    }
    if let Some(first) = binding {
        // A binding fixes the width after all branches pass the same profile check.
        let expected = TEXT_PROFILE.iter().find(|(f, _)| *f == family)?.1;
        return _binding_text_result(family, first, nullable, Some(expected));
    }
    _text_result(family, &carrier, nullable, maximum.or(widest))
}

/// py: `_project/project_sql_emission_rows.py:6912`
pub fn _int_carrier_result(
    family: &str,
    values: &[Arc<Realization>],
    nullable: &crate::py::BoolOrStr,
    preserve_input: bool,
) -> Option<Arc<Realization>> {
    let carrier = _concrete_values(values);
    let kinds: &[&str] = match family {
        "postgres" => &["pg_int2", "pg_int4", "pg_int8"],
        "mysql" => &["my_smallint", "my_int", "my_bigint", "my_signed_int"],
        _ => return None,
    };
    if carrier?.tag != "Int" {
        return None;
    }
    let binding = values.iter().any(|value| value.binding);
    let mut bounds: Option<(i64, i64, i64)> = None;
    let mut most = None;
    for value in values.iter().filter(|value| !_typed_null(value)) {
        let kind = value.storage.get("kind")?;
        if value.storage.len() != 1 || !kinds.iter().any(|name| str_is(kind, name)) {
            return None;
        }
        let (lo, hi) = proven_int_bounds(value)?;
        let width = int_width(kind)?;
        bounds = Some(match bounds {
            None => (lo, hi, width),
            Some((low, high, bits)) => (lo.min(low), hi.max(high), width.max(bits)),
        });
        if binding {
            most = most.max(written_most(value));
        }
    }
    let (low, high, bits) = bounds?;
    if preserve_input && let Some(value) = values.first().filter(|value| !_typed_null(value)) {
        let mut realization = Realization::new(
            "Int",
            value.storage.clone(),
            nullable.clone(),
            value.domain.clone(),
            value.proven_int_range,
        );
        realization.binding = binding;
        realization.proven_most = binding.then(|| written_most(value)).flatten();
        return Some(Arc::new(realization).varying(values));
    }
    let kind = match (family, bits) {
        ("mysql", _) => "my_signed_int",
        ("postgres", 16) => "pg_int2",
        ("postgres", 32) => "pg_int4",
        ("postgres", 64) => "pg_int8",
        _ => return None,
    };
    let storage = dict(&[("kind", kind)]);
    let checked = _checked_int(Some(&storage), low, high, nullable.clone())?;
    let mut checked = (*checked).clone();
    checked.binding = binding;
    checked.proven_most = most;
    Some(Arc::new(checked).varying(values))
}

/// Opaque values are identified by both their physical storage and
/// their logical domain. A text column cannot stand in for either.
pub(in crate::_project) fn document_or_bytes_carrier(
    family: &str,
    tag: &str,
    storage: &Dict,
    domain: &Dict,
) -> bool {
    let Some(pyvalue::json::Value::Str(name)) = storage.get("kind") else {
        return false;
    };
    let Some(name) = name.as_str() else {
        return false;
    };
    if (family, tag, name) == ("mysql", "Bytes", "my_varbinary") {
        return storage.len() == 2
            && matches!(storage.get("length"),
            Some(pyvalue::json::Value::Int(n)) if matches!(n.decimal_unlimited().parse::<u16>(), Ok(1..)))
            && only_kind(domain, "bytes");
    }
    let domain_name = match (family, tag, name) {
        ("postgres", "Bytes", "pg_bytea") | ("mysql", "Bytes", "my_blob") => "bytes",
        ("postgres", "Json", "pg_json" | "pg_jsonb") | ("mysql", "Json", "my_json") => "json",
        _ => return false,
    };
    storage.len() == 1 && only_kind(domain, domain_name)
}

pub(in crate::_project) fn bool_carrier(family: &str, value: &Realization) -> bool {
    value.tag == "Bool"
        && only_kind(&value.domain, "bool01")
        && match family {
            "postgres" => only_kind(&value.storage, "pg_bool"),
            "mysql" => {
                only_kind(&value.storage, "my_bool01")
                    || only_kind(&value.storage, "my_signed_bool")
            }
            _ => false,
        }
}

/// py: `_project/project_sql_emission_rows.py:6964`
pub fn _bool_carrier_result(
    family: &str,
    values: &[Arc<Realization>],
    nullable: &crate::py::BoolOrStr,
    preserve_input: bool,
) -> Option<Arc<Realization>> {
    let carrier = _concrete_values(values);
    if carrier?.tag != "Bool" {
        return None;
    }
    if values
        .iter()
        .any(|value| !_typed_null(value) && !bool_carrier(family, value))
    {
        return None;
    }
    if preserve_input && let Some(value) = values.first().filter(|value| !_typed_null(value)) {
        return Some(Arc::new(Realization::new(
            "Bool",
            value.storage.clone(),
            nullable.clone(),
            value.domain.clone(),
            None,
        )));
    }
    Some(_bool(family, nullable))
}

/// `set(domain) == {"kind", "max_characters", "encoding", "collation", "padding"}`.
fn text_profile_keys(domain: &Dict) -> bool {
    domain.len() == 5
        && ["kind", "max_characters", "encoding", "collation", "padding"]
            .iter()
            .all(|key| domain.contains_key(*key))
}

/// `_text_domain(value) == expected` for a profile of three strs.
fn text_domain_is(value: &Realization, expected: &[&str]) -> bool {
    _text_domain(value)
        .iter()
        .zip(expected)
        .all(|(got, want)| got.is_some_and(|got| str_is(got, want)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::py::BoolOrStr::Bool;

    #[test]
    fn a_typed_null_requires_exact_profiles_and_the_same_tag() {
        let profile = dict(&[("kind", "typed_null")]);
        let mut null = Realization::new("Int", profile.clone(), Bool(true), profile, None);
        let int = |kind, bounds| {
            Arc::new(Realization::new(
                "Int",
                dict(&[("kind", kind)]),
                Bool(false),
                Dict::new(),
                Some(bounds),
            ))
        };
        let combined = |null| {
            _int_carrier_result(
                "postgres",
                &[null, int("pg_int2", (-5, 2)), int("pg_int8", (1, 90000))],
                &Bool(true),
                true,
            )
        };
        assert!(combined(Arc::new(null.clone())).is_some_and(
            |r| kind_is(&r.storage, "pg_int8") && r.proven_int_range == Some((-5, 90000))
        ));
        null.domain.insert("max".into(), int_value(2));
        assert!(combined(Arc::new(null.clone())).is_none());
        null.domain.shift_remove("max");
        null.tag = "Text".into();
        assert!(combined(Arc::new(null)).is_none());
    }

    #[test]
    fn a_bound_text_branch_still_checks_the_other_profiles() -> Result<(), &'static str> {
        let mut domain = dict(&[
            ("kind", "text"),
            ("encoding", "UTF8"),
            ("collation", "C"),
            ("padding", "NO PAD"),
        ]);
        domain.insert("max_characters".into(), int_value(6));
        let mut text = Realization::new(
            "Text",
            dict(&[("kind", "pg_text")]),
            Bool(false),
            domain,
            None,
        );
        let bound = deferred_text("postgres", &text, &Bool(false), None)
            .ok_or("a text parameter can await a binding")?;
        let combined = |value| {
            _text_carrier_result(
                "postgres",
                &[bound.clone(), Arc::new(value)],
                &Bool(true),
                None,
            )
        };
        assert!(
            combined(text.clone()).is_some_and(|result| result.binding && result.nullable_true())
        );
        text.domain.insert("padding".into(), str_value("PAD SPACE"));
        assert!(combined(text).is_none());
        Ok(())
    }
}

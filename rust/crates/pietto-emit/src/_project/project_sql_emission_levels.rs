//! Mirror of `pietto._project.project_sql_emission_levels` (`src/pietto/_project/project_sql_emission_levels.py`, 315 lines; Pietto 191f0eed).
//!
//! Levels are [`Lv`] values, as in `sum_forms`.

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::_project::project_sql_emission_sum_forms::{
    Lv, NARROW, WIDE, distinct, json_canonical, json_loads, set,
};

fn field(side: &str, ordinal: i64, carrier: &str) -> Lv {
    Lv::t([Lv::s(side), Lv::Int(ordinal), Lv::s(carrier)])
}

/// py: `_project/project_sql_emission_levels.py:50`
pub static ORDER: LazyLock<Lv> = LazyLock::new(|| Lv::t([Lv::s(WIDE), Lv::s(NARROW), Lv::s(WIDE)]));
/// py: `_project/project_sql_emission_levels.py:51`
pub static ITEM: LazyLock<Lv> = LazyLock::new(|| Lv::t([Lv::s(WIDE), Lv::s(WIDE)]));
/// py: `_project/project_sql_emission_levels.py:53`
pub static PER_ORDER_JOIN: LazyLock<Lv> = LazyLock::new(|| {
    Lv::t([
        Lv::s("left"),
        field("B", 1, WIDE),
        field("A", 0, WIDE),
        ORDER.clone(),
        ITEM.clone(),
    ])
});
/// py: `_project/project_sql_emission_levels.py:54`
pub static _PER_ORDER_KEYS: LazyLock<Lv> = LazyLock::new(|| {
    Lv::t([
        field("A", 0, WIDE),
        field("A", 1, NARROW),
        field("A", 2, WIDE),
    ])
});

/// py: `_project/project_sql_emission_levels.py:57`
pub const _SUMMED: &[&str] = &["my_bigint", "my_int"];

/// py: `_project/project_sql_emission_levels.py:58`
pub const _KEYS: &[&str] = &["my_bigint", "my_int", "my_varchar"];

/// py: `_project/project_sql_emission_levels.py:59` (None: any field)
pub const _READS: &[(&str, Option<&[&str]>)] = &[
    ("count", None),
    ("count_distinct", Some(_KEYS)),
    ("min", None),
    ("max", Some(_SUMMED)),
    ("avg", Some(_SUMMED)),
];

/// A column's kind (`chain`'s `kind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Field(Lv),
    Extreme(Lv),
    Sum,
    Count,
    Avg,
}

fn entry<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        return None;
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, found)| found)
}

/// py: `_project/project_sql_emission_levels.py:68`
///
/// `json.loads(carrier)["storage"]["kind"]`, None where that raises.
#[must_use]
pub fn _storage(carrier: &Lv) -> Option<Value> {
    let Lv::Str(text) = carrier else { return None };
    entry(entry(&json_loads(text)?, "storage")?, "kind").cloned()
}

/// `_storage(carrier) in storages`.
// shortcut: Python raises TypeError for an unhashable kind against a
// frozenset; contract validation admits only `str` kinds, so here it is "not in".
fn stored(carrier: &Lv, storages: &[&str]) -> bool {
    matches!(_storage(carrier), Some(Value::Str(kind)) if storages.iter().any(|s| kind.as_str() == Some(s)))
}

/// py: `_project/project_sql_emission_levels.py:75`
#[must_use]
pub fn _extreme(carrier: &Lv) -> Lv {
    if !stored(carrier, &["my_smallint", "my_int"]) {
        return carrier.clone();
    }
    let Lv::Str(text) = carrier else {
        unreachable!()
    };
    let Some(Value::Object(mut pairs)) = json_loads(text) else {
        unreachable!()
    };
    let storage = Value::Object(vec![(
        Key::Str(PyStr::from("kind")),
        Value::Str(PyStr::from("my_signed_int")),
    )]);
    for (key, value) in &mut pairs {
        if *key == Key::Str(PyStr::from("storage")) {
            *value = storage.clone();
        }
    }
    Lv::Str(json_canonical(&Value::Object(pairs)))
}

/// py: `_project/project_sql_emission_levels.py:87`
#[must_use]
pub fn _aggregate(level: &Lv) -> bool {
    level.at(3).len() > 0
        || level
            .at(4)
            .items()
            .iter()
            .any(|item| !item.at(0).is("read"))
}

/// py: `_project/project_sql_emission_levels.py:93`
#[must_use]
pub fn _shaped(level: &Lv) -> bool {
    let Some(parts @ [_, where_, ..]) = level.tuple() else {
        return false;
    };
    parts.len() == 5
        && matches!(where_, Lv::Bool(_))
        && parts[2..].iter().all(|part| part.tuple().is_some())
        && parts[4]
            .items()
            .iter()
            .all(|item| item.tuple().is_some_and(|item| item.len() == 2))
}

/// py: `_project/project_sql_emission_levels.py:105`
#[must_use]
pub fn chain(levels: &Lv) -> bool {
    let Some(all) = levels.tuple() else {
        return false;
    };
    if all.is_empty() || !all.iter().all(_shaped) {
        return false;
    }
    let route = !all[0].at(0).is_none();
    if all.len() < if route { 2 } else { 3 } {
        return false;
    }
    let mut kinds: Vec<Vec<Kind>> = Vec::new();
    let mut sums: Vec<usize> = Vec::new();
    for (index, level) in all.iter().enumerate() {
        let [join, where_, lets, keys, items] = level.items() else {
            unreachable!()
        };
        let below: &[Kind] = kinds.last().map_or(&[], Vec::as_slice);
        let kind = |column: &Lv| -> Option<Kind> {
            let column = column.tuple().filter(|column| !column.is_empty())?;
            if (column[0].is("A") || column[0].is("B")) && index == 0 && column.len() == 3 {
                return (route || column[0].is("A")).then(|| Kind::Field(column[2].clone()));
            }
            if column[0].is("U") && column.len() == 2 {
                let position = usize::try_from(column[1].int()?).ok()?;
                return below.get(position).cloned();
            }
            None
        };
        let items_of = items.items();
        if index > 0 && !join.is_none() {
            return false;
        }
        // Over the per-order bottom, L2 is T1's second level, whatever kind.
        if route && index == 1 && !_second_level(&all[0].at(4), level) {
            return false;
        }
        let current = if route && index == 0 {
            _per_order(level)
        } else if !_aggregate(level) {
            let current: Option<Vec<Kind>> =
                items_of.iter().map(|item| kind(&item.at(1))).collect();
            if lets.len() > 0 || items_of.is_empty() {
                return false;
            }
            current
        } else {
            let current = _aggregate_level(level, &kind);
            if current.is_some()
                && index + 1 < all.len()
                && !(keys.len() > 0 && items_of.iter().any(|item| item.at(0).is("sum")))
            {
                return false;
            }
            current
        };
        let Some(current) = current else { return false };
        if items_of.iter().any(|item| item.at(0).is("sum")) {
            sums.push(index);
        }
        // Law item 4 (b): no WHERE above the lowest level with a sum.
        if matches!(where_, Lv::Bool(true)) && sums.first().is_some_and(|&lowest| index > lowest) {
            return false;
        }
        kinds.push(current);
    }
    // Law item 4 (a): every sum below the top feeds a sum or the result.
    !sums.is_empty()
        && (0..all.len() - 1).all(|index| {
            kinds[index]
                .iter()
                .enumerate()
                .all(|(position, value)| *value != Kind::Sum || _consumed(levels, index, position))
        })
}

/// py: `_project/project_sql_emission_levels.py:176`
#[must_use]
pub fn _per_order(level: &Lv) -> Option<Vec<Kind>> {
    let [join, where_, lets, keys, items] = level.items() else {
        unreachable!()
    };
    let items = items.items();
    let count = Lv::t([Lv::s("count"), field("B", 0, WIDE)]);
    let same = || {
        let mut expected: HashSet<Lv> = _PER_ORDER_KEYS
            .items()
            .iter()
            .map(|key| Lv::t([Lv::s("read"), key.clone()]))
            .collect();
        expected.insert(count.clone());
        let found = set(items);
        found.len() == expected.len() && found.iter().all(|item| expected.contains(*item))
    };
    if *join != *PER_ORDER_JOIN
        || matches!(where_, Lv::Bool(true))
        || lets.len() > 0
        || *keys != *_PER_ORDER_KEYS
        || items.len() != 4
        || !same()
    {
        return None;
    }
    Some(
        items
            .iter()
            .map(|item| {
                if item.at(0).is("count") {
                    Kind::Count
                } else {
                    Kind::Field(item.at(1).at(2).clone())
                }
            })
            .collect(),
    )
}

/// py: `_project/project_sql_emission_levels.py:195`
#[must_use]
pub fn _second_level(per_order: &Lv, level: &Lv) -> bool {
    let [_, where_, lets, keys, items] = level.items() else {
        unreachable!()
    };
    let index = |item: Lv| {
        let position = per_order.items().iter().position(|found| *found == item);
        Lv::t([
            Lv::s("U"),
            Lv::Int(position.expect("ValueError: not in tuple") as i64),
        ])
    };
    let per_order_keys = _PER_ORDER_KEYS.items();
    let customer = index(Lv::t([Lv::s("read"), per_order_keys[1].clone()]));
    let amount = index(Lv::t([Lv::s("read"), per_order_keys[2].clone()]));
    let lines = index(Lv::t([Lv::s("count"), field("B", 0, WIDE)]));
    let allowed = [
        Lv::t([Lv::s("read"), customer.clone()]),
        Lv::t([Lv::s("sum"), amount]),
        Lv::t([Lv::s("sum"), lines]),
    ];
    let items = items.items();
    !matches!(where_, Lv::Bool(true))
        && lets.len() == 0
        && keys.tuple() == Some(std::slice::from_ref(&customer))
        && distinct(items)
        && items.iter().all(|item| allowed.contains(item))
}

/// py: `_project/project_sql_emission_levels.py:213`
#[must_use]
pub fn _summable(value: Option<&Kind>) -> bool {
    match value {
        Some(Kind::Sum | Kind::Count) => true,
        Some(Kind::Field(carrier)) => stored(carrier, _SUMMED),
        _ => false,
    }
}

/// py: `_project/project_sql_emission_levels.py:224`
#[must_use]
pub fn _aggregate_level(level: &Lv, kind: &dyn Fn(&Lv) -> Option<Kind>) -> Option<Vec<Kind>> {
    let [_, _, lets, keys, items] = level.items() else {
        unreachable!()
    };
    let (lets, keys) = (lets.items(), keys.items());
    if lets.iter().any(|column| !_summable(kind(column).as_ref()))
        || keys.iter().any(|key| match kind(key) {
            Some(Kind::Field(carrier)) => !stored(&carrier, _KEYS),
            _ => true,
        })
    {
        return None;
    }
    let mut current: Vec<Option<Kind>> = Vec::new();
    let mut read: BTreeSet<i64> = BTreeSet::new();
    for item in items.items() {
        let [function, column] = item.items() else {
            unreachable!()
        };
        if function.is("read") {
            current.push(if keys.contains(column) {
                kind(column)
            } else {
                None
            });
        } else if column.tuple().is_some() && column.starts(&["L"]) {
            let position = match column.items() {
                [_, position] => position.int(),
                _ => None,
            };
            let position = position.filter(|p| usize::try_from(*p).is_ok_and(|p| p < lets.len()));
            let position = position.filter(|_| function.is("sum"))?;
            read.insert(position);
            current.push(Some(Kind::Sum));
        } else if function.is("sum") {
            current.push(_summable(kind(column).as_ref()).then_some(Kind::Sum));
        } else if function.is("count") && column.is_none() {
            current.push(Some(Kind::Count));
        } else if let Some((name, storages)) = _READS.iter().find(|(name, _)| function.is(name)) {
            let value = kind(column);
            let extremes = matches!(*name, "min" | "max" | "avg");
            current.push(match value {
                Some(Kind::Field(carrier) | Kind::Extreme(carrier))
                    if (extremes || matches!(value, Some(Kind::Field(_))))
                        && storages.is_none_or(|storages| stored(&carrier, storages))
                        // MC G1-G3 (lead ruling of 2026-11-21, S02-SMALLINT): a
                        // `count` or `min` of a SMALLINT field is S02's own cell's
                        // alone, which no level of a chain is.
                        && !(matches!(*name, "count" | "min")
                            && matches!(value, Some(Kind::Field(_)))
                            && stored(&carrier, &["my_smallint"]))
                        // Law item 3: an extreme is the argument of `min`, `max` or
                        // `avg` only as a BIGINT field's: a SMALLINT or INT field's
                        // (its cast, _extreme), a Float's, a Timestamp's or any other
                        // field's is read by no aggregate, `min` included.
                        && !(matches!(value, Some(Kind::Extreme(_)))
                            && !stored(&carrier, &["my_bigint"])) =>
                {
                    Some(match *name {
                        "count" | "count_distinct" => Kind::Count,
                        "avg" => Kind::Avg,
                        _ => Kind::Extreme(_extreme(&carrier)),
                    })
                }
                _ => None,
            });
        } else {
            return None;
        }
    }
    // `read` holds valid positions only, so it is `set(range(len(lets)))` when as long. A
    // None item makes `chain` fail as a None result does.
    if read.len() != lets.len() {
        return None;
    }
    current.into_iter().collect()
}

/// py: `_project/project_sql_emission_levels.py:292`
#[must_use]
pub fn _consumed(levels: &Lv, index: usize, position: usize) -> bool {
    let column = Lv::t([Lv::s("U"), Lv::Int(position as i64)]);
    let all = levels.items();
    let above = &all[index + 1];
    let [_, _, lets, _, items] = above.items() else {
        unreachable!()
    };
    let items = items.items();
    if _aggregate(above) {
        return items.iter().any(|item| {
            let [function, read] = item.items() else {
                unreachable!()
            };
            function.is("sum")
                && (*read == column
                    || read.tuple().is_some()
                        && read.starts(&["L"])
                        && lets.at(read.at(1).int().expect("a let index") as usize) == column)
        });
    }
    if index + 2 == all.len() {
        return items.iter().any(|item| item.at(1) == column);
    }
    items
        .iter()
        .enumerate()
        .any(|(out, item)| item.at(1) == column && _consumed(levels, index + 1, out))
}

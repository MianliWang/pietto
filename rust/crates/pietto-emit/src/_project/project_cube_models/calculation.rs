//! Calculations whose measures belong to different cubes.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use indexmap::IndexMap;
use pietto_semantic::semantic::aggregates::semantic_aggregate_call_name;
use pietto_semantic::semantic::models::{MemberFact, ModelFact};

use super::{CubeModel, Exporter, Member, NOT_READ, Piece, ReadOf, omit, read_models};

pub(super) fn across(fact: &MemberFact) -> bool {
    fact.measure
        && fact
            .reads
            .iter()
            .any(|read| !read.inside && !read.paths.is_empty())
}

/// A direct join to an exported cube pins the referenced measure. A calculation can use an
/// aggregate by name only where selecting it separately does not round an intermediate value.
fn references(
    exporter: &Exporter<'_>,
    root: usize,
    fact: &MemberFact,
    found: &[CubeModel],
    paths: &super::Paths,
) -> Result<IndexMap<Vec<String>, String>, String> {
    let ast = &exporter.context.ast;
    let mut parts = IndexMap::new();
    for read in &fact.reads {
        let item = ast.get(read.member);
        if item.name == "constructor" {
            return Err(super::CONSTRUCTOR.to_owned());
        }
        let kind = semantic_aggregate_call_name(ast, item.expression);
        if read.inside
            || !fact.aggregates.is_empty()
            || !matches!(
                kind.as_deref(),
                Some("count" | "count_distinct" | "sum" | "min" | "max")
            )
        {
            return Err("Cube needs a separate, unrounded measure for each part".to_owned());
        }
        let (target, name) = match read.paths.as_slice() {
            [] => (root, item.name.clone()),
            [id] => {
                let path = &ast.get(*id).name;
                let join = found
                    .get(root)
                    .and_then(|cube| cube.joins.iter().find(|join| &join.path == path))
                    .ok_or_else(|| format!("the path {path} has no exported join"))?;
                if let Some((_, reason)) = paths.omitted.iter().find(|(name, _)| name == path) {
                    return Err(format!("the path {path} is unavailable: {reason}"));
                }
                if found
                    .get(root)
                    .is_some_and(|cube| exporter.shadowed(root, cube, &join.cube))
                {
                    return Err(format!(
                        "the path {path} is unavailable: {}",
                        super::shadow_reason(&join.cube)
                    ));
                }
                // An unqualified foreign measure can start a separate branch at
                // the target and include rows with no match at the root.
                (join.target, format!("{}.{}", join.cube, item.name))
            }
            _ => return Err("Cube needs a direct join to the measure's cube".to_owned()),
        };
        if !found.get(target).is_some_and(|cube| {
            cube.measures
                .iter()
                .any(|member| !member.hidden && member.name == item.name)
        }) {
            return Err(format!("the measure {name} is not exported"));
        }
        let mut path: Vec<_> = read
            .paths
            .iter()
            .map(|id| ast.get(*id).name.clone())
            .collect();
        path.push(item.name.clone());
        parts.insert(path, super::reference(&name));
    }
    Ok(parts)
}

/// The other cubes' measures must be known before a reference to one can be written.
pub(super) fn add(
    exporter: &Exporter<'_>,
    root: usize,
    model: &ModelFact,
    found: &mut [CubeModel],
    paths: &super::Paths,
) {
    let ast = &exporter.context.ast;
    let mut wanted = Vec::new();
    let mut reads = Vec::new();
    for (at, fact) in model
        .members
        .iter()
        .enumerate()
        .filter(|(_, fact)| across(fact))
    {
        let item = ast.get(fact.item);
        let Some(cube) = found.get(root) else {
            return;
        };
        if cube
            .omitted
            .iter()
            .flatten()
            .any(|(name, _)| *name == item.name)
        {
            continue;
        }
        match references(exporter, root, fact, found, paths) {
            Ok(parts) => {
                let of = ReadOf::Calculation(item.name.clone(), parts.keys().cloned().collect());
                reads.push(exporter.read(model, of, &item.name_span));
                wanted.push((at, &item.name, parts));
            }
            Err(reason) => {
                if let Some(cube) = found.get_mut(root) {
                    omit(cube, &item.name, reason);
                }
            }
        }
    }
    let Some(cube) = found.get_mut(root).filter(|_| !reads.is_empty()) else {
        return;
    };
    let sqls = read_models(exporter.context, &reads);
    let mut pending = IndexMap::new();
    for ((at, name, parts), result) in wanted.into_iter().zip(sqls) {
        let made = result.and_then(|read| {
            let kind = exporter.kind(&read)?;
            let mut sql = String::new();
            for piece in &read.value {
                match piece {
                    Piece::Text(text) => sql.push_str(&exporter.plain(text)?),
                    Piece::Column { chain, name } if chain.is_empty() => {
                        let place: usize = name
                            .strip_prefix('c')
                            .and_then(|id| id.parse().ok())
                            .ok_or(NOT_READ)?;
                        sql.push_str(parts.get_index(place).ok_or(NOT_READ)?.1);
                    }
                    _ => return Err(NOT_READ.to_owned()),
                }
            }
            if let Some(lineage) = read.lineage {
                cube.lineage.insert(name.clone(), lineage);
            }
            Ok(Member {
                name: name.clone(),
                kind,
                sql: Some(sql),
                filter: None,
                hidden: false,
            })
        });
        match made {
            Ok(member) => {
                let targets: Vec<_> = cube
                    .joins
                    .iter()
                    .filter(|join| {
                        parts
                            .keys()
                            .any(|path| matches!(path.as_slice(), [step, _] if step == &join.path))
                    })
                    .map(|join| join.cube.clone())
                    .collect();
                pending.insert(name.clone(), (at, member, targets));
            }
            Err(reason) => omit(cube, name, reason),
        }
    }
    // A failed calculation never shadows a join. Resolve independent names
    // first. A cycle of conflicting names has no preferred winner.
    while !pending.is_empty() {
        let mut ready = Vec::new();
        for (name, (_, _, targets)) in &pending {
            if let Some(target) = targets
                .iter()
                .find(|target| *target == name || cube.calculations.contains(*target))
            {
                ready.push((name.clone(), Some(super::shadow_reason(target))));
            } else if !targets.iter().any(|target| pending.contains_key(target)) {
                ready.push((name.clone(), None));
            }
        }
        if ready.is_empty() {
            // Reject only names that can reach themselves. Dependents may
            // become available once these conflicts have gone.
            for (name, (_, _, targets)) in &pending {
                let mut seen = HashSet::new();
                let mut stack: Vec<_> = targets.iter().collect();
                while let Some(other) = stack.pop() {
                    if other == name {
                        ready.push((name.clone(), Some(super::shadow_reason(name))));
                        break;
                    }
                    if seen.insert(other)
                        && let Some((_, _, more)) = pending.get(other)
                    {
                        stack.extend(more);
                    }
                }
            }
        }
        for (name, reason) in ready {
            let Some((at, member, _)) = pending.shift_remove(&name) else {
                continue;
            };
            if let Some(reason) = reason {
                omit(cube, &name, reason);
                continue;
            }
            let earlier: HashSet<_> = model
                .members
                .iter()
                .take(at)
                .map(|fact| &ast.get(fact.item).name)
                .collect();
            let position = cube
                .measures
                .iter()
                .rposition(|other| earlier.contains(&other.name))
                .map_or(0, |last| last + 1);
            cube.measures.insert(position, member);
            cube.calculations.insert(name);
        }
    }
}

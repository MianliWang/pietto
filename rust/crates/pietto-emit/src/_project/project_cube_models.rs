//! Models as Cube has them: the keys, joins and measures of each cube and one view for each model.
//! Cube computes a measure over the distinct rows of its cube, as Pietto does, where the cube has a
//! primary key, each aggregate is a typed measure and each cube stands once in a view.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

mod calculation;

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use super::project_cube_export::{forbidden, omission};
use super::project_sql_emission_cli::MAX_BATCH_BYTES;

use pietto_ast::ast_nodes::{Definition, ModelItem, NodeId, Span};
use pietto_project::_project::describe::catalog_keys;
use pietto_semantic::semantic::models::{MemberFact, ModelFact};
use pietto_semantic::semantic::total_order::RowFacts;
use pyvalue::PyStr;

use super::project_export::{ModelLineage, member, snake_case, string};
use super::project_export_models::{
    ModelRead, ModelSql, NOT_READ, Piece, ReadOf, Step, read_models,
};
use super::project_sql_emission_cli::_EmissionContext;

/// The names that Cube puts together, `cube__member`, are identifiers of PostgreSQL.
pub(super) const ALIAS_BYTES: usize = 63;

/// An exported cube, as models read it.
pub(super) struct CubeFacts<'a> {
    pub(super) module: &'a PyStr,
    pub(super) name: &'a str,
    /// Whether its rows are a table of the database, whose columns keep their physical names.
    pub(super) source: bool,
    /// The name and the column of each dimension, in order.
    pub(super) dimensions: Vec<(&'a str, &'a str)>,
}

/// What the models add to one cube.
#[derive(Default)]
pub(super) struct CubeModel {
    pub(super) keys: Vec<String>,
    pub(super) lineage: HashMap<String, ModelLineage>,
    calculations: HashSet<String>,
    pub(super) joins: Vec<Join>,
    pub(super) dimensions: Vec<Member>,
    pub(super) measures: Vec<Member>,
    /// Each path and member that the cube does without, and why; `None` for a cube without a model.
    pub(super) omitted: Option<Vec<(String, String)>>,
}

impl CubeModel {
    pub(super) fn display(&self, sql: String, storage: Option<&str>) -> String {
        if storage == Some("pg_float8") && (self.omitted.is_some() || !self.keys.is_empty()) {
            // Cube can put it into a user's expression as it stands.
            format!("(({sql}){})", pietto_sql::sql::render::ONE_ZERO)
        } else {
            sql
        }
    }

    pub(super) fn reads(&self) -> impl Iterator<Item = &ModelLineage> {
        self.joins
            .iter()
            .map(|join| &join.path)
            .chain(
                self.dimensions
                    .iter()
                    .chain(&self.measures)
                    .map(|member| &member.name),
            )
            .filter_map(|name| self.lineage.get(name))
    }
}

pub(super) struct Join {
    path: String,
    /// The place of the target's cube.
    target: usize,
    pub(super) cube: String,
    pub(super) sql: String,
    pub(super) relationship: &'static str,
}

/// A dimension or a measure.
#[derive(Clone)]
pub(super) struct Member {
    pub(super) name: String,
    pub(super) kind: &'static str,
    /// `None` for a count of the rows.
    pub(super) sql: Option<String>,
    pub(super) filter: Option<String>,
    /// Whether only another measure reads it.
    pub(super) hidden: bool,
}

pub(super) struct View {
    pub(super) name: String,
    pub(super) module: String,
    pub(super) model: String,
    pub(super) cubes: Vec<ViewCube>,
    pub(super) omitted: Vec<(String, String)>,
    ambiguous: HashSet<usize>,
}

pub(super) struct ViewCube {
    pub(super) join_path: String,
    /// What stands before the names of its members; `None` for the root.
    pub(super) prefix: Option<String>,
    pub(super) members: Includes,
}

pub(super) enum Includes {
    Only(Vec<String>),
    AllExcept(Vec<String>),
}

/// Whether Cube and YAML take `sql` as it is.
pub(super) type Written<'a> = &'a dyn Fn(&str) -> Option<String>;
/// Why the cube of the first name can have no member of the second.
pub(super) type Named<'a> = &'a dyn Fn(&str, &str) -> Option<String>;
/// The Cube type of a column of this storage.
pub(super) type TypeOf<'a> = &'a dyn Fn(&str) -> Option<&'static str>;

/// What stands for an aggregate: its function, whether it is DISTINCT, and its argument.
type Calls<'a> = &'a mut dyn FnMut(&str, bool, &[Piece]) -> Result<String, String>;

/// The path names and the cubes they visit, in breadth-first order.
type Routes = IndexMap<usize, (Vec<String>, Vec<usize>)>;

struct Paths {
    placed: Routes,
    ambiguous: HashSet<usize>,
    omitted: Vec<(String, String)>,
}

// Charge only ambiguous entries, including YAML quoting and the qualification
// of short names. A large ordinary export has no such limit.
fn charge(remaining: &mut usize, root: &str, path: &str) -> Result<(), &'static str> {
    let bytes = omission(root, path, AMBIGUOUS).len();
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or("Cube path omissions exceed the 64 MiB output limit; narrow the exact selectors.")?;
    Ok(())
}

impl View {
    // The first witnesses determine availability. Keep their order and extend
    // every simple route through a merge, even along a shared suffix.
    fn complete(
        &mut self,
        root: usize,
        label: &str,
        found: &[CubeModel],
        remaining: &mut usize,
    ) -> Result<(), &'static str> {
        if self.ambiguous.is_empty() {
            return Ok(());
        }
        let mut listed = HashSet::new();
        for (path, reason) in &self.omitted {
            if reason == AMBIGUOUS {
                charge(remaining, label, path)?;
                listed.insert(path.clone());
            }
        }
        let mut active = HashSet::from([root]);
        let mut stack = vec![(root, 0, 0)];
        let mut path = String::new();
        while let Some((cube, next, length)) = stack.last_mut() {
            let Some(join) = found.get(*cube).and_then(|m| m.joins.get(*next)) else {
                active.remove(cube);
                path.truncate(*length);
                stack.pop();
                continue;
            };
            *next += 1;
            if !active.insert(join.target) {
                continue;
            }
            stack.push((join.target, 0, path.len()));
            if !path.is_empty() {
                path.push('.');
            }
            path.push_str(&join.path);
            if self.ambiguous.contains(&join.target) && !listed.contains(&path) {
                charge(remaining, label, &path)?;
                self.omitted.push((path.clone(), AMBIGUOUS.to_owned()));
            }
        }
        Ok(())
    }
}

/// A breadth-first tree from root, optionally avoiding one cube.
fn tree(root: usize, found: &[CubeModel], avoid: Option<usize>) -> Routes {
    let mut placed = IndexMap::from([(root, (Vec::new(), vec![root]))]);
    let mut next = 0;
    while let Some((&cube, path)) = placed.get_index(next) {
        let (chain, way) = path.clone();
        next += 1;
        for join in found.get(cube).into_iter().flat_map(|cube| &cube.joins) {
            if Some(join.target) != avoid {
                placed.entry(join.target).or_insert_with(|| {
                    (
                        [&chain[..], std::slice::from_ref(&join.path)].concat(),
                        [&way[..], &[join.target]].concat(),
                    )
                });
            }
        }
    }
    placed
}

struct Exporter<'a> {
    context: &'a _EmissionContext,
    cubes: &'a [CubeFacts<'a>],
    of: HashMap<(Option<&'a PyStr>, &'a str), usize>,
    refused: Written<'a>,
    name: Named<'a>,
    type_of: TypeOf<'a>,
    lineage: bool,
}

/// What the models of the project add to `cubes`, by their places, and the views.
pub(super) fn cube_models(
    context: &_EmissionContext,
    cubes: &[CubeFacts<'_>],
    refused: Written<'_>,
    name: Named<'_>,
    type_of: TypeOf<'_>,
    lineage: bool,
) -> Result<(Vec<CubeModel>, Vec<View>), &'static str> {
    let mut found: Vec<CubeModel> = cubes.iter().map(|_| CubeModel::default()).collect();
    let exporter = Exporter {
        context,
        cubes,
        of: (cubes.iter().enumerate())
            .map(|(place, cube)| ((Some(cube.module), cube.name), place))
            .collect(),
        refused,
        name,
        type_of,
        lineage,
    };
    let models: Vec<(usize, &ModelFact)> = (context.models.iter())
        .filter_map(|model| Some((exporter.cube(&model.relation)?, model)))
        .collect();
    if models.is_empty() {
        return Ok((found, Vec::new()));
    }
    exporter.join(&models, &mut found);
    for (place, model) in &models {
        exporter.members(*place, model, &mut found);
    }
    let paths: Vec<_> = models
        .iter()
        .map(|(place, _)| exporter.paths(*place, &found))
        .collect();
    for ((place, model), paths) in models.iter().zip(&paths) {
        exporter.calculations(*place, model, &mut found, paths);
    }
    let mut views = Vec::new();
    let mut remaining = MAX_BATCH_BYTES;
    for ((place, model), paths) in models.iter().zip(paths) {
        let (Some(facts), Some(cube)) = (cubes.get(*place), found.get(*place)) else {
            continue;
        };
        for (path, reason) in cube.omitted.iter().flatten() {
            if reason == AMBIGUOUS {
                charge(&mut remaining, facts.name, path)?;
            }
        }
        let Some(mut view) = exporter.view(*place, model, &mut found, paths) else {
            continue;
        };
        let label = if view.cubes.is_empty() {
            facts.name
        } else {
            &context.ast.get(model.node).name
        };
        view.complete(*place, label, &found, &mut remaining)?;
        if view.cubes.is_empty() {
            if let Some(cube) = found.get_mut(*place) {
                for (member, reason) in view.omitted {
                    omit(cube, &member, reason);
                }
                omit(cube, &view.name, "no member fits the view".to_owned());
            }
        } else {
            views.push(view);
        }
    }
    Ok((found, views))
}

impl Exporter<'_> {
    fn cube(&self, relation: &(Option<PyStr>, NodeId)) -> Option<usize> {
        let name = self.context.ast.node(relation.1).text_field("name")?;
        self.of.get(&(relation.0.as_ref(), name)).copied()
    }

    /// The first key of a relation whose fields are None nowhere.
    fn key(&self, relation: NodeId, rows: &RowFacts) -> Vec<String> {
        let source = match Definition::of(&self.context.ast, relation) {
            Some(Definition::SourceDef(source)) => Some(source),
            _ => None,
        };
        let keys = catalog_keys(&self.context.ast, rows, source);
        let strict = keys
            .into_iter()
            .find(|key| key.strict && !key.fields.is_empty());
        strict.map(|key| key.fields).unwrap_or_default()
    }

    /// The paths that Cube can follow. A cube has at most one join to another, and Cube refuses a
    /// whole model whose joined cubes have no primary key.
    fn join(&self, models: &[(usize, &ModelFact)], found: &mut [CubeModel]) {
        let ast = &self.context.ast;
        let mut paths = Vec::new();
        for &(place, model) in models {
            let mut omitted = Vec::new();
            let key = self.key(model.relation.1, &model.rows);
            let mut targets = HashMap::new();
            for path in &model.paths {
                *targets.entry(&path.target).or_insert(0) += 1;
            }
            for path in &model.paths {
                let name = &ast.get(path.item).name;
                let proofs = model.proofs(ast, path);
                let target = self.cube(&path.target);
                let own = self.key(path.target.1, &path.rows);
                let reason = match target {
                    _ if targets.get(&path.target).is_some_and(|count| *count > 1) => AMBIGUOUS,
                    None => "its relation is not in this export",
                    Some(_) if !snake_case(name) => "its name is not a lowercase snake-case name",
                    Some(target) if target == place => "Cube joins no cube to itself",
                    Some(_) if key.is_empty() => {
                        "Cube joins cubes with a primary key, and no key of the model's relation has only fields that are never None"
                    }
                    Some(_) if own.is_empty() => {
                        "Cube joins cubes with a primary key, and no key of its relation has only fields that are never None"
                    }
                    Some(_) if proofs.one.is_none() && proofs.reverse_one.is_none() => {
                        "it reaches several rows, each of which several rows reach, and Cube has no such join"
                    }
                    Some(target) => {
                        let relationship = match proofs.one {
                            Some(_) => "many_to_one",
                            None => "one_to_many",
                        };
                        paths.push((place, model, path, target, relationship, own));
                        continue;
                    }
                };
                omitted.push((name.clone(), reason.to_owned()));
            }
            if let Some(cube) = found.get_mut(place) {
                cube.keys = key;
                cube.omitted = Some(omitted);
            }
        }
        let reads: Vec<ModelRead> = (paths.iter())
            .map(|(_, model, path, _, relationship, _)| {
                let field = path.rows.fields.keys().next().cloned().unwrap_or_default();
                let item = ast.get(path.item);
                let many = *relationship == "one_to_many";
                self.read(
                    model,
                    ReadOf::Path(item.name.clone(), field, many),
                    &item.name_span,
                )
            })
            .collect();
        for ((place, _, path, target, relationship, keys), sql) in
            paths.into_iter().zip(read_models(self.context, &reads))
        {
            let name = &ast.get(path.item).name;
            let condition = sql.and_then(|sql| {
                if let Some(lineage) = sql.lineage
                    && let Some(cube) = found.get_mut(place)
                {
                    cube.lineage.insert(name.clone(), lineage);
                }
                let own = |step: &&Step| step.chain == [name.clone()];
                let on = (sql.steps.iter().find(own)).map(|step| step.condition.clone());
                self.condition(
                    place,
                    target,
                    &on.ok_or("Pietto has no single condition for it")?,
                )
            });
            let Some(cube) = found.get_mut(place) else {
                continue;
            };
            match condition {
                Ok(sql) => {
                    cube.joins.push(Join {
                        path: name.clone(),
                        target,
                        cube: self
                            .cubes
                            .get(target)
                            .map_or("", |cube| cube.name)
                            .to_owned(),
                        sql,
                        relationship,
                    });
                    if let Some(target) = found.get_mut(target) {
                        target.keys = keys;
                    }
                }
                Err(reason) => omit(cube, name, reason),
            }
        }
    }

    fn read(&self, model: &ModelFact, of: ReadOf, span: &Span) -> ModelRead {
        ModelRead {
            lineage: self.lineage,
            module: model.module.clone().unwrap_or_default(),
            relation: self.context.ast.get(model.node).name.clone(),
            span: span.clone(),
            of,
        }
    }

    /// The name and the column of the dimension that `name` stands for in the cube at `place`.
    fn dimension(&self, place: usize, name: &str) -> Option<(&str, &str)> {
        let cube = self.cubes.get(place)?;
        if !cube.source {
            let position = name
                .strip_prefix('c')
                .and_then(|digits| digits.parse().ok());
            if let Some(found) = position.and_then(|place: usize| cube.dimensions.get(place)) {
                return Some(*found);
            }
            return (cube.dimensions.iter().find(|(label, _)| *label == name)).copied();
        }
        (cube.dimensions.iter().find(|(_, column)| *column == name)).copied()
    }

    fn condition(&self, place: usize, target: usize, on: &[Piece]) -> Result<String, String> {
        let target_name = self.cubes.get(target).ok_or(NOT_READ)?.name;
        if !cube_reference(target_name) {
            return Err(format!(
                "Cube cannot read {target_name} as a join target; rename the relation"
            ));
        }
        let mut sql = String::new();
        for piece in on {
            match piece {
                Piece::Text(text) => sql.push_str(&self.plain(text)?),
                Piece::Column { chain, name } => {
                    let (cube, scope) = match chain.as_slice() {
                        [] => (place, "CUBE"),
                        _ => (target, target_name),
                    };
                    let (_, column) = self.dimension(cube, name).ok_or(NOT_READ)?;
                    sql.push_str(&format!("{{{scope}}}.{}", quoted(column)));
                }
                Piece::Filter { .. } | Piece::Aggregate { .. } => return Err(NOT_READ.to_owned()),
            }
        }
        Ok(sql)
    }

    fn plain(&self, text: &str) -> Result<String, String> {
        match (self.refused)(text) {
            Some(point) => Err(format!(
                "its SQL contains {point}, which export-cube does not write"
            )),
            None => Ok(text.to_owned()),
        }
    }

    /// The SQL of `pieces` over the rows of the cube at `place`. A field over `steps`, each of which
    /// reaches one row at most, is a scalar SELECT: Cube fails where a measure reads another cube
    /// and a request repeats its rows, and reads that cube over any path that the request joins.
    fn sql(
        &self,
        place: usize,
        pieces: &[Piece],
        steps: &[Step],
        calls: Calls<'_>,
    ) -> Result<String, String> {
        let mut sql = String::new();
        for piece in pieces {
            match piece {
                Piece::Text(text) => sql.push_str(&self.plain(text)?),
                Piece::Column { chain, name } if chain.is_empty() => {
                    let (_, column) = self.dimension(place, name).ok_or(NOT_READ)?;
                    sql.push_str(&format!("{{CUBE}}.{}", quoted(column)));
                }
                Piece::Column { chain, name } => {
                    sql.push_str(&self.scalar(place, chain, name, steps)?);
                }
                Piece::Filter {
                    condition,
                    value,
                    otherwise,
                } => {
                    let test = self.sql(place, condition, steps, calls)?;
                    let yes = self.sql(place, value, steps, calls)?;
                    sql.push_str(&format!(
                        "(CASE WHEN {test} THEN {yes} ELSE {otherwise} END)"
                    ));
                }
                Piece::Aggregate {
                    function,
                    distinct,
                    argument,
                } => sql.push_str(&calls(function, *distinct, argument)?),
            }
        }
        Ok(sql)
    }

    /// The field `name` of the row that the paths `chain` lead to, None where there is none.
    fn scalar(
        &self,
        place: usize,
        chain: &[String],
        name: &str,
        steps: &[Step],
    ) -> Result<String, String> {
        let mut from = String::new();
        let mut first = String::new();
        for depth in 1..=chain.len() {
            let step = (steps
                .iter()
                .find(|step| Some(&*step.chain) == chain.get(..depth)))
            .ok_or(NOT_READ)?;
            let table = step.table.as_deref().ok_or(
                "it reads a table or query over a path, which the database would compute for each row",
            )?;
            let mut on = String::new();
            for piece in &step.condition {
                match piece {
                    Piece::Text(text) => on.push_str(&self.plain(text)?),
                    Piece::Column { chain, name } if chain.is_empty() => {
                        let (_, column) = self.dimension(place, name).ok_or(NOT_READ)?;
                        on.push_str(&format!("{{CUBE}}.{}", quoted(column)));
                    }
                    Piece::Column { chain, name } => {
                        on.push_str(&format!(
                            "\"_p{}\".{}",
                            chain.len(),
                            self.plain(&quoted(name))?
                        ));
                    }
                    Piece::Filter { .. } | Piece::Aggregate { .. } => {
                        return Err(NOT_READ.to_owned());
                    }
                }
            }
            let table = format!("{} AS \"_p{depth}\"", self.plain(table)?);
            if depth == 1 {
                (from, first) = (table, on);
            } else {
                from.push_str(&format!(" LEFT JOIN {table} ON {on}"));
            }
        }
        let field = format!("\"_p{}\".{}", chain.len(), self.plain(&quoted(name))?);
        Ok(format!("(SELECT {field} FROM {from} WHERE {first})"))
    }

    fn members(&self, place: usize, model: &ModelFact, found: &mut [CubeModel]) {
        let ast = &self.context.ast;
        let (mut wanted, mut reads) = (Vec::new(), Vec::new());
        let mut omitted = Vec::new();
        for fact in &model.members {
            let item = ast.get(fact.item);
            if let Some(reason) = self
                .cubes
                .get(place)
                .and_then(|cube| (self.name)(cube.name, &item.name))
            {
                omitted.push((item.name.clone(), reason));
            } else if self.totals(fact, &mut HashSet::new()) {
                omitted.push((
                    item.name.clone(),
                    "Cube has no measure for total(...)".to_owned(),
                ));
            } else if !calculation::across(fact) {
                wanted.push(fact);
                let of = ReadOf::Member(item.name.clone());
                reads.push(self.read(model, of, &item.name_span));
            }
        }
        let keys = (found.get(place)).map_or_else(Vec::new, |cube| cube.keys.clone());
        let joined = found
            .iter()
            .any(|cube| cube.joins.iter().any(|join| join.target == place));
        let mut dimensions = Vec::new();
        let mut measures: Vec<(usize, Member)> = Vec::new();
        let mut computed = Vec::new();
        let sqls = read_models(self.context, &reads);
        for (at, (fact, sql)) in wanted.into_iter().zip(sqls).enumerate() {
            let name = &ast.get(fact.item).name;
            let made = sql.and_then(|mut sql| {
                if let Some(lineage) = sql.lineage.take()
                    && let Some(cube) = found.get_mut(place)
                {
                    cube.lineage.insert(name.clone(), lineage);
                }
                let kind = self.kind(&sql)?;
                if !fact.measure {
                    let mut dimension = self.computed(place, name, kind, &sql.value, &sql.steps)?;
                    let mut value = dimension.sql.ok_or(NOT_READ)?;
                    // Even a constant is NULL on the missing side of an optional path.
                    if joined {
                        let key = self.key_column(place, keys.first().ok_or(NOT_READ)?)?;
                        value = format!("CASE WHEN {key} IS NOT NULL THEN {value} END");
                    }
                    dimension.sql = Some(
                        found
                            .get(place)
                            .ok_or(NOT_READ)?
                            .display(value, Some(storage(&sql))),
                    );
                    return Ok(Some(dimension));
                }
                match sql.value.as_slice() {
                    [
                        Piece::Aggregate {
                            function,
                            distinct,
                            argument,
                        },
                    ] => self
                        .aggregate(
                            place,
                            name,
                            (function, *distinct, argument),
                            &sql.steps,
                            &keys,
                        )
                        .map(Some),
                    _ => {
                        computed.push((at, name.clone(), kind, sql));
                        Ok(None)
                    }
                }
            });
            match made {
                Ok(None) => {}
                Ok(Some(member)) if fact.measure => measures.push((at, member)),
                Ok(Some(member)) => dimensions.push(member),
                Err(reason) if fact.measure && reason == NOT_READ => {
                    omitted.push((name.clone(), NOT_COMPUTED.to_owned()));
                }
                Err(reason) => omitted.push((name.clone(), reason)),
            }
        }
        let mut names: HashSet<String> = (self.cubes.get(place).into_iter())
            .flat_map(|cube| cube.dimensions.iter().map(|(name, _)| (*name).to_owned()))
            .chain(
                model
                    .members
                    .iter()
                    .map(|fact| ast.get(fact.item).name.clone()),
            )
            .collect();
        for (at, name, kind, value) in computed {
            let ModelSql { value, steps, .. } = value;
            // As in a median, whose text gathers the rows by itself. It would gather a row that a
            // LEFT JOIN did not find, too.
            if (value.iter()).any(|piece| matches!(piece, Piece::Column { .. })) {
                let reason = NOT_COMPUTED;
                omitted.push((name, reason.to_owned()));
                continue;
            }
            let mut parts: Vec<Member> = Vec::new();
            let sql = self.sql(
                place,
                &value,
                &steps,
                &mut |function, distinct, argument| {
                    let own = format!("{name}_{}", function.to_lowercase());
                    let mut part =
                        self.aggregate(place, &own, (function, distinct, argument), &steps, &keys)?;
                    part.hidden = true;
                    let same = |known: &&Member| {
                        known.name != "constructor"
                            && (known.kind, &known.sql, &known.filter)
                                == (part.kind, &part.sql, &part.filter)
                    };
                    if let Some(known) = measures
                        .iter()
                        .map(|found| &found.1)
                        .chain(&parts)
                        .find(same)
                    {
                        return Ok(reference(&known.name));
                    }
                    let cube = self.cubes.get(place).ok_or(NOT_READ)?;
                    let available = ALIAS_BYTES.saturating_sub(cube.name.len() + 2);
                    let mut number = 1;
                    loop {
                        if part.name.len() > available {
                            part.name = format!("p{number}");
                            if part.name.len() > available {
                                return Err(
                                    "no private measure name fits the PostgreSQL alias".to_owned()
                                );
                            }
                        }
                        if !names.contains(&part.name)
                            && !parts.iter().any(|known| known.name == part.name)
                        {
                            break;
                        }
                        number += 1;
                        part.name = format!("{own}_{number}");
                    }
                    let read = reference(&part.name);
                    parts.push(part);
                    Ok(read)
                },
            );
            match sql {
                Ok(sql) => {
                    names.extend(parts.iter().map(|part| part.name.clone()));
                    measures.extend(parts.into_iter().map(|part| (at, part)));
                    measures.push((
                        at,
                        Member {
                            name,
                            kind,
                            sql: Some(sql),
                            filter: None,
                            hidden: false,
                        },
                    ));
                }
                Err(reason) => omitted.push((name, reason)),
            }
        }
        measures.sort_by_key(|found| found.0);
        if let Some(cube) = found.get_mut(place) {
            cube.dimensions = dimensions;
            cube.measures = measures.into_iter().map(|found| found.1).collect();
            for (name, reason) in omitted {
                omit(cube, &name, reason);
            }
        }
    }

    fn calculations(
        &self,
        place: usize,
        model: &ModelFact,
        found: &mut [CubeModel],
        paths: &Paths,
    ) {
        calculation::add(self, place, model, found, paths);
        let ast = &self.context.ast;
        if let Some(cube) = found.get_mut(place) {
            let items = &ast.get(model.node).items;
            let place = |name: &str| {
                items.iter().position(|item| match *item {
                    ModelItem::ModelPathDef(id) => ast.get(id).name == name,
                    ModelItem::ModelMemberDef(id) => ast.get(id).name == name,
                })
            };
            if let Some(omitted) = &mut cube.omitted {
                omitted.sort_by_key(|(name, _)| place(name));
            }
        }
    }

    /// A member can depend on a total in a module with different visible functions.
    fn totals(&self, fact: &MemberFact, seen: &mut HashSet<NodeId>) -> bool {
        fact.calls_total
            || fact.reads.iter().any(|read| {
                seen.insert(read.member.raw())
                    && self
                        .context
                        .models
                        .iter()
                        .flat_map(|model| &model.members)
                        .find(|other| other.item == read.member)
                        .is_some_and(|other| self.totals(other, seen))
            })
    }

    fn kind(&self, sql: &ModelSql) -> Result<&'static str, String> {
        let storage = storage(sql);
        (self.type_of)(storage)
            .ok_or_else(|| format!("export-cube does not qualify the storage {storage}"))
    }

    fn key_column(&self, place: usize, key: &str) -> Result<String, String> {
        let cube = self.cubes.get(place).ok_or(NOT_READ)?;
        let (_, column) = cube
            .dimensions
            .iter()
            .find(|own| own.0 == key)
            .ok_or(NOT_READ)?;
        Ok(format!("{{CUBE}}.{}", quoted(column)))
    }

    fn computed(
        &self,
        place: usize,
        name: &str,
        kind: &'static str,
        value: &[Piece],
        steps: &[Step],
    ) -> Result<Member, String> {
        let mut none = |_: &str, _: bool, _: &[Piece]| Err(NOT_READ.to_owned());
        let sql = self.sql(place, value, steps, &mut none)?;
        Ok(Member {
            name: name.to_owned(),
            kind,
            sql: Some(sql),
            filter: None,
            hidden: false,
        })
    }

    /// One aggregate as a measure of Cube's own type, which Cube computes over the distinct rows of
    /// the cube where a request repeats them.
    fn aggregate(
        &self,
        place: usize,
        name: &str,
        (function, distinct, argument): (&str, bool, &[Piece]),
        steps: &[Step],
        keys: &[String],
    ) -> Result<Member, String> {
        let key_column = |key: &String| self.key_column(place, key);
        let key = keys.first().map(key_column).transpose()?;
        let (argument, filter) = match argument {
            [
                Piece::Filter {
                    condition,
                    value,
                    otherwise: "NULL",
                },
            ] => {
                let test = self.computed(place, name, "boolean", condition, steps)?;
                (value.as_slice(), test.sql)
            }
            _ => (argument, None),
        };
        let mut member = self.computed(place, name, "count", argument, steps)?;
        member.kind = match (function, distinct) {
            ("COUNT", true) => "count_distinct",
            ("COUNT", false) => "count",
            ("SUM", false) => "sum",
            ("AVG", false) => "avg",
            ("MIN", _) => "min",
            ("MAX", _) => "max",
            _ => {
                return Err(format!(
                    "Cube has no measure for {function} of distinct values"
                ));
            }
        };
        // On a many-side grouping Cube can turn COUNT(x) into COUNT(DISTINCT x), and without
        // an x it does so in the SELECT list and not in the HAVING.
        // Count the whole key of each qualifying row. A composite key needs a
        // row value: concatenating (1, 12) and (11, 2) gives the same text.
        if member.kind == "count"
            && let Some(first) = &key
        {
            let row = if keys.len() == 1 {
                first.clone()
            } else {
                let fields = keys.iter().map(key_column).collect::<Result<Vec<_>, _>>()?;
                format!("ROW({})", fields.join(", "))
            };
            member.sql = if argument.is_empty() {
                Some(row)
            } else {
                let value = member.sql.ok_or(NOT_READ)?;
                Some(format!("CASE WHEN ({value}) IS NOT NULL THEN {row} END"))
            };
        } else if argument.is_empty() {
            member.sql = None;
        }
        if (member.kind == "count" && keys.len() > 1)
            || filter.is_some()
            || (!argument.is_empty()
                && !matches!(argument, [Piece::Column { chain, .. }] if chain.is_empty()))
        {
            // A row that a LEFT JOIN did not find has a value too, as `1` or `x is None`.
            member.filter = match (key, filter) {
                (Some(key), Some(test)) => Some(format!("{key} IS NOT NULL AND ({test})")),
                (Some(key), None) => Some(format!("{key} IS NOT NULL")),
                (None, test) => test,
            };
        }
        Ok(member)
    }

    // Cube resolves a dotted step as a property or a member before a cube.
    fn shadowed(&self, from: usize, cube: &CubeModel, name: &str) -> bool {
        name == "sql"
            || self
                .cubes
                .get(from)
                .is_some_and(|facts| facts.dimensions.iter().any(|field| field.0 == name))
            || cube
                .dimensions
                .iter()
                .chain(&cube.measures)
                .any(|member| member.name == name)
    }

    fn paths(&self, root: usize, found: &[CubeModel]) -> Paths {
        let mut placed = tree(root, found, None);
        let mut omitted = Vec::new();
        let mut ambiguous = HashSet::new();
        for (cube, (chain, way)) in &placed {
            for join in found.get(*cube).into_iter().flat_map(|cube| &cube.joins) {
                if join.target == root
                    || placed.get(&join.target).is_some_and(|(_, route)| {
                        route.strip_suffix(&[join.target]) == Some(way.as_slice())
                    })
                {
                    continue;
                }
                // A back edge also ends a simple path if its source can be reached
                // without the target. Find one witness, never enumerate all walks.
                let path = if way.contains(&join.target) {
                    let alternate = tree(root, found, Some(join.target));
                    let Some((alternate, _)) = alternate.get(cube) else {
                        continue;
                    };
                    dotted(alternate, &join.path)
                } else {
                    dotted(chain, &join.path)
                };
                ambiguous.insert(join.target);
                omitted.push((path, AMBIGUOUS.to_owned()));
            }
        }
        let mut excluded = HashSet::new();
        placed.retain(|target, (chain, way)| {
            if way.iter().any(|step| ambiguous.contains(step)) {
                excluded.insert(*target);
                omitted.push((chain.join("."), AMBIGUOUS.to_owned()));
                return false;
            }
            true
        });
        Paths {
            placed,
            omitted,
            ambiguous: excluded,
        }
    }

    /// The view of `model`: its cube and each cube that its paths reach, once. Cube would read both
    /// of two ways to one cube over the first of them, without a word.
    fn view(
        &self,
        root: usize,
        model: &ModelFact,
        found: &mut [CubeModel],
        paths: Paths,
    ) -> Option<View> {
        let declared = &self.context.ast.get(model.node).name;
        let name = format!("{declared}_view");
        if short(declared) {
            omit(found.get_mut(root)?, &name, SHORT.to_owned());
            return None;
        }
        if !snake_case(&name) {
            omit(
                found.get_mut(root)?,
                &name,
                "its name is not a lowercase snake-case name".to_owned(),
            );
            return None;
        }
        if self.context.models.iter().any(|other| {
            other.node != model.node
                && self.context.ast.get(other.node).name == *declared
                && self.cube(&other.relation).is_some()
        }) {
            omit(
                found.get_mut(root)?,
                &name,
                "another model has the same view name".to_owned(),
            );
            return None;
        }
        if self.cubes.iter().any(|cube| cube.name == name) {
            let reason = format!("the cube {name} has the name of its view");
            omit(found.get_mut(root)?, &name, reason);
            return None;
        }
        let start = self.cubes.get(root)?.name;
        if !cube_reference(start)
            || matches!(start, "cube" | "view" | "view_group" | "context" | "memo")
        {
            let reason = format!("Cube cannot start a view at {start}; rename the relation");
            omit(found.get_mut(root)?, &name, reason);
            return None;
        }
        let module = model.module.as_ref()?;
        if let Some(point) = forbidden(module) {
            omit(
                found.get_mut(root)?,
                &name,
                format!("its module path contains {point}, which export-cube does not write"),
            );
            return None;
        }
        let Paths {
            mut placed,
            mut omitted,
            ambiguous,
        } = paths;
        placed.retain(|_, (chain, way)| {
            for pair in way.windows(2) {
                if let [from, to] = *pair
                    && let (Some(cube), Some(target)) = (found.get(from), self.cubes.get(to))
                    && self.shadowed(from, cube, target.name)
                {
                    let name = target.name;
                    let reason = shadow_reason(name);
                    omitted.push((chain.join("."), reason));
                    return false;
                }
            }
            true
        });
        let mut cubes = Vec::new();
        let mut names: HashMap<String, usize> = HashMap::new();
        let mut kept = Vec::new();
        for (cube, (chain, _)) in &placed {
            let (facts, model) = (self.cubes.get(*cube)?, found.get(*cube)?);
            let mut excluded = Vec::new();
            let members = model
                .dimensions
                .iter()
                .chain(&model.measures)
                .filter(|member| {
                    if member.hidden {
                        excluded.push(member.name.clone());
                        return false;
                    }
                    if !chain.is_empty() && model.calculations.contains(&member.name) {
                        excluded.push(member.name.clone());
                        omitted.push((
                            dotted(chain, &member.name),
                            "read it in its own view to keep its path to the other measure"
                                .to_owned(),
                        ));
                        return false;
                    }
                    true
                });
            let prefix = chain.join("_");
            let shown = |name: &str| match prefix.as_str() {
                "" => name.to_owned(),
                prefix => format!("{prefix}_{name}"),
            };
            let fields = (facts.dimensions.iter()).map(|(name, _)| *name);
            let own: Vec<_> = (fields.chain(members.map(|member| member.name.as_str())))
                .map(|name| (name.to_owned(), shown(name)))
                .collect();
            for (_, name) in &own {
                *names.entry(name.clone()).or_default() += 1;
            }
            kept.push((own, excluded));
        }
        for ((chain, way), (own, mut excluded)) in placed.values().zip(kept) {
            let prefix = chain.join("_");
            if short(&prefix) {
                omitted.push((prefix, SHORT.to_owned()));
                continue;
            }
            let mut members = Vec::new();
            for (member, shown) in own {
                let reason = if member == "constructor" {
                    CONSTRUCTOR.to_owned()
                } else if shown.len() + name.len() + 2 > ALIAS_BYTES {
                    format!("the alias {name}__{shown} is longer than {ALIAS_BYTES} bytes")
                } else if !chain.is_empty() && names.get(&shown).is_some_and(|count| *count > 1) {
                    format!("another member of the view is {shown} too")
                } else {
                    members.push(member);
                    continue;
                };
                omitted.push((dotted(chain, &member), reason));
                excluded.push(member);
            }
            // Both compilers accept * with explicit exclusions. Never expose
            // a private aggregate, a calculation from another view or a rejected alias.
            if excluded.iter().any(|name| short(name)) {
                members.retain(|name| {
                    if short(name) {
                        omitted.push((dotted(chain, name), SHORT.to_owned()));
                        return false;
                    }
                    true
                });
            }
            if members.is_empty() {
                continue;
            }
            let members = if members.iter().any(|name| short(name)) {
                Includes::AllExcept(excluded)
            } else {
                Includes::Only(members)
            };
            let steps = way
                .iter()
                .filter_map(|cube| self.cubes.get(*cube))
                .map(|cube| cube.name);
            cubes.push(ViewCube {
                join_path: steps.collect::<Vec<_>>().join("."),
                prefix: (!chain.is_empty()).then_some(prefix),
                members,
            });
        }
        Some(View {
            name,
            module: module.as_str()?.to_owned(),
            model: declared.clone(),
            cubes,
            omitted,
            ambiguous,
        })
    }
}

// Bare cube names pass through JavaScript module syntax and Cube's context
// bindings. Dotted member names do not. Python keywords are already refused.
fn cube_reference(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "case",
        "catch",
        "const",
        "debugger",
        "default",
        "delete",
        "do",
        "enum",
        "export",
        "extends",
        "false",
        "function",
        "implements",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "package",
        "private",
        "protected",
        "public",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "typeof",
        "var",
        "void",
    ];
    !RESERVED.contains(&name) && !matches!(name, "groups" | "security_context" | "user_attributes")
}

// Cube 1.6.79 parses a string containing just a Python f-string prefix as null.
pub(super) fn short(name: &str) -> bool {
    matches!(name, "f" | "fr" | "rf")
}

const SHORT: &str = "Cube 1.6.79 cannot read this name as a string in a view";
const CONSTRUCTOR: &str = "Cube reserves constructor in member references";
const AMBIGUOUS: &str =
    "several paths lead to this relation; give the second role its own table with one path";
const NOT_COMPUTED: &str = "Cube has no measure that computes it";

fn shadow_reason(name: &str) -> String {
    format!("{name} names a Cube property or member on this path; rename that cube or member")
}

fn storage(sql: &ModelSql) -> &str {
    string(member(member(&sql.representation, "storage"), "kind"))
}

fn reference(name: &str) -> String {
    format!("{{CUBE.{name}}}")
}

fn dotted(chain: &[String], name: &str) -> String {
    [chain, &[name.to_owned()]].concat().join(".")
}

fn omit(cube: &mut CubeModel, name: &str, reason: String) {
    let reason = match forbidden(&PyStr::from(reason.as_str())).is_some() {
        true => NOT_READ.to_owned(),
        false => reason,
    };
    let omitted = cube.omitted.get_or_insert_with(Vec::new);
    omitted.push((name.to_owned(), reason));
}

pub(super) fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ambiguity_charges_the_exact_yaml_entry_including_a_short_name() {
        let entry = format!("          - name: 'rows.f'\n            reason: '{AMBIGUOUS}'\n");
        let mut remaining = entry.len();
        assert!(charge(&mut remaining, "rows", "f").is_ok());
        assert_eq!(remaining, 0);
        let mut remaining = entry.len() - 1;
        assert!(charge(&mut remaining, "rows", "f").is_err());
    }
}

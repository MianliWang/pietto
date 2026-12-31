//! Opt-in, offline suggestions from the verified physical statement. Estimates
//! may select a second rendering, never establish an equality or a key.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::_project::project_sql_emission_ast::{
    SQLJoinQuery, Scan, build_row_requirements, resource_limits,
};
use crate::_project::project_sql_emission_contract::{
    BoundField, BoundSource, get_member, read_contract, str_of,
};
use crate::_project::project_sql_emission_joins::{JoinBody, JoinInput};
use crate::_project::project_sql_emission_rendering::{
    WriterRequest, cut_relations, mysql_repeated_read, render_join_variant,
};
use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_ir::ir::model::OrderDirectionIR;
use pietto_sql::sql::null_order::{NullOrderDialect, null_order_sql};
use sha2::{Digest, Sha256};

const COLLATION: &str = "utf8mb4_0900_ai_ci";

/// The types whose order and equality a plain index has on both servers, but for those of a text.
const INDEXED: [&str; 3] = ["Int", "Decimal", "Date"];

#[derive(PartialEq, Eq)]
struct Column {
    namespace: String,
    relation: String,
    column: String,
}
impl Column {
    fn read(record: &Value) -> Option<Self> {
        let name = |key| {
            let text = str_of(get_member(record, key)?)?;
            (!text.is_empty() && text.chars().count() <= 64 && !text.contains('\0'))
                .then(|| text.to_owned())
        };
        Some(Self {
            namespace: name("namespace")?,
            relation: name("relation")?,
            column: name("column")?,
        })
    }

    fn document(&self) -> Value {
        object(vec![
            ("namespace", string(&self.namespace)),
            ("relation", string(&self.relation)),
            ("column", string(&self.column)),
        ])
    }
}

/// Every count fits a signed 64-bit integer. Products of two counts therefore
/// fit in u128, including snapshots too large for exact JSON floats.
struct Population {
    column: Column,
    rows: u128,
    non_null: u128,
    distinct: u128,
}

fn count(record: &Value, name: &str) -> Option<u128> {
    let Value::Int(n) = get_member(record, name)? else {
        return None;
    };
    let value = n.decimal_unlimited().parse::<u64>().ok()?;
    (value <= i64::MAX as u64).then_some(u128::from(value))
}

fn fields(record: &Value, n: usize) -> Option<()> {
    matches!(record, Value::Object(pairs) if pairs.len() == n).then_some(())
}

impl Population {
    fn read(record: &Value, selected: Option<u128>) -> Option<Self> {
        let rows = count(record, "rows")?;
        let kept = selected.unwrap_or(rows);
        let non_null = kept.checked_sub(count(record, "nulls")?)?;
        let distinct = count(record, "distinct")?;
        if kept > rows || distinct > non_null || (distinct == 0) != (non_null == 0) {
            return None;
        }
        Some(Self {
            column: Column::read(record)?,
            rows,
            non_null,
            distinct,
        })
    }
}

pub(in crate::_project) struct Statistics {
    statement: String,
    estimates: Estimates,
}

enum Estimates {
    Lookup(Box<LookupCounts>),
    Asof {
        earlier_rows: u128,
        joined_rows: u128,
        indexed: bool,
    },
}

struct LookupCounts {
    left: Population,
    selected: u128,
    right: Population,
    max_frequency: u128,
    indexed: bool,
}

impl Statistics {
    pub(in crate::_project) fn parse(raw: &PyStr) -> Option<Self> {
        let bytes = raw.as_str()?.as_bytes();
        if bytes.len() > 16 * 1024 {
            return None;
        }
        // The same duplicate-key (including escaped keys), Unicode, depth and
        // number checks as the contract reader. No paths, values or SQL.
        let (record, _) = read_contract(bytes).ok()?;
        if str_of(get_member(&record, "format")?)? != "pietto.statistics.v1" {
            return None;
        }
        let statement = str_of(get_member(&record, "statement_sha256")?)?;
        if statement.len() != 64
            || !statement
                .bytes()
                .all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f'))
        {
            return None;
        }
        let estimates = if let Some(page) = get_member(&record, "asof") {
            fields(&record, 3)?;
            fields(page, 3)?;
            let Value::Bool(indexed) = get_member(page, "indexed")? else {
                return None;
            };
            Estimates::Asof {
                earlier_rows: count(page, "earlier_rows")?,
                joined_rows: count(page, "joined_rows")?,
                indexed: *indexed,
            }
        } else {
            Estimates::Lookup(Box::new(LookupCounts::read(&record)?))
        };
        Some(Self {
            statement: statement.to_owned(),
            estimates,
        })
    }

    /// The ordinary page proof is independent of these estimates. If it holds,
    /// the full window is the same verified alternative used on a size retry.
    fn asof_choice(&self, base: &EmissionArtifactBase, digest: &str) -> Option<&'static str> {
        let Estimates::Asof {
            earlier_rows,
            joined_rows,
            indexed,
        } = &self.estimates
        else {
            return None;
        };
        // A chain of projections joins nothing, and it has no units to ask for.
        if matches!(base.ast, Query::SQLSelect(_)) {
            return None;
        }
        crate::_project::project_asof_joins::mysql_page(
            WriterRequest::Project(&base.request),
            statement_units(&base.arena, &base.ast),
        )?;
        // The minimum per key reads the entire joined input. Avoid that extra
        // scan in the measured small-input region (index-advice-v1.md).
        Some(if self.statement != digest {
            "snapshot_mismatch"
        } else if !*indexed
            && *joined_rows >= 1_000
            && (1..=1_000).contains(earlier_rows)
            && *earlier_rows <= *joined_rows / 10
        {
            "small_asof_input"
        } else {
            "asof_page"
        })
    }
}

impl LookupCounts {
    fn read(record: &Value) -> Option<Self> {
        fields(record, 5)?;
        if str_of(get_member(record, "collation")?)? != COLLATION {
            return None;
        }
        let left = get_member(record, "left")?;
        let right = get_member(record, "right")?;
        fields(left, 7)?;
        fields(right, 8)?;
        let selected = count(left, "selected")?;
        let max_frequency = count(right, "max_frequency")?;
        let Value::Bool(indexed) = get_member(right, "indexed")? else {
            return None;
        };
        let right = Population::read(right, None)?;
        // A largest bucket must cover at least the mean and leave one row
        // for each other nonempty bucket.
        if max_frequency * right.distinct < right.non_null
            || max_frequency > right.non_null
            || max_frequency + right.distinct > right.non_null + 1
        {
            return None;
        }
        Some(Self {
            left: Population::read(left, Some(selected))?,
            selected,
            right,
            max_frequency,
            indexed: *indexed,
        })
    }

    // One probe per distinct left key visits disjoint right buckets under
    // the common native collation. At most `shared` buckets match, each has
    // at most max_frequency rows and every other bucket retains at least
    // one row. All repeat probes could hit the largest bucket. This sum is
    // at most the v1 bound, even at the largest accepted counts.
    fn candidate_pairs(&self) -> u128 {
        let shared = self.left.distinct.min(self.right.distinct);
        let first =
            (shared * self.max_frequency).min(self.right.non_null - self.right.distinct + shared);
        first + (self.left.non_null - self.left.distinct) * self.max_frequency
    }

    fn cost(&self) -> (&'static str, u128) {
        // Keep the v1 report's simple upper bound. Only the plan choice
        // needs the tighter estimate from the distinct counts.
        let bound = self.left.non_null * self.max_frequency;
        // MySQL 8.4.13 measurements in index-advice-v1.md. Compare
        // candidates to the remaining budget without scaling a wide product.
        let budget = self.right.rows / 2;
        let probes = self.selected + 8 * self.left.non_null;
        let reason = if !self.indexed {
            "no_leading_index"
        } else if bound == 0 || self.right.rows < 5_000 {
            "small_or_empty"
        } else if probes >= budget
            || self.selected > self.right.distinct
            || self.left.rows > 2 * self.right.distinct
        {
            // With few right keys MySQL can choose to scan the right
            // index first. This also happens with few selected rows when
            // only the left join key is indexed. The snapshot says nothing
            // about access to the left filter, so check both populations.
            "broad_filter"
        } else if self.candidate_pairs() <= budget - probes {
            "selective_lookup"
        } else if self.left.distinct < self.left.non_null {
            "repeated_keys"
        } else {
            "many_candidates"
        };
        (reason, bound)
    }
}

fn source_key(input: &JoinInput, read: &rows::SQLStageReference) -> Option<Column> {
    let Producer::Source(source) = &input.producer else {
        return None;
    };
    let field = read.column.field.as_ref()?;
    if !Arc::ptr_eq(&input.symbol, read.scope.as_ref()?)
        || !source.fields.iter().any(|f| Arc::ptr_eq(f, field))
        || rows::declared_storage(field).as_deref() != Some("my_varchar")
        || rows::text_collation(&read.realization) != Some(COLLATION)
        || read.realization.domain.get("encoding").and_then(str_of) != Some("utf8mb4")
        || read.realization.domain.get("padding").and_then(str_of) != Some("NO PAD")
    {
        return None;
    }
    Some(Column {
        namespace: source.namespace.clone(),
        relation: source.name.clone(),
        column: field.column.clone(),
    })
}

struct Lookup<'a> {
    join: &'a Arc<JoinBody>,
    left: Column,
    right: Column,
    filtered: bool,
}

fn left_filter(ast: &Ast, join: &JoinBody, value: &RowValue, statistics: bool) -> bool {
    let RowValue::SQLOperation(op) = value else {
        return false;
    };
    let Producer::Source(source) = &join.inputs.0.producer else {
        return false;
    };
    let field = |v: &RowValue| {
        matches!(v, RowValue::SQLStageReference(read)
        if read.realization.tag == "Int"
            && read.column.field.as_ref()
                .is_some_and(|field| source.fields.iter().any(|f| Arc::ptr_eq(field, f))))
    };
    let literal = |v: &RowValue| {
        matches!(v, RowValue::SQLAnchor(a)
        if tag_of(ast, &a.original) == Some("Int"))
    };
    let comparison = |op: &rows::SQLOperation| {
        op.kind == "comparison"
            && matches!(
                op.original.operator(ast),
                Some("==" | "<=" | "<" | ">=" | ">")
            )
            && matches!(op.operands.as_slice(), [a, b]
                if field(a) && literal(b) || literal(a) && field(b))
    };
    // Keep advice-only documents and their size checks unchanged. With a
    // snapshot, count the population after the entire left predicate.
    if !statistics || op.kind == "comparison" {
        return comparison(op);
    }
    match (op.kind.as_str(), op.operands.as_slice()) {
        ("between", [read, low, high]) => field(read) && literal(low) && literal(high),
        ("logical", [RowValue::SQLOperation(a), RowValue::SQLOperation(b)]) => {
            op.original.operator(ast) == Some("and") && comparison(a) && comparison(b)
        }
        _ => false,
    }
}

fn lookup<'a>(
    base: &EmissionArtifactBase,
    units: &'a [Unit],
    statistics: bool,
) -> Option<Lookup<'a>> {
    if base.request.family != "mysql" || !matches!(&base.ast, Query::SQLJoinQuery(_)) {
        return None;
    }
    let [Unit::Join(join), rest @ ..] = units else {
        return None;
    };
    if join.kind() != AuthoredJoinKind::Inner
        || join.narrowed.is_some()
        || join.latest.is_some()
        || !join.equalities.is_empty()
        || join.membership.is_some()
    {
        return None;
    }
    let RowValue::SQLOperation(op) = join.predicate.as_ref()? else {
        return None;
    };
    if op.kind != "comparison"
        || op.original.operator(&base.arena) != Some("==")
        || !op.repeats.is_empty()
    {
        return None;
    }
    let [
        RowValue::SQLStageReference(a),
        RowValue::SQLStageReference(b),
    ] = op.operands.as_slice()
    else {
        return None;
    };
    let (left, right) = if Arc::ptr_eq(a.scope.as_ref()?, &join.inputs.0.symbol) {
        (a, b)
    } else {
        (b, a)
    };
    let left = source_key(&join.inputs.0, left)?;
    let right = source_key(&join.inputs.1, right)?;
    if left.namespace == right.namespace && left.relation == right.relation {
        return None;
    }
    let mut filtered = false;
    for item in rest {
        let Unit::Row(row) = item else { return None };
        if row.window.is_some() || !row.laterals.is_empty() || row.apart.is_some() {
            return None;
        }
        if let Some(test) = &row.predicate {
            if filtered
                || row.block.kind().value() != "where"
                || test.guard_copy
                || !left_filter(&base.arena, join, &test.value, statistics)
            {
                return None;
            }
            filtered = true;
        }
    }
    Some(Lookup {
        join,
        left,
        right,
        filtered,
    })
}

fn quote(column: &str, mysql: bool) -> String {
    let mark = if mysql { "`" } else { "\"" };
    format!("{mark}{}{mark}", column.replace(mark, &mark.repeat(2)))
}

/// Add the plain fields of a source that a condition, as a whole, compares with one value each.
fn compared_fields<'a>(
    base: &EmissionArtifactBase,
    source: &BoundSource,
    condition: &'a RowValue,
    found: &mut Vec<&'a Arc<BoundField>>,
) {
    let RowValue::SQLOperation(test) = condition else {
        return;
    };
    let (ast, family) = (&base.arena, base.request.family.as_str());
    match (test.original.operator(ast), test.operands.as_slice()) {
        (Some("and"), operands) => {
            for operand in operands {
                compared_fields(base, source, operand, found);
            }
        }
        // A value that reads no row is one for all rows.
        (
            Some("=="),
            [RowValue::SQLStageReference(read), known] | [known, RowValue::SQLStageReference(read)],
        ) if !rows::_reads_row(known) => {
            let operands = &test.operands;
            let at = usize::from(rows::_reads_row(&operands[1]));
            let value = &rows::realization_of(ast, known, family).tag;
            let tag = &read.realization.tag;
            let field = read.column.field.as_ref();
            found.extend(field.filter(|field| {
                // The equality of a text compares its bytes, and so does the index of a PostgreSQL
                // column. One of MySQL does under the binary collation alone. No index serves a
                // column that the SQL reads under a COLLATE or a CAST, as a YEAR beside a parameter.
                let plain = match rows::declared_storage(field).as_deref() {
                    Some("pg_text" | "pg_varchar") => {
                        !rows::operand_collates(ast, family, rows::TextUse::Equal, operands)[at]
                    }
                    Some("my_varchar") => !rows::own_collation(&read.realization),
                    _ => {
                        INDEXED.contains(&tag.as_str())
                            && (read.column.char_source().is_none()
                                || rows::whole_time(ast, test, at, false))
                    }
                };
                plain
                    // Both servers look a Decimal up by a whole number too.
                    && (tag == value || tag == "Decimal" && value == "Int")
                    && source.fields.iter().any(|own| Arc::ptr_eq(own, field))
                    && !found.iter().any(|known| Arc::ptr_eq(known, field))
            }));
        }
        _ => {}
    }
}

/// Match the emitted direction and placement of NULL, even after renaming.
/// The owning source must still be known by identity. A computed expression
/// with the same name as a source field does not qualify.
fn order_index(base: &EmissionArtifactBase, units: &[Unit]) -> Option<Value> {
    let [rows @ .., Unit::Result(body)] = units else {
        return None;
    };
    // The contract can name other sources. Follow the statement's scan and
    // match every key by field identity within that same physical source.
    let Unit::Row(first) = rows.first()? else {
        return None;
    };
    let Scan::Source(scan) = &first.scan else {
        return None;
    };
    let source = &scan.realization;
    if !body.r#final
        || body.distinct.is_some()
        || body.limit.is_none()
        || rows.iter().any(|row| {
            !matches!(row, Unit::Row(row)
            if row.aggregation.is_none() && row.window.is_none() && row.laterals.is_empty())
        })
    {
        return None;
    }
    let mysql = base.request.family == "mysql";
    let dialect = if mysql {
        NullOrderDialect::MySql
    } else {
        NullOrderDialect::PostgreSql
    };
    // An index holds the rows of one value in the order of its next columns.
    let mut single = Vec::new();
    for row in rows {
        if let Unit::Row(row) = row
            && let Some(test) = &row.predicate
        {
            compared_fields(base, source, &test.value, &mut single);
        }
    }
    let first = |field: &&Arc<BoundField>| string(format!("{} ASC", quote(&field.column, mysql)));
    let mut keys: Vec<_> = single.iter().map(first).collect();
    let mut seen = std::collections::HashSet::new();
    for item in &body.order.as_ref()?.items {
        let read = &item.read;
        let field = read.field.as_ref()?;
        let real = read.realization.as_deref()?;
        if !source.fields.iter().any(|f| Arc::ptr_eq(f, field))
            || !INDEXED.contains(&real.tag.as_str())
            || !seen.insert(&field.column)
        {
            return None;
        }
        if single.iter().any(|known| Arc::ptr_eq(known, field)) {
            continue;
        }
        let column = quote(&field.column, mysql);
        let direction = match item.direction.as_str() {
            "asc" => OrderDirectionIR::Asc,
            "desc" => OrderDirectionIR::Desc,
            _ => return None,
        };
        let nullable = !real.nullable_false() && !body.scan.body.tested_not_none(&base.arena, read);
        let nulls = null_order_sql(
            dialect,
            direction == OrderDirectionIR::Desc,
            item.nulls.is_first(),
            nullable,
        );
        if let Some(test) = nulls.test_direction() {
            keys.push(string(format!("({column} IS NULL) {}", test.value())));
        }
        keys.push(string(format!(
            "{column} {}{}",
            direction.value(),
            nulls.suffix()
        )));
    }
    if keys.is_empty() || keys.len() > if mysql { 16 } else { 32 } {
        return None;
    }
    Some(object(vec![
        ("kind", string("ordered_limit")),
        ("namespace", string(&source.namespace)),
        ("relation", string(&source.name)),
        ("keys", Value::Array(keys)),
        (
            "applies_when",
            string(
                "Fields that the filter compares with one value by == come first, then the ORDER BY. Check the full key order, directions and NULL placement against the plan for a small LIMIT.",
            ),
        ),
        (
            "counterexample",
            string(
                "Under any other filter a server can read most of this index to find a few rows and take longer than without it, even where the plan shows no sort. Where many rows pass an == filter, the keys without its field can be faster. A plain column index can miss the required NULL order.",
            ),
        ),
    ]))
}

impl Lookup<'_> {
    fn advice(&self) -> Value {
        object(vec![
            ("kind", string("text_lookup")),
            ("namespace", string(&self.right.namespace)),
            ("relation", string(&self.right.relation)),
            (
                "keys",
                Value::Array(vec![string(quote(&self.right.column, true))]),
            ),
            ("left", self.left.document()),
            ("right", self.right.document()),
            ("collation", string(COLLATION)),
            (
                "applies_when",
                string(
                    "The default SQL cannot look this index up. It helps only the form that --statistics selects for a selective left filter. Check a full leading key in the native collation. The exact binary comparison must remain.",
                ),
            ),
            (
                "counterexample",
                string(
                    "240 copies of 'a' against 400 of 'A' or 'á' yield 96000 folded candidates but zero exact pairs. A scan can win.",
                ),
            ),
        ])
    }

    fn decide(&self, digest: &str, stats: Option<&Statistics>) -> (&'static str, Option<u128>) {
        if !self.filtered {
            return ("no_left_filter", None);
        }
        let Some(stats) = stats else {
            return ("no_statistics", None);
        };
        let Estimates::Lookup(counts) = &stats.estimates else {
            return ("snapshot_mismatch", None);
        };
        if stats.statement != digest
            || counts.left.column != self.left
            || counts.right.column != self.right
        {
            return ("snapshot_mismatch", None);
        }
        let (reason, bound) = counts.cost();
        (reason, Some(bound))
    }

    fn alternative(
        &self,
        base: &EmissionArtifactBase,
        query: &Arc<SQLJoinQuery>,
        units: &[Unit],
        diagnostics: &[Arc<Diagnostic>],
    ) -> Arc<EmissionOutcome> {
        let rendered = match render_join_variant(&base.arena, query, Some(self.join)) {
            Ok(rendered) => rendered,
            Err(error) => return render_failure(diagnostics, &error),
        };
        if mysql_repeated_read(units, &rendered).is_some() {
            return blocked(
                diagnostics,
                one("PIE-B1008", "internal_artifact_correspondence"),
            );
        }
        let (original_requirements, generated_requirements) =
            build_row_requirements(&base.arena, &base.request, &base.ast);
        verified_outcome(
            &base.request,
            diagnostics,
            EmissionArtifactBase {
                arena: base.arena.clone(),
                request: base.request.clone(),
                ast: base.ast.clone(),
                rendered,
                original_requirements,
                generated_requirements,
                fixed_values: base.fixed_values.clone(),
                parameter_uses: base.parameter_uses.clone(),
                proven: Default::default(),
            },
        )
    }
}

/// Called only for an explicitly requested single project emission. No
/// estimates survive the call. Keep the ordinary serializer's final check
/// and byte limit, including the optional advice in the latter.
pub(in crate::_project) fn apply(
    baseline: &Arc<EmissionOutcome>,
    statistics: Option<&Statistics>,
    advice: bool,
) -> Arc<EmissionOutcome> {
    let Some(base) = baseline.artifact.as_ref().and_then(|item| item.base()) else {
        return baseline.clone();
    };
    if baseline.status != "VERIFIED" {
        return baseline.clone();
    }
    let digest: String = Sha256::digest(&base.rendered.sql)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    // The outer units alone cannot rule out a second read inside a WHERE or
    // a projected expression. The plan records those reads independently.
    let plan = base.request.plan().ok();
    let units = match base.ast {
        Query::SQLJoinQuery(_) | Query::SQLRowQuery(_)
            if plan
                .as_ref()
                .is_some_and(|p| p.expression_block_uses.is_empty()) =>
        {
            statement_units(&base.arena, &base.ast)
        }
        _ => &[],
    };
    let site = lookup(base, units, statistics.is_some());
    let (mut reason, bound) = match &site {
        _ if baseline.changed.get().is_some() || !plan.is_some_and(|p| p.parameters.is_empty()) => {
            ("unsupported_statement", None)
        }
        Some(site) => site.decide(&digest, statistics),
        None => (
            statistics
                .and_then(|stats| stats.asof_choice(base, &digest))
                .unwrap_or("unsupported_statement"),
            None,
        ),
    };
    let mut chosen = baseline.clone();
    let candidate = match (&site, &base.ast, reason) {
        (Some(site), Query::SQLJoinQuery(query), "selective_lookup") => {
            Some(site.alternative(base, query, units, &baseline.diagnostics))
        }
        (None, _, "small_asof_input") => Some(realize_project_sql(
            &base.arena,
            &Arc::new(PreparedEmission {
                early: false,
                ..(*base.request).clone()
            }),
        )),
        _ => None,
    };
    if let Some(candidate) = candidate {
        if candidate.status == "VERIFIED" {
            chosen = candidate;
        } else if !candidate.blockers.is_empty()
            && candidate.blockers.iter().all(|b| b.code == "PIE-B1007")
        {
            reason = "statement_limit";
        } else {
            return candidate;
        }
    }
    let written = if advice {
        let mut candidates = Vec::new();
        // The ORDER BY stays above a relation that the statement keeps apart, so no index serves it.
        let merged = |_: &Value| {
            cut_relations(&base.arena, WriterRequest::Project(&base.request), units).is_empty()
        };
        if let Some(order) = order_index(base, units).filter(merged) {
            reason = "ordered_limit";
            candidates.push(order);
        }
        if let Some(site) = site {
            candidates.push(site.advice());
        }
        loop {
            let original = Arc::ptr_eq(&chosen, baseline);
            let plan = if original {
                "baseline"
            } else if reason == "small_asof_input" {
                "asof_full_window"
            } else {
                "exact_with_lookup"
            };
            let report = object(vec![
                ("format", string("pietto.index-advice.v1")),
                ("statement_sha256", string(digest.as_str())),
                ("plan", string(plan)),
                ("reason", string(reason)),
                (
                    "candidate_pairs_upper_bound",
                    optional(bound, |n| Value::Int(n.into())),
                ),
                ("candidates", Value::Array(candidates.clone())),
            ]);
            let mut document = _public_document(&chosen);
            let Value::Object(ref mut fields) = document else {
                return blocked(
                    &baseline.diagnostics,
                    one("PIE-B1008", "internal_artifact_correspondence"),
                );
            };
            fields.push((Key::Str(PyStr::from("index_advice")), report));
            let data = canonical_bytes(&document);
            // Reserve the final newline. Retry at most once, preserving the
            // requested advice. The ordinary serializer checks the baseline too.
            if original
                || i64::try_from(data.len())
                    .is_ok_and(|n| n < resource_limits(&base.request).artifact_bytes)
            {
                break data.into();
            }
            chosen = baseline.clone();
            reason = "statement_limit";
        }
    } else {
        if Arc::ptr_eq(&chosen, baseline) {
            return chosen;
        }
        chosen.written.clone()
    };
    Arc::new(EmissionOutcome {
        status: chosen.status.clone(),
        diagnostics: chosen.diagnostics.clone(),
        artifact: chosen.artifact.clone(),
        blockers: chosen.blockers.clone(),
        cli_errors: chosen.cli_errors.clone(),
        family: baseline.family.clone(),
        written,
        changed: chosen.changed.clone(),
    })
}

//! Mirror of `pietto._project.project_guard_rendering` (`src/pietto/_project/project_guard_rendering.py`, 413 lines; Pietto 191f0eed).
//! Closed guarded statements linked from verified typed original fragments.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission_ast::Producer;
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinInput};
use pietto_emit::_project::project_sql_emission_rendering::{
    _Writer, _join_condition, RenderingEvent, Subject, spaced,
};
use pietto_emit::_project::project_sql_emission_rows::char_column;
use pietto_plan::_project::project_sql_emission_parameters::{NativeUse, PyValue};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::entry;
use pyvalue::PyInt;

use crate::_project::project_execution_binding_verification::{artifact_arguments, use_owner};
use crate::_project::project_guard_lowering::{
    original_fragments, original_hint, refined_guard_syntax, terminal_order,
};
use crate::_project::project_guard_program::{
    GuardControl, GuardParameterUse, GuardStatement, NativeGuardStatement, column_label,
    final_labels, producer_name, source_ref, unit_cte, value_error,
};
use crate::_project::project_guard_verification::{strict, verify_native_guard, verify_statement};
use crate::_project::project_refinement_rendering::{
    _parameters, ParameterLeaf, ParameterUse, UseOwnerValue, render, text_suffix,
};
use crate::py::ArtifactFields;

/// The namespace and qualifier roles of a source subject, which the guard drops.
const DROPPED_ROLES: [&str; 6] = [
    "namespace",
    "join_namespace",
    "set_namespace",
    "qualifier",
    "join_qualifier",
    "set_qualifier",
];
/// The relation roles of a source subject, which name its guard CTE.
const RELATION_ROLES: [&str; 3] = ["relation", "join_relation", "set_relation"];

/// `original_values[use.server_index - 1]`.
fn value_at(values: &[PyValue], r#use: &NativeUse) -> Result<PyValue, Raised> {
    usize::try_from(r#use.server_index - 1)
        .ok()
        .and_then(|i| values.get(i))
        .cloned()
        .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
}

/// The statement being written: `chunks`, `uses`, `assigned` and the nested writers.
struct Out {
    postgres: bool,
    limit: i64,
    chunks: Vec<u8>,
    uses: Vec<Arc<GuardParameterUse>>,
    assigned: Vec<(String, UseOwnerValue)>,
}
impl Out {
    fn emit(&mut self, data: &[u8]) -> Result<(), Raised> {
        self.chunks.extend_from_slice(data);
        if self.chunks.len() as i64 > self.limit {
            return Err(value_error("GUARD_RESOURCE_LIMIT"));
        }
        Ok(())
    }
    fn text(&mut self, text: &str) -> Result<(), Raised> {
        self.emit(text.as_bytes())
    }
    fn identifier(&mut self, name: &str) -> Result<(), Raised> {
        let quote = if self.postgres { "\"" } else { "`" };
        let doubled = quote.repeat(2);
        self.text(&format!("{quote}{}{quote}", name.replace(quote, &doubled)))
    }
    fn parameter(
        &mut self,
        domain: &str,
        owner: UseOwnerValue,
        value: PyValue,
        original: Option<Arc<NativeUse>>,
    ) -> Result<(), Raised> {
        let index = if self.postgres {
            match (self.assigned.iter()).position(|(d, o)| d == domain && *o == owner) {
                Some(index) => index,
                None => {
                    self.assigned.push((domain.to_owned(), owner.clone()));
                    self.assigned.len() - 1
                }
            }
        } else {
            self.uses.len()
        } as i64;
        self.uses.push(Arc::new(ParameterUse {
            domain: domain.to_owned(),
            owner,
            index: index + 1,
            value,
            original,
        }));
        self.text(&if self.postgres {
            format!("${}", index + 1)
        } else {
            "?".to_owned()
        })
    }
    fn controls(&mut self, control: &Arc<GuardControl>) -> Result<(), Raised> {
        if self.postgres {
            self.text("CAST(")?;
        }
        self.parameter(
            "guard",
            UseOwnerValue::Control(control.clone()),
            PyValue::Int(PyInt::from(control.value)),
            None,
        )?;
        if self.postgres {
            self.text(" AS BIGINT)")?;
        }
        Ok(())
    }
    fn cast_integer(&mut self, value: i64) -> Result<(), Raised> {
        let suffix = if self.postgres {
            " AS BIGINT)"
        } else {
            " AS SIGNED)"
        };
        self.text(&format!("CAST({value}{suffix}"))
    }
    fn column(&mut self, alias: &str, name: &str) -> Result<(), Raised> {
        self.identifier(alias)?;
        self.text(".")?;
        self.identifier(name)
    }
    fn names(&mut self, items: &[String]) -> Result<(), Raised> {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.text(", ")?;
            }
            self.identifier(item)?;
        }
        Ok(())
    }
    fn cte_open(&mut self, name: &str, columns: &[String]) -> Result<(), Raised> {
        self.identifier(name)?;
        self.text(" (")?;
        self.names(columns)?;
        self.text(if self.postgres {
            ") AS MATERIALIZED ("
        } else {
            ") AS ("
        })
    }
}

/// py: `_project/project_guard_rendering.py:22`
pub fn render_guard(statement: &Arc<GuardStatement>) -> Result<NativeGuardStatement, Raised> {
    entry(|| {
        verify_statement(statement)?;
        let p = &statement.program;
        let artifact = &p.preparation.artifact;
        let fields = artifact.fields();
        if statement.kind == "data" && statement.subjects.is_empty() {
            let arguments = artifact_arguments(artifact)?;
            let uses = (fields.parameter_uses().iter())
                .map(|u| {
                    Ok(Arc::new(ParameterUse {
                        domain: "original".to_owned(),
                        owner: UseOwnerValue::Original(use_owner(u)),
                        index: u.server_index,
                        value: value_at(&arguments, u)?,
                        original: Some(u.clone()),
                    }))
                })
                .collect::<Result<_, Raised>>()?;
            let native = NativeGuardStatement {
                statement: statement.clone(),
                sql: fields.rendered().sql.clone(),
                uses,
                arguments,
            };
            verify_native_guard(&native)?;
            return Ok(native);
        }
        if p.refinement.is_some() {
            let syntax = Arc::new(refined_guard_syntax(statement)?);
            let rendered = render(&syntax, artifact, &[], Some(statement), None)?;
            let native = NativeGuardStatement {
                statement: statement.clone(),
                sql: rendered.sql,
                uses: rendered.uses,
                arguments: rendered.arguments,
            };
            verify_native_guard(&native)?;
            return Ok(native);
        }
        let prefix = p.prefix.as_str();
        let postgres = fields.family() == "postgres";
        let limits = fields.limits();
        let sources = fields.sources();
        // The compiled renderer reads no project arena.
        let empty = Ast::default();
        let mut out = Out {
            postgres,
            limit: limits.sql_bytes,
            chunks: Vec::new(),
            uses: Vec::new(),
            assigned: Vec::new(),
        };
        let original_values = artifact_arguments(artifact)?;
        let parameter_events: Vec<&Arc<RenderingEvent>> = (fields.rendered().events.iter())
            .filter(|e| e.kind == "parameter")
            .collect();
        strict(parameter_events.len(), fields.parameter_uses().len())?;
        let original_uses: Vec<(*const RenderingEvent, &Arc<NativeUse>)> = (parameter_events
            .iter())
        .map(|e| Arc::as_ptr(e))
        .zip(fields.parameter_uses())
        .collect();
        let mut references: Vec<(Subject, String)> = Vec::new();
        for (i, source) in sources.iter().enumerate() {
            references.push((
                Subject::from(&source_ref(fields, source)?),
                format!("{prefix}s{i}"),
            ));
        }
        let relation = |out: &mut Out, item: &JoinInput| -> Result<(), Raised> {
            let name = match &item.producer {
                Producer::Source(producer) => {
                    let index = (sources.iter())
                        .position(|s| Arc::ptr_eq(s, producer))
                        .ok_or_else(|| Raised::new("StopIteration", ""))?;
                    format!("{prefix}s{index}")
                }
                producer => producer_name(producer)?,
            };
            out.identifier(&name)?;
            out.text(" AS ")?;
            out.identifier(&item.symbol.name)
        };
        let condition = |out: &mut Out, unit: &JoinBody| -> Result<(), Raised> {
            if unit.equalities.is_empty() && unit.predicate.is_none() {
                return out.text("TRUE");
            }
            let mut writer = match fields {
                ArtifactFields::Project(a) => _Writer::new(&a.arena, &a.request),
                ArtifactFields::Compiled(a) => _Writer::compiled(&empty, &a.request),
            };
            writer.read_text_sources();
            // Not `in_order`: no index of a table answers a test here, for every relation that the
            // statement reads is stored whole by its `MAX(1) OVER ()`.
            _join_condition(&mut writer, unit)?;
            let leaves = match &unit.predicate {
                Some(predicate) => _parameters(predicate)?,
                None => Vec::new(),
            };
            let mut pending = leaves.iter();
            for event in &writer.events {
                if event.kind != "parameter" {
                    out.emit(&writer.chunks[event.start as usize..event.end as usize])?;
                    continue;
                }
                let Some(leaf) = pending.next() else {
                    return Err(Raised::new("StopIteration", ""));
                };
                let (subject, r#use) = match leaf {
                    ParameterLeaf::Read(read) => {
                        (Subject::from(read.original.r#ref()), &read.r#use)
                    }
                    ParameterLeaf::Parameter(parameter) => {
                        (Subject::from(&parameter.site), &parameter.r#use)
                    }
                    ParameterLeaf::Now(_) => {
                        return Err(Raised::new(
                            "AttributeError",
                            "'SQLOperation' object has no attribute 'site'",
                        ));
                    }
                };
                if event.subject != subject {
                    return Err(value_error("GUARD_PARAMETER_SOURCE"));
                }
                out.parameter(
                    "original",
                    UseOwnerValue::Original(use_owner(r#use)),
                    value_at(&original_values, r#use)?,
                    Some(r#use.clone()),
                )?;
            }
            if pending.next().is_some() {
                return Err(value_error("GUARD_PARAMETER_DENOMINATOR"));
            }
            Ok(())
        };
        let (extra, ordering) = terminal_order(p)?;
        let public: Vec<String> = (0..p.output.columns.len())
            .map(|i| format!("{prefix}v{i}"))
            .collect();
        let order_names: Vec<String> = extra.iter().map(|x| x.0.clone()).collect();
        let mut all_data = public.clone();
        all_data.extend(order_names.iter().cloned());
        let (data_name, guard_name, wire_name) = (
            format!("{prefix}data"),
            format!("{prefix}guards"),
            format!("{prefix}wire"),
        );
        let channel = format!("{prefix}channel");
        let marker = format!("{prefix}materialization");
        let guards: Vec<String> = (0..statement.subjects.len())
            .map(|i| format!("{prefix}g{i}"))
            .collect();
        if (1 + guards.len() + all_data.len()) as i64 > limits.columns {
            return Err(value_error("GUARD_RESOURCE_LIMIT"));
        }
        out.text("WITH ")?;
        let mut comma = false;
        strict(sources.len(), p.source_reads.len())?;
        for (index, (source, reads)) in sources.iter().zip(&p.source_reads).enumerate() {
            if comma {
                out.text(", ")?;
            }
            comma = true;
            let mut columns = reads.clone();
            if !postgres || reads.is_empty() {
                columns.push(marker.clone());
            }
            out.cte_open(&format!("{prefix}s{index}"), &columns)?;
            out.text("SELECT ")?;
            for (j, name) in reads.iter().enumerate() {
                if j > 0 {
                    out.text(", ")?;
                }
                if char_column(source, name) {
                    out.text("CAST(")?;
                    out.column("s", name)?;
                    out.text(text_suffix(postgres))?;
                } else {
                    out.column("s", name)?;
                }
            }
            if !postgres || reads.is_empty() {
                if !reads.is_empty() {
                    out.text(", ")?;
                }
                out.text(if postgres { "1" } else { "MAX(1) OVER ()" })?;
                out.text(" AS ")?;
                out.identifier(&marker)?;
            }
            out.text(" FROM ")?;
            out.identifier(&source.namespace)?;
            out.text(".")?;
            out.identifier(&source.name)?;
            out.text(" AS ")?;
            out.identifier("s")?;
            out.text(")")?;
        }
        let units = p.output.units.len() as i64;
        for fragment in original_fragments(p)? {
            if comma {
                out.text(", ")?;
            }
            comma = true;
            let r#final = fragment.position == units - 1;
            let (name, mut columns) = if r#final {
                (data_name.clone(), all_data.clone())
            } else {
                unit_cte(&fields.ast(), fragment.position as usize, &fragment.unit)?
            };
            columns.extend(fragment.told.iter().cloned());
            let mut named = columns.clone();
            if !postgres {
                named.push(marker.clone());
            }
            out.cte_open(&name, &named)?;
            if !postgres {
                out.text("SELECT ")?;
                for (i, n) in columns.iter().enumerate() {
                    if i > 0 {
                        out.text(", ")?;
                    }
                    out.column("b", n)?;
                }
                out.text(", MAX(1) OVER () AS ")?;
                out.identifier(&marker)?;
                out.text(" FROM (")?;
            }
            let labels = if r#final {
                final_labels(&fragment.unit, &public)?
            } else {
                Vec::new()
            };
            let mut injected = false;
            for event in &fragment.events {
                if r#final
                    && !extra.is_empty()
                    && event.kind == "syntax"
                    && event.role == "from"
                    && !injected
                {
                    for (new_name, alias, read, _item) in &extra {
                        out.text(", ")?;
                        out.column(alias, read)?;
                        out.text(" AS ")?;
                        out.identifier(new_name)?;
                    }
                    injected = true;
                }
                let lookup = |names: &[(Subject, String)]| {
                    (names.iter())
                        .find(|(s, _)| *s == event.subject)
                        .map(|x| x.1.clone())
                };
                let role = event.role.as_str();
                if event.kind == "parameter" {
                    let (_, r#use) = (original_uses.iter())
                        .find(|(e, _)| std::ptr::eq(*e, Arc::as_ptr(event)))
                        .expect("every parameter event has its use");
                    out.parameter(
                        "original",
                        UseOwnerValue::Original(use_owner(r#use)),
                        value_at(&original_values, r#use)?,
                        Some((*r#use).clone()),
                    )?;
                } else if let Some(name) = lookup(&references)
                    && (DROPPED_ROLES.contains(&role) || RELATION_ROLES.contains(&role))
                {
                    if RELATION_ROLES.contains(&role) {
                        out.identifier(&name)?;
                    }
                } else if let Some(label) =
                    lookup(&labels).filter(|_| event.kind == "identifier" && role == "label")
                {
                    out.identifier(&label)?;
                } else {
                    out.emit(&fields.rendered().sql[event.start as usize..event.end as usize])?;
                }
            }
            if !postgres {
                out.text(") AS ")?;
                out.identifier("b")?;
            }
            out.text(")")?;
        }
        let close = if postgres {
            ")) THEN 1 ELSE 0 END AS BIGINT)"
        } else {
            ")) THEN 1 ELSE 0 END AS SIGNED)"
        };
        if statement.kind != "data" {
            out.text(", ")?;
            out.cte_open(&guard_name, &guards)?;
            out.text("SELECT ")?;
            for (i, subject) in statement.subjects.iter().enumerate() {
                if i > 0 {
                    out.text(", ")?;
                }
                out.text("CAST(CASE WHEN EXISTS (SELECT 1 FROM ")?;
                relation(&mut out, &subject.inputs.0)?;
                out.text(" WHERE EXISTS (SELECT 1 FROM ")?;
                relation(&mut out, &subject.inputs.1)?;
                out.text(" WHERE ")?;
                condition(&mut out, &subject.unit)?;
                out.text(" LIMIT ")?;
                out.controls(&statement.controls[0])?;
                out.text(" OFFSET ")?;
                out.controls(&statement.controls[1])?;
                out.text(close)?;
                out.text(" AS ")?;
                out.identifier(&guards[i])?;
            }
            out.text(")")?;
        }
        // The statement's own SELECT.
        let select = &format!("SELECT {}", original_hint(p)?);
        if statement.kind == "guard" {
            out.text(" ")?;
            out.text(select)?;
            out.names(&guards)?;
            out.text(" FROM ")?;
            out.identifier(&guard_name)?;
        } else if statement.kind == "combined" {
            out.text(", ")?;
            let mut wire = vec![channel.clone()];
            wire.extend(guards.iter().cloned());
            wire.extend(all_data.iter().cloned());
            out.cte_open(&wire_name, &wire)?;
            out.text("SELECT ")?;
            out.cast_integer(0)?;
            for name in &guards {
                out.text(", ")?;
                out.column("g", name)?;
            }
            for _ in &all_data {
                out.text(", NULL")?;
            }
            out.text(" FROM ")?;
            out.identifier(&guard_name)?;
            out.text(" AS ")?;
            out.identifier("g")?;
            out.text(" UNION ALL SELECT ")?;
            out.cast_integer(1)?;
            for name in &guards {
                out.text(", ")?;
                out.column("g", name)?;
            }
            for name in &all_data {
                out.text(", ")?;
                out.column("d", name)?;
            }
            out.text(" FROM ")?;
            out.identifier(&guard_name)?;
            out.text(" AS ")?;
            out.identifier("g")?;
            out.text(" CROSS JOIN ")?;
            out.identifier(&data_name)?;
            out.text(" AS ")?;
            out.identifier("d")?;
            out.text(" WHERE ")?;
            for (i, name) in guards.iter().enumerate() {
                if i > 0 {
                    out.text(" AND ")?;
                }
                out.column("g", name)?;
                out.text(" = 0")?;
            }
            out.text(") ")?;
            out.text(select)?;
            out.identifier(&channel)?;
            for name in &guards {
                out.text(", ")?;
                out.identifier(name)?;
            }
            for (name, original) in public.iter().zip(&p.output.columns) {
                out.text(", ")?;
                out.identifier(name)?;
                out.text(" AS ")?;
                out.identifier(column_label(original))?;
            }
            for name in &order_names {
                out.text(", ")?;
                out.identifier(name)?;
            }
            out.text(" FROM ")?;
            out.identifier(&wire_name)?;
            out.text(" ORDER BY ")?;
            out.identifier(&channel)?;
            out.text(" ASC")?;
            for (name, direction) in &ordering {
                out.text(", ")?;
                out.identifier(name)?;
                out.text(&format!(" {}", direction.to_uppercase()))?;
            }
        } else {
            out.text(" ")?;
            out.text(select)?;
            for (i, (name, original)) in public.iter().zip(&p.output.columns).enumerate() {
                if i > 0 {
                    out.text(", ")?;
                }
                out.identifier(name)?;
                out.text(" AS ")?;
                out.identifier(column_label(original))?;
            }
            out.text(" FROM ")?;
            out.identifier(&data_name)?;
            if !ordering.is_empty() {
                out.text(" ORDER BY ")?;
                for (i, (name, direction)) in ordering.iter().enumerate() {
                    if i > 0 {
                        out.text(", ")?;
                    }
                    out.identifier(name)?;
                    out.text(&format!(" {}", direction.to_uppercase()))?;
                }
            }
        }
        let arguments = if postgres {
            // `{u.index: u.value for u in uses}`: the last use of an index wins.
            (1..=out.assigned.len() as i64)
                .map(|i| {
                    (out.uses.iter().rev())
                        .find(|u| u.index == i)
                        .map(|u| u.value.clone())
                        .ok_or_else(|| Raised::new("KeyError", &i.to_string()))
                })
                .collect::<Result<Vec<_>, Raised>>()?
        } else {
            out.uses.iter().map(|u| u.value.clone()).collect()
        };
        let sql = if postgres {
            out.chunks
        } else {
            spaced(out.chunks)
        };
        if sql.len() as i64 > out.limit {
            return Err(value_error("GUARD_RESOURCE_LIMIT"));
        }
        let native = NativeGuardStatement {
            statement: statement.clone(),
            sql,
            uses: out.uses,
            arguments,
        };
        verify_native_guard(&native)?;
        Ok(native)
    })
}

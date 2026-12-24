//! Mirror of `pietto._project.project_guard_verification` (`src/pietto/_project/project_guard_verification.py`, 673 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_emit::_project::project_sql_emission_ast::{OrCompiled, Producer, Unit};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinInput};
use pietto_emit::_project::project_sql_emission_rendering::{RenderingEvent, Subject};
use pietto_emit::_project::project_sql_emission_rows::{PlanRef, char_column};
use pietto_emit::py::ResultColumnOrResultGroupColumn as R;
use pietto_plan::_project::project_sql_emission_parameters::{NativeUse, PyValue, same_value};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::entry;
use pietto_results::_project::project_result_output::{
    OutputUnit, source_read_columns, verify_output,
};
use pyvalue::PyInt;

use crate::_project::project_execution::results_raised;
use crate::_project::project_execution_binding_verification::{
    artifact_arguments, native_value, occurrence_value, use_owner, use_tag,
};
use crate::_project::project_guard_lowering::original_hint;
use crate::_project::project_guard_preparation::verify_preparation;
use crate::_project::project_guard_program::{
    GuardControl, GuardProgram, GuardStatement, NativeGuardStatement, boundary_units, column_label,
    final_labels, obligations_of, one, producer_name, pure_static_proofs, reserved_names,
    scope_name, source_ref, unit_cte,
};
use crate::_project::project_refinement_rendering::UseOwnerValue;
use crate::_project::project_refinement_verification::{_Bytes, Native};

/// py: `_project/project_guard_verification.py:34`
pub fn need(condition: bool, reason: &str) -> Result<(), Raised> {
    if condition {
        Ok(())
    } else {
        Err(Raised::new("ValueError", &format!("GUARD_{reason}")))
    }
}

/// `re.fullmatch(r"__pietto_guard_(?:[1-9][0-9]*_)?", prefix)`.
fn private_prefix(prefix: &str) -> bool {
    let Some(rest) = prefix.strip_prefix("__pietto_guard_") else {
        return false;
    };
    let Some(number) = rest.strip_suffix('_') else {
        return rest.is_empty();
    };
    number.starts_with(|c: char| ('1'..='9').contains(&c))
        && number.bytes().all(|b| b.is_ascii_digit())
}

/// `zip(a, b, strict=True)` past the shorter one.
pub(crate) fn strict(a: usize, b: usize) -> Result<(), Raised> {
    match a.cmp(&b) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Less => Err(Raised::new(
            "ValueError",
            "zip() argument 2 is longer than argument 1",
        )),
        std::cmp::Ordering::Greater => Err(Raised::new(
            "ValueError",
            "zip() argument 2 is shorter than argument 1",
        )),
    }
}

/// py: `_project/project_guard_verification.py:40`
pub fn verify_program(program: &GuardProgram) -> Result<(), Raised> {
    entry(|| {
        let p = &program.preparation;
        verify_preparation(p)?;
        let obligations = obligations_of(p);
        let output = &program.output;
        let held = p.artifact.held();
        verify_output(output, &held, &output.contract, output.binding.as_ref())
            .map_err(results_raised)?;
        let own = (output.guarded.as_ref())
            .is_some_and(|guarded| std::ptr::addr_eq(Arc::as_ptr(guarded), Arc::as_ptr(p)));
        need(own || obligations.is_empty(), "OUTPUT_PURPOSE")?;
        if let Some(refinement) = &program.refinement {
            crate::_project::project_refinement_verification::verify_refinement(refinement)?;
            need(
                refinement.original.same(&p.artifact) && Arc::ptr_eq(&refinement.output, output),
                "REFINEMENT_ROOT",
            )?;
        }
        let mut expected = Vec::new();
        for (i, obligation) in obligations.iter().enumerate() {
            let (joins, pairs) = (obligation.joins(), obligation.input_pairs());
            for (j, (reference, pair)) in joins.iter().zip(&pairs).enumerate() {
                let units = boundary_units(output, reference);
                need(units.len() == 1, "SUBJECT_BOUNDARY")?;
                let unit = units[0].clone();
                let inputs = [&unit.inputs.0, &unit.inputs.1];
                need(
                    pair.len() == 2
                        && inputs.iter().zip(pair).all(|(item, root)| {
                            let at = match &item.original {
                                OrCompiled::Project(input) => PlanRef::Project(input.r#ref.clone()),
                                OrCompiled::Compiled(input) => {
                                    PlanRef::Compiled(input.r#ref.clone())
                                }
                            };
                            at == *root
                        }),
                    "SUBJECT_INPUT_PAIRS",
                )?;
                expected.push((obligation, i, j, unit));
            }
            strict(joins.len(), pairs.len())?;
        }
        need(
            program.subjects.len() == expected.len(),
            "SUBJECT_DENOMINATOR",
        )?;
        for (subject, (obligation, i, j, unit)) in program.subjects.iter().zip(&expected) {
            need(
                subject.obligation.same(obligation)
                    && subject.request_position == *i as i64
                    && subject.boundary_position == *j as i64
                    && Arc::ptr_eq(&subject.unit, unit)
                    && Arc::ptr_eq(&subject.inputs.0, &unit.inputs.0)
                    && Arc::ptr_eq(&subject.inputs.1, &unit.inputs.1),
                "SUBJECT_IDENTITY",
            )?;
        }
        need(private_prefix(&program.prefix), "NAMESPACE")?;
        let names = reserved_names(p.artifact.fields(), output)?;
        need(
            !names.iter().any(|name| name.starts_with(&program.prefix)),
            "NAMESPACE_CAPTURE",
        )?;
        need(
            program.source_reads == source_read_columns(output).map_err(results_raised)?,
            "SOURCE_READ_CLOSURE",
        )
    })
}

/// py: `_project/project_guard_verification.py:113`
pub fn verify_statement(statement: &GuardStatement) -> Result<(), Raised> {
    entry(|| {
        let program = &statement.program;
        verify_program(program)?;
        need(
            ["guard", "combined", "data"].contains(&statement.kind.as_str()),
            "STATEMENT_KIND",
        )?;
        let mut positions = Vec::new();
        for subject in &statement.subjects {
            let matches: Vec<usize> = (program.subjects.iter().enumerate())
                .filter(|(_, s)| Arc::ptr_eq(s, subject))
                .map(|(i, _)| i)
                .collect();
            need(matches.len() == 1, "SELECTED_SUBJECTS")?;
            positions.extend(matches);
        }
        let required: Vec<usize> = (program.subjects.iter().enumerate())
            .filter(|(_, subject)| pure_static_proofs(program, subject).is_empty())
            .map(|(i, _)| i)
            .collect();
        need(positions == required, "SELECTED_SUBJECT_COVERAGE")?;
        need(
            !positions.is_empty() || statement.kind == "data",
            "EMPTY_GUARD_WORK",
        )?;
        need(statement.controls.len() == 2, "CONTROLS")?;
        for (control, name) in statement
            .controls
            .iter()
            .zip(["witness_limit", "second_match_offset"])
        {
            need(
                control.kind == name && control.value == 1,
                "SATURATION_CONTROL",
            )?;
        }
        Ok(())
    })
}

/// `_Read.parameter`, the guard subclass's override `_Bytes::parameter` dispatches to: PostgreSQL
/// placeholders are allocated per `(domain, owner)`, MySQL's are positional.
impl _Bytes<'_> {
    pub(crate) fn guard_parameter(
        &mut self,
        native: &NativeGuardStatement,
        domain: &str,
        owner: UseOwnerValue,
        index: i64,
        value: PyValue,
        original: Option<&Arc<NativeUse>>,
    ) -> Result<(), Raised> {
        let statement = &native.statement;
        let postgres = self.family == "postgres";
        let index = if postgres && statement.program.refinement.is_some() {
            if domain == "guard" {
                let positions: Vec<usize> = (statement.controls.iter().enumerate())
                    .filter(
                        |(_, c)| matches!(&owner, UseOwnerValue::Control(o) if Arc::ptr_eq(o, c)),
                    )
                    .map(|(i, _)| i)
                    .collect();
                self.base + one(&positions)? as i64 + 1
            } else {
                index
            }
        } else if postgres {
            let indexes: Vec<i64> = (self.allocated.iter().enumerate())
                .filter(|(_, (d, o))| d == domain && *o == owner)
                .map(|(i, _)| i as i64 + 1)
                .collect();
            if indexes.is_empty() {
                self.allocated.push((domain.to_owned(), owner.clone()));
                self.allocated.len() as i64
            } else {
                need(indexes.len() == 1, "PARAMETER_IDENTITY")?;
                indexes[0]
            }
        } else {
            self.uses.len() as i64 + 1
        };
        self.take(&if postgres {
            format!("${index}")
        } else {
            "?".to_owned()
        })?;
        need(self.uses.len() < native.uses.len(), "PARAMETER_DENOMINATOR")?;
        let actual = &native.uses[self.uses.len()];
        let same_original = match (&actual.original, original) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        need(
            actual.domain == domain
                && actual.owner == owner
                && actual.index == index
                && same_original
                && same_value(&actual.value, &value)?,
            "PARAMETER_CORRESPONDENCE",
        )?;
        self.uses.push((domain.to_owned(), owner, index, value));
        Ok(())
    }
}

/// py: `_project/project_guard_verification.py:158`
/// Consume one closed native grammar; original scalar parsing is upstream-owned.
pub struct _Read<'a> {
    pub bytes: _Bytes<'a>,
    pub statement: &'a GuardStatement,
    pub program: &'a GuardProgram,
}
impl<'a> _Read<'a> {
    /// py: line 161
    pub fn new(native: &'a NativeGuardStatement) -> Result<Self, Raised> {
        let statement = &*native.statement;
        let program = &*statement.program;
        Ok(Self {
            bytes: _Bytes::of(
                Native::Guard(native),
                &program.preparation.artifact,
                &[],
                None,
            )?,
            statement,
            program,
        })
    }
    fn postgres(&self) -> bool {
        self.bytes.family == "postgres"
    }
    /// The statement's own SELECT over fragments of the original, whose hint it takes.
    fn statement_select(&mut self) -> Result<(), Raised> {
        self.take("SELECT ")?;
        self.take(original_hint(self.program)?)
    }
    fn take(&mut self, text: &str) -> Result<(), Raised> {
        self.bytes.take(text)
    }
    fn identifier(&mut self, name: &str) -> Result<(), Raised> {
        self.bytes.identifier(name)
    }
    /// py: line 203
    pub fn control(&mut self, control: &Arc<GuardControl>) -> Result<(), Raised> {
        if self.postgres() {
            self.take("CAST(")?;
        }
        self.bytes.parameter(
            "guard",
            UseOwnerValue::Control(control.clone()),
            0,
            PyValue::Int(PyInt::from(control.value)),
            None,
        )?;
        if self.postgres() {
            self.take(" AS BIGINT)")?;
        }
        Ok(())
    }
    /// py: line 210
    pub fn column(&mut self, alias: &str, name: &str) -> Result<(), Raised> {
        self.identifier(alias)?;
        self.take(".")?;
        self.identifier(name)
    }
    /// py: line 215
    pub fn names(&mut self, values: &[String]) -> Result<(), Raised> {
        self.bytes.list_identifiers(values, ", ")
    }
    /// py: line 218
    pub fn cte(&mut self, name: &str, fields: &[String]) -> Result<(), Raised> {
        self.identifier(name)?;
        self.take(" (")?;
        self.names(fields)?;
        self.take(if self.postgres() {
            ") AS MATERIALIZED ("
        } else {
            ") AS ("
        })
    }
    /// py: line 224
    pub fn integer(&mut self, n: i64) -> Result<(), Raised> {
        let suffix = if self.postgres() {
            " AS BIGINT)"
        } else {
            " AS SIGNED)"
        };
        self.take(&format!("CAST({n}{suffix}"))
    }
    /// py: line 231
    pub fn relation(&mut self, item: &JoinInput) -> Result<(), Raised> {
        let name = match &item.producer {
            Producer::Source(producer) => {
                let sources = self.program.preparation.artifact.fields().sources();
                let positions: Vec<usize> = (sources.iter().enumerate())
                    .filter(|(_, s)| Arc::ptr_eq(s, producer))
                    .map(|(i, _)| i)
                    .collect();
                format!("{}s{}", self.program.prefix, one(&positions)?)
            }
            producer => producer_name(producer)?,
        };
        self.identifier(&name)?;
        self.take(" AS ")?;
        self.identifier(&item.symbol.name)
    }
    /// py: line 244
    pub fn r#match(&mut self, unit: &JoinBody) -> Result<(), Raised> {
        let mut count = 0;
        for equality in &unit.equalities {
            if count > 0 {
                self.take(" AND ")?;
            }
            self.take("(")?;
            self.column(&scope_name(&equality.left_scope)?, &equality.left.name)?;
            self.take(" = ")?;
            self.column(&scope_name(&equality.right_scope)?, &equality.right.name)?;
            self.take(")")?;
            count += 1;
        }
        if let Some(predicate) = &unit.predicate {
            if count > 0 {
                self.take(" AND ")?;
            }
            self.bytes.row_scalar(predicate, "")?;
            count += 1;
        }
        if count == 0 {
            need(
                matches!(&unit.join, OrCompiled::Project(join) if join.kind == AuthoredJoinKind::Cross),
                "MATCH_PREDICATE",
            )?;
            self.take("TRUE")?;
        }
        Ok(())
    }
    /// py: line 264
    /// Read upstream-verified CTEs, then reconstruct exact guard boundaries.
    pub fn refined(&mut self) -> Result<(), Raised> {
        use crate::_project::project_guard_lowering::refined_names;
        use crate::_project::project_refinement_rendering::{Arg, Expr, conjunction, r#ref};
        let (p, statement) = (self.program, self.statement);
        need(statement.kind == "guard", "REFINED_STATEMENT")?;
        let q = (p.refinement.as_ref()).ok_or_else(|| {
            Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'statement'",
            )
        })?;
        if !q.statement.ctes.is_empty() {
            self.take(if q.statement.recursive {
                "WITH RECURSIVE "
            } else {
                "WITH "
            })?;
            for (i, cte) in q.statement.ctes.iter().enumerate() {
                if i > 0 {
                    self.take(", ")?;
                }
                self.identifier(&cte.name)?;
                self.take(" (")?;
                self.names(&cte.columns)?;
                self.take(") AS (")?;
                self.bytes.query(&cte.query)?;
                self.take(")")?;
            }
            self.take(" ")?;
        }
        let relation = |read: &mut Self, item: &JoinInput| -> Result<(), Raised> {
            let (source, names) = refined_names(q, item);
            need(
                names.len() == 1,
                if source {
                    "REFINED_SOURCE"
                } else {
                    "REFINED_PRODUCER"
                },
            )?;
            read.identifier(&names[0])?;
            read.take(" AS ")?;
            read.identifier(&item.symbol.name)
        };
        let one = format!("{}one", p.prefix);
        self.bytes.statement_select()?;
        for (i, subject) in statement.subjects.iter().enumerate() {
            if i > 0 {
                self.take(", ")?;
            }
            self.take("CAST(CASE WHEN EXISTS (SELECT 1 AS ")?;
            self.identifier(&one)?;
            self.take(" FROM ")?;
            relation(self, &subject.inputs.0)?;
            self.take(" WHERE EXISTS (SELECT 1 AS ")?;
            self.identifier(&one)?;
            self.take(" FROM ")?;
            relation(self, &subject.inputs.1)?;
            self.take(" WHERE ")?;
            let unit = &subject.unit;
            let mut predicates = Vec::new();
            for e in &unit.equalities {
                predicates.push(Expr::new(
                    "=",
                    vec![
                        Arg::Expr(r#ref(&scope_name(&e.left_scope)?, &e.left.name)),
                        Arg::Expr(r#ref(&scope_name(&e.right_scope)?, &e.right.name)),
                    ],
                ));
            }
            if let Some(predicate) = &unit.predicate {
                predicates.push(Expr::new(
                    "original_scalar",
                    vec![Arg::Value(predicate.clone()), Arg::Str(String::new())],
                ));
            }
            self.bytes.condition(Some(&conjunction(predicates)))?;
            let control = |i: usize| {
                (statement.controls.get(i).cloned())
                    .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
            };
            self.take(" LIMIT ")?;
            self.control(&control(0)?)?;
            self.take(" OFFSET ")?;
            self.control(&control(1)?)?;
            self.take(if self.postgres() {
                ")) THEN 1 ELSE 0 END AS BIGINT)"
            } else {
                ")) THEN 1 ELSE 0 END AS SIGNED)"
            })?;
            self.take(" AS ")?;
            self.identifier(&format!("{}g{i}", p.prefix))?;
        }
        self.finish()
    }
    /// py: line 339
    pub fn run(&mut self) -> Result<(), Raised> {
        if self.program.refinement.is_some() {
            return self.refined();
        }
        let (p, statement) = (self.program, self.statement);
        let fields = p.preparation.artifact.fields();
        let prefix = p.prefix.as_str();
        let original = fields.rendered();
        let units = &p.output.units;
        let (mut extra, mut ordering) = (Vec::new(), Vec::new());
        if let Some(OutputUnit::Unit(Unit::Result(terminal))) = units.last()
            && let Some(order) = &terminal.order
        {
            for (i, item) in order.items.iter().enumerate() {
                let name = if terminal.distinct.is_none() {
                    let name = format!("{prefix}o{i}");
                    extra.push((
                        name.clone(),
                        terminal.scan.symbol.name.clone(),
                        item.read.name.clone(),
                    ));
                    name
                } else {
                    let positions: Vec<usize> = (terminal.columns.iter().enumerate())
                        .filter(|(_, c)| {
                            let read = match c {
                                R::ResultColumn(c) => &c.read,
                                R::ResultGroupColumn(c) => &c.read,
                            };
                            read.terminal == item.read.terminal && read.name == item.read.name
                        })
                        .map(|(j, _)| j)
                        .collect();
                    need(positions.len() == 1, "DISTINCT_ORDER")?;
                    format!("{prefix}v{}", positions[0])
                };
                ordering.push((name, item.direction.clone()));
            }
        }
        let public: Vec<String> = (0..p.output.columns.len())
            .map(|i| format!("{prefix}v{i}"))
            .collect();
        let mut data_fields = public.clone();
        data_fields.extend(extra.iter().map(|x| x.0.clone()));
        let guards: Vec<String> = (0..statement.subjects.len())
            .map(|i| format!("{prefix}g{i}"))
            .collect();
        let channel = format!("{prefix}channel");
        let marker = format!("{prefix}materialization");
        let mysql = !self.postgres();
        self.take("WITH ")?;
        let mut source_names: Vec<(Subject, String)> = Vec::new();
        strict(fields.sources().len(), p.source_reads.len())?;
        for (i, (source, reads)) in fields.sources().iter().zip(&p.source_reads).enumerate() {
            let name = format!("{prefix}s{i}");
            source_names.push((Subject::from(&source_ref(fields, source)?), name.clone()));
            if i > 0 {
                self.take(", ")?;
            }
            let mut columns = reads.clone();
            if mysql || reads.is_empty() {
                columns.push(marker.clone());
            }
            self.cte(&name, &columns)?;
            self.take("SELECT ")?;
            for (j, field) in reads.iter().enumerate() {
                if j > 0 {
                    self.take(", ")?;
                }
                let char = char_column(source, field);
                if char {
                    self.take("CAST(")?;
                }
                self.column("s", field)?;
                if char {
                    self.take(if mysql {
                        " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                    } else {
                        " AS pg_catalog.text)"
                    })?;
                }
            }
            if mysql || reads.is_empty() {
                if !reads.is_empty() {
                    self.take(", ")?;
                }
                self.take(if mysql { "MAX(1) OVER ()" } else { "1" })?;
                self.take(" AS ")?;
                self.identifier(&marker)?;
            }
            self.take(" FROM ")?;
            self.identifier(&source.namespace)?;
            self.take(".")?;
            self.identifier(&source.name)?;
            self.take(" AS ")?;
            self.identifier("s")?;
            self.take(")")?;
        }
        let role = |name: &str| -> Vec<&Arc<RenderingEvent>> {
            original.events.iter().filter(|e| e.role == name).collect()
        };
        let (opens, closes) = (role("cte_body_open"), role("cte_body_close"));
        need(
            opens.len() == closes.len() && closes.len() + 1 == units.len(),
            "ORIGINAL_UNIT_DENOMINATOR",
        )?;
        let mut ranges: Vec<(i64, i64)> = (opens.iter().zip(&closes))
            .map(|(a, b)| (a.end, b.start))
            .collect();
        let r#final = role("with_body");
        need(
            r#final.len() == usize::from(units.len() > 1),
            "ORIGINAL_FINAL_RANGE",
        )?;
        ranges.push((
            r#final.first().map_or(0, |e| e.end),
            original.sql.len() as i64,
        ));
        let mut parameters = fields.parameter_uses().iter();
        let mut by_event: Vec<(*const RenderingEvent, &Arc<NativeUse>)> = Vec::new();
        for event in &original.events {
            if event.kind == "parameter" {
                let Some(r#use) = parameters.next() else {
                    return Err(Raised::new("StopIteration", ""));
                };
                by_event.push((Arc::as_ptr(event), r#use));
            }
        }
        need(parameters.next().is_none(), "ORIGINAL_PARAMETERS")?;
        let artifact = &p.preparation.artifact;
        for (position, (unit, (start, end))) in units.iter().zip(ranges).enumerate() {
            self.take(", ")?;
            let last = position == units.len() - 1;
            let (name, mut fields) = if last {
                (format!("{prefix}data"), data_fields.clone())
            } else {
                unit_cte(&fields.ast(), position, unit)?
            };
            // The columns for guards stand right before the text that opens the CTE's body, each
            // after its separator.
            let open = original.events.iter().position(|event| event.end == start);
            let before = open
                .filter(|_| !last)
                .map_or(&[][..], |open| &original.events[..open]);
            let columns = before.rchunks(2).map_while(|pair| match pair {
                [comma, column] if comma.role == "kept_item" => Some(column),
                _ => None,
            });
            let columns = columns.map(|column| {
                let name = original
                    .sql
                    .get(column.start as usize + 1..column.end as usize - 1);
                String::from_utf8_lossy(name.unwrap_or_default()).into_owned()
            });
            let from = fields.len();
            fields.extend(columns);
            fields[from..].reverse();
            let mut columns = fields.clone();
            if mysql {
                columns.push(marker.clone());
            }
            self.cte(&name, &columns)?;
            if mysql {
                self.take("SELECT ")?;
                for (i, field) in fields.iter().enumerate() {
                    if i > 0 {
                        self.take(", ")?;
                    }
                    self.column("b", field)?;
                }
                self.take(", MAX(1) OVER () AS ")?;
                self.identifier(&marker)?;
                self.take(" FROM (")?;
            }
            let labels = if last {
                final_labels(unit, &public)?
            } else {
                Vec::new()
            };
            let mut added = false;
            for event in &original.events {
                if event.start < start
                    || event.end > end
                    || matches!(event.role.as_str(), "value_space" | "statement_hint")
                {
                    continue;
                }
                if last
                    && !extra.is_empty()
                    && event.kind == "syntax"
                    && event.role == "from"
                    && !added
                {
                    for (label, alias, column) in &extra {
                        self.take(", ")?;
                        self.column(alias, column)?;
                        self.take(" AS ")?;
                        self.identifier(label)?;
                    }
                    added = true;
                }
                let named = |names: &[(Subject, String)]| {
                    names
                        .iter()
                        .find(|(s, _)| *s == event.subject)
                        .map(|x| x.1.clone())
                };
                if event.kind == "parameter" {
                    let (_, r#use) = by_event
                        .iter()
                        .find(|(e, _)| std::ptr::eq(*e, Arc::as_ptr(event)))
                        .expect("every parameter event is mapped");
                    let value = native_value(
                        use_tag(r#use),
                        &occurrence_value(artifact, r#use)?,
                        self.bytes.family,
                    )?;
                    self.bytes.parameter(
                        "original",
                        UseOwnerValue::Original(use_owner(r#use)),
                        0,
                        value,
                        Some(r#use),
                    )?;
                } else if let Some(name) = named(&source_names)
                    && SOURCE_ROLES.contains(&event.role.as_str())
                {
                    if RELATION_ROLES.contains(&event.role.as_str()) {
                        self.identifier(&name)?;
                    }
                } else if let Some(label) =
                    named(&labels).filter(|_| event.kind == "identifier" && event.role == "label")
                {
                    self.identifier(&label)?;
                } else {
                    let text = original_text(&original.sql, event)?;
                    self.take(&text)?;
                }
            }
            if mysql {
                self.take(") AS ")?;
                self.identifier("b")?;
            }
            self.take(")")?;
        }
        if statement.kind != "data" {
            self.take(", ")?;
            self.cte(&format!("{prefix}guards"), &guards)?;
            self.take("SELECT ")?;
            for (i, subject) in statement.subjects.iter().enumerate() {
                if i > 0 {
                    self.take(", ")?;
                }
                self.take("CAST(CASE WHEN EXISTS (SELECT 1 FROM ")?;
                self.relation(&subject.inputs.0)?;
                self.take(" WHERE EXISTS (SELECT 1 FROM ")?;
                self.relation(&subject.inputs.1)?;
                self.take(" WHERE ")?;
                self.r#match(&subject.unit)?;
                self.take(" LIMIT ")?;
                self.control(&statement.controls[0])?;
                self.take(" OFFSET ")?;
                self.control(&statement.controls[1])?;
                self.take(if self.postgres() {
                    ")) THEN 1 ELSE 0 END AS BIGINT)"
                } else {
                    ")) THEN 1 ELSE 0 END AS SIGNED)"
                })?;
                self.take(" AS ")?;
                self.identifier(&guards[i])?;
            }
            self.take(")")?;
        }
        if statement.kind == "guard" {
            self.take(" ")?;
            self.statement_select()?;
            self.names(&guards)?;
            self.take(" FROM ")?;
            self.identifier(&format!("{prefix}guards"))?;
        } else if statement.kind == "combined" {
            self.take(", ")?;
            let mut wire = vec![channel.clone()];
            wire.extend(guards.iter().cloned());
            wire.extend(data_fields.iter().cloned());
            self.cte(&format!("{prefix}wire"), &wire)?;
            self.take("SELECT ")?;
            self.integer(0)?;
            for name in &guards {
                self.take(", ")?;
                self.column("g", name)?;
            }
            for _ in &data_fields {
                self.take(", NULL")?;
            }
            self.take(" FROM ")?;
            self.identifier(&format!("{prefix}guards"))?;
            self.take(" AS ")?;
            self.identifier("g")?;
            self.take(" UNION ALL SELECT ")?;
            self.integer(1)?;
            for name in &guards {
                self.take(", ")?;
                self.column("g", name)?;
            }
            for name in &data_fields {
                self.take(", ")?;
                self.column("d", name)?;
            }
            self.take(" FROM ")?;
            self.identifier(&format!("{prefix}guards"))?;
            self.take(" AS ")?;
            self.identifier("g")?;
            self.take(" CROSS JOIN ")?;
            self.identifier(&format!("{prefix}data"))?;
            self.take(" AS ")?;
            self.identifier("d")?;
            self.take(" WHERE ")?;
            for (i, name) in guards.iter().enumerate() {
                if i > 0 {
                    self.take(" AND ")?;
                }
                self.column("g", name)?;
                self.take(" = 0")?;
            }
            self.take(") ")?;
            self.statement_select()?;
            self.identifier(&channel)?;
            for name in &guards {
                self.take(", ")?;
                self.identifier(name)?;
            }
            for (name, column) in public.iter().zip(&p.output.columns) {
                self.take(", ")?;
                self.identifier(name)?;
                self.take(" AS ")?;
                self.identifier(column_label(column))?;
            }
            for (name, _, _) in &extra {
                self.take(", ")?;
                self.identifier(name)?;
            }
            self.take(" FROM ")?;
            self.identifier(&format!("{prefix}wire"))?;
            self.take(" ORDER BY ")?;
            self.identifier(&channel)?;
            self.take(" ASC")?;
            for (name, direction) in &ordering {
                self.take(", ")?;
                self.identifier(name)?;
                self.take(&format!(" {}", direction.to_uppercase()))?;
            }
        } else {
            self.take(" ")?;
            self.statement_select()?;
            for (i, (name, column)) in public.iter().zip(&p.output.columns).enumerate() {
                if i > 0 {
                    self.take(", ")?;
                }
                self.identifier(name)?;
                self.take(" AS ")?;
                self.identifier(column_label(column))?;
            }
            self.take(" FROM ")?;
            self.identifier(&format!("{prefix}data"))?;
            if !ordering.is_empty() {
                self.take(" ORDER BY ")?;
                for (i, (name, direction)) in ordering.iter().enumerate() {
                    if i > 0 {
                        self.take(", ")?;
                    }
                    self.identifier(name)?;
                    self.take(&format!(" {}", direction.to_uppercase()))?;
                }
            }
        }
        self.finish()
    }
    /// py: line 604
    pub fn finish(&mut self) -> Result<(), Raised> {
        let Native::Guard(native) = self.bytes.native else {
            unreachable!("_Read reads a guard native")
        };
        need(
            self.bytes.position == self.bytes.text.len()
                && self.bytes.uses.len() == native.uses.len(),
            "NATIVE_COVERAGE",
        )?;
        crate::_project::project_refinement_verification::_need(
            !self.bytes.misspaced && self.bytes.well_hinted(),
            "NATIVE_SQL",
        )?;
        let expected: Vec<&PyValue> = if self.postgres() {
            // `arguments[index] = value`: the last use of an index wins.
            let mut arguments: Vec<(i64, &PyValue)> = Vec::new();
            for (_, _, index, value) in &self.bytes.uses {
                match arguments.iter_mut().find(|a| a.0 == *index) {
                    Some(slot) => slot.1 = value,
                    None => arguments.push((*index, value)),
                }
            }
            arguments.sort_by_key(|a| a.0);
            need(
                arguments
                    .iter()
                    .enumerate()
                    .all(|(i, a)| a.0 == i as i64 + 1),
                "PARAMETER_GAP",
            )?;
            arguments.into_iter().map(|a| a.1).collect()
        } else {
            self.bytes.uses.iter().map(|u| &u.3).collect()
        };
        let mut same = expected.len() == native.arguments.len();
        for (a, b) in expected.iter().zip(&native.arguments) {
            same = same && same_value(a, b)?;
        }
        need(same, "NATIVE_ARGUMENTS")
    }
}

/// The relation roles whose source subject `_Read` renames; with the namespace and qualifier
/// roles (`SOURCE_ROLES`), which it drops.
const RELATION_ROLES: [&str; 3] = ["relation", "join_relation", "set_relation"];
const SOURCE_ROLES: [&str; 9] = [
    "namespace",
    "join_namespace",
    "set_namespace",
    "qualifier",
    "join_qualifier",
    "set_qualifier",
    "relation",
    "join_relation",
    "set_relation",
];

/// `original.sql[event.start : event.end].decode()`.
pub(crate) fn original_text(sql: &[u8], event: &RenderingEvent) -> Result<String, Raised> {
    String::from_utf8(sql[event.start as usize..event.end as usize].to_vec())
        .map_err(|_| Raised::new("UnicodeDecodeError", "'utf-8' codec can't decode"))
}

/// py: `_project/project_guard_verification.py:630`
pub fn verify_native_guard(native: &NativeGuardStatement) -> Result<(), Raised> {
    entry(|| {
        verify_statement(&native.statement)?;
        let program = &native.statement.program;
        let limits = program.preparation.artifact.fields().limits();
        need(
            native.sql.len() as i64 <= limits.sql_bytes
                && native.uses.len() as i64 <= limits.parameters,
            "RESOURCE_LIMIT",
        )?;
        if native.statement.kind == "data" && native.statement.subjects.is_empty() {
            let artifact = &program.preparation.artifact;
            let fields = artifact.fields();
            need(
                native.sql == fields.rendered().sql
                    && native.uses.len() == fields.parameter_uses().len(),
                "ORIGINAL_DATA_CORRESPONDENCE",
            )?;
            let expected = artifact_arguments(artifact)?;
            for (actual, original) in native.uses.iter().zip(fields.parameter_uses()) {
                let at = original.server_index - 1;
                let value = usize::try_from(at)
                    .ok()
                    .and_then(|i| expected.get(i))
                    .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
                need(
                    actual.domain == "original"
                        && actual.owner == UseOwnerValue::Original(use_owner(original))
                        && matches!(&actual.original, Some(o) if Arc::ptr_eq(o, original))
                        && actual.index == original.server_index
                        && same_value(&actual.value, value)?,
                    "ORIGINAL_PARAMETER_CORRESPONDENCE",
                )?;
            }
            let mut same = native.arguments.len() == expected.len();
            for (a, b) in native.arguments.iter().zip(&expected) {
                same = same && same_value(a, b)?;
            }
            return need(same, "NATIVE_ARGUMENTS");
        }
        _Read::new(native)?.run()
    })
}

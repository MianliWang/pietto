//! native: how the MySQL SQL of a single file compares two texts by their bytes.
//!
//! A file does not know the collation of a column, so each comparison of two texts has a COLLATE.
//! MySQL 8.4.13 finds the rows of such a test by an index of that collation alone, and by none where
//! it merges the relation of the column; of two tables whose test hides both columns it expects each
//! pair to pass (b-filetext/REPORT-r2.md). So an equality that a condition needs has a second test for
//! each side that is a column: that it equals the bytes of the other side, `a = UNHEX(HEX(b))`. A
//! binary string that is no column takes the collation of the column beside it, so an index of any
//! collation finds the rows, equal bytes are equal under each of them, and no two collations meet.
//!
//! The second tests keep MySQL from storing the rows of an `any`, so one whose rows it can store with
//! a key has none. A relation gives a column with the COLLATE where MySQL stores the relation, as a key
//! of it serves the first test only under the binary collation, and where only such an `any` compares
//! the column.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    ComparisonIR, ExistsIR, ExpressionIR, FieldRefIR, RelationIR, SymbolId,
};

use crate::sql::joins::{_exists_keyword, ConditionOf, is_outer, joined_tests};
use crate::sql::latest_rows::conjuncts;
use crate::sql::mysql_ctes::{digest, input_of};
use crate::sql::mysql_expressions::{any_collation, is_literal, is_text, reruns};
use crate::sql::relations::{_read_targets, Sources, relation_expressions, source_order};

/// A column of a table or a relation.
type TextColumn = (Arc<SymbolId>, String);

/// What the comparisons of a statement need to know of the Text columns of its relations.
#[derive(Default)]
pub struct TextColumns {
    sources: HashSet<Arc<SymbolId>>,
    relations: HashMap<Arc<SymbolId>, Relation>,
    /// Columns proved safe before the inputs were wrapped in a derived table.
    ports: HashMap<String, BTreeSet<String>>,
    /// Those by their names.
    named: HashMap<String, Arc<SymbolId>>,
}

/// A relation of a statement.
#[derive(Default)]
struct Relation {
    /// Whether MySQL merges it into its readers.
    merged: bool,
    /// Whether its SQL reads its inputs through a derived table, which gives a column its collation but
    /// no COLLATE.
    derived: bool,
    /// The outputs that it gives with the COLLATE.
    collated: BTreeSet<String>,
    /// Those that have the binary collation: these, and each that is one of them.
    known: BTreeSet<String>,
    /// Outputs forwarded from table columns. A computed text can mix two collations, even
    /// where MySQL stores it. A projected COLLATE alone does not give it a source index.
    columns: BTreeSet<String>,
    /// Of a merged one, the outputs that MySQL reads from a relation that it stores.
    stored: BTreeSet<String>,
}

/// How SQL writes a comparison of texts: with the COLLATE at these operands, and then for each of these
/// columns a test beside the bytes of the other side.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Collates {
    pub at: Vec<bool>,
    pub bare: Vec<usize>,
    /// The two aliases can use one lookup under their shared collation.
    pub shared: bool,
}

impl TextColumns {
    /// Those of a statement, whose relations each follow the ones that they read. MySQL stores the rows
    /// of each that is not `merged`. `derived`: the SQL of a relation has a derived table of inputs.
    pub fn of(
        statement: &[Arc<RelationIR>],
        sources: &Sources,
        merged: &dyn Fn(&Arc<SymbolId>) -> bool,
        derived: &dyn Fn(&RelationIR) -> bool,
    ) -> Self {
        let mut columns = Self {
            sources: sources.keys().cloned().collect(),
            ..Self::default()
        };
        for relation in statement {
            let mut own = Relation {
                merged: merged(&relation.symbol),
                derived: derived(relation),
                ..Relation::default()
            };
            for (output, (owner, name)) in plain_outputs(relation).filter(|_| own.merged) {
                let below = columns.relations.get(&owner);
                if below.is_some_and(|below| !below.merged || below.stored.contains(&name)) {
                    own.stored.insert(output);
                }
            }
            let symbol = &relation.symbol;
            columns.relations.insert(symbol.clone(), own);
            columns.named.insert(relation.name.clone(), symbol.clone());
        }
        let mut read = Compared::default();
        for relation in statement.iter().rev() {
            read.relation(relation, &columns);
            let merged = columns.relations.get(&relation.symbol);
            let merged = merged.is_some_and(|own| own.merged);
            for (output, column) in plain_outputs(relation).filter(|_| merged) {
                let output = (relation.symbol.clone(), output);
                for read in [&mut read.any, &mut read.by_index, &mut read.beside_table] {
                    if read.contains(&output) {
                        read.insert(column.clone());
                    }
                }
            }
        }
        for relation in statement {
            let below: HashMap<_, _> = plain_outputs(relation).collect();
            let merged = columns.relations.get(&relation.symbol);
            let merged = merged.is_some_and(|own| own.merged);
            // Of a relation that it merges, MySQL reads a literal as NULL for the row that an outer
            // JOIN lacks, but no constant that it computes, such as a literal with a COLLATE.
            let bare = |value: &ExpressionIR| merged && is_literal(value);
            let texts = (relation.projections.iter())
                .filter(|item| is_text(&item.expression) && !bare(&item.expression))
                .filter_map(|item| item.name.clone());
            for name in texts {
                let output = (relation.symbol.clone(), name.clone());
                let plain = below.get(&name);
                let below = plain.and_then(|(owner, name)| {
                    let owner = columns.relations.get(owner)?;
                    let known = owner.known.contains(name);
                    Some((owner.merged, known))
                });
                let from_column = plain.is_some_and(|read| columns.is_column(read));
                let Some(own) = columns.relations.get_mut(&relation.symbol) else {
                    continue;
                };
                // MySQL reads a column of a table through one COLLATE, not one of a merged relation.
                let direct = !matches!(below, Some((true, ..)));
                let collated = if read.cased.contains(&output) {
                    false
                } else if !own.merged {
                    read.any.contains(&output)
                } else if own.stored.contains(&name) {
                    direct && read.beside_table.contains(&output)
                } else {
                    direct && read.any.contains(&output) && !read.by_index.contains(&output)
                };
                if collated || matches!(below, Some((_, true))) {
                    own.known.insert(name.clone());
                }
                if from_column {
                    own.columns.insert(name.clone());
                }
                if collated {
                    own.collated.insert(name);
                }
            }
        }
        columns
    }

    fn is_column(&self, (owner, name): &TextColumn) -> bool {
        if let Some(ports) = self.ports.get(&owner.name) {
            return ports.contains(name);
        }
        self.sources.contains(owner)
            || self
                .relations
                .get(owner)
                .is_some_and(|table| table.columns.contains(name))
    }

    /// A derived stage can reuse the name of its input. Read all the old ports before replacing them.
    pub fn hold_ports(&mut self, name: &str, fields: &[(String, ExpressionIR)]) {
        let ports = fields.iter().filter_map(|(port, field)| {
            let (_, read) = column(field)?;
            self.is_column(&read).then(|| port.clone())
        });
        let ports = ports.collect();
        self.ports.insert(name.to_owned(), ports);
    }

    /// The reach table of an asof window projects each Text key with an explicit COLLATE.
    pub fn hold_key(&mut self, owner: &str, name: &str) {
        self.ports
            .entry(owner.to_owned())
            .or_default()
            .insert(name.to_owned());
    }

    /// What the SQL of a relation takes from these facts.
    pub fn digest(&self, relation: &RelationIR) -> u64 {
        let own = self.relations.get(&relation.symbol);
        let read: Vec<_> = (_read_targets(relation).iter())
            .map(|read| self.relations.get(read))
            .map(|read| read.map(|read| (read.merged, &read.known, &read.columns, &read.stored)))
            .collect();
        digest(&(own.map(|own| (own.derived, &own.collated)), read))
    }

    /// Whether MySQL merges the relation of a column and reads it from one that it stores.
    fn is_stored(&self, side: &Option<(Option<&str>, TextColumn)>) -> bool {
        side.as_ref().is_some_and(|(_, (owner, name))| {
            let owner = self.relations.get(owner);
            owner.is_some_and(|owner| owner.stored.contains(name))
        })
    }

    /// Whether the SQL of a relation gives this output with the COLLATE.
    pub fn gives_collated(&self, relation: &SymbolId, output: &str) -> bool {
        let relation = self.relations.get(relation);
        relation.is_some_and(|relation| relation.collated.contains(output))
    }

    /// How SQL writes the comparison `test` in the relation `reader`. `rerun`: the rows of the subquery
    /// around it, which MySQL runs again for each row outside. `equal`: it is an equality of the first
    /// two operands by which MySQL keeps a row.
    pub fn collates(
        &self,
        test: &str,
        operands: &[&ExpressionIR],
        reader: &str,
        rerun: Option<&str>,
        equal: bool,
    ) -> Collates {
        let sides: Vec<_> = operands.iter().map(|operand| column(operand)).collect();
        let tied = |side: &Option<(Option<&str>, _)>| {
            side.as_ref().is_some_and(|(row, _)| ties(*row, operands))
        };
        // The SQL of a merged relation has it already.
        let known = |side: &Option<(_, TextColumn)>| {
            side.as_ref().is_some_and(|(_, (owner, name))| {
                let owner = self.relations.get(owner);
                owner.is_some_and(|owner| owner.merged && owner.known.contains(name))
            })
        };
        let mut at: Vec<_> = sides.iter().map(|side| !known(side)).collect();
        if !equal {
            // MySQL looks up the first operand of a list or a range alone.
            if let ("in" | "between", Some(value)) = (test, sides.first()) {
                let own = |(row, _): &(Option<&str>, _)| rerun.is_none() || *row == rerun;
                at[0] &= !(tied(value) && value.as_ref().is_some_and(own));
            }
            let mut bare = Vec::new();
            if matches!(test, "<" | "<=" | ">" | ">=")
                && let [Some((a, left)), Some((b, right))] = sides.as_slice()
                && a != b
                && self.is_column(left)
                && self.is_column(right)
            {
                // A correlated lookup searches the inner row, in either operand order.
                for (index, row) in [a, b].into_iter().enumerate() {
                    if rerun.map_or(
                        !matches!(operands[1 - index], ExpressionIR::AnyFieldIR(_)),
                        |own| *row == Some(own),
                    ) {
                        bare.push(index);
                    }
                }
            }
            return Collates {
                at,
                bare,
                shared: false,
            };
        }
        let bare: Vec<_> = (0..2)
            .filter(|side| {
                let side = &sides[*side];
                tied(side) && side.as_ref().is_some_and(|(_, read)| self.is_column(read))
            })
            .collect();
        // Where MySQL merges a relation between the rows that it stores and an outer JOIN, it finds them
        // by a value that is a column alone.
        let own = (self.named.get(reader)).and_then(|symbol| self.relations.get(symbol));
        if rerun.is_none()
            && own.is_some_and(|own| !own.derived)
            && (sides.iter()).any(|side| tied(side) && known(side) && self.is_stored(side))
        {
            at.fill(false);
        }
        // Two aliases of the same forwarded column share its collation even where a letter
        // function needs the original one. The plain equality keeps the full key of the stored rows.
        let shared = bare.len() == 2
            && self.is_stored(&sides[0])
            && !known(&sides[0])
            && matches!((&sides[0], &sides[1]), (Some((_, a)), Some((_, b))) if a == b);
        Collates { at, bare, shared }
    }
}

/// The Text columns that the relations of a statement compare with a text of another row, or that one
/// computes.
#[derive(Default)]
struct Compared {
    any: HashSet<TextColumn>,
    /// MySQL maps letters by the original collation of each of these outputs.
    cased: HashSet<TextColumn>,
    /// Those that MySQL can find by an index of their own there, or for a literal: not in an `any` whose
    /// rows it can store with a key.
    by_index: HashSet<TextColumn>,
    /// Those beside another text than one that it reads from a relation which it stores.
    beside_table: HashSet<TextColumn>,
}

impl Compared {
    fn relation(&mut self, relation: &RelationIR, columns: &TextColumns) {
        for equality in (relation.joins.iter())
            .flat_map(|join| &join.hops)
            .flat_map(|hop| &hop.equalities)
        {
            let sides = [&equality.left, &equality.right];
            let sides = sides.map(|side| ExpressionIR::FieldRefIR(side.clone()));
            self.comparison(&sides.each_ref(), false, columns);
        }
        let keyed = keyed_tests(relation);
        for item in source_order(relation_expressions(relation)) {
            match &item {
                ExpressionIR::ComparisonIR(node) => {
                    let keyed = keyed.contains(&Arc::as_ptr(node));
                    self.comparison(&[&node.left, &node.right], keyed, columns);
                }
                ExpressionIR::BetweenIR(node) => {
                    let operands = [&node.value, &node.lower, &node.upper];
                    self.comparison(&operands, false, columns);
                }
                ExpressionIR::MembershipIR(node) => {
                    let operands: Vec<_> = [&node.value].into_iter().chain(&node.options).collect();
                    self.comparison(&operands, false, columns);
                }
                ExpressionIR::CallIR(call) if matches!(&*call.callee, "lower" | "upper") => {
                    self.letters(&item, relation);
                }
                ExpressionIR::CallIR(call) if call.callee == "same_value" => {
                    let operands: Vec<_> = call.arguments.iter().collect();
                    self.comparison(&operands, false, columns);
                }
                _ => {}
            }
        }
        // Follow computed outputs too, through stored as well as merged relations.
        for output in &relation.projections {
            if let Some(name) = &output.name
                && self
                    .cased
                    .contains(&(relation.symbol.clone(), name.clone()))
            {
                self.letters(&output.expression, relation);
            }
        }
    }

    fn letters(&mut self, value: &ExpressionIR, relation: &RelationIR) {
        any_collation(value, &mut |part| {
            if let Some((_, read)) = column(part) {
                self.cased.insert(read);
            } else if let ExpressionIR::FieldRefIR(field) = part {
                self.cased
                    .insert((relation.symbol.clone(), field.name.clone()));
            }
            false
        });
    }

    fn comparison(&mut self, operands: &[&ExpressionIR], keyed: bool, columns: &TextColumns) {
        let is_literal = |operand: &&ExpressionIR| matches!(operand, ExpressionIR::LiteralIR(_));
        let stored = (operands.iter()).all(|operand| columns.is_stored(&column(operand)));
        for operand in operands.iter().filter(|operand| is_text(operand)) {
            let Some((row, column)) = column(operand) else {
                continue;
            };
            let tied = ties(row, operands);
            if tied {
                self.any.insert(column.clone());
            }
            if tied && !stored {
                self.beside_table.insert(column.clone());
            }
            if tied && !keyed || operands.iter().any(is_literal) {
                self.by_index.insert(column);
            }
        }
    }
}

/// The comparisons in each `any` of a relation whose rows MySQL can store with a key.
fn keyed_tests(relation: &RelationIR) -> HashSet<*const ComparisonIR> {
    let mut joined = HashSet::new();
    let mut found = HashSet::new();
    let mut read = |condition: &ExpressionIR, own: &str| {
        if !has_key(condition, own) {
            return;
        }
        for item in conjuncts(condition) {
            if let ExpressionIR::ComparisonIR(node) = item {
                found.insert(Arc::as_ptr(node));
            }
        }
    };
    for join in &relation.joins {
        if let Some(condition) = &join.condition {
            if _exists_keyword(join.kind).is_some() {
                let own = &relation.inputs[join.target_input as usize];
                read(condition, &own.binding);
            }
            if !is_outer(join.kind) {
                joined.extend(joined_anys(condition));
            }
        }
    }
    if let Some(filter) = &relation.filter {
        joined.extend(joined_anys(&filter.expression));
    }
    for value in source_order(relation_expressions(relation)) {
        if let ExpressionIR::ExistsIR(any) = &value
            && joined.contains(&Arc::as_ptr(any))
        {
            read(&any.predicate, &any.binding);
        }
    }
    found
}

/// The `any` of a condition that MySQL joins.
fn joined_anys(condition: &ExpressionIR) -> HashSet<*const ExistsIR> {
    let mut found = HashSet::new();
    let mut pending = joined_tests(condition, ConditionOf::Statement);
    while let Some((any, semijoin)) = pending.pop() {
        if !reruns(any, semijoin) {
            found.insert(Arc::as_ptr(any));
            if semijoin {
                pending.extend(joined_tests(&any.predicate, ConditionOf::Any));
            }
        }
    }
    found
}

/// A column that is a value, and the name of its row.
fn column(value: &ExpressionIR) -> Option<(Option<&str>, TextColumn)> {
    match value {
        ExpressionIR::AnyFieldIR(field) => {
            let column = (field.relation.clone(), field.name.clone());
            Some((Some(&field.binding), column))
        }
        ExpressionIR::FieldRefIR(field) => {
            let id = field.field.as_ref()?;
            let column = (id.owner.clone()?, id.name.clone());
            Some((row(field), column))
        }
        _ => None,
    }
}

fn row(field: &FieldRefIR) -> Option<&str> {
    match &*field.qualifier {
        [row] => Some(row),
        _ => None,
    }
}

/// The name of the row of each column that an expression reads.
fn rows(expression: &ExpressionIR) -> impl Iterator<Item = Option<String>> {
    source_order(vec![expression.clone()]).filter_map(|part| match &part {
        ExpressionIR::AnyFieldIR(field) => Some(Some(field.binding.clone())),
        ExpressionIR::FieldRefIR(field) => Some(row(field).map(str::to_owned)),
        _ => None,
    })
}

/// Whether one of the operands of a comparison reads another row than `own`, or computes a constant.
fn ties(own: Option<&str>, operands: &[&ExpressionIR]) -> bool {
    operands.iter().any(|operand| {
        let mut rows = rows(operand).peekable();
        match rows.peek() {
            Some(_) => rows.any(|row| row.as_deref() != own),
            None => !matches!(operand, ExpressionIR::LiteralIR(_)),
        }
    })
}

/// Whether MySQL can store the rows `own` of an `any` with a key: each test that ties them to a row
/// outside is an equality.
pub fn has_key(condition: &ExpressionIR, own: &str) -> bool {
    let tests = conjuncts(condition).into_iter();
    tests
        .filter(|item| ties_rows(item, own))
        .all(|item| match item {
            ExpressionIR::ComparisonIR(node) => node.operator == "==",
            ExpressionIR::MembershipIR(node) => !node.negated && node.options.len() == 1,
            _ => false,
        })
}

/// Whether a condition reads the rows `own` and others.
fn ties_rows(condition: &ExpressionIR, own: &str) -> bool {
    let (mut inside, mut outside) = (false, false);
    rows(condition).any(|row| {
        if row.as_deref() == Some(own) {
            inside = true;
        } else {
            outside = true;
        }
        inside && outside
    })
}

/// The Text outputs of a relation that are a column which it reads, each with that one.
fn plain_outputs(relation: &RelationIR) -> impl Iterator<Item = (String, TextColumn)> {
    relation.projections.iter().filter_map(|item| {
        let ExpressionIR::FieldRefIR(field) = &item.expression else {
            return None;
        };
        let read = (input_of(field, relation).clone(), field.name.clone());
        is_text(&item.expression).then_some((item.name.clone()?, read))
    })
}

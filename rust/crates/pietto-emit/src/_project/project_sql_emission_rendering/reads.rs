//! Relation reads inside values: EXISTS, IN, scalar reads and the guarded NOT IN.

use super::*;
use pietto_semantic::semantic::decimal_types::DecimalType;

impl<'a> _Writer<'a> {
    /// py: line 379: `EXISTS (SELECT 1 FROM <producer> AS <alias>)`, `(EXISTS (...) <> 0)` when
    /// `compared`, or, for a scalar read, `(SELECT <alias>.<column> FROM <producer> AS <alias>)`.
    pub fn block_read(&mut self, value: &SQLBlockRead, alias: &str) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let target = &value.target;
        let kind = value.kind.as_str();
        let use_ref = Subject::from(&target.r#use.r#ref());
        let compared = self.compares(value);
        if kind == "scalar" {
            let at = value.column.ok_or_else(|| unrenderable("scalar read"))?;
            let (name, _) =
                rows::block_column(target, at).ok_or_else(|| unrenderable("scalar read"))?;
            let char = rows::block_char_source(target, at);
            self.syntax("(", "scalar_open", &reference)?;
            self.syntax("SELECT ", "scalar_select", &reference)?;
            self.char_open(char, &reference)?;
            self.identifier(&target.symbol.name, "scalar_scope", &use_ref)?;
            self.syntax(".", "scalar_column_qualifier", &reference)?;
            self.identifier(&name, "scalar_column", &reference)?;
            self.char_close(char, &reference)?;
        } else if kind == "exists" {
            let open = if compared { "(EXISTS (" } else { "EXISTS (" };
            self.syntax(open, "exists_open", &reference)?;
            self.syntax("SELECT ", "exists_select", &reference)?;
            self.emit(SENTINEL, "literal", "exists_sentinel", &reference)?;
        } else {
            return Err(unrenderable("block read kind"));
        }
        self.syntax(" FROM ", &format!("{kind}_from"), &reference)?;
        self.block_producer(target, kind, &use_ref, false)?;
        if let Some(predicate) = &value.predicate {
            self.syntax(" WHERE ", "exists_where", &reference)?;
            let over_stored = keeps(&target.producer, &self.readers, &self.stored);
            let place = (self.place).inside(over_stored, Some(target.symbol.clone()));
            let place = std::mem::replace(&mut self.place, place);
            // A guard that tests the relation again says nothing of the rows of that.
            let asking = std::mem::take(&mut self.asking);
            self.condition(predicate, alias, Place::Test)?;
            (self.place, self.asking) = (place, asking);
        }
        let close = if compared { ") <> 0)" } else { ")" };
        self.syntax(close, &format!("{kind}_close"), &reference)?;
        self.enclose(kind, &reference, start);
        Ok(())
    }

    /// A read names a table, a correlated inline body, or a CTE. The caller
    /// owns the FROM token and any column or predicate around this relation.
    fn block_producer(
        &mut self,
        target: &SQLBlockTarget,
        kind: &str,
        use_ref: &Subject,
        distinct: bool,
    ) -> Raises<()> {
        match (&target.source, &target.producer) {
            (Some(source), Producer::Source(bound)) => {
                let relation = Subject::from(&source.r#ref());
                self.identifier(&bound.namespace, &format!("{kind}_namespace"), &relation)?;
                self.syntax(".", &format!("{kind}_qualifier"), &relation)?;
                self.identifier(&bound.name, &format!("{kind}_relation"), &relation)?;
            }
            (None, Producer::Unit(unit)) if inline_body(unit) => {
                // A capturing let is the derived relation of its own read.
                let producer = unit_subject(unit)?;
                self.syntax("(", "inline_open", &producer)?;
                let outer = std::mem::take(&mut self.outer);
                _unit_select(self, unit)?;
                self.outer = outer;
                self.syntax(")", "inline_close", &producer)?;
            }
            (None, Producer::Unit(unit)) => {
                let producer = unit_subject(unit)?;
                let set = distinct.then(|| member_set(self.ast, unit));
                if let Some([open, _]) = set {
                    self.syntax(open, "member_set_open", &producer)?;
                }
                self.unit_read(unit, &format!("{kind}_reference"), &producer)?;
                if let Some([_, close]) = set {
                    self.syntax(close, "member_set_close", &producer)?;
                }
            }
            _ => return Err(unrenderable("block producer")),
        }
        self.syntax(" AS ", &format!("{kind}_alias"), use_ref)?;
        self.identifier(&target.symbol.name, &format!("{kind}_scope"), use_ref)?;
        match &target.producer {
            Producer::Unit(unit) if target.source.is_none() && !inline_body(unit) => {
                self.copy_columns(unit)
            }
            _ => Ok(()),
        }
    }

    fn membership_column(
        target: &SQLBlockTarget,
        guarded: bool,
    ) -> Raises<(String, &'static str, Subject)> {
        let (name, _) =
            rows::block_read_column(target).ok_or_else(|| unrenderable("membership read"))?;
        let (role, subject) = match (&target.source, &target.producer) {
            (Some(source), Producer::Source(_)) => {
                ("in_source_column", Subject::from(&source.r#ref()))
            }
            (None, Producer::Unit(unit)) if inline_body(unit) && !guarded => {
                ("in_column", Subject::from(&unit_column(unit, 0).terminal))
            }
            (None, Producer::Unit(unit)) if !inline_body(unit) => {
                let [column] = unit.cte_columns() else {
                    return Err(unrenderable("membership column"));
                };
                ("in_column", Subject::from(&column.binding))
            }
            _ => return Err(unrenderable("membership producer")),
        };
        Ok((name, role, subject))
    }

    /// Which of the value and the column of a membership read take the binary COLLATE.
    fn membership_collates(&self, operand: &RowValue, target: &rows::SQLBlockTarget) -> Vec<bool> {
        let family = self.family();
        let value = rows::text_operands(self.ast, family, std::slice::from_ref(operand)).remove(0);
        let column = rows::block_read_column(target).map(|(_, realization)| realization);
        let operands = [value.as_deref(), column.as_deref()];
        rows::text_collates(family, rows::TextUse::Equal, &operands)
    }

    /// The value of `<v> NOT IN`, coalesced where MySQL would lose the ON of an outer JOIN by it
    /// (`pushed_equalities`).
    fn member(&mut self, read: &SQLBlockRead, operand: &RowValue, alias: &str) -> Raises<()> {
        if !self.members.contains(read) {
            return self.scalar(operand, alias);
        }
        let start = self.offset;
        let reference = Subject::from(read.original.original_ref());
        self.syntax("COALESCE(", "equality_coalesce_open", &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(")", "equality_coalesce_close", &reference)?;
        self.enclose("equality_coalesce", &reference, start);
        Ok(())
    }

    /// The type of each side of `<v> [NOT] IN` one column, `<v>` first.
    fn membership_casts(
        &self,
        target: &SQLBlockTarget,
        operand: &RowValue,
    ) -> Raises<Vec<Option<DecimalType>>> {
        let (_, column) =
            rows::block_read_column(target).ok_or_else(|| unrenderable("membership read"))?;
        let value = rows::realization_of(self.ast, operand, self.family());
        rows::equality_types(self.family(), &[&value, &column])
            .map_err(|_| unrenderable("membership types"))
    }

    /// py: line 424: `(<v> [NOT] IN (SELECT <e>.<c> FROM <producer> AS <e>))`, in `(... <> 0)` when
    /// `compared`; the producer is a top-level CTE, a qualified source or a capturing let's
    /// inline chain.
    pub(super) fn block_membership(&mut self, value: &SQLBlockRead, alias: &str) -> Raises<()> {
        if matches!(self.request, WriterRequest::Project(request) if value.guarded(request)) {
            return self.guarded_not_in(value, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let target = &value.target;
        let (name, role, subject) = Self::membership_column(target, false)?;
        let [operand] = value.operands.as_slice() else {
            return Err(Raised::value_error("unrenderable membership read"));
        };
        let collates = self.membership_collates(operand, target);
        let use_ref = Subject::from(&target.r#use.r#ref());
        let compared = self.compares(value);
        let zeroed = self.any_float(&value.operands);
        let casts = self.membership_casts(target, operand)?;
        let bare = rows::whole_members(self.ast, operand, target);
        self.syntax(if compared { "((" } else { "(" }, "in_open", &reference)?;
        self.held = bare[0];
        self.equality_side(casts[0], &reference, |w| w.member(value, operand, alias))?;
        self.held = false;
        self.collate(collates[0], &reference)?;
        self.canonical_zero(zeroed, &reference)?;
        let operator = if value.kind == "not_in" {
            " NOT IN ("
        } else {
            " IN ("
        };
        self.syntax(operator, "in_operator", &reference)?;
        self.syntax("SELECT ", "in_select", &reference)?;
        let char = rows::block_char_source(target, 0).filter(|_| !bare[1]);
        self.equality_side(casts[1], &reference, |w| {
            w.char_open(char, &use_ref)?;
            w.identifier(&target.symbol.name, "in_column_scope", &use_ref)?;
            w.syntax(".", "in_column_qualifier", &use_ref)?;
            w.identifier(&name, role, &subject)?;
            w.char_close(char, &use_ref)
        })?;
        self.collate(collates[1], &reference)?;
        self.canonical_zero(zeroed, &reference)?;
        self.syntax(" FROM ", "in_from", &reference)?;
        self.block_producer(target, "in", &use_ref, self.member_sets.contains(value))?;
        let close = if compared { ")) <> 0)" } else { "))" };
        self.syntax(close, "in_close", &reference)?;
        self.enclose("relation_membership", &reference, start);
        Ok(())
    }

    /// Phase88 88A R1 (`docs/language.md`, Rewrite rules): a rewritten `v NOT IN r` as
    /// `(NOT EXISTS (SELECT 1 FROM <producer> AS <e> WHERE <e>.<c> = <v>) AND NOT EXISTS (SELECT 1
    /// FROM <producer> AS <e> WHERE <e>.<c> IS NULL) AND (<v> IS NOT NULL OR NOT EXISTS (SELECT 1
    /// FROM <producer> AS <e>)))`, each read over the producer's own CTE or source.
    fn guarded_not_in(&mut self, value: &SQLBlockRead, alias: &str) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let [operand] = value.operands.as_slice() else {
            return Err(Raised::value_error("unrenderable guarded membership read"));
        };
        // Resolve the one eligible column once. Each of the three reads
        // still owns its events, in SQL order.
        let target = &value.target;
        let use_ref = Subject::from(&target.r#use.r#ref());
        let (name, role, subject) = Self::membership_column(target, true)?;
        let casts = self.membership_casts(target, operand)?;
        let bare = rows::whole_members(self.ast, operand, target);
        let read = |w: &mut Self, column: bool, cast: Option<DecimalType>| -> Raises<()> {
            w.emit(SENTINEL, "literal", "not_in_sentinel", &reference)?;
            w.syntax(" FROM ", "not_in_from", &reference)?;
            w.block_producer(target, "in", &use_ref, false)?;
            if column {
                w.syntax(" WHERE ", "not_in_where", &reference)?;
                let char = rows::block_char_source(target, 0).filter(|_| !bare[1]);
                w.equality_side(cast, &reference, |w| {
                    w.char_open(char, &use_ref)?;
                    w.identifier(&target.symbol.name, "in_column_scope", &use_ref)?;
                    w.syntax(".", "in_column_qualifier", &use_ref)?;
                    w.identifier(&name, role, &subject)?;
                    w.char_close(char, &use_ref)
                })?;
            }
            Ok(())
        };
        let zeroed = self.any_float(&value.operands);
        self.syntax("(NOT EXISTS (SELECT ", "not_in_match_open", &reference)?;
        read(self, true, casts[1])?;
        let collates = self.membership_collates(operand, target);
        self.collate(collates[1], &reference)?;
        self.canonical_zero(zeroed, &reference)?;
        self.syntax(" = ", "not_in_match_equal", &reference)?;
        self.held = bare[0];
        self.equality_side(casts[0], &reference, |w| w.member(value, operand, alias))?;
        self.held = false;
        self.collate(collates[0], &reference)?;
        self.canonical_zero(zeroed, &reference)?;
        self.syntax(") AND NOT EXISTS (SELECT ", "not_in_null_open", &reference)?;
        read(self, true, None)?;
        self.syntax(" IS NULL) AND (", "not_in_null_close", &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(
            " IS NOT NULL OR NOT EXISTS (SELECT ",
            "not_in_empty_open",
            &reference,
        )?;
        read(self, false, None)?;
        self.syntax(")))", "not_in_close", &reference)?;
        self.enclose("relation_membership", &reference, start);
        Ok(())
    }
}

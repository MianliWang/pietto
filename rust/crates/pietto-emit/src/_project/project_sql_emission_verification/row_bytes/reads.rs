//! Re-read of relation reads inside values.

use super::*;

impl RowBytes<'_> {
    pub(super) fn block_membership(
        &mut self,
        value: &SQLBlockRead,
        alias: &str,
        start: i64,
    ) -> Check<()> {
        use pietto_plan::_project::project_sql_emission_parameters::OriginalRef;
        if let (Some(rewrite), "not_in", OriginalRef::Project(site)) = (
            self.rewrite,
            value.kind.as_str(),
            value.original.original_ref(),
        ) && rewrite.rewrites(ProjectSQLRewriteRule::R1, &site)
        {
            return self.guarded_not_in(value, alias, start);
        }
        let reference = sub(value.original.original_ref());
        let target = &value.target;
        let (Some((name, column)), [operand]) =
            (rows::block_read_column(target), value.operands.as_slice())
        else {
            return Err("ValueError: membership read shape");
        };
        let names = [
            self.operand_collation(operand),
            Self::collation_of(Some(&column)),
        ];
        let collates = self.collated(true, false, &names);
        let use_ref = sub(&target.r#use.r#ref());
        let (open, close) = if self.compares(value) {
            ("((", ")) <> 0)")
        } else {
            ("(", "))")
        };
        let zeroed = self.float(operand);
        let casts = self.membership_casts(value, operand)?;
        let bare = rows::whole_members(self.ast, operand, target);
        self.syn("in_open", &reference, open)?;
        self.whole = bare[0];
        self.equality_side(casts[0], &reference, |r| r.member(value, operand, alias))?;
        self.whole = false;
        self.collate(collates[0], &reference)?;
        self.zero(zeroed, &reference)?;
        let operator = if value.kind == "not_in" {
            " NOT IN ("
        } else {
            " IN ("
        };
        self.syn("in_operator", &reference, operator)?;
        self.syn("in_select", &reference, "SELECT ")?;
        let (role, subject) = match (&target.source, &target.producer) {
            (Some(source), Producer::Source(_)) => ("in_source_column", sub(&source.r#ref())),
            (None, Producer::Unit(unit)) if _inline_body(unit) => {
                if unit_len(unit) == 0 {
                    return Err("IndexError");
                }
                ("in_column", sub(&unit_column(unit, 0).terminal))
            }
            (None, Producer::Unit(unit)) => {
                let column = unit.cte_columns().first().ok_or("IndexError")?;
                ("in_column", sub(&column.binding))
            }
            _ => return Err("AttributeError: producer"),
        };
        let char = rows::block_char_source(target, 0).filter(|_| !bare[1]);
        self.equality_side(casts[1], &reference, |r| {
            r.char_open(char, &use_ref)?;
            r.ident("in_column_scope", &use_ref, &target.symbol.name)?;
            r.syn("in_column_qualifier", &use_ref, ".")?;
            r.ident(role, &subject, &name)?;
            r.char_close(char, &use_ref)
        })?;
        self.collate(collates[1], &reference)?;
        self.zero(zeroed, &reference)?;
        self.syn("in_from", &reference, " FROM ")?;
        let mut copied = false;
        match (&target.source, &target.producer) {
            (Some(source), Producer::Source(bound)) => {
                let relation = sub(&source.r#ref());
                self.ident("in_namespace", &relation, &bound.namespace)?;
                self.syn("in_qualifier", &relation, ".")?;
                self.ident("in_relation", &relation, &bound.name)?;
            }
            (None, Producer::Unit(unit)) if _inline_body(unit) => {
                let producer = unit_subject(unit)?;
                self.syn("inline_open", &producer, "(")?;
                let outer = std::mem::take(&mut self.outer);
                self.inline_select(unit)?;
                self.outer = outer;
                self.syn("inline_close", &producer, ")")?;
            }
            (None, Producer::Unit(unit)) => {
                let producer = unit_subject(unit)?;
                if self.member_sets.contains(value) {
                    let [open, close] = member_set(self.ast, unit);
                    self.syn("member_set_open", &producer, open)?;
                    self.ident(
                        "in_reference",
                        &producer,
                        &unit.symbol().ok_or("AttributeError: symbol")?.name,
                    )?;
                    self.syn("member_set_close", &producer, close)?;
                } else {
                    copied = self.unit_read(unit, "in_reference", &producer)?;
                }
            }
            _ => return Err("AttributeError: producer"),
        }
        self.syn("in_alias", &use_ref, " AS ")?;
        self.ident("in_scope", &use_ref, &target.symbol.name)?;
        if let Producer::Unit(unit) = &target.producer {
            self.copy_columns(unit, copied)?;
        }
        self.syn("in_close", &reference, close)?;
        self.span("relation_membership", &reference, start);
        Ok(())
    }

    /// Phase88 88A R1's form of a rewritten `v NOT IN r`: three reads of the producer's own
    /// CTE or source, the first testing `<e>.<c> = v`, the second `<e>.<c> IS NULL`, the
    /// third none, beside `v IS NOT NULL` (`docs/language.md`, Rewrite rules).
    fn guarded_not_in(&mut self, value: &SQLBlockRead, alias: &str, start: i64) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let [operand] = value.operands.as_slice() else {
            return Err("ValueError: membership read shape");
        };
        let zeroed = self.float(operand);
        let casts = self.membership_casts(value, operand)?;
        let bare = rows::whole_members(self.ast, operand, &value.target);
        self.syn("not_in_match_open", &reference, "(NOT EXISTS (SELECT ")?;
        self.guarded_read(value, &reference, Some(casts[1]), bare[1])?;
        let (_, column) =
            rows::block_read_column(&value.target).ok_or("ValueError: membership read shape")?;
        let names = [
            self.operand_collation(operand),
            Self::collation_of(Some(&column)),
        ];
        let collates = self.collated(true, false, &names);
        self.collate(collates[1], &reference)?;
        self.zero(zeroed, &reference)?;
        self.syn("not_in_match_equal", &reference, " = ")?;
        self.whole = bare[0];
        self.equality_side(casts[0], &reference, |r| r.member(value, operand, alias))?;
        self.whole = false;
        self.collate(collates[0], &reference)?;
        self.zero(zeroed, &reference)?;
        self.syn("not_in_null_open", &reference, ") AND NOT EXISTS (SELECT ")?;
        self.guarded_read(value, &reference, Some(None), bare[1])?;
        self.syn("not_in_null_close", &reference, " IS NULL) AND (")?;
        self.scalar(operand, alias)?;
        self.syn(
            "not_in_empty_open",
            &reference,
            " IS NOT NULL OR NOT EXISTS (SELECT ",
        )?;
        self.guarded_read(value, &reference, None, bare[1])?;
        self.syn("not_in_close", &reference, ")))")?;
        self.span("relation_membership", &reference, start);
        Ok(())
    }

    /// The value of `v NOT IN`, in a COALESCE where an outer JOIN inside the antijoin would lose
    /// its ON by an equality with the bare column.
    fn member(&mut self, read: &SQLBlockRead, operand: &RowValue, alias: &str) -> Check<()> {
        if !self.members.contains(read) {
            return self.scalar(operand, alias);
        }
        let reference = sub(read.original.original_ref());
        let start = self.t.offset;
        self.syn("equality_coalesce_open", &reference, "COALESCE(")?;
        self.scalar(operand, alias)?;
        self.syn("equality_coalesce_close", &reference, ")")?;
        self.span("equality_coalesce", &reference, start);
        Ok(())
    }

    /// The CASTs of `v [NOT] IN` one column, `v` first.
    fn membership_casts(
        &self,
        value: &SQLBlockRead,
        operand: &RowValue,
    ) -> Check<Vec<Option<decimals::Digits>>> {
        let (_, column) =
            rows::block_read_column(&value.target).ok_or("ValueError: membership read shape")?;
        let operand = rows::realization_of(self.ast, operand, self.family);
        decimals::equality(self.family, &[&operand, &column])
    }

    /// One read of R1's form: `1 FROM <producer> AS <e>`, then ` WHERE <e>.<c>` when it
    /// tests the column, under its CAST but where it stands `bare`; a correlated (inline) producer
    /// has no such form.
    fn guarded_read(
        &mut self,
        value: &SQLBlockRead,
        reference: &RenderSubject,
        column: Option<Option<decimals::Digits>>,
        bare: bool,
    ) -> Check<()> {
        let target = &value.target;
        let use_ref = sub(&target.r#use.r#ref());
        let (name, _) =
            rows::block_read_column(target).ok_or("ValueError: membership read shape")?;
        self.t.take(
            "literal",
            "not_in_sentinel",
            reference,
            Some(SENTINEL),
            false,
        )?;
        self.syn("not_in_from", reference, " FROM ")?;
        let (role, subject) = match (&target.source, &target.producer) {
            (Some(source), Producer::Source(bound)) => {
                let relation = sub(&source.r#ref());
                self.ident("in_namespace", &relation, &bound.namespace)?;
                self.syn("in_qualifier", &relation, ".")?;
                self.ident("in_relation", &relation, &bound.name)?;
                ("in_source_column", relation)
            }
            (None, Producer::Unit(unit)) if !_inline_body(unit) => {
                let binding = &unit.cte_columns().first().ok_or("IndexError")?.binding;
                let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
                self.ident("in_reference", &unit_subject(unit)?, &symbol.name)?;
                ("in_column", sub(binding))
            }
            _ => return Err("AttributeError: producer"),
        };
        self.syn("in_alias", &use_ref, " AS ")?;
        self.ident("in_scope", &use_ref, &target.symbol.name)?;
        if let Some(cast) = column {
            self.syn("not_in_where", reference, " WHERE ")?;
            let char = rows::block_char_source(target, 0).filter(|_| !bare);
            self.equality_side(cast, reference, |r| {
                r.char_open(char, &use_ref)?;
                r.ident("in_column_scope", &use_ref, &target.symbol.name)?;
                r.syn("in_column_qualifier", &use_ref, ".")?;
                r.ident(role, &subject, &name)?;
                r.char_close(char, &use_ref)
            })?;
        }
        Ok(())
    }

    fn compares(&self, value: &SQLBlockRead) -> bool {
        (self.compared.iter()).any(|read| std::ptr::eq(&**read, value))
    }

    pub(super) fn block_read(
        &mut self,
        value: &SQLBlockRead,
        alias: &str,
        start: i64,
    ) -> Check<()> {
        let reference = sub(value.original.original_ref());
        let target = &value.target;
        let use_ref = sub(&target.r#use.r#ref());
        let mut close = ")";
        let kind: &'static str = match value.kind.as_str() {
            "scalar" => {
                let at = value.column.ok_or("ValueError: scalar read column")?;
                let (name, _) =
                    rows::block_column(target, at).ok_or("ValueError: scalar read column")?;
                let char = rows::block_char_source(target, at);
                self.syn("scalar_open", &reference, "(")?;
                self.syn("scalar_select", &reference, "SELECT ")?;
                self.char_open(char, &reference)?;
                self.ident("scalar_scope", &use_ref, &target.symbol.name)?;
                self.syn("scalar_column_qualifier", &reference, ".")?;
                self.ident("scalar_column", &reference, &name)?;
                self.char_close(char, &reference)?;
                "scalar"
            }
            "exists" => {
                let mut open = "EXISTS (";
                if self.compares(value) {
                    (open, close) = ("(EXISTS (", ") <> 0)");
                }
                self.syn("exists_open", &reference, open)?;
                self.syn("exists_select", &reference, "SELECT ")?;
                self.t.take(
                    "literal",
                    "exists_sentinel",
                    &reference,
                    Some(SENTINEL),
                    false,
                )?;
                "exists"
            }
            _ => return Err("ValueError: block read kind"),
        };
        self.syn(&format!("{kind}_from"), &reference, " FROM ")?;
        let mut copied = false;
        match (&target.source, &target.producer) {
            (Some(source), Producer::Source(bound)) => {
                let relation = sub(&source.r#ref());
                self.ident(&format!("{kind}_namespace"), &relation, &bound.namespace)?;
                self.syn(&format!("{kind}_qualifier"), &relation, ".")?;
                self.ident(&format!("{kind}_relation"), &relation, &bound.name)?;
            }
            (None, Producer::Unit(unit)) if _inline_body(unit) => {
                let producer = unit_subject(unit)?;
                self.syn("inline_open", &producer, "(")?;
                let outer = std::mem::take(&mut self.outer);
                self.inline_select(unit)?;
                self.outer = outer;
                self.syn("inline_close", &producer, ")")?;
            }
            (None, Producer::Unit(unit)) => {
                let producer = unit_subject(unit)?;
                copied = self.unit_read(unit, &format!("{kind}_reference"), &producer)?;
            }
            _ => return Err("AttributeError: producer"),
        }
        self.syn(&format!("{kind}_alias"), &use_ref, " AS ")?;
        self.ident(&format!("{kind}_scope"), &use_ref, &target.symbol.name)?;
        if let Producer::Unit(unit) = &target.producer {
            self.copy_columns(unit, copied)?;
        }
        if let Some(predicate) = &value.predicate {
            self.syn("exists_where", &reference, " WHERE ")?;
            let kept = self.reads_kept_input(&target.producer);
            let outside = self.enter(kept, Some(Tested::Read(target.symbol.clone())));
            let asking = std::mem::take(&mut self.asking);
            self.condition(predicate, alias, Of::Test)?;
            self.asking = asking;
            (self.kept_here, self.kept_outside, self.tested) = outside;
        }
        self.syn(&format!("{kind}_close"), &reference, close)?;
        self.span(kind, &reference, start);
        Ok(())
    }
}

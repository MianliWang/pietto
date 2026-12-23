//! Re-read of Collect and Unnest.

use super::*;

impl RowBytes<'_> {
    /// A nested group: its count, then each array, all under one scope.
    pub(super) fn carriers(
        &mut self,
        carriers: &Carriers,
        scope: &str,
        role: &str,
        subject: &RenderSubject,
        expression: Option<&RenderSubject>,
    ) -> Check<()> {
        if carriers.len() < 2 {
            return Err("ValueError: nested group without arrays");
        }
        for (index, (read, label, carrier)) in carriers.iter().enumerate() {
            let carrier = sub(carrier);
            if index > 0 {
                self.syn("separator", &carrier, ", ")?;
            }
            let start = self.t.offset;
            self.ident(role, subject, scope)?;
            self.syn("qualifier", &carrier, ".")?;
            self.ident("collect_carrier_column", &carrier, read)?;
            if index == 0
                && let Some(expression) = expression
            {
                self.span("reference", expression, start);
            }
            self.syn("alias", &carrier, " AS ")?;
            self.ident("label", &carrier, label)?;
        }
        Ok(())
    }

    /// ROW_NUMBER over exactly the keys, one per ORDER item, no NULLS.
    pub(super) fn ordinal(&mut self, value: &CollectOrdinal) -> Check<()> {
        let reference = sub(&value.order.order.r#ref());
        if value.keys.is_empty() {
            return Err("ValueError: ordinal without keys");
        }
        self.syn("ordinal_window", &reference, "ROW_NUMBER() OVER (ORDER BY ")?;
        for (position, (item, name, item_direction)) in value.keys.iter().enumerate() {
            let item_ref = sub(&item.item.r#ref());
            if position > 0 {
                self.syn("order_separator", &item_ref, ", ")?;
            }
            self.ident(
                "order_scope",
                &sub(&item.port.plan_ref()),
                &value.scope.name,
            )?;
            self.syn("order_qualifier", &item_ref, ".")?;
            self.ident("order_column", &sub(&item.read.terminal), name)?;
            self.syn("order_direction", &item_ref, direction(item_direction)?)?;
        }
        self.syn("ordinal_window", &reference, ")")?;
        self.syn("alias", &reference, " AS ")?;
        self.ident("ordinal_column", &reference, &value.symbol.name)
    }

    /// LEFT ... ON TRUE: one single-row aggregate per parent row that reads only its own
    /// collected terminal under its own alias.
    pub(super) fn collect_lateral(&mut self, lateral: &CollectLateral) -> Check<()> {
        let reference = sub(&lateral.collect.r#ref());
        let target = &lateral.target;
        let use_ref = sub(&target.r#use.r#ref());
        let scope = target.symbol.name.as_str();
        let unit = match &target.producer {
            Producer::Unit(unit @ Unit::Result(_)) if !lateral.arrays.is_empty() => unit,
            _ => return Err("ValueError: collect lateral shape"),
        };
        self.syn("collect_lateral_open", &reference, " LEFT JOIN LATERAL (")?;
        self.syn("select", &reference, "SELECT ")?;
        self.syn("collect_count", &reference, "COUNT(*)")?;
        self.syn("alias", &reference, " AS ")?;
        self.ident("label", &reference, "n")?;
        for (child, read, order, alias) in &lateral.arrays {
            let child = sub(child);
            self.syn("separator", &child, ", ")?;
            self.syn("collect_array", &child, "ARRAY_AGG(")?;
            self.ident("collect_reference", &use_ref, scope)?;
            self.syn("qualifier", &child, ".")?;
            self.ident("collect_array", &child, read)?;
            self.syn("collect_array_order", &child, " ORDER BY ")?;
            self.ident("collect_reference", &use_ref, scope)?;
            self.syn("qualifier", &child, ".")?;
            self.ident("ordinal_column", &child, order)?;
            self.syn("collect_array", &child, ")")?;
            self.syn("alias", &child, " AS ")?;
            self.ident("label", &child, alias)?;
        }
        self.syn("from", &reference, " FROM ")?;
        if let Some(wrapper) = &lateral.wrapper {
            self.syn("distinct_wrapper_open", &reference, "(")?;
            self.syn("select", &reference, "SELECT ")?;
            if lateral.arrays.len() != lateral.sources.len() {
                return Err("ValueError: zip() arguments differ in length");
            }
            for (position, ((child, read, _, _), source)) in
                lateral.arrays.iter().zip(&lateral.sources).enumerate()
            {
                let child = sub(child);
                if position > 0 {
                    self.syn("separator", &child, ", ")?;
                }
                self.ident("result_carry_scope", &child, &wrapper.name)?;
                self.syn("result_carry_qualifier", &child, ".")?;
                self.ident("result_carry_column", &child, source)?;
                self.syn("alias", &child, " AS ")?;
                self.ident("label", &child, read)?;
            }
            let order = sub(&lateral.ordinal.order.order.r#ref());
            self.syn("separator", &order, ", ")?;
            self.ordinal(&lateral.ordinal)?;
            self.syn("from", &reference, " FROM ")?;
        }
        let block = unit_subject(unit)?;
        if _inline_body(unit) {
            self.syn("inline_open", &block, "(")?;
            self.inline_select(unit)?;
            self.syn("inline_close", &block, ")")?;
        } else {
            let symbol = unit.symbol().ok_or("AttributeError: symbol")?;
            self.ident("collect_reference", &block, &symbol.name)?;
        }
        if let Some(wrapper) = &lateral.wrapper {
            self.syn("alias", &reference, " AS ")?;
            self.ident("result_scope", &reference, &wrapper.name)?;
            self.syn("distinct_wrapper_close", &reference, ")")?;
        }
        self.syn("alias", &use_ref, " AS ")?;
        self.ident("collect_reference", &use_ref, scope)?;
        self.syn("collect_lateral_close", &reference, ") AS ")?;
        self.ident("collect_scope", &reference, &lateral.symbol.name)?;
        self.syn("collect_on_true", &reference, " ON TRUE")
    }

    /// One single-argument schema-qualified call per array, in one LATERAL ROWS FROM,
    /// then one column alias per element column.
    pub(super) fn unnest_rows(&mut self, item: &JoinInput) -> Check<()> {
        let reference = sub(&item.original.r#ref());
        let Producer::Unnest(producer) = &item.producer else {
            return Err("AttributeError: unnest");
        };
        let unnest = sub(&producer.unnest.r#ref());
        let source = sub(&producer.unnest.source_ref());
        if !self.pg()
            || producer.arrays.is_empty()
            || producer.arrays.len() != producer.columns.len()
        {
            return Err("ValueError: Unnest rows shape");
        }
        self.syn("unnest_rows_open", &reference, "LATERAL ROWS FROM (")?;
        for (index, array) in producer.arrays.iter().enumerate() {
            if index > 0 {
                self.syn("separator", &unnest, ", ")?;
            }
            self.syn("unnest_function", &unnest, "pg_catalog.unnest(")?;
            self.ident("unnest_scope", &source, &producer.scope.name)?;
            self.syn("qualifier", &source, ".")?;
            self.ident("unnest_array", &source, array)?;
            self.syn("unnest_function_close", &unnest, ")")?;
        }
        self.syn("unnest_rows_close", &reference, ")")?;
        self.syn("join_alias", &reference, " AS ")?;
        self.ident("join_scope", &reference, &item.symbol.name)?;
        self.syn("unnest_columns_open", &reference, " (")?;
        for (index, column) in producer.columns.iter().enumerate() {
            if usize::try_from(column.position) != Ok(index)
                || column.column.name != format!("c{index}")
            {
                return Err("ValueError: Unnest column alias");
            }
            if index > 0 {
                self.syn("separator", &reference, ", ")?;
            }
            let terminal = sub(&column.column.terminal);
            self.ident("unnest_column", &terminal, &column.column.name)?;
        }
        self.syn("unnest_columns_close", &reference, ")")
    }
}

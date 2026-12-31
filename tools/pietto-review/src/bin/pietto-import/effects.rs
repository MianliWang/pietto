//! Offline statement review. A target is an authored name, never a binding.
//! Keep the parser's order and refuse to publish a partial script.
use super::{R, SQL, digest, evidence, files};
use pietto_import::parse::{parser_error, unmarked, with_parser};
use serde_json::{Value, json};
use sqlparser::{
    ast::{
        AlterTableOperation, AssignmentTarget, CopySource, CopyTarget, DropBehavior, Expr,
        FlushType, FromTable, Ident, MergeAction, ObjectName, OnConflictAction, OnInsert, Query,
        RenameTableNameKind, SetExpr, SqliteOnConflict, Statement, TableFactor, TableObject,
        TruncateIdentityOption,
    },
    parser::Parser,
    tokenizer::{Location, Token},
};
use std::path::Path;

pub(super) fn read_sql(file: &Path, dialect: &str) -> R<String> {
    if !matches!(dialect, "postgres" | "mysql" | "duckdb" | "sqlite") {
        return Err("sql_dialect");
    }
    let (dir, name) = files::split(file)?;
    if !name.to_ascii_lowercase().ends_with(".sql") {
        return Err("sql_path");
    }
    files::read(&dir, name, SQL)
}

pub(super) fn review(file: &Path, dialect: &str) -> R<Value> {
    let sql = read_sql(file, dialect)?;
    let mut report = json!({
        "operation":"review_effects", "dialect":dialect,
        "bytes":sql.len(), "sql_sha256":digest(&sql),
        "status":"unknown", "issue":null, "statements":[],
        "binding":"unknown", "read_only":"unknown", "affected_rows":"unknown",
        "transaction_outcome":"unknown", "execution":"not_run"
    });
    match with_parser(unmarked(&sql), dialect, |parser| -> super::R<_> {
        Ok(script(parser, dialect))
    }) {
        Ok(Ok(entries)) => {
            report["statements"] = Value::Array(entries);
            report["status"] = json!("parsed_unbound");
        }
        Ok(Err(issue)) => report["issue"] = issue,
        Err(code) => report["issue"] = json!({"code":code}),
    }
    Ok(report)
}

fn position(p: Location) -> Value {
    json!({"line":p.line,"column":p.column})
}

fn uses_stdin(stmt: &Statement) -> bool {
    match stmt {
        Statement::Copy { target, .. } => matches!(target, CopyTarget::Stdin),
        Statement::Explain { statement, .. } | Statement::Prepare { statement, .. } => {
            uses_stdin(statement)
        }
        Statement::CreateTrigger(t) => t
            .statements
            .as_ref()
            .is_some_and(|body| body.statements().iter().any(uses_stdin)),
        _ => false,
    }
}

fn script(parser: &mut Parser<'_>, dialect: &str) -> Result<Vec<Value>, Value> {
    let mut rows = Vec::new();
    loop {
        // Let the SQL parser consume a statement, including any internal delimiters.
        while parser.consume_token(&Token::SemiColon) {}
        if parser.peek_token_ref().token == Token::EOF {
            return if rows.is_empty() {
                Err(json!({"code":"sql_empty"}))
            } else {
                Ok(rows)
            };
        }
        let ordinal = rows.len() + 1;
        let start = position(parser.peek_token_ref().span.start);
        let problem = |code: &str| json!({"code":code,"ordinal":ordinal,"start":start});
        let first = parser.index();
        let stmt = parser
            .parse_statement()
            .map_err(|err| problem(parser_error(err)))?;
        // The parser takes the token behind FLUSH TABLES, which ends the statement.
        if let Statement::Flush {
            object_type: FlushType::Tables,
            ..
        } = stmt
        {
            parser.prev_token();
        }
        if uses_stdin(&stmt) {
            return Err(problem("copy_stdin"));
        }
        if !matches!(parser.peek_token_ref().token, Token::SemiColon | Token::EOF) {
            let mut issue = problem("statement_boundary");
            issue["unexpected"] = position(parser.peek_token_ref().span.start);
            return Err(issue);
        }
        let last = (first..parser.index())
            .rev()
            .map(|i| parser.token_at(i))
            .find(|t| !matches!(t.token, Token::Whitespace(_) | Token::EOF))
            .ok_or_else(|| problem("statement_boundary"))?;
        rows.push(json!({
            "ordinal":ordinal, "start":start, "end":position(last.span.end),
            "effect":statement(&stmt,dialect), "evidence":evidence::inspect(&stmt,dialect)
        }));
    }
}

fn ident(id: &Ident) -> Value {
    if id.quote_style == Some('\'') {
        return Value::Null;
    }
    json!({"name":id.value,"quote":id.quote_style})
}

pub(super) fn object_name(name: &ObjectName) -> Value {
    let mut parts = Vec::new();
    for part in &name.0 {
        let Some(id) = part.as_ident() else {
            return Value::Null;
        };
        let value = ident(id);
        if value.is_null() {
            return Value::Null;
        }
        parts.push(value);
    }
    Value::Array(parts)
}

fn table(factor: &TableFactor) -> Value {
    match factor {
        TableFactor::Table {
            name, args: None, ..
        } => object_name(name),
        _ => Value::Null,
    }
}

fn alteration(action: &AlterTableOperation) -> Value {
    use AlterTableOperation::*;
    match action {
        AddColumn { column_def, .. } => {
            json!({"kind":"add_column","column":ident(&column_def.name)})
        }
        DropColumn {
            column_names,
            drop_behavior,
            ..
        } => {
            json!({"kind":"drop_column","columns":column_names.iter().map(ident).collect::<Vec<_>>(),
                "cascade":matches!(drop_behavior,Some(DropBehavior::Cascade))})
        }
        RenameColumn {
            old_column_name: old,
            new_column_name: new,
        } => json!({"kind":"rename_column","from":ident(old),"to":ident(new)}),
        RenameTable {
            table_name: RenameTableNameKind::To(name) | RenameTableNameKind::As(name),
        } => json!({"kind":"rename_table","to":object_name(name)}),
        AlterColumn { column_name, .. } => {
            json!({"kind":"alter_column","column":ident(column_name)})
        }
        ModifyColumn { col_name, .. } => json!({"kind":"modify_column","column":ident(col_name)}),
        ChangeColumn {
            old_name, new_name, ..
        } => json!({"kind":"change_column","from":ident(old_name),"to":ident(new_name)}),
        _ => json!({"kind":"unknown"}),
    }
}

fn query(q: &Query, dialect: &str) -> Value {
    let mut report = body(&q.body, dialect);
    if let Some(with) = &q.with {
        report["ctes"]=Value::Array(with.cte_tables.iter().map(|cte| {
            json!({"alias":ident(&cte.alias.name),"effect":query(&cte.query,dialect)})
        }).collect());
    }
    if !q.locks.is_empty() {
        report["locks"]=Value::Array(q.locks.iter().map(|lock|{
            json!({"kind":lock.lock_type.to_string(),"of":lock.of.as_ref().map(object_name)})
        }).collect());
    }
    report
}

fn body(expr: &SetExpr, dialect: &str) -> Value {
    match expr {
        SetExpr::Insert(s) | SetExpr::Delete(s) | SetExpr::Update(s) | SetExpr::Merge(s) => {
            statement(s, dialect)
        }
        SetExpr::Query(q) => json!({"kind":"subquery","impact":"unknown","body":query(q,dialect)}),
        SetExpr::SetOperation { left, right, .. } => json!({
            "kind":"set","impact":"unknown","left":body(left,dialect),"right":body(right,dialect)
        }),
        SetExpr::Select(s) if let Some(into) = &s.into => {
            // Other dialects can assign variables or designate an external file.
            let destination = match &into.targets[..] {
                [Expr::Identifier(id)] if dialect == "postgres" => {
                    object_name(&ObjectName::from(id.clone()))
                }
                [Expr::CompoundIdentifier(ids)] if dialect == "postgres" => {
                    object_name(&ObjectName::from(ids.clone()))
                }
                _ => Value::Null,
            };
            let impact = if destination.is_null() {
                "unknown"
            } else {
                "schema_and_rows"
            };
            json!({"kind":"select_into","impact":impact,"target":destination})
        }
        SetExpr::Select(_) | SetExpr::Values(_) | SetExpr::Table(_) => {
            json!({"kind":"query","impact":"unknown"})
        }
    }
}

fn statement(stmt: &Statement, dialect: &str) -> Value {
    use Statement::*;
    match stmt {
        Query(q) => query(q, dialect),
        Insert(i) => {
            if i.multi_table_insert_type.is_some() {
                let targets: Vec<_> = i
                    .multi_table_into_clauses
                    .iter()
                    .chain(
                        i.multi_table_when_clauses
                            .iter()
                            .flat_map(|c| &c.into_clauses),
                    )
                    .chain(i.multi_table_else_clause.iter().flatten())
                    .map(|c| object_name(&c.table_name))
                    .collect();
                return json!({"kind":"insert","impact":"rows","target":null,"targets":targets,
                    "source":i.source.as_ref().map(|q|query(q,dialect))});
            }
            let target = match &i.table {
                TableObject::TableName(name) => object_name(name),
                _ => Value::Null,
            };
            let conflict = i.on.as_ref().map(|on| match on {
                OnInsert::DuplicateKeyUpdate(_) => "duplicate_key_update",
                OnInsert::OnConflict(c) => match c.action {
                    OnConflictAction::DoUpdate(_) => "do_update",
                    OnConflictAction::DoNothing => "do_nothing",
                },
                _ => "unknown",
            });
            let ignore = matches!(i.or, Some(SqliteOnConflict::Ignore));
            let replace = matches!(i.or, Some(SqliteOnConflict::Replace));
            let conflict = match i.or {
                // Each acts on every key that an ON CONFLICT clause does not name.
                Some(
                    SqliteOnConflict::Abort | SqliteOnConflict::Fail | SqliteOnConflict::Rollback,
                ) => Some("unknown"),
                _ => conflict,
            };
            let widths = i.source.as_ref().and_then(|q| match &*q.body {
                SetExpr::Values(values) => {
                    Some(values.rows.iter().map(|r| r.len()).collect::<Vec<_>>())
                }
                _ => None,
            });
            let mismatch = widths.as_ref().is_some_and(|sizes| {
                sizes.iter().any(|size| {
                    let expected = if i.columns.is_empty() {
                        sizes.first().copied()
                    } else {
                        Some(i.columns.len())
                    };
                    Some(*size) != expected
                })
            });
            json!({"kind":"insert","impact":"rows","target":target,
                "columns":i.columns.iter().map(object_name).collect::<Vec<_>>(),
                "by_name":i.by_name,"values_widths":widths,"width_mismatch_observed":mismatch,
                "ignore":i.ignore || ignore,"returning":i.returning.is_some(),
                "replace":i.replace_into || replace,
                "overwrite":i.overwrite,"conflict":conflict,
                "source":i.source.as_ref().map(|q|query(q,dialect))})
        }
        Update(u) => {
            let target = if u.table.joins.is_empty() {
                table(&u.table.relation)
            } else {
                Value::Null
            };
            let assignments: Vec<_> = u
                .assignments
                .iter()
                .map(|a| {
                    let columns = match &a.target {
                        AssignmentTarget::ColumnName(c) => std::slice::from_ref(c),
                        AssignmentTarget::Tuple(cs) => &cs[..],
                    };
                    columns.iter().map(object_name).collect::<Vec<_>>()
                })
                .collect();
            json!({"kind":"update","impact":"rows","target":target,"where_present":u.selection.is_some(),"returning":u.returning.is_some(),
                "replace":matches!(u.or,Some(SqliteOnConflict::Replace)),"assignment_targets":assignments})
        }
        Delete(d) => {
            let (FromTable::WithFromKeyword(tables) | FromTable::WithoutKeyword(tables)) = &d.from;
            // MySQL spells aliases before FROM or between FROM and USING.
            // In PostgreSQL, DELETE FROM a USING ... still targets a directly.
            let aliases = if dialect == "mysql" && d.using.is_some() && d.tables.is_empty() {
                tables
                    .iter()
                    .map(|t| table(&t.relation))
                    .collect::<Vec<_>>()
            } else {
                d.tables.iter().map(object_name).collect()
            };
            let target = match &tables[..] {
                [t] if aliases.is_empty() && t.joins.is_empty() => table(&t.relation),
                _ => Value::Null,
            };
            json!({"kind":"delete","impact":"rows","target":target,"where_present":d.selection.is_some(),"returning":d.returning.is_some(),
                "target_aliases":aliases})
        }
        Merge(m) => {
            let actions: Vec<_> = m
                .clauses
                .iter()
                .map(|clause| match &clause.action {
                    MergeAction::Insert(_) => "insert",
                    MergeAction::Update(_) => "update",
                    MergeAction::Delete { .. } => "delete",
                    MergeAction::DoNothing { .. } => "do_nothing",
                })
                .collect();
            json!({"kind":"merge","impact":"rows","target":table(&m.table),"actions":actions})
        }
        Truncate(t) => json!({"kind":"truncate","impact":"rows",
            "identity":t.identity.as_ref().map(|i|match i {TruncateIdentityOption::Restart=>"restart",TruncateIdentityOption::Continue=>"continue"}),
            "cascade":t.cascade.as_ref().map(ToString::to_string),
            "targets":t.table_names.iter().map(|n|object_name(&n.name)).collect::<Vec<_>>() }),
        CreateTable(t) => {
            json!({"kind":"create_table","impact":"schema_and_rows","target":object_name(&t.name),
            "columns":t.columns.iter().map(|c|ident(&c.name)).collect::<Vec<_>>(),
            "replace":t.or_replace,"temporary":t.temporary,"if_not_exists":t.if_not_exists,
            "source":t.query.as_ref().map(|q|query(q,dialect))})
        }
        AlterTable(t) => {
            json!({"kind":"alter_table","impact":"schema_and_rows","target":object_name(&t.name),
            "actions":t.operations.iter().map(alteration).collect::<Vec<_>>()})
        }
        RenameTable(renames) => json!({"kind":"rename_table","impact":"schema",
            "actions":renames.iter().map(|r|json!({"from":object_name(&r.old_name),
                "to":object_name(&r.new_name)})).collect::<Vec<_>>() }),
        Drop {
            object_type,
            names,
            if_exists,
            cascade,
            ..
        } => json!({"kind":"drop","impact":"schema_and_rows",
            "object_type":object_type.to_string(),"targets":names.iter().map(object_name).collect::<Vec<_>>(),
            "if_exists":if_exists,"cascade":cascade}),
        CreateView(v) => {
            json!({"kind":"create_view","impact":"schema","target":object_name(&v.name),
            "replace":v.or_replace,"materialized":v.materialized,"definition":query(&v.query,dialect)})
        }
        CreateIndex(i) => {
            json!({"kind":"create_index","impact":"schema","target":i.name.as_ref().map(object_name),
            "table":object_name(&i.table_name),"unique":i.unique})
        }
        CreateTrigger(t) => {
            let body = t.statements.as_ref().map(|b| {
                b.statements()
                    .iter()
                    .map(|s| statement(s, dialect))
                    .collect::<Vec<_>>()
            });
            json!({"kind":"create_trigger","impact":"schema","target":object_name(&t.name),
                "table":object_name(&t.table_name),"deferred_body":body})
        }
        Copy { source, to, .. } => {
            let (relation, q) = match source {
                CopySource::Table { table_name, .. } => (object_name(table_name), Value::Null),
                CopySource::Query(q) => (Value::Null, query(q, dialect)),
            };
            json!({"kind":if *to {"copy_to"}else{"copy_from"},"impact":"data_transfer",
                "relation":relation,"query":q})
        }
        StartTransaction {
            modifier,
            modes,
            statements,
            exception,
            has_end_keyword,
            ..
        } if statements.is_empty() && exception.is_none() && !has_end_keyword => {
            json!({"kind":"begin","impact":"transaction",
                "modifier":modifier.as_ref().map(ToString::to_string),
                "modes":modes.iter().map(ToString::to_string).collect::<Vec<_>>()})
        }
        Commit { chain, .. } => json!({"kind":"commit","impact":"transaction","chain":chain}),
        Rollback { chain, savepoint } => {
            json!({"kind":if savepoint.is_some(){"rollback_to"}else{"rollback"},
            "impact":"transaction","chain":chain,"savepoint":savepoint.as_ref().map(ident)})
        }
        Savepoint { name } => {
            json!({"kind":"savepoint","impact":"transaction","savepoint":ident(name)})
        }
        ReleaseSavepoint { name } => {
            json!({"kind":"release","impact":"transaction","savepoint":ident(name)})
        }
        Set(sqlparser::ast::Set::SetTransaction { modes, session, .. }) => {
            json!({"kind":"set_transaction","impact":"transaction","session":session,
                "modes":modes.iter().map(ToString::to_string).collect::<Vec<_>>()})
        }
        LockTables { tables } => json!({"kind":"lock_tables","impact":"locks",
            "locks":tables.iter().map(|t|json!({"table":ident(&t.table),
                "alias":t.alias.as_ref().map(ident),"kind":t.lock_type.to_string()})).collect::<Vec<_>>()}),
        UnlockTables => json!({"kind":"unlock_tables","impact":"locks"}),
        Grant(_) => json!({"kind":"grant","impact":"permission"}),
        Revoke(_) => json!({"kind":"revoke","impact":"permission"}),
        Explain {
            statement: s,
            analyze,
            options,
            ..
        } => {
            let analyze_present = *analyze
                || options
                    .iter()
                    .flatten()
                    .any(|o| o.name.value.eq_ignore_ascii_case("analyze"));
            json!({"kind":"explain","impact":"unknown","analyze_present":analyze_present,"statement":statement(s,dialect)})
        }
        Prepare { statement: s, .. } => {
            json!({"kind":"prepare","impact":"unknown","statement":statement(s,dialect)})
        }
        Execute { .. } => json!({"kind":"execute","impact":"unknown"}),
        Call(_) => json!({"kind":"call","impact":"unknown"}),
        _ => json!({"kind":"unknown","impact":"unknown"}),
    }
}

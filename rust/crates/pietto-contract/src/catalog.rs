//! `pietto contract snapshot-query`: the one read-only catalog query of each target. Its single
//! result value is a `pietto.catalog-snapshot.v1` document; the user's own client prints it.

/// The dialects, in the order the CLI lists them.
pub const DIALECTS: &[&str] = &["postgres", "mysql", "duckdb", "sqlite"];

/// How to run the query with each target's own client. PostgreSQL and MySQL clients convert the
/// result to the client's character set, so each line asks for UTF-8.
pub const CLIENTS: &[(&str, &str)] = &[
    (
        "postgres",
        "PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json",
    ),
    (
        "mysql",
        "mysql --default-character-set=utf8mb4 -N -B -r < snapshot.sql > catalog.json",
    ),
    (
        "duckdb",
        "duckdb -readonly -noheader -list FILE.duckdb < snapshot.sql > catalog.json",
    ),
    (
        "sqlite",
        "sqlite3 -readonly FILE.sqlite < snapshot.sql > catalog.json",
    ),
];

const POSTGRES: &str = concat!(
    pietto_emit::postgres_collation_names!(),
    r", collations AS MATERIALIZED (
  SELECT n.oid, pg_catalog.json_agg(n.collname ORDER BY n.last, n.spelled DESC, n.collname) AS names
  FROM names n GROUP BY n.oid)
SELECT pg_catalog.json_build_object(
  'format', 'pietto.catalog-snapshot.v1',
  'dialect', 'postgres',
  'server', pg_catalog.json_build_object(
    'version_num', pg_catalog.current_setting('server_version_num')::pg_catalog.int8,
    'server_encoding', pg_catalog.current_setting('server_encoding'),
    'datcollate', d.datcollate, 'datctype', d.datctype,
    'datlocprovider', d.datlocprovider, 'datlocale', COALESCE(
      pg_catalog.to_jsonb(d)->>'datlocale', pg_catalog.to_jsonb(d)->>'daticulocale')),
  'relations', COALESCE((
    SELECT pg_catalog.json_agg(pg_catalog.json_build_object(
      'namespace', n.nspname, 'name', c.relname, 'kind', c.relkind, 'has_children', c.relhassubclass,
      'has_foreign_descendants', EXISTS (
        WITH RECURSIVE d(relid) AS (
          SELECT i.inhrelid FROM pg_catalog.pg_inherits i WHERE i.inhparent = c.oid
          UNION SELECT i.inhrelid FROM pg_catalog.pg_inherits i JOIN d ON i.inhparent = d.relid)
        SELECT 1 FROM d JOIN pg_catalog.pg_class dc ON dc.oid = d.relid WHERE dc.relkind = 'f'),
      'columns', COALESCE((
        SELECT pg_catalog.json_agg(pg_catalog.json_build_object(
          'ordinal', a.attnum, 'name', a.attname,
          'type', pg_catalog.format_type(a.atttypid, a.atttypmod),
          'type_oid', a.atttypid::pg_catalog.int8, 'typmod', a.atttypmod,
          'type_name', t.typname, 'type_namespace', tn.nspname, 'type_type', t.typtype,
          'enum_labels', (SELECT pg_catalog.json_agg(e.enumlabel ORDER BY e.enumsortorder)
                          FROM pg_catalog.pg_enum e WHERE e.enumtypid = t.oid),
          'collation', co.collname, 'collation_namespace', cn.nspname,
          'collation_names', COALESCE(cs.names, '[]'::pg_catalog.json),
          'not_null', a.attnotnull,
          'not_null_valid', CASE WHEN v.before_18 AND a.attnotnull THEN true ELSE (
            SELECT pg_catalog.bool_and(k.convalidated) FROM pg_catalog.pg_constraint k
            WHERE k.conrelid = a.attrelid AND k.contype = 'n' AND a.attnum = ANY (k.conkey)) END,
          'not_null_no_inherit', CASE WHEN v.before_18 AND a.attnotnull THEN c.relhassubclass AND EXISTS (
            WITH RECURSIVE d(relid) AS (
              SELECT i.inhrelid FROM pg_catalog.pg_inherits i WHERE i.inhparent = c.oid
              UNION SELECT i.inhrelid FROM pg_catalog.pg_inherits i JOIN d ON i.inhparent = d.relid)
            SELECT 1 FROM d WHERE (
              SELECT NOT da.attnotnull FROM pg_catalog.pg_attribute da
              WHERE da.attrelid = d.relid AND da.attname = a.attname AND NOT da.attisdropped)) ELSE (
            SELECT pg_catalog.bool_or(k.connoinherit) FROM pg_catalog.pg_constraint k
            WHERE k.conrelid = a.attrelid AND k.contype = 'n' AND a.attnum = ANY (k.conkey)) END,
          'identity', a.attidentity, 'generated', a.attgenerated) ORDER BY a.attnum)
        FROM pg_catalog.pg_attribute a
        JOIN pg_catalog.pg_type t ON t.oid = a.atttypid
        JOIN pg_catalog.pg_namespace tn ON tn.oid = t.typnamespace
        LEFT JOIN pg_catalog.pg_collation co ON co.oid = a.attcollation
        LEFT JOIN pg_catalog.pg_namespace cn ON cn.oid = co.collnamespace
        LEFT JOIN collations cs ON cs.oid = a.attcollation
        WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped), '[]'::pg_catalog.json),
      'constraints', COALESCE((
        SELECT pg_catalog.json_agg(pg_catalog.json_build_object(
          'name', k.conname, 'type', k.contype, 'valid', k.convalidated,
          'enforced', COALESCE((pg_catalog.to_jsonb(k)->>'conenforced')::pg_catalog.bool, true),
          'index_valid', CASE WHEN k.contype IN ('p', 'u') THEN (SELECT i.indisvalid FROM pg_catalog.pg_index i
                                                                WHERE i.indexrelid = k.conindid) END,
          'columns', (SELECT pg_catalog.json_agg(a.attname ORDER BY u.ord)
                      FROM pg_catalog.unnest(k.conkey) WITH ORDINALITY AS u(attnum, ord)
                      JOIN pg_catalog.pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = u.attnum),
          'references', CASE WHEN k.contype = 'f' THEN pg_catalog.json_build_object(
            'namespace', fn.nspname, 'name', fc.relname,
            'columns', (SELECT pg_catalog.json_agg(a.attname ORDER BY u.ord)
                        FROM pg_catalog.unnest(k.confkey) WITH ORDINALITY AS u(attnum, ord)
                        JOIN pg_catalog.pg_attribute a ON a.attrelid = k.confrelid AND a.attnum = u.attnum)) END
        ) ORDER BY k.conname)
        FROM pg_catalog.pg_constraint k
        LEFT JOIN pg_catalog.pg_class fc ON fc.oid = k.confrelid
        LEFT JOIN pg_catalog.pg_namespace fn ON fn.oid = fc.relnamespace
        WHERE k.conrelid = c.oid AND k.contype IN ('p', 'u', 'f')
          AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint w
                          WHERE w.oid = k.conparentid AND w.conrelid = k.conrelid)), '[]'::pg_catalog.json),
      'unique_indexes', COALESCE((
        SELECT pg_catalog.json_agg(pg_catalog.json_build_object(
          'name', ic.relname, 'valid', i.indisvalid, 'partial', i.indpred IS NOT NULL,
          'expressions', i.indexprs IS NOT NULL,
          'columns', COALESCE((SELECT pg_catalog.json_agg(a.attname ORDER BY u.ord)
                      FROM pg_catalog.unnest(i.indkey::pg_catalog.int2[]) WITH ORDINALITY AS u(attnum, ord)
                      JOIN pg_catalog.pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = u.attnum
                      WHERE u.ord <= i.indnkeyatts), '[]'::pg_catalog.json)
        ) ORDER BY ic.relname)
        FROM pg_catalog.pg_index i JOIN pg_catalog.pg_class ic ON ic.oid = i.indexrelid
        WHERE i.indrelid = c.oid AND i.indisunique
          AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_constraint k
                          WHERE k.conindid = i.indexrelid AND k.conrelid = c.oid
                            AND k.contype IN ('p', 'u', 'x'))), '[]'::pg_catalog.json)
    ) ORDER BY n.nspname, c.relname)
    FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    WHERE {schemas} AND c.relkind IN ('r', 'p', 'v', 'm', 'f')), '[]'::pg_catalog.json))
FROM pg_catalog.pg_database d CROSS JOIN (
  SELECT pg_catalog.current_setting('server_version_num')::pg_catalog.int4 < 180000 AS before_18) v
WHERE d.datname = pg_catalog.current_database();
"
);

const MYSQL: &str = r"SELECT JSON_OBJECT(
  'format', 'pietto.catalog-snapshot.v1',
  'dialect', 'mysql',
  'server', JSON_OBJECT(
    'version', VERSION(),
    'character_set_server', @@character_set_server, 'collation_server', @@collation_server,
    'lower_case_table_names', @@lower_case_table_names, 'sql_mode', @@sql_mode,
    'time_zone', @@time_zone),
  'relations', COALESCE((
    SELECT JSON_ARRAYAGG(JSON_OBJECT(
      'namespace', t.TABLE_SCHEMA, 'name', t.TABLE_NAME, 'kind', t.TABLE_TYPE,
      'columns', COALESCE((
        SELECT JSON_ARRAYAGG(JSON_OBJECT(
          'ordinal', c.ORDINAL_POSITION, 'name', c.COLUMN_NAME, 'type', c.COLUMN_TYPE,
          'data_type', c.DATA_TYPE, 'max_characters', c.CHARACTER_MAXIMUM_LENGTH,
          'precision', c.NUMERIC_PRECISION, 'scale', c.NUMERIC_SCALE,
          'datetime_precision', c.DATETIME_PRECISION,
          'character_set', c.CHARACTER_SET_NAME, 'collation', c.COLLATION_NAME,
          'enum_duplicate', {enum_duplicate},
          'not_null', c.IS_NULLABLE = 'NO', 'extra', c.EXTRA))
        FROM information_schema.COLUMNS c
        WHERE c.TABLE_SCHEMA = t.TABLE_SCHEMA AND c.TABLE_NAME = t.TABLE_NAME), JSON_ARRAY()),
      'indexes', COALESCE((
        SELECT JSON_ARRAYAGG(JSON_OBJECT(
          'name', s.INDEX_NAME, 'position', s.SEQ_IN_INDEX, 'column', s.COLUMN_NAME,
          'prefix', s.SUB_PART, 'expression', s.EXPRESSION IS NOT NULL))
        FROM information_schema.STATISTICS s
        WHERE s.TABLE_SCHEMA = t.TABLE_SCHEMA AND s.TABLE_NAME = t.TABLE_NAME AND s.NON_UNIQUE = 0), JSON_ARRAY()),
      'foreign_keys', COALESCE((
        SELECT JSON_ARRAYAGG(JSON_OBJECT(
          'name', k.CONSTRAINT_NAME, 'position', k.ORDINAL_POSITION, 'column', k.COLUMN_NAME,
          'references', JSON_OBJECT('namespace', k.REFERENCED_TABLE_SCHEMA,
                                    'name', k.REFERENCED_TABLE_NAME, 'column', k.REFERENCED_COLUMN_NAME)))
        FROM information_schema.KEY_COLUMN_USAGE k
        WHERE k.TABLE_SCHEMA = t.TABLE_SCHEMA AND k.TABLE_NAME = t.TABLE_NAME
          AND k.REFERENCED_TABLE_NAME IS NOT NULL), JSON_ARRAY())))
    FROM information_schema.TABLES t
    WHERE {schemas}), JSON_ARRAY()));
";

const DUCKDB: &str = r"SELECT json_object(
  'format', 'pietto.catalog-snapshot.v1',
  'dialect', 'duckdb',
  'server', json_object('version', version(), 'default_collation', current_setting('default_collation')),
  'relations', COALESCE((
    SELECT json_group_array(json_object(
      'namespace', r.schema_name, 'name', r.name, 'kind', r.kind,
      'columns', COALESCE((SELECT json_group_array(json_object(
          'ordinal', c.column_index, 'name', c.column_name, 'type', c.data_type,
          'not_null', NOT c.is_nullable, 'precision', c.numeric_precision, 'scale', c.numeric_scale))
        FROM duckdb_columns() c
        WHERE c.database_name = r.database_name AND c.schema_name = r.schema_name
          AND c.table_name = r.name), json_array()),
      'constraints', COALESCE((SELECT json_group_array(json_object(
          'name', k.constraint_name, 'type', k.constraint_type, 'columns', k.constraint_column_names,
          'references', CASE WHEN k.constraint_type = 'FOREIGN KEY' THEN json_object(
            'name', k.referenced_table, 'columns', k.referenced_column_names) END))
        FROM duckdb_constraints() k
        WHERE k.database_name = r.database_name AND k.schema_name = r.schema_name
          AND k.table_name = r.name
          AND k.constraint_type IN ('PRIMARY KEY', 'UNIQUE', 'FOREIGN KEY')), json_array())))
    FROM (SELECT database_name, schema_name, table_name AS name, 'table' AS kind
          FROM duckdb_tables() WHERE NOT internal AND NOT temporary
          UNION ALL SELECT database_name, schema_name, view_name, 'view'
          FROM duckdb_views() WHERE NOT internal AND NOT temporary) r
    WHERE r.database_name = current_database() AND {schemas}), json_array()));
";

const SQLITE: &str = r#"SELECT json_object(
  'format', 'pietto.catalog-snapshot.v1',
  'dialect', 'sqlite',
  'server', json_object('version', sqlite_version(), 'encoding', (SELECT encoding FROM pragma_encoding)),
  'relations', COALESCE((
    SELECT json_group_array(json_object(
      'namespace', l.schema, 'name', l.name, 'kind', l.type, 'strict', l.strict, 'without_rowid', l.wr,
      'columns', (SELECT json_group_array(json_object(
          'ordinal', c.cid + 1, 'name', c.name, 'type', c.type, 'not_null', c."notnull",
          'primary_key_position', c.pk, 'hidden', c.hidden))
        FROM pragma_table_xinfo(l.name, l.schema) c),
      'indexes', (SELECT json_group_array(json_object(
          'name', i.name, 'unique', i."unique", 'origin', i.origin, 'partial', i.partial,
          'columns', (SELECT json_group_array(ii.name) FROM pragma_index_info(i.name, l.schema) ii)))
        FROM pragma_index_list(l.name, l.schema) i),
      'foreign_keys', (SELECT json_group_array(json_object(
          'id', f.id, 'position', f.seq, 'column', f."from",
          'references', json_object('name', f."table", 'column', f."to")))
        FROM pragma_foreign_key_list(l.name, l.schema) f)))
    FROM pragma_table_list l
    WHERE {schemas} AND l.type IN ('table', 'view') AND substr(l.name, 1, 7) <> 'sqlite_'), json_array()));
"#;

/// A schema name as each dialect's string literal; `None` for a name the target cannot hold.
fn literal(dialect: &str, name: &str) -> Option<String> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }
    let plain = name
        .bytes()
        .all(|b| (0x20..0x7f).contains(&b) && b != b'\\');
    Some(match dialect {
        "postgres" if !plain => {
            // An escape string reads the same under every standard_conforming_strings.
            let octal: String = name.bytes().map(|b| format!("\\{b:03o}")).collect();
            format!("E'{octal}'")
        }
        // Hex reads the same under NO_BACKSLASH_ESCAPES and every connection character set.
        "mysql" if !plain => {
            let hex: String = name.bytes().map(|b| format!("{b:02X}")).collect();
            format!("CAST(X'{hex}' AS CHAR CHARACTER SET utf8mb4)")
        }
        _ => format!("'{}'", name.replace('\'', "''")),
    })
}

/// The query text for `dialect` over `schemas` (each once, in code-point order; none: every
/// schema that is not the target's own), or the first schema name the target cannot hold.
///
/// # Errors
/// An empty schema name or one with NUL; an unknown dialect (the CLI's choices exclude it).
pub fn snapshot_query(dialect: &str, schemas: &[String]) -> Result<String, String> {
    let mut names: Vec<&String> = schemas.iter().collect();
    names.sort();
    names.dedup();
    let mut literals = Vec::new();
    for name in names {
        literals.push(literal(dialect, name).ok_or_else(|| name.clone())?);
    }
    let (template, column, own) = match dialect {
        "postgres" => (
            POSTGRES,
            "n.nspname",
            "n.nspname <> 'information_schema' AND pg_catalog.left(n.nspname, 3) <> 'pg_'",
        ),
        "mysql" => (
            MYSQL,
            "t.TABLE_SCHEMA",
            "t.TABLE_SCHEMA NOT IN ('mysql', 'information_schema', 'performance_schema', 'sys')",
        ),
        "duckdb" => (
            DUCKDB,
            "r.schema_name",
            "r.schema_name NOT IN ('information_schema', 'pg_catalog')",
        ),
        "sqlite" => (SQLITE, "l.schema", "l.schema = 'main'"),
        _ => return Err(dialect.to_owned()),
    };
    let filter = if literals.is_empty() {
        own.to_owned()
    } else {
        format!("{column} IN ({})", literals.join(", "))
    };
    let mysql;
    let template = if dialect == "mysql" {
        use pietto_emit::_project::project_mysql_enum::DUPLICATE_SQL;
        mysql = template.replace("{enum_duplicate}", &DUPLICATE_SQL);
        &mysql
    } else {
        template
    };
    Ok(template.replace("{schemas}", &filter))
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn schema_literals_quote_and_refuse() {
        let query = |d: &str, s: &[&str]| {
            snapshot_query(d, &s.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
        };
        let pg = query("postgres", &["tpch", "o'k", "tpch"]).unwrap_or_default();
        assert!(pg.contains("n.nspname IN ('o''k', 'tpch')"), "{pg}");
        let odd = query("postgres", &["a\\b"]).unwrap_or_default();
        assert!(odd.contains(r"n.nspname IN (E'\141\134\142')"), "{odd}");
        let literal = query("mysql", &["{enum_duplicate}"]).unwrap();
        assert!(literal.contains("t.TABLE_SCHEMA IN ('{enum_duplicate}')"));
        let my = query("mysql", &["é"]).unwrap_or_default();
        assert!(
            my.contains("CAST(X'C3A9' AS CHAR CHARACTER SET utf8mb4)"),
            "{my}"
        );
        assert_eq!(query("sqlite", &["x\0"]), Err("x\0".to_owned()));
        assert_eq!(query("duckdb", &[""]), Err(String::new()));
        let own = query("sqlite", &[]).unwrap_or_default();
        assert!(own.contains("WHERE l.schema = 'main' AND"), "{own}");
        assert!(
            DIALECTS
                .iter()
                .all(|d| !query(d, &[]).unwrap_or_default().contains("{schemas}"))
        );
    }
}

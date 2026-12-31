//! What a refusal says to the user: its PIE-M code, its detail word, a message and the way on.
use sqlparser::tokenizer::{Location, Span};

use crate::refusal::Refusal;

/// A refusal of a SQL text as a report prints it. The end is exclusive, as the compiler's is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub code: &'static str,
    pub detail: &'static str,
    pub construct: &'static str,
    pub message: String,
    pub suggestion: &'static str,
    pub start: (u64, u64),
    pub end: (u64, u64),
}

impl Refusal {
    /// The report of a refusal; None for a word about the contract, an option or the database,
    /// which has no place in the SQL text.
    pub fn report(&self, dialect: &str) -> Option<Report> {
        let construct = self.construct.unwrap_or("SQL text");
        let (code, detail, message, suggestion) = match self.word {
            "sql_syntax" | "sql_parser" => (
                "PIE-M1001",
                "sql_parse_failed",
                format!("the text does not parse as {dialect} SQL at this place"),
                "correct the SQL, name the dialect that it was written for with --dialect, or write a form that the importer's parser does not know in another way",
            ),
            "sql_unsupported" if construct == "parameter" && dialect == "postgres" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the parameter has no declared type".to_owned(),
                "compare it with an integer column and give its type with --parameter-types int8",
            ),
            "sql_unsupported"
                if matches!(
                    construct,
                    "EXISTS that labels a column of the query around it"
                        | "subquery in the SELECT of an EXISTS"
                ) =>
            {
                (
                    "PIE-M1002",
                    "sql_construct_not_admitted",
                    "a label in this EXISTS can rename a column of an enclosing query on MySQL".to_owned(),
                    "write SELECT 1 in the EXISTS",
                )
            }
            "sql_unsupported" | "sql_comment" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("the importer has no rule for this {construct} on {dialect}"),
                match construct {
                    "FILTER" => "write the test inside the aggregate, as in COUNT(CASE WHEN qty > 0 THEN 1 END)",
                    "label before its value" => "write the label behind its value, as in qty AS total",
                    _ => "write the query without it, or convert the rest and write this part in Pietto",
                },
            ),
            "sql_star" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                match &self.part {
                    Some(columns) => format!("this {construct} reads columns that Pietto has no type or no name for: {columns}"),
                    None => format!("this {construct} may read a column that the contract does not list"),
                },
                "name the columns that the query needs",
            ),
            "sql_rounding" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("this {construct} leaves decimal places out, and the importer writes no rounding that the SQL does not name"),
                "round the value first, as in CAST(ROUND(x, 2) AS NUMERIC(12, 2))",
            ),
            "sql_double" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "DuckDB holds this value as a DOUBLE and rounds its binary digits".to_owned(),
                "convert without the rounding, and round the decimal value in Pietto, as in round(avg(price), 2) or round(price / qty, 2)",
            ),
            "sql_collation" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the text sorts by the collation of its column or of the database, or by one that is not stated, and Pietto sorts Text by code points".to_owned(),
                "sort by a number or a date behind the text, or leave this key out and add an order in Pietto if code points are right for the readers; for a dbt project or a drafted source, --from with a catalog snapshot states the collation",
            ),
            "sql_precedence" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("this {construct} reads another test without parentheses, which databases bind in different ways"),
                "put parentheses around the inner test",
            ),
            "sql_padded" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "PostgreSQL pads the values of a char(n) column with spaces, and Pietto reads them without".to_owned(),
                "leave this output out, and add the column in Pietto if the readers do not need the spaces",
            ),
            "sql_enum" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the importer takes an ENUM of MySQL as a column alone: a value that MySQL computes from one, a set operation and a key of WITH ROLLUP sort by letters, and Pietto sorts an enum by its declaration".to_owned(),
                "leave this part out and write it in Pietto; the ENUM column itself converts as an output, a group and, without WITH ROLLUP, a sort key",
            ),
            "sql_units" => (
                "PIE-M1004",
                "sql_type_unrepresentable",
                "the SQL reads the integer or the text that the file stores for this column, not its value".to_owned(),
                "write this part in Pietto, whose fields read the value",
            ),
            "sql_binary64" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "SQLite rounds this constant to another number than its digits say".to_owned(),
                "write the number that you mean with at most 15 digits, or 17 beside a Float, such as 0.07 for 0.06 + 0.01",
            ),
            "sql_whole" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "in some rows both numbers are integers, and there SQLite drops the places of the quotient".to_owned(),
                "write the integers of the CASE or coalesce with a decimal point, such as 1.0",
            ),
            "sql_time_text" => (
                "PIE-M1004",
                "sql_literal_out_of_range",
                "SQLite compares this time as text, and stores six decimal places".to_owned(),
                "write the time as '2024-03-01 12:30:00.000000', or compare with >= or <",
            ),
            "sql_empty" | "sql_multiple" | "sql_not_query" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "a file to convert holds exactly one SELECT statement".to_owned(),
                "put the SELECT statement of one report into a file of its own",
            ),
            "sql_template" | "sql_conditional_comment" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("the importer reads no {construct}"),
                "give the SQL text that the server receives, without templates or hints",
            ),
            "sql_identifier" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("the {construct} is a name that the importer does not carry over"),
                match dialect {
                    "tsql" => {
                        "write the name of a table, a column or a label in brackets, as in [level]. The importer takes ASCII names of at most 63 characters and none in double quotes"
                    }
                    "duckdb" | "sqlite" => {
                        "use an ASCII name of at most 63 characters that is no keyword, or write AS before the alias of a table"
                    }
                    _ => "use an ASCII name of at most 63 characters that is no keyword",
                },
            ),
            "sql_alias_taken" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("another input or the query has the name of this {construct}"),
                "give each table and CTE a name of its own that no source of the contract has",
            ),
            "sql_cte_taken" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "a CTE of the WITH has this name, and SQLite reads it here, before or within its own query".to_owned(),
                "for the table, write main. before the name or give the CTE another one; for the CTE, define it before the query that reads it",
            ),
            "sql_output" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "an output has no label, or the label of another output".to_owned(),
                "give each output a label of its own with AS",
            ),
            "sql_unused_cte" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "no block reads this CTE".to_owned(),
                "remove the CTE from the query",
            ),
            "sql_limit" => (
                "PIE-M1002",
                "sql_text_limit_exceeded",
                format!("the query passes a limit of the importer: {construct}"),
                "split the report into smaller queries",
            ),
            "sql_parameters" if self.span.is_some() => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the parameter has no declared type".to_owned(),
                "give one type for each position, from $1 on, with --parameter-types",
            ),
            "sql_source" if self.span.is_some() => (
                "PIE-M1003",
                "sql_table_missing",
                "no source of the emission contract is this table".to_owned(),
                "write the table's name as the contract does, or add the table to the contract",
            ),
            "sql_other_database" => (
                "PIE-M1003",
                "sql_table_missing",
                "the table is in another database than the one that --database names, and the importer reads the tables of one".to_owned(),
                "name the database of the report's tables with --database, or write the part of the other database in Pietto",
            ),
            "dbt_table" => (
                "PIE-M1003",
                "sql_table_missing",
                match &self.part {
                    Some(why) => format!("the new project does not declare this table: {why}"),
                    None => "the new project declares no table that the SQL names so".to_owned(),
                },
                match &self.part {
                    Some(_) => "leave the model to dbt, whose table the converted models read, or read the table through a view or a model whose names and types Pietto has",
                    None => "name each table through `ref()` or `source()`, build the project and run `dbt docs generate` again",
                },
            ),
            "sql_table_twice" => (
                "PIE-M1003",
                "sql_table_conflict",
                "two sources of the emission contract are this table".to_owned(),
                "keep one source of the table, or export only the one that reports read",
            ),
            "tsql_column_case" => (
                "PIE-M1003",
                "sql_column_conflict",
                "multiple columns of one table match this name when case is ignored".to_owned(),
                "verify the SQL Server collation and use distinct column names in the source and target",
            ),
            "tsql_alias" => (
                "PIE-M1003",
                "sql_table_missing",
                "no table of the FROM has this name or alias".to_owned(),
                "write the name in the same letters as in the FROM. A table with an alias has no other name",
            ),
            "sql_ambiguous" => (
                "PIE-M1003",
                "sql_column_conflict",
                "two tables of the query have this column".to_owned(),
                "write the table's name or alias before the column",
            ),
            "sql_correlated" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the subquery reads a column of the query around it".to_owned(),
                "join the grouped subquery by that column, or test the rows with EXISTS",
            ),
            "sql_hidden" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "an output has the name of this column, and this place could read either".to_owned(),
                "give the output another label",
            ),
            "sql_total_places" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "DuckDB gives these values one type of 38 digits and rounds the one with more decimal places".to_owned(),
                "cast the longest number first, as in CAST(SUM(amount) AS DECIMAL(18, 2))",
            ),
            "sql_word_column" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "a column or an output of the query has the name of this constant, and the database can read one for the other".to_owned(),
                "write 1 = 1 for true and 1 = 0 for false, or the table's name before the column",
            ),
            "sql_set_order" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "SQLite looks for this name in each query of the set operation, and can find it in another output".to_owned(),
                "write AS and the name behind the output in the first query, or order by the position of the output",
            ),
            "sql_same_text" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "MySQL takes this key for an output that has the same text over another column".to_owned(),
                "write the table before the columns of the key, under an alias that no other table of the statement has",
            ),
            "sql_same_case" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "MySQL takes this CASE for another of the query, which has the same parts with or without a value after CASE".to_owned(),
                "write `CASE WHEN x = ...` in the place of `CASE x WHEN ...`",
            ),
            "sql_ungrouped" if construct == "ambiguous subtotal key" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("{dialect} can take this expression for another key of the subtotal"),
                "repeat the key exactly, or compute the expressions in a CTE and group by their columns",
            ),
            "sql_ungrouped" if matches!(construct, "GROUPING argument" | "expression key in HAVING") => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("this {construct} is no key that {dialect} knows here"),
                "name a key of the GROUP BY; for HAVING on MySQL, compute the key in a CTE and group by its column",
            ),
            "sql_ungrouped" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "a query with groups selects a column that is no key".to_owned(),
                "add the column to GROUP BY, or select min or max of it",
            ),
            "sql_sets" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                format!("the importer has no rule for a {construct}"),
                "list the sets that the report needs, as in GROUPING SETS ((a, b), (a), ())",
            ),
            "sql_day" => (
                "PIE-M1004",
                "sql_literal_out_of_range",
                "the text beside a date or a time is no full date of the years 1000 to 9999".to_owned(),
                "write a date as '2024-03-01' and a time as '2024-03-01 12:30:00'",
            ),
            "sql_year" => (
                "PIE-M1004",
                "sql_literal_out_of_range",
                "the day lies outside the years 1000 to 9999".to_owned(),
                "compare with a day from '1000-01-01' to '9999-12-31'",
            ),
            "certificate" => (
                "PIE-M1009",
                "internal_certificate_mismatch",
                format!(
                    "the importer's own check does not find this {construct} in its conversion"
                ),
                "report the statement to the Pietto project; this is no fault of the SQL",
            ),
            "dbt_inlined" => (
                "PIE-M1005",
                "dbt_manifest_mismatch",
                "the CTE is not the ephemeral model that the manifest holds".to_owned(),
                "run `dbt docs generate` again and leave the compiled SQL as dbt writes it",
            ),
            "dbt_columns" => (
                "PIE-M1005",
                "dbt_manifest_mismatch",
                "the catalog lists other columns of the model than its SQL gives".to_owned(),
                "build the model and run `dbt docs generate` again, so that both files are of one state of the project",
            ),
            "dbt_contract" => (
                "PIE-M1005",
                "dbt_model_not_admitted",
                format!(
                    "the model's dbt contract stores {}, so its table may not hold what its SQL gives",
                    self.part.as_deref().unwrap_or("a column as another type")
                ),
                "leave it to dbt, whose table the converted models read, or give the column the type of its SQL in the dbt contract",
            ),
            "sql_literal_text" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the importer reads no private-use character of plane 15".to_owned(),
                "write the character as another one, or convert the rest and write this part in Pietto",
            ),
            "sql_column" | "sql_open_numeric" | "sql_invalid_numeric" if self.part.is_some() => (
                "PIE-M1003",
                "sql_column_missing",
                format!("Pietto has no type for this column: {}", self.part.as_deref().unwrap_or_default()),
                match self.word {
                    "sql_open_numeric" => "declare the table's source in the project with this field as `Decimal(p, s)`, draft its contract entry and convert again, or leave the column out",
                    "sql_invalid_numeric" => "use a fresh catalog snapshot with consistent type information for this column, or leave the column out",
                    _ => "leave the column out, or cast it to another type in the database",
                },
            ),
            "sql_column_name" => (
                "PIE-M1003",
                "sql_column_missing",
                format!("the table has this column, and no field can have its name, {}", self.part.as_deref().unwrap_or_default()),
                "read a view that gives the column another name",
            ),
            "sql_column_left_out" => (
                "PIE-M1003",
                "sql_column_missing",
                {
                    let part = self.part.as_deref().unwrap_or_default();
                    let source = part.split_once('.').map_or(part, |(source, _)| source);
                    format!("the table has this column, and its source {source} has no field for it")
                },
                "add the column to the contract",
            ),
            "sql_column_open" => (
                "PIE-M1003",
                "sql_column_missing",
                "a table of this SELECT may have a column of this name that the contract leaves out, which changes what the SQL reads".to_owned(),
                "write the table's name or alias before a column, and an output of GROUP BY by its position, or name a catalog snapshot or a schema dump that lists the table's columns with --from",
            ),
            "sql_column_part" | "sql_value_part" => (
                "PIE-M1003",
                "sql_column_missing",
                format!(
                    "a table of this SELECT has a column {}, and DuckDB can read the name as a part of its value",
                    self.part.as_deref().unwrap_or_default()
                ),
                if self.word == "sql_column_part" {
                    "give the table that you mean an alias that is no column's name, and write it before the column"
                } else {
                    "Pietto reads no part of a value here: read a view that gives the part as a column of its own"
                },
            ),
            "sql_nearer" => (
                "PIE-M1003",
                "sql_column_missing",
                format!("this SELECT has a table or an output of this name, and {dialect} reads that one here"),
                "write the table's name or alias before a column, an output of GROUP BY by its position, or the expression of an output in place of its label",
            ),
            "sql_label" => (
                "PIE-M1003",
                "sql_column_missing",
                "this is the label of an output, which the importer reads only as a whole item of the ORDER BY".to_owned(),
                "write the expression of the output in place of its label",
            ),
            "sql_no_alias" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "the importer has no rule for a derived table without an alias".to_owned(),
                "write an alias behind it, as in `(SELECT ...) AS t`",
            ),
            "sql_no_output" => (
                "PIE-M1002",
                "sql_construct_not_admitted",
                "Pietto orders a query with groups by its outputs, and this is none".to_owned(),
                "add the expression to the SELECT list with a label, and order by the label",
            ),
            "sql_column" => (
                "PIE-M1003",
                "sql_column_missing",
                "no field of the contract is this column".to_owned(),
                "write the column's name as the contract does, or add the column to the contract",
            ),
            "sql_literal" => (
                "PIE-M1004",
                "sql_literal_out_of_range",
                "the number lies outside signed 64 bits".to_owned(),
                "compare with a number from -9223372036854775808 to 9223372036854775807",
            ),
            _ => return None,
        };
        let first = Location::new(1, 1);
        let span = self.span.unwrap_or(Span::new(first, first));
        let place = |at: Location| (at.line, at.column);
        Some(Report {
            code,
            detail,
            construct,
            message,
            suggestion,
            start: place(span.start),
            end: place(span.end),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::convert::{Field, Source};
    use crate::map::convert;
    use crate::refusal::Refusal;

    fn source(namespace: &str, storage: &str) -> Source {
        let field = |name: &str, storage: &str| Field {
            name: name.into(),
            column: name.into(),
            storage: storage.into(),
            decimal: None,
            nullable: true,
            collation: None,
            labels: Vec::new(),
        };
        Source {
            name: "lines".into(),
            namespace: namespace.into(),
            relation: "lines".into(),
            fields: vec![field("order_id", storage), field("qty", storage)],
            left_out: None,
        }
    }

    /// `line:column-line:column code detail construct` of each refusal.
    fn refused(dialect: &str, sql: &str) -> Vec<String> {
        let (namespace, storage, database) = match dialect {
            "postgres" => ("app", "pg_int4", "warehouse"),
            "mysql" => ("app", "my_bigint", "app"),
            "duckdb" => ("arrow", "arrow_int64", "arrow"),
            _ => ("main", "sqlite_integer", "main"),
        };
        let sources = [source(namespace, storage)];
        let refused = convert(sql, &sources, "report", dialect, database, &[], &[]).unwrap_err();
        let shown = |refusal: &Refusal| {
            let r = refusal.report(dialect).unwrap();
            let ((a, b), (c, d)) = (r.start, r.end);
            format!("{a}:{b}-{c}:{d} {} {} {}", r.code, r.detail, r.construct)
        };
        refused.refusals.iter().map(shown).collect()
    }

    #[test]
    fn a_refusal_names_the_innermost_construct_and_its_place() {
        for (sql, expected) in [
            (
                "SELECT order_id\nFROM app.lines\nWHERE qty >= 2 AND qty LIKE 'a%'",
                "3:20-3:33 PIE-M1002 sql_construct_not_admitted LIKE",
            ),
            (
                "SELECT order_id, qty % 2 AS d FROM app.lines",
                "1:18-1:25 PIE-M1002 sql_construct_not_admitted operator",
            ),
            (
                "SELECT * FROM app.lines",
                "1:8-1:9 PIE-M1002 sql_construct_not_admitted SELECT *",
            ),
            (
                "SELECT order_id FROM app.orders",
                "1:22-1:32 PIE-M1003 sql_table_missing table",
            ),
            (
                "SELECT price FROM app.lines",
                "1:8-1:13 PIE-M1003 sql_column_missing column",
            ),
            (
                "SELECT a.qty FROM app.lines a, app.lines b WHERE order_id = 1",
                "1:50-1:58 PIE-M1003 sql_column_conflict column",
            ),
            (
                "SELECT qty FROM app.lines WHERE qty > 9223372036854775808",
                "1:39-1:58 PIE-M1004 sql_literal_out_of_range literal",
            ),
            (
                "SELECT qty FROM app.lines WHERE qty > $1",
                "1:39-1:41 PIE-M1002 sql_construct_not_admitted parameter",
            ),
            (
                "SELECT qty FROM app.lines WHERE qty >",
                "1:38-1:38 PIE-M1001 sql_parse_failed SQL text",
            ),
            (
                "SELECT qty FROM app.lines;\n-- done\nCOMMIT",
                "3:1-3:1 PIE-M1002 sql_construct_not_admitted statement",
            ),
            (
                "SELECT qty FROM app.lines SELECT 1",
                "1:27-1:27 PIE-M1001 sql_parse_failed SQL text",
            ),
        ] {
            assert_eq!(refused("postgres", sql), [expected], "{sql}");
        }
        for (dialect, table) in [
            ("postgres", "app.lines"),
            ("mysql", "app.lines"),
            ("duckdb", "\"lines\""),
            ("sqlite", "main.\"lines\""),
        ] {
            let sql = format!("SELECT qty\nFROM {table}\nORDER BY qty\nLIMIT 3 OFFSET 2");
            assert_eq!(
                refused(dialect, &sql),
                ["4:7-4:17 PIE-M1002 sql_construct_not_admitted LIMIT"],
                "{dialect}"
            );
        }
    }

    /// The parser keeps no place of these tests of MySQL, or that of the operand alone.
    #[test]
    fn a_test_without_a_rule_has_its_name_and_a_place() {
        let sql = "SELECT qty\nFROM app.lines\nWHERE order_id > 1 AND";
        for (test, expected) in [
            ("qty REGEXP '^a'", "3:24-3:39 {} REGEXP"),
            ("(qty NOT RLIKE '^a' OR qty = 3)", "3:25-3:43 {} RLIKE"),
            ("MATCH (qty) AGAINST ('a')", "3:24-3:29 {} MATCH"),
            ("(qty > 2) IS TRUE", "3:25-3:32 {} truth test"),
            ("(qty > 2) IS NOT UNKNOWN", "3:25-3:32 {} truth test"),
        ] {
            let expected = expected.replace("{}", "PIE-M1002 sql_construct_not_admitted");
            assert_eq!(refused("mysql", &format!("{sql} {test}")), [expected]);
        }
    }

    #[test]
    fn every_refused_part_is_named_once() {
        let sql = "SELECT qty % 2 AS a, coalesce(lines.no, md5(qty)) + 1 AS b, x.c AS c
FROM app.lines, app.other x
WHERE qty ~ 'a' AND order_id = 1
ORDER BY a, no2 LIMIT 2 OFFSET 1";
        assert_eq!(
            refused("postgres", sql),
            [
                "1:8-1:15 PIE-M1002 sql_construct_not_admitted operator",
                "1:31-1:39 PIE-M1003 sql_column_missing column",
                "1:41-1:48 PIE-M1002 sql_construct_not_admitted function call",
                "2:17-2:28 PIE-M1003 sql_table_missing table",
                "3:7-3:16 PIE-M1002 sql_construct_not_admitted operator",
                "4:23-4:33 PIE-M1002 sql_construct_not_admitted LIMIT",
            ]
        );
    }
}

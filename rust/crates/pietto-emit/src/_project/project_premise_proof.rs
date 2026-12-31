//! Which declared facts of the stored data a database's own catalog proves: one rule for the
//! execution routes and `pietto contract check`.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::BTreeSet;

/// One field of a declared key: its column and its logical type's name (`Text`, `Float`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyField {
    pub column: String,
    pub type_name: String,
}

/// What a statement relies on of one physical relation: columns that hold no NULL, keys that no two
/// rows share, and Text columns with the collation that the contract declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationPremises {
    pub namespace: String,
    pub name: String,
    pub non_null: Vec<String>,
    pub keys: Vec<Vec<KeyField>>,
    pub collations: Vec<(String, String)>,
}

/// What the catalog says of one relation: the columns that a validated constraint keeps from NULL,
/// the columns of each valid unique index over all its rows, without an expression, a prefix or a
/// predicate, and each Text column with every name that proves its
/// collation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationFacts {
    pub not_null: BTreeSet<String>,
    pub unique: Vec<Vec<String>>,
    pub collations: BTreeSet<(String, String)>,
}

/// The CTE `names`: each PostgreSQL collation's `oid` beside the `pg_catalog` names that prove it.
/// SQL that compares two columns needs one name for both (42P22), so a collation is proven by its
/// own name only; a column of the database's `default` takes any other's, so each name of the same
/// rule proves that one: the same provider, locale and ICU rules, `C` as `POSIX`, and `UTF-8` as
/// `utf8` in a locale. A nondeterministic collation has no name here. In a list, the `last` one is
/// `default` itself, and one `spelled` as its locale comes first. One text
/// serves PostgreSQL 15 to 18, which name a locale's column in two ways and have ICU rules from 16
/// on: a bare name is the catalog's column where the server has one, else the NULL of `absent`.
/// Printed statements hold it too, so each operator, function, type and relation names its schema,
/// and `absent` has each column that a release lacks: `d.x` calls a function `x` where `d` has none.
#[macro_export]
macro_rules! postgres_collation_names {
    () => {
        "WITH k AS (SELECT x.* FROM (SELECT NULL::pg_catalog.text AS datlocprovider,NULL::pg_catalog.text AS datlocale,NULL::pg_catalog.text AS daticulocale,NULL::pg_catalog.text AS daticurules,NULL::pg_catalog.text AS colllocale,NULL::pg_catalog.text AS colliculocale,NULL::pg_catalog.text AS collicurules) AS absent CROSS JOIN LATERAL (SELECT c.oid,c.collname,c.collnamespace,c.collencoding,d.encoding,CASE WHEN c.oid OPERATOR(pg_catalog.=) 100::pg_catalog.oid THEN datlocprovider ELSE c.collprovider END AS p,CASE WHEN c.oid OPERATOR(pg_catalog.=) 100::pg_catalog.oid THEN coalesce(datlocale,daticulocale,d.datcollate) ELSE coalesce(colllocale,colliculocale,c.collcollate) END AS l,CASE WHEN c.oid OPERATOR(pg_catalog.=) 100::pg_catalog.oid THEN daticurules ELSE collicurules END AS r FROM pg_catalog.pg_collation c CROSS JOIN pg_catalog.pg_database d WHERE d.datname OPERATOR(pg_catalog.=) pg_catalog.current_database() AND c.collisdeterministic) AS x),s AS (SELECT k.*,CASE WHEN (k.p OPERATOR(pg_catalog.=) 'b' OR k.p OPERATOR(pg_catalog.=) 'c') AND (k.l OPERATOR(pg_catalog.=) 'C' OR k.l OPERATOR(pg_catalog.=) 'POSIX') THEN 'C' ELSE k.p::pg_catalog.text OPERATOR(pg_catalog.||) ':' OPERATOR(pg_catalog.||) pg_catalog.regexp_replace(k.l,'[.]utf-?8$','.utf8','i') OPERATOR(pg_catalog.||) ':' OPERATOR(pg_catalog.||) coalesce(k.r,'') END AS rule FROM k),names AS (SELECT c.oid,n.collname,n.oid OPERATOR(pg_catalog.=) 100::pg_catalog.oid AS last,n.collname OPERATOR(pg_catalog.=) n.l AS spelled FROM s c JOIN s n ON n.rule OPERATOR(pg_catalog.=) c.rule AND (c.oid OPERATOR(pg_catalog.=) 100::pg_catalog.oid OR n.oid OPERATOR(pg_catalog.=) c.oid) WHERE n.collnamespace OPERATOR(pg_catalog.=) 'pg_catalog'::pg_catalog.regnamespace::pg_catalog.oid AND (n.collencoding OPERATOR(pg_catalog.=) -1 OR n.collencoding OPERATOR(pg_catalog.=) n.encoding))"
    };
}

/// The columns of the relation `$1` beside each name that proves their collation.
pub const POSTGRES_COLLATIONS_SQL: &str = concat!(
    postgres_collation_names!(),
    " SELECT a.attname::pg_catalog.text,n.collname::pg_catalog.text FROM pg_catalog.pg_attribute a JOIN names n ON n.oid OPERATOR(pg_catalog.=) a.attcollation WHERE a.attrelid OPERATOR(pg_catalog.=) $1::oid AND a.attnum OPERATOR(pg_catalog.>) 0 AND NOT a.attisdropped ORDER BY a.attnum,n.collname"
);

/// The Text columns of one MySQL relation beside their collation.
pub const MYSQL_COLLATIONS_SQL: &str = "SELECT COLUMN_NAME,COLLATION_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=%s AND TABLE_NAME=%s AND COLLATION_NAME IS NOT NULL ORDER BY ORDINAL_POSITION";

/// Whether two values of a type that the server's unique index holds equal are the only ones that
/// Pietto's `==` does; a MySQL `Float` key is left to the data check, as its `-0.0` and `0.0`
/// split in some of MySQL's own comparisons (sheet 2, Q11).
fn index_decides(family: &str, type_name: &str) -> bool {
    !(family == "mysql" && type_name == "Float")
}

/// Whether a unique index over `index` keeps rows apart that agree on `key`: its columns are all
/// among the key's.
fn covers(index: &[String], key: &[&str]) -> bool {
    !index.is_empty() && index.iter().all(|column| key.contains(&column.as_str()))
}

impl RelationPremises {
    /// The premises that `facts` do not prove, in their own order.
    #[must_use]
    pub fn unproven(&self, family: &str, facts: &RelationFacts) -> Self {
        let proven = |key: &Vec<KeyField>| {
            let columns: Vec<&str> = key.iter().map(|field| field.column.as_str()).collect();
            (key.iter()).all(|field| index_decides(family, &field.type_name))
                && facts.unique.iter().any(|index| covers(index, &columns))
        };
        Self {
            namespace: self.namespace.clone(),
            name: self.name.clone(),
            non_null: (self.non_null.iter())
                .filter(|column| !facts.not_null.contains(*column))
                .cloned()
                .collect(),
            keys: (self.keys.iter())
                .filter(|key| !proven(key))
                .cloned()
                .collect(),
            collations: (self.collations.iter())
                .filter(|declared| !facts.collations.contains(*declared))
                .cloned()
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyField, RelationFacts, RelationPremises};

    fn names(columns: &[&str]) -> Vec<String> {
        columns.iter().map(|c| (*c).to_owned()).collect()
    }

    fn key(fields: &[(&str, &str)]) -> Vec<KeyField> {
        (fields.iter())
            .map(|(column, type_name)| KeyField {
                column: (*column).to_owned(),
                type_name: (*type_name).to_owned(),
            })
            .collect()
    }

    /// A key is proven by an index over some of its columns and by no wider one; a column by its
    /// own constraint; a MySQL Float key by no index.
    #[test]
    fn the_catalog_proves_a_column_by_its_constraint_and_a_key_by_an_index_within_it() {
        let premises = RelationPremises {
            namespace: "s".to_owned(),
            name: "r".to_owned(),
            non_null: names(&["a", "b"]),
            keys: vec![
                key(&[("a", "Int"), ("b", "Text")]),
                key(&[("b", "Text")]),
                key(&[("v", "Float")]),
            ],
            collations: Vec::new(),
        };
        let facts = |not_null: &[&str], unique: &[&[&str]]| RelationFacts {
            not_null: names(not_null).into_iter().collect(),
            unique: unique.iter().map(|columns| names(columns)).collect(),
            ..RelationFacts::default()
        };
        let rest = |family: &str, facts: &RelationFacts| {
            let rest = premises.unproven(family, facts);
            let keys: Vec<Vec<String>> = (rest.keys.iter())
                .map(|key| key.iter().map(|field| field.column.clone()).collect())
                .collect();
            (rest.non_null, keys)
        };
        for family in ["postgres", "mysql"] {
            assert_eq!(
                rest(family, &facts(&["a"], &[&["a"]])),
                (names(&["b"]), vec![names(&["b"]), names(&["v"])]),
            );
            // An index over more columns than the key has, or over none, proves nothing.
            assert_eq!(
                rest(family, &facts(&["a", "b"], &[&["a", "b", "c"], &[]])).1,
                [names(&["a", "b"]), names(&["b"]), names(&["v"])],
            );
        }
        let float = facts(&[], &[&["v"]]);
        assert_eq!(
            rest("postgres", &float).1,
            [names(&["a", "b"]), names(&["b"])]
        );
        assert_eq!(rest("mysql", &float).1.len(), 3);
    }

    /// A declared collation holds where it is a name that the catalog gives its own column.
    #[test]
    fn the_catalog_proves_a_collation_by_any_of_its_names() {
        let pair = |(column, name): (&str, &str)| (column.to_owned(), name.to_owned());
        let premises = RelationPremises {
            namespace: "s".to_owned(),
            name: "r".to_owned(),
            non_null: Vec::new(),
            keys: Vec::new(),
            collations: [("a", "C"), ("b", "C"), ("c", "en_US.utf8")]
                .map(pair)
                .to_vec(),
        };
        let facts = RelationFacts {
            collations: [("a", "C"), ("a", "POSIX"), ("c", "default"), ("c", "C")]
                .map(pair)
                .into(),
            ..RelationFacts::default()
        };
        let rest = premises.unproven("postgres", &facts).collations;
        assert_eq!(rest, [("b", "C"), ("c", "en_US.utf8")].map(pair));
    }
}

//! MySQL ENUM equality in the catalog. A collation can equate even two ASCII
//! names that differ in more than case. Ask MySQL before trusting their ordinals.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::collections::HashMap;
use std::sync::LazyLock;

use super::project_catalog_storage::mysql_labels;

/// The column's own comparison of all its labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison {
    Unproved,
    Distinct,
    Merged {
        positions: [usize; 2],
        labels: [String; 2],
    },
}

/// A snapshot's `enum_duplicate` is null without evidence, [] if all labels
/// differ, or two one-based positions. Invalid evidence is not a missing fact.
#[must_use]
pub fn comparison(
    column_type: &str,
    collation: Option<&str>,
    max_characters: Option<i64>,
    duplicate: Option<&[usize]>,
) -> Option<Comparison> {
    if duplicate.is_some() && !matches!(max_characters, Some(1..=255)) {
        return None;
    }
    let Some(labels) = mysql_labels(column_type) else {
        return duplicate.is_none().then_some(Comparison::Unproved);
    };
    let Some(name) = collation.and_then(|s| s.strip_prefix("utf8mb4_")) else {
        return duplicate.is_none().then_some(Comparison::Unproved);
    };
    if !labels
        .iter()
        .all(|s| s.len() <= 255 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        return duplicate.is_none().then_some(Comparison::Unproved);
    }
    // Only these untailored collations have offline keys here.
    let fold = match name {
        "0900_ai_ci" | "general_ci" => Some(true),
        "0900_bin" | "bin" | "0900_as_cs" => Some(false),
        _ if COLLATIONS.split_ascii_whitespace().any(|s| s == name) => None,
        _ => return duplicate.is_none().then_some(Comparison::Unproved),
    };
    // For other collations assume only the equality the server reports.
    // Group every occurrence of both endpoints together so MIN, MAX and
    // the first repeated group must still agree with the evidence.
    let merged = match (fold, duplicate) {
        (None, Some([a, b])) => Some((
            labels.get(a.checked_sub(1)?)?,
            labels.get(b.checked_sub(1)?)?,
        )),
        _ => None,
    };
    let mut groups = HashMap::new();
    for (i, label) in labels.iter().enumerate() {
        let key = if fold == Some(true) {
            label.to_ascii_uppercase()
        } else if let Some((first, last)) = merged
            && label == last
        {
            first.clone()
        } else {
            label.clone()
        };
        groups.entry(key).or_insert([i + 1, i + 1])[1] = i + 1;
    }
    let repeated = groups
        .into_values()
        .filter(|[first, last]| first != last)
        .min();
    if duplicate.is_some_and(|pair| pair != repeated.as_ref().map_or(&[][..], |p| &p[..])) {
        return None;
    }
    Some(match repeated {
        Some([a, b]) => Comparison::Merged {
            positions: [a, b],
            labels: [labels.get(a - 1)?.clone(), labels.get(b - 1)?.clone()],
        },
        None if fold.is_none() && duplicate.is_none() => Comparison::Unproved,
        None => Comparison::Distinct,
    })
}

// COLLATE requires a literal. Use only names from the pinned server, never
// interpolate catalog text. An unlisted collation supplies no evidence.
const COLLATIONS: &str = "
0900_ai_ci 0900_as_ci 0900_as_cs 0900_bin bg_0900_ai_ci bg_0900_as_cs bin bs_0900_ai_ci
bs_0900_as_cs croatian_ci cs_0900_ai_ci cs_0900_as_cs czech_ci danish_ci da_0900_ai_ci
da_0900_as_cs de_pb_0900_ai_ci de_pb_0900_as_cs eo_0900_ai_ci eo_0900_as_cs esperanto_ci
estonian_ci es_0900_ai_ci es_0900_as_cs es_trad_0900_ai_ci es_trad_0900_as_cs et_0900_ai_ci
et_0900_as_cs general_ci german2_ci gl_0900_ai_ci gl_0900_as_cs hr_0900_ai_ci hr_0900_as_cs
hungarian_ci hu_0900_ai_ci hu_0900_as_cs icelandic_ci is_0900_ai_ci is_0900_as_cs ja_0900_as_cs
ja_0900_as_cs_ks latvian_ci la_0900_ai_ci la_0900_as_cs lithuanian_ci lt_0900_ai_ci
lt_0900_as_cs lv_0900_ai_ci lv_0900_as_cs mn_cyrl_0900_ai_ci mn_cyrl_0900_as_cs nb_0900_ai_ci
nb_0900_as_cs nn_0900_ai_ci nn_0900_as_cs persian_ci pl_0900_ai_ci pl_0900_as_cs polish_ci
romanian_ci roman_ci ro_0900_ai_ci ro_0900_as_cs ru_0900_ai_ci ru_0900_as_cs sinhala_ci
sk_0900_ai_ci sk_0900_as_cs slovak_ci slovenian_ci sl_0900_ai_ci sl_0900_as_cs spanish2_ci
spanish_ci sr_latn_0900_ai_ci sr_latn_0900_as_cs sv_0900_ai_ci sv_0900_as_cs swedish_ci
tr_0900_ai_ci tr_0900_as_cs turkish_ci unicode_520_ci unicode_ci vietnamese_ci vi_0900_ai_ci
vi_0900_as_cs zh_0900_as_cs
";

/// One read-only expression for the snapshot and the live catalog. Only
/// unescaped ASCII labels fit the split. The width check precedes JSON_TABLE
/// so that two names can never be compared after truncation.
pub static DUPLICATE_SQL: LazyLock<String> = LazyLock::new(|| {
    let mut sql = String::from(
        "CASE WHEN c.DATA_TYPE='enum' AND c.CHARACTER_SET_NAME='utf8mb4'
 AND c.CHARACTER_MAXIMUM_LENGTH BETWEEN 1 AND 255
 AND NOT REGEXP_LIKE(REPLACE(SUBSTRING(c.COLUMN_TYPE,7,CHAR_LENGTH(c.COLUMN_TYPE)-8),CHAR(39,44,39),''),'[^a-zA-Z0-9_]','c')
 THEN CASE c.COLLATION_NAME",
    );
    for name in COLLATIONS.split_ascii_whitespace() {
        sql.push_str(&format!(
            "
 WHEN 'utf8mb4_{name}' THEN COALESCE((SELECT JSON_ARRAY(MIN(j.n),MAX(j.n))
 FROM JSON_TABLE(CONCAT('[',REPLACE(SUBSTRING(c.COLUMN_TYPE,6,CHAR_LENGTH(c.COLUMN_TYPE)-6),CHAR(39),CHAR(34)),']'),
 '$[*]' COLUMNS(n FOR ORDINALITY, label VARCHAR(255) CHARACTER SET utf8mb4 PATH '$' ERROR ON ERROR)) j
 GROUP BY j.label COLLATE utf8mb4_{name} HAVING COUNT(*)>1 ORDER BY MIN(j.n) LIMIT 1),JSON_ARRAY())"
        ));
    }
    sql.push_str(" END END");
    sql
});

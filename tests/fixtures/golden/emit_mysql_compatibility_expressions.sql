-- expression_compatibility
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    CASE WHEN CHAR_LENGTH(LOWER(TRIM(`email`))) < CHAR_LENGTH(TRIM(`email`)) THEN COALESCE(LOWER(REPLACE(REPLACE(TRIM(`email`), X'c8ba', RIGHT(LOWER(LPAD(LPAD(LEFT(TRIM(`email`), 0), 1, X'c8ba'), 2, X'c4b0')), 1)), X'c8be', RIGHT(LOWER(LPAD(LPAD(LEFT(TRIM(`email`), 0), 1, X'c8be'), 2, X'c4b0')), 1))), ELT(UUID_TO_BIN(_utf8mb4 'Pietto: lower() of a text too long for max_allowed_packet'), TRIM(`email`))) ELSE LOWER(REVERSE(REVERSE(TRIM(`email`)))) END AS `normalized`,
    CHAR_LENGTH(`email`) AS `text_length`,
    `score` = 10 AS `equal`,
    `score` <> 11 AS `not_equal`,
    `score` < 12 AS `less`,
    `score` <= 13 AS `less_equal`,
    `score` > 8 AS `greater`,
    `score` >= 7 AS `greater_equal`,
    `score` BETWEEN 1 AND 100 AS `ranged`,
    `deleted_at` IS NULL AS `is_null`,
    `email` IS NOT NULL AS `not_null`,
    +`score` AS `positive`,
    -`score` AS `negative`,
    `score` + 2 AS `added`,
    `score` - 2 AS `subtracted`,
    `score` * 2 AS `multiplied`,
    `score` DIV 2 AS `divided`,
    `score` % 2 AS `modulo`,
    `active` AND TRUE AS `conjunction`,
    `active` OR FALSE AS `disjunction`,
    `score` + (2 * 3) AS `precedence`,
    (`score` + 2) * 3 AS `grouped`
FROM `analytics`.`metrics`
WHERE ((`age` >= 18) AND (`deleted_at` IS NULL)) OR (`email` IS NOT NULL);

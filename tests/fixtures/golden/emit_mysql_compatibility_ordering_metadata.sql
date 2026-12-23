-- FirstRelation
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `id` AS `id`,
    `email` AS `email`
FROM `app`.`users`
WHERE `active` = TRUE;

-- SecondRelation
WITH `FirstRelation` AS (
SELECT
    `id` AS `id`,
    `email` AS `email`
FROM `app`.`users`
WHERE `active` = TRUE
)
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    CASE WHEN CHAR_LENGTH(LOWER(TRIM(`email`))) < CHAR_LENGTH(TRIM(`email`)) THEN COALESCE(LOWER(REPLACE(REPLACE(TRIM(`email`), X'c8ba', RIGHT(LOWER(LPAD(LPAD(LEFT(TRIM(`email`), 0), 1, X'c8ba'), 2, X'c4b0')), 1)), X'c8be', RIGHT(LOWER(LPAD(LPAD(LEFT(TRIM(`email`), 0), 1, X'c8be'), 2, X'c4b0')), 1))), ELT(UUID_TO_BIN(_utf8mb4 'Pietto: lower() of a text too long for max_allowed_packet'), TRIM(`email`))) ELSE LOWER(REVERSE(REVERSE(TRIM(`email`)))) END AS `normalized_email`
FROM `FirstRelation`;

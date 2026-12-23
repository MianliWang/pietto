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
    LOWER(TRIM(`email`)) AS `normalized_email`
FROM `FirstRelation`;

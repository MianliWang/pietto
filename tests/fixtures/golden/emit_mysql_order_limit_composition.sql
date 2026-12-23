-- recent_active_users
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `id` AS `id`,
    CASE WHEN CHAR_LENGTH(LOWER(`email`)) < CHAR_LENGTH(`email`) THEN COALESCE(LOWER(REPLACE(REPLACE(`email`, X'c8ba', RIGHT(LOWER(LPAD(LPAD(LEFT(`email`, 0), 1, X'c8ba'), 2, X'c4b0')), 1)), X'c8be', RIGHT(LOWER(LPAD(LPAD(LEFT(`email`, 0), 1, X'c8be'), 2, X'c4b0')), 1))), ELT(UUID_TO_BIN(_utf8mb4 'Pietto: lower() of a text too long for max_allowed_packet'), `email`)) ELSE LOWER(REVERSE(REVERSE(`email`))) END AS `normalized`
FROM `users`
WHERE `active` = TRUE
ORDER BY
    `created_at` DESC,
    `id` ASC
LIMIT 100;

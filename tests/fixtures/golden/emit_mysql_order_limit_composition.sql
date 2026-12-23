-- recent_active_users
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `id` AS `id`,
    LOWER(`email`) AS `normalized`
FROM `users`
WHERE `active` = TRUE
ORDER BY
    `created_at` DESC,
    `id` ASC
LIMIT 100;

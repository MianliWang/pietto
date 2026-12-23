-- revenue_by_status
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `status` AS `status`,
    COUNT(*) AS `total`,
    SUM(`amount`) AS `revenue`
FROM `orders`
WHERE `status` = 'paid'
GROUP BY
    `status`;

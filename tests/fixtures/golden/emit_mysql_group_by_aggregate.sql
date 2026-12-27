-- revenue_by_status
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    ANY_VALUE(`status`) AS `status`,
    COUNT(*) AS `total`,
    SUM(`amount`) AS `revenue`
FROM `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin
GROUP BY
    `status` COLLATE utf8mb4_0900_bin;

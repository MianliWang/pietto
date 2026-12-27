-- decimal_order_stats_by_status
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    ANY_VALUE(`status`) AS `status`,
    SUM(`amount`) AS `total_amount`,
    AVG(`amount`) AS `average_amount`,
    MIN(`amount`) AS `smallest_amount`,
    MAX(`orders`.`amount`) AS `largest_amount`
FROM `orders` AS `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin
GROUP BY
    `status` COLLATE utf8mb4_0900_bin;

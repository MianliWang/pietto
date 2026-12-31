-- decimal_order_stats
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COALESCE(SUM(`amount`), 0) AS `total_amount`,
    COALESCE(SUM(`orders`.`amount`), 0) AS `total_amount_qualified`,
    AVG(`amount`) AS `average_amount`,
    AVG(`orders`.`amount`) AS `average_amount_qualified`,
    MIN(COALESCE(`amount`)) AS `smallest_amount`,
    MIN(COALESCE(`orders`.`amount`)) AS `smallest_amount_qualified`,
    MAX(COALESCE(`amount`)) AS `largest_amount`,
    MAX(COALESCE(`orders`.`amount`)) AS `largest_amount_qualified`
FROM `orders` AS `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin;

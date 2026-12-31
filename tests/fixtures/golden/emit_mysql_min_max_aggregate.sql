-- order_extremes
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    MIN(COALESCE(`amount`)) AS `smallest_amount`,
    MAX(COALESCE(`score`)) + 0 AS `highest_score`,
    MIN(COALESCE(`orders`.`order_date`)) AS `first_order_date`,
    MAX(COALESCE(`orders`.`created_at`)) AS `latest_created_at`
FROM `orders` AS `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin;

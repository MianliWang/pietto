-- order_extremes
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    MIN(`amount`) AS `smallest_amount`,
    MAX(`score`) + 0 AS `highest_score`,
    MIN(`orders`.`order_date`) AS `first_order_date`,
    MAX(`orders`.`created_at`) AS `latest_created_at`
FROM `orders` AS `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin;

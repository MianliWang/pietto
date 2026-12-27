-- unique_customers_by_status
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    ANY_VALUE(`status`) AS `status`,
    COUNT(DISTINCT `customer_id`) AS `unique_customers`,
    COUNT(DISTINCT `orders`.`status` COLLATE utf8mb4_0900_bin) AS `unique_statuses`
FROM `orders` AS `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin
GROUP BY
    `status` COLLATE utf8mb4_0900_bin;

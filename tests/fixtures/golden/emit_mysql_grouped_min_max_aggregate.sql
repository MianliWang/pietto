-- order_extremes_by_status
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    ANY_VALUE(`status`) AS `status`,
    MIN(`amount`) AS `smallest_amount`,
    MAX(`created_at`) AS `latest_created_at`
FROM `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin
GROUP BY
    `status` COLLATE utf8mb4_0900_bin;

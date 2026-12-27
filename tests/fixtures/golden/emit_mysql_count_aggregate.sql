-- paid_order_stats
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COUNT(*) AS `total`
FROM `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin;

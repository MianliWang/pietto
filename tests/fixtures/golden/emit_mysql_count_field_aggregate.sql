-- order_completeness
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COUNT(*) AS `total`,
    COUNT(`amount`) AS `known_amounts`,
    COUNT(`orders`.`score`) AS `known_scores`
FROM `orders` AS `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin;

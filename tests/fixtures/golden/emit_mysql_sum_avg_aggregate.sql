-- paid_order_stats
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COUNT(*) AS `total`,
    COALESCE(SUM(`amount`), 0) AS `revenue`,
    COALESCE(CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END, 0e0) AS `score_total`,
    AVG(CAST(`amount` AS DOUBLE)) AS `average_amount`,
    CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END / COUNT(`score`) AS `average_score`
FROM `orders`
WHERE `status` = 'paid' COLLATE utf8mb4_0900_bin;

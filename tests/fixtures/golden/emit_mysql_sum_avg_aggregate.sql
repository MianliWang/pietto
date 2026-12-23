-- paid_order_stats
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COUNT(*) AS `total`,
    SUM(`amount`) AS `revenue`,
    CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END AS `score_total`,
    AVG(CAST(`amount` AS DOUBLE)) AS `average_amount`,
    CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END / COUNT(`score`) AS `average_score`
FROM `orders`
WHERE `status` = 'paid';

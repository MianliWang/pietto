-- Run only in a fresh, disposable PostgreSQL instance as its administrator.
-- Use psql -X -v ON_ERROR_STOP=1 -f tools/proofs/relational.sql
-- No project, external table, extension or connection is consulted.
BEGIN;
SET LOCAL statement_timeout = '5s';
SET LOCAL search_path = pg_catalog, pg_temp;

-- A row occurrence can be a path, a vertex or an entire (vertex, depth) pair.
CREATE TEMP TABLE edges(src integer, dst integer);
INSERT INTO edges VALUES (1,2),(1,3),(2,4),(3,4);
DO $$
BEGIN
    IF (WITH RECURSIVE walk(id) AS (
        VALUES (1) UNION ALL SELECT e.dst FROM walk w JOIN edges e ON e.src=w.id
    ) SELECT array_agg(id ORDER BY id) FROM walk)
        IS DISTINCT FROM ARRAY[1,2,3,4,4] THEN
        RAISE EXCEPTION 'lost a path to vertex 4';
    END IF;
    INSERT INTO edges VALUES (4,1);
    IF (WITH RECURSIVE walk(id) AS (
        VALUES (1) UNION SELECT e.dst FROM walk w JOIN edges e ON e.src=w.id
    ) SELECT array_agg(id ORDER BY id) FROM walk)
        IS DISTINCT FROM ARRAY[1,2,3,4] THEN
        RAISE EXCEPTION 'set recursion did not reach its fixed point';
    END IF;
    IF (WITH RECURSIVE walk(id,depth) AS (
        VALUES (1,0) UNION
        SELECT e.dst,depth+1 FROM walk w JOIN edges e ON e.src=w.id WHERE depth<3
    ) SELECT array_agg(id ORDER BY depth,id) FROM walk)
        IS DISTINCT FROM ARRAY[1,2,3,4,1] THEN
        RAISE EXCEPTION 'deduplicated only part of a recursive row';
    END IF;
    IF (WITH RECURSIVE walk(id) AS (
        SELECT 1 WHERE false UNION ALL SELECT e.dst FROM walk w JOIN edges e ON e.src=w.id
    ) SELECT count(*) FROM walk) <> 0 THEN
        RAISE EXCEPTION 'empty anchor produced rows';
    END IF;
    IF (WITH RECURSIVE walk(id) AS (
        VALUES (NULL::integer) UNION SELECT id FROM walk
    ) SELECT ARRAY[count(*),count(id)] FROM walk) <> ARRAY[1,0]::bigint[] THEN
        RAISE EXCEPTION 'NULL row lost or duplicated';
    END IF;
END $$;

-- Each side can report a locally consistent snapshot. The join still needs
-- independent evidence of a common epoch and lossless transport.
CREATE TEMP TABLE snapshots(provider text, epoch integer, units integer);
INSERT INTO snapshots VALUES ('a',1,40),('b',1,60),('a',2,10),('b',2,90);
DO $$
BEGIN
    IF (SELECT array_agg(total ORDER BY epoch) FROM
        (SELECT epoch,sum(units) AS total FROM snapshots GROUP BY epoch) s)
        IS DISTINCT FROM ARRAY[100,100]::bigint[] OR
       (SELECT sum(units) FROM snapshots WHERE (provider,epoch) IN (('a',1),('b',2)))
        IS DISTINCT FROM 130::bigint THEN
        RAISE EXCEPTION 'snapshot distinction lost';
    END IF;
    IF 9007199254740993::bigint::float8::bigint = 9007199254740993::bigint OR
       '2026-01-01 00:30+00'::timestamptz AT TIME ZONE 'UTC' =
       '2026-01-01 00:30+00'::timestamptz AT TIME ZONE 'America/Toronto' OR
       ('A' COLLATE "C") = 'a' OR lower('A' COLLATE "C") <> 'a' THEN
        RAISE EXCEPTION 'precision, time or equality witness changed';
    END IF;
END $$;

-- The same physical rows, labels and types under distinct view authorities.
CREATE ROLE witness_east NOLOGIN;
CREATE ROLE witness_west NOLOGIN;
CREATE SCHEMA witness_shop;
CREATE TABLE witness_shop.ledger(id integer, tenant text, units integer);
INSERT INTO witness_shop.ledger VALUES
    (1,'witness_east',12),(2,'witness_west',20),(3,'witness_east',NULL);
ALTER TABLE witness_shop.ledger ENABLE ROW LEVEL SECURITY;
CREATE POLICY own ON witness_shop.ledger USING (tenant=current_user);
CREATE VIEW witness_shop.caller WITH (security_invoker=true) AS
    SELECT id AS item,units FROM witness_shop.ledger;
CREATE VIEW witness_shop.publisher AS SELECT id AS item,units FROM witness_shop.ledger;
GRANT USAGE ON SCHEMA witness_shop TO witness_east,witness_west;
GRANT SELECT ON ALL TABLES IN SCHEMA witness_shop TO witness_east,witness_west;
SET LOCAL ROLE witness_east;
DO $$
BEGIN
    IF (SELECT ARRAY[count(*),count(units),sum(units)] FROM witness_shop.caller)
        IS DISTINCT FROM ARRAY[2,1,12]::bigint[] OR
       (SELECT ARRAY[count(*),count(units),sum(units)] FROM witness_shop.publisher)
        IS DISTINCT FROM ARRAY[3,2,32]::bigint[] OR
       (SELECT count(*) FROM witness_shop.caller c JOIN witness_shop.publisher p USING(item))
        <> 2 THEN RAISE EXCEPTION 'east authority changed'; END IF;
END $$;
RESET ROLE;
SET LOCAL ROLE witness_west;
DO $$
BEGIN
    IF (SELECT ARRAY[count(*),count(units),sum(units)] FROM witness_shop.caller)
        IS DISTINCT FROM ARRAY[1,1,20]::bigint[] OR
       (SELECT ARRAY[count(*),count(units),sum(units)] FROM witness_shop.publisher)
        IS DISTINCT FROM ARRAY[3,2,32]::bigint[] THEN
        RAISE EXCEPTION 'west authority changed';
    END IF;
END $$;
RESET ROLE;
REVOKE SELECT ON witness_shop.ledger FROM witness_east;
SET LOCAL ROLE witness_east;
DO $$
BEGIN
    PERFORM count(*) FROM witness_shop.caller;
    RAISE EXCEPTION 'caller view survived loss of permission';
EXCEPTION WHEN insufficient_privilege THEN NULL;
END $$;
RESET ROLE;
ROLLBACK;

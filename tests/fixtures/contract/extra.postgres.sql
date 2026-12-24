-- The relations of snapshot.postgres.json outside the schema public, for PostgreSQL 18.7.
CREATE SCHEMA extra;
CREATE TABLE extra.edge (
  id bigint PRIMARY KEY,
  t text COLLATE "C" NOT NULL,
  d text,
  p text COLLATE "POSIX",
  v varchar(10),
  ch char(5),
  i2 smallint, i4 integer,
  b boolean NOT NULL,
  f8 double precision, f4 real,
  n numeric(10,3), nu numeric, nn numeric(5,-2),
  dt date, ts timestamp, ts0 timestamp(0), tz timestamptz,
  u uuid, by bytea, j json, jb jsonb,
  g bigint GENERATED ALWAYS AS (id * 2) STORED,
  idn bigint GENERATED ALWAYS AS IDENTITY,
  k text COLLATE "C",
  nv bigint,
  arr integer[],
  ts6 timestamp(6),
  wide numeric(70,2)
);
ALTER TABLE extra.edge ADD CONSTRAINT edge_nv_not_null NOT NULL nv NOT VALID;
CREATE UNIQUE INDEX edge_k_partial ON extra.edge (k) WHERE id > 0;
CREATE UNIQUE INDEX edge_lower ON extra.edge (lower(t));
CREATE UNIQUE INDEX edge_incl ON extra.edge (i4) INCLUDE (i2);
ALTER TABLE extra.edge ADD CONSTRAINT edge_t_unique UNIQUE (t);
ALTER TABLE extra.edge ADD CONSTRAINT edge_d_unique UNIQUE NULLS NOT DISTINCT (d);
CREATE TABLE extra.child (id bigint PRIMARY KEY, edge_id bigint, edge_t text COLLATE "C");
ALTER TABLE extra.child ADD CONSTRAINT child_edge_nv FOREIGN KEY (edge_id) REFERENCES extra.edge (id) NOT VALID;
ALTER TABLE extra.child ADD CONSTRAINT child_edge_ne FOREIGN KEY (edge_t) REFERENCES extra.edge (t) NOT ENFORCED;
-- A key by a plain unique index, on which a foreign key of its own table rests.
CREATE TABLE extra.tree (id bigint NOT NULL, up bigint);
CREATE UNIQUE INDEX tree_id ON extra.tree (id);
ALTER TABLE extra.tree ADD CONSTRAINT tree_up FOREIGN KEY (up) REFERENCES extra.tree (id);
CREATE VIEW extra.v_edge AS SELECT id, t FROM extra.edge;
CREATE MATERIALIZED VIEW extra.mv AS SELECT id FROM extra.edge;
CREATE SCHEMA "o'dd\sch";
CREATE TABLE "o'dd\sch"."Mixed Case" ("Col" bigint);
CREATE TABLE extra.parent (id bigint PRIMARY KEY, a bigint NOT NULL NO INHERIT, b bigint NOT NULL,
  t text COLLATE "C", u bigint UNIQUE, r bigint REFERENCES extra.edge (id));
CREATE TABLE extra.kid () INHERITS (extra.parent);
-- Foreign tables among a relation's descendants. No statement here reads their files.
CREATE EXTENSION file_fdw;
CREATE SERVER files FOREIGN DATA WRAPPER file_fdw;
-- A partitioned table with a foreign table two levels down, beside a branch of regular partitions.
CREATE TABLE extra.events (id bigint NOT NULL, region integer NOT NULL, note text COLLATE "C" NOT NULL)
  PARTITION BY LIST (region);
CREATE TABLE extra.events_near PARTITION OF extra.events FOR VALUES IN (1) PARTITION BY LIST (id);
CREATE TABLE extra.events_near_1 PARTITION OF extra.events_near FOR VALUES IN (1);
CREATE TABLE extra.events_far PARTITION OF extra.events FOR VALUES IN (2) PARTITION BY LIST (id);
CREATE FOREIGN TABLE extra.events_remote PARTITION OF extra.events_far FOR VALUES IN (2)
  SERVER files OPTIONS (filename '/tmp/events_remote.csv', format 'csv');
-- A table whose inheritance child is a foreign table.
CREATE TABLE extra.fparent (id bigint NOT NULL, note text COLLATE "C" NOT NULL);
CREATE FOREIGN TABLE extra.fkid () INHERITS (extra.fparent)
  SERVER files OPTIONS (filename '/tmp/fkid.csv', format 'csv');
-- A key built one partition at a time, as PostgreSQL's partitioning docs show. ALTER TABLE ONLY
-- adds the parent's key with an index that stays invalid until every partition's index is attached:
-- ledger_high's is, ledger_low's is not yet; every partition's index of ledger_done is.
CREATE TABLE extra.ledger (id bigint NOT NULL, note text COLLATE "C") PARTITION BY RANGE (id);
CREATE TABLE extra.ledger_low PARTITION OF extra.ledger FOR VALUES FROM (0) TO (100);
CREATE TABLE extra.ledger_high PARTITION OF extra.ledger FOR VALUES FROM (100) TO (200);
ALTER TABLE ONLY extra.ledger ADD PRIMARY KEY (id);
ALTER TABLE extra.ledger_high ADD PRIMARY KEY (id);
ALTER INDEX extra.ledger_pkey ATTACH PARTITION extra.ledger_high_pkey;
CREATE TABLE extra.ledger_done (id bigint NOT NULL) PARTITION BY RANGE (id);
CREATE TABLE extra.ledger_done_1 PARTITION OF extra.ledger_done FOR VALUES FROM (0) TO (100);
ALTER TABLE ONLY extra.ledger_done ADD PRIMARY KEY (id);
ALTER TABLE extra.ledger_done_1 ADD PRIMARY KEY (id);
ALTER INDEX extra.ledger_done_pkey ATTACH PARTITION extra.ledger_done_1_pkey;
-- A foreign key to a partitioned table: PostgreSQL adds a constraint of its own for each partition.
CREATE TABLE extra.shelf (id bigint PRIMARY KEY) PARTITION BY RANGE (id);
CREATE TABLE extra.shelf_low PARTITION OF extra.shelf FOR VALUES FROM (0) TO (10);
CREATE TABLE extra.shelf_high PARTITION OF extra.shelf FOR VALUES FROM (10) TO (20);
CREATE TABLE extra.book (id bigint PRIMARY KEY, shelf_id bigint NOT NULL REFERENCES extra.shelf);

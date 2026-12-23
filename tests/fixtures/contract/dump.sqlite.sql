CREATE TABLE "customer" (
  "c_custkey" INTEGER NOT NULL,
  "c_name" TEXT NOT NULL,
  "c_address" TEXT NOT NULL,
  "c_nationkey" INTEGER NOT NULL,
  "c_phone" TEXT NOT NULL,
  "c_acctbal" REAL NOT NULL,
  "c_mktsegment" TEXT NOT NULL,
  "c_comment" TEXT NOT NULL,
  PRIMARY KEY ("c_custkey")
) STRICT;
CREATE TABLE edge (id INTEGER PRIMARY KEY, k TEXT UNIQUE, n TEXT NOT NULL, r REAL, bl BLOB, i INT, x ANY) STRICT;
CREATE TABLE expr (id INTEGER PRIMARY KEY, n TEXT NOT NULL) STRICT;
CREATE UNIQUE INDEX expr_n ON expr (lower(n));
CREATE TABLE filtered (id INTEGER PRIMARY KEY, k TEXT) STRICT;
CREATE INDEX filtered_k ON filtered (k) WHERE id > 0;
CREATE TABLE gen (id INTEGER PRIMARY KEY, g INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL) STRICT;
CREATE TABLE "lineitem" (
  "l_orderkey" INTEGER NOT NULL,
  "l_partkey" INTEGER NOT NULL,
  "l_suppkey" INTEGER NOT NULL,
  "l_linenumber" INTEGER NOT NULL,
  "l_quantity" REAL NOT NULL,
  "l_extendedprice" REAL NOT NULL,
  "l_discount" REAL NOT NULL,
  "l_tax" REAL NOT NULL,
  "l_returnflag" TEXT NOT NULL,
  "l_linestatus" TEXT NOT NULL,
  "l_shipdate" TEXT NOT NULL,
  "l_commitdate" TEXT NOT NULL,
  "l_receiptdate" TEXT NOT NULL,
  "l_shipinstruct" TEXT NOT NULL,
  "l_shipmode" TEXT NOT NULL,
  "l_comment" TEXT NOT NULL,
  PRIMARY KEY ("l_orderkey", "l_linenumber")
) STRICT;
CREATE TABLE loose (id INTEGER PRIMARY KEY, v VARCHAR(25), dt DATE, b BOOLEAN, nu NUMERIC, untyped);
CREATE TABLE "nation" (
  "n_nationkey" INTEGER NOT NULL,
  "n_name" TEXT NOT NULL,
  "n_regionkey" INTEGER NOT NULL,
  "n_comment" TEXT NOT NULL,
  PRIMARY KEY ("n_nationkey")
) STRICT;
CREATE TABLE "orders" (
  "o_orderkey" INTEGER NOT NULL,
  "o_custkey" INTEGER NOT NULL,
  "o_orderstatus" TEXT NOT NULL,
  "o_totalprice" REAL NOT NULL,
  "o_orderdate" TEXT NOT NULL,
  "o_orderpriority" TEXT NOT NULL,
  "o_clerk" TEXT NOT NULL,
  "o_shippriority" INTEGER NOT NULL,
  "o_comment" TEXT NOT NULL,
  PRIMARY KEY ("o_orderkey")
) STRICT;
CREATE TABLE "part" (
  "p_partkey" INTEGER NOT NULL,
  "p_name" TEXT NOT NULL,
  "p_mfgr" TEXT NOT NULL,
  "p_brand" TEXT NOT NULL,
  "p_type" TEXT NOT NULL,
  "p_size" INTEGER NOT NULL,
  "p_container" TEXT NOT NULL,
  "p_retailprice" REAL NOT NULL,
  "p_comment" TEXT NOT NULL,
  PRIMARY KEY ("p_partkey")
) STRICT;
CREATE TABLE "partsupp" (
  "ps_partkey" INTEGER NOT NULL,
  "ps_suppkey" INTEGER NOT NULL,
  "ps_availqty" INTEGER NOT NULL,
  "ps_supplycost" REAL NOT NULL,
  "ps_comment" TEXT NOT NULL,
  PRIMARY KEY ("ps_partkey", "ps_suppkey")
) STRICT;
CREATE TABLE "region" (
  "r_regionkey" INTEGER NOT NULL,
  "r_name" TEXT NOT NULL,
  "r_comment" TEXT NOT NULL,
  PRIMARY KEY ("r_regionkey")
) STRICT;
CREATE TABLE "supplier" (
  "s_suppkey" INTEGER NOT NULL,
  "s_name" TEXT NOT NULL,
  "s_address" TEXT NOT NULL,
  "s_nationkey" INTEGER NOT NULL,
  "s_phone" TEXT NOT NULL,
  "s_acctbal" REAL NOT NULL,
  "s_comment" TEXT NOT NULL,
  PRIMARY KEY ("s_suppkey")
) STRICT;
CREATE TABLE textpk (code TEXT PRIMARY KEY, parent INTEGER REFERENCES Edge, other TEXT REFERENCES wr (a)) STRICT;
CREATE VIEW v_edge AS SELECT id, k FROM edge;
CREATE TABLE wr (a TEXT, b INTEGER, PRIMARY KEY (a, b)) STRICT, WITHOUT ROWID;

CREATE SCHEMA extra;
CREATE TABLE extra.edge(id BIGINT PRIMARY KEY, t VARCHAR NOT NULL UNIQUE, i INTEGER, h HUGEINT, n DECIMAL(15,2), big DECIMAL(38,10), f DOUBLE, r FLOAT, dt DATE, ts TIMESTAMP, tz TIMESTAMP WITH TIME ZONE, b BOOLEAN, u UUID, bl BLOB, j JSON, l BIGINT[], UNIQUE(i, h));
CREATE TABLE customer(c_custkey BIGINT, c_name VARCHAR NOT NULL, c_address VARCHAR NOT NULL, c_nationkey BIGINT NOT NULL, c_phone VARCHAR NOT NULL, c_acctbal DECIMAL(15,2) NOT NULL, c_mktsegment VARCHAR NOT NULL, c_comment VARCHAR NOT NULL, PRIMARY KEY(c_custkey));
CREATE TABLE lineitem(l_orderkey BIGINT, l_partkey BIGINT NOT NULL, l_suppkey BIGINT NOT NULL, l_linenumber BIGINT, l_quantity DECIMAL(15,2) NOT NULL, l_extendedprice DECIMAL(15,2) NOT NULL, l_discount DECIMAL(15,2) NOT NULL, l_tax DECIMAL(15,2) NOT NULL, l_returnflag VARCHAR NOT NULL, l_linestatus VARCHAR NOT NULL, l_shipdate DATE NOT NULL, l_commitdate DATE NOT NULL, l_receiptdate DATE NOT NULL, l_shipinstruct VARCHAR NOT NULL, l_shipmode VARCHAR NOT NULL, l_comment VARCHAR NOT NULL, PRIMARY KEY(l_orderkey, l_linenumber));
CREATE TABLE nation(n_nationkey BIGINT, n_name VARCHAR NOT NULL, n_regionkey BIGINT NOT NULL, n_comment VARCHAR NOT NULL, PRIMARY KEY(n_nationkey));
CREATE TABLE orders(o_orderkey BIGINT, o_custkey BIGINT NOT NULL, o_orderstatus VARCHAR NOT NULL, o_totalprice DECIMAL(15,2) NOT NULL, o_orderdate DATE NOT NULL, o_orderpriority VARCHAR NOT NULL, o_clerk VARCHAR NOT NULL, o_shippriority BIGINT NOT NULL, o_comment VARCHAR NOT NULL, PRIMARY KEY(o_orderkey));
CREATE TABLE part(p_partkey BIGINT, p_name VARCHAR NOT NULL, p_mfgr VARCHAR NOT NULL, p_brand VARCHAR NOT NULL, p_type VARCHAR NOT NULL, p_size BIGINT NOT NULL, p_container VARCHAR NOT NULL, p_retailprice DECIMAL(15,2) NOT NULL, p_comment VARCHAR NOT NULL, PRIMARY KEY(p_partkey));
CREATE TABLE partsupp(ps_partkey BIGINT, ps_suppkey BIGINT, ps_availqty BIGINT NOT NULL, ps_supplycost DECIMAL(15,2) NOT NULL, ps_comment VARCHAR NOT NULL, PRIMARY KEY(ps_partkey, ps_suppkey));
CREATE TABLE region(r_regionkey BIGINT, r_name VARCHAR NOT NULL, r_comment VARCHAR NOT NULL, PRIMARY KEY(r_regionkey));
CREATE TABLE supplier(s_suppkey BIGINT, s_name VARCHAR NOT NULL, s_address VARCHAR NOT NULL, s_nationkey BIGINT NOT NULL, s_phone VARCHAR NOT NULL, s_acctbal DECIMAL(15,2) NOT NULL, s_comment VARCHAR NOT NULL, PRIMARY KEY(s_suppkey));
CREATE TABLE extra.child(id BIGINT PRIMARY KEY, edge_id BIGINT, FOREIGN KEY (edge_id) REFERENCES extra.edge(id));
CREATE VIEW extra.v_edge AS SELECT id, t FROM extra.edge;


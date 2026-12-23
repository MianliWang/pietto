--
-- PostgreSQL database dump
--

\restrict uC1BDRaeHInwKbInlGGg7jsKs4RjPSu7mhCKOmXOt9U96gwGoQz4qRMvaIJ2iS5

-- Dumped from database version 18.6 (Debian 18.6-1.pgdg12+2)
-- Dumped by pg_dump version 18.6 (Debian 18.6-1.pgdg12+2)

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: extra; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA extra;


ALTER SCHEMA extra OWNER TO postgres;

--
-- Name: o'dd\sch; Type: SCHEMA; Schema: -; Owner: postgres
--

CREATE SCHEMA "o'dd\sch";


ALTER SCHEMA "o'dd\sch" OWNER TO postgres;

--
-- Name: file_fdw; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS file_fdw WITH SCHEMA public;


--
-- Name: EXTENSION file_fdw; Type: COMMENT; Schema: -; Owner: 
--

COMMENT ON EXTENSION file_fdw IS 'foreign-data wrapper for flat file access';


--
-- Name: files; Type: SERVER; Schema: -; Owner: postgres
--

CREATE SERVER files FOREIGN DATA WRAPPER file_fdw;


ALTER SERVER files OWNER TO postgres;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: book; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.book (
    id bigint NOT NULL,
    shelf_id bigint NOT NULL
);


ALTER TABLE extra.book OWNER TO postgres;

--
-- Name: child; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.child (
    id bigint NOT NULL,
    edge_id bigint,
    edge_t text COLLATE pg_catalog."C"
);


ALTER TABLE extra.child OWNER TO postgres;

--
-- Name: edge; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.edge (
    id bigint NOT NULL,
    t text NOT NULL COLLATE pg_catalog."C",
    d text,
    p text COLLATE pg_catalog."POSIX",
    v character varying(10),
    ch character(5),
    i2 smallint,
    i4 integer,
    b boolean NOT NULL,
    f8 double precision,
    f4 real,
    n numeric(10,3),
    nu numeric,
    nn numeric(5,-2),
    dt date,
    ts timestamp without time zone,
    ts0 timestamp(0) without time zone,
    tz timestamp with time zone,
    u uuid,
    by bytea,
    j json,
    jb jsonb,
    g bigint GENERATED ALWAYS AS ((id * 2)) STORED,
    idn bigint NOT NULL,
    k text COLLATE pg_catalog."C",
    nv bigint,
    arr integer[],
    ts6 timestamp(6) without time zone,
    wide numeric(70,2)
);


ALTER TABLE extra.edge OWNER TO postgres;

--
-- Name: edge_idn_seq; Type: SEQUENCE; Schema: extra; Owner: postgres
--

ALTER TABLE extra.edge ALTER COLUMN idn ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME extra.edge_idn_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: events; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.events (
    id bigint NOT NULL,
    region integer NOT NULL,
    note text NOT NULL COLLATE pg_catalog."C"
)
PARTITION BY LIST (region);


ALTER TABLE extra.events OWNER TO postgres;

--
-- Name: events_far; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.events_far (
    id bigint CONSTRAINT events_id_not_null NOT NULL,
    region integer CONSTRAINT events_region_not_null NOT NULL,
    note text CONSTRAINT events_note_not_null NOT NULL COLLATE pg_catalog."C"
)
PARTITION BY LIST (id);


ALTER TABLE extra.events_far OWNER TO postgres;

--
-- Name: events_near; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.events_near (
    id bigint CONSTRAINT events_id_not_null NOT NULL,
    region integer CONSTRAINT events_region_not_null NOT NULL,
    note text CONSTRAINT events_note_not_null NOT NULL COLLATE pg_catalog."C"
)
PARTITION BY LIST (id);


ALTER TABLE extra.events_near OWNER TO postgres;

--
-- Name: events_near_1; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.events_near_1 (
    id bigint CONSTRAINT events_id_not_null NOT NULL,
    region integer CONSTRAINT events_region_not_null NOT NULL,
    note text CONSTRAINT events_note_not_null NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE extra.events_near_1 OWNER TO postgres;

--
-- Name: events_remote; Type: FOREIGN TABLE; Schema: extra; Owner: postgres
--

CREATE FOREIGN TABLE extra.events_remote (
    id bigint CONSTRAINT events_id_not_null NOT NULL,
    region integer CONSTRAINT events_region_not_null NOT NULL,
    note text CONSTRAINT events_note_not_null NOT NULL COLLATE pg_catalog."C"
)
SERVER files
OPTIONS (
    filename '/tmp/events_remote.csv',
    format 'csv'
);


ALTER FOREIGN TABLE extra.events_remote OWNER TO postgres;

--
-- Name: fparent; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.fparent (
    id bigint NOT NULL,
    note text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE extra.fparent OWNER TO postgres;

--
-- Name: fkid; Type: FOREIGN TABLE; Schema: extra; Owner: postgres
--

CREATE FOREIGN TABLE extra.fkid (
)
INHERITS (extra.fparent)
SERVER files
OPTIONS (
    filename '/tmp/fkid.csv',
    format 'csv'
);


ALTER FOREIGN TABLE extra.fkid OWNER TO postgres;

--
-- Name: parent; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.parent (
    id bigint NOT NULL,
    a bigint NOT NULL NO INHERIT,
    b bigint NOT NULL,
    t text COLLATE pg_catalog."C",
    u bigint,
    r bigint
);


ALTER TABLE extra.parent OWNER TO postgres;

--
-- Name: kid; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.kid (
)
INHERITS (extra.parent);


ALTER TABLE extra.kid OWNER TO postgres;

--
-- Name: ledger; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.ledger (
    id bigint NOT NULL,
    note text COLLATE pg_catalog."C"
)
PARTITION BY RANGE (id);


ALTER TABLE extra.ledger OWNER TO postgres;

--
-- Name: ledger_done; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.ledger_done (
    id bigint NOT NULL
)
PARTITION BY RANGE (id);


ALTER TABLE extra.ledger_done OWNER TO postgres;

--
-- Name: ledger_done_1; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.ledger_done_1 (
    id bigint CONSTRAINT ledger_done_id_not_null NOT NULL
);


ALTER TABLE extra.ledger_done_1 OWNER TO postgres;

--
-- Name: ledger_high; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.ledger_high (
    id bigint CONSTRAINT ledger_id_not_null NOT NULL,
    note text COLLATE pg_catalog."C"
);


ALTER TABLE extra.ledger_high OWNER TO postgres;

--
-- Name: ledger_low; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.ledger_low (
    id bigint CONSTRAINT ledger_id_not_null NOT NULL,
    note text COLLATE pg_catalog."C"
);


ALTER TABLE extra.ledger_low OWNER TO postgres;

--
-- Name: mv; Type: MATERIALIZED VIEW; Schema: extra; Owner: postgres
--

CREATE MATERIALIZED VIEW extra.mv AS
 SELECT id
   FROM extra.edge
  WITH NO DATA;


ALTER MATERIALIZED VIEW extra.mv OWNER TO postgres;

--
-- Name: shelf; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.shelf (
    id bigint NOT NULL
)
PARTITION BY RANGE (id);


ALTER TABLE extra.shelf OWNER TO postgres;

--
-- Name: shelf_high; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.shelf_high (
    id bigint CONSTRAINT shelf_id_not_null NOT NULL
);


ALTER TABLE extra.shelf_high OWNER TO postgres;

--
-- Name: shelf_low; Type: TABLE; Schema: extra; Owner: postgres
--

CREATE TABLE extra.shelf_low (
    id bigint CONSTRAINT shelf_id_not_null NOT NULL
);


ALTER TABLE extra.shelf_low OWNER TO postgres;

--
-- Name: v_edge; Type: VIEW; Schema: extra; Owner: postgres
--

CREATE VIEW extra.v_edge AS
 SELECT id,
    t
   FROM extra.edge;


ALTER VIEW extra.v_edge OWNER TO postgres;

--
-- Name: Mixed Case; Type: TABLE; Schema: o'dd\sch; Owner: postgres
--

CREATE TABLE "o'dd\sch"."Mixed Case" (
    "Col" bigint
);


ALTER TABLE "o'dd\sch"."Mixed Case" OWNER TO postgres;

--
-- Name: customer; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.customer (
    c_custkey bigint NOT NULL,
    c_name text NOT NULL COLLATE pg_catalog."C",
    c_address text NOT NULL COLLATE pg_catalog."C",
    c_nationkey bigint NOT NULL,
    c_phone text NOT NULL COLLATE pg_catalog."C",
    c_acctbal numeric(15,2) NOT NULL,
    c_mktsegment text NOT NULL COLLATE pg_catalog."C",
    c_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.customer OWNER TO postgres;

--
-- Name: lineitem; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.lineitem (
    l_orderkey bigint NOT NULL,
    l_partkey bigint NOT NULL,
    l_suppkey bigint NOT NULL,
    l_linenumber bigint NOT NULL,
    l_quantity numeric(15,2) NOT NULL,
    l_extendedprice numeric(15,2) NOT NULL,
    l_discount numeric(15,2) NOT NULL,
    l_tax numeric(15,2) NOT NULL,
    l_returnflag text NOT NULL COLLATE pg_catalog."C",
    l_linestatus text NOT NULL COLLATE pg_catalog."C",
    l_shipdate date NOT NULL,
    l_commitdate date NOT NULL,
    l_receiptdate date NOT NULL,
    l_shipinstruct text NOT NULL COLLATE pg_catalog."C",
    l_shipmode text NOT NULL COLLATE pg_catalog."C",
    l_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.lineitem OWNER TO postgres;

--
-- Name: nation; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.nation (
    n_nationkey bigint NOT NULL,
    n_name text NOT NULL COLLATE pg_catalog."C",
    n_regionkey bigint NOT NULL,
    n_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.nation OWNER TO postgres;

--
-- Name: orders; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.orders (
    o_orderkey bigint NOT NULL,
    o_custkey bigint NOT NULL,
    o_orderstatus text NOT NULL COLLATE pg_catalog."C",
    o_totalprice numeric(15,2) NOT NULL,
    o_orderdate date NOT NULL,
    o_orderpriority text NOT NULL COLLATE pg_catalog."C",
    o_clerk text NOT NULL COLLATE pg_catalog."C",
    o_shippriority bigint NOT NULL,
    o_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.orders OWNER TO postgres;

--
-- Name: part; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.part (
    p_partkey bigint NOT NULL,
    p_name text NOT NULL COLLATE pg_catalog."C",
    p_mfgr text NOT NULL COLLATE pg_catalog."C",
    p_brand text NOT NULL COLLATE pg_catalog."C",
    p_type text NOT NULL COLLATE pg_catalog."C",
    p_size bigint NOT NULL,
    p_container text NOT NULL COLLATE pg_catalog."C",
    p_retailprice numeric(15,2) NOT NULL,
    p_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.part OWNER TO postgres;

--
-- Name: partsupp; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.partsupp (
    ps_partkey bigint NOT NULL,
    ps_suppkey bigint NOT NULL,
    ps_availqty bigint NOT NULL,
    ps_supplycost numeric(15,2) NOT NULL,
    ps_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.partsupp OWNER TO postgres;

--
-- Name: region; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.region (
    r_regionkey bigint NOT NULL,
    r_name text NOT NULL COLLATE pg_catalog."C",
    r_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.region OWNER TO postgres;

--
-- Name: supplier; Type: TABLE; Schema: public; Owner: postgres
--

CREATE TABLE public.supplier (
    s_suppkey bigint NOT NULL,
    s_name text NOT NULL COLLATE pg_catalog."C",
    s_address text NOT NULL COLLATE pg_catalog."C",
    s_nationkey bigint NOT NULL,
    s_phone text NOT NULL COLLATE pg_catalog."C",
    s_acctbal numeric(15,2) NOT NULL,
    s_comment text NOT NULL COLLATE pg_catalog."C"
);


ALTER TABLE public.supplier OWNER TO postgres;

--
-- Name: events_far; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.events ATTACH PARTITION extra.events_far FOR VALUES IN (2);


--
-- Name: events_near; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.events ATTACH PARTITION extra.events_near FOR VALUES IN (1);


--
-- Name: events_near_1; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.events_near ATTACH PARTITION extra.events_near_1 FOR VALUES IN ('1');


--
-- Name: events_remote; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.events_far ATTACH PARTITION extra.events_remote FOR VALUES IN ('2');


--
-- Name: ledger_done_1; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger_done ATTACH PARTITION extra.ledger_done_1 FOR VALUES FROM ('0') TO ('100');


--
-- Name: ledger_high; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger ATTACH PARTITION extra.ledger_high FOR VALUES FROM ('100') TO ('200');


--
-- Name: ledger_low; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger ATTACH PARTITION extra.ledger_low FOR VALUES FROM ('0') TO ('100');


--
-- Name: shelf_high; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.shelf ATTACH PARTITION extra.shelf_high FOR VALUES FROM ('10') TO ('20');


--
-- Name: shelf_low; Type: TABLE ATTACH; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.shelf ATTACH PARTITION extra.shelf_low FOR VALUES FROM ('0') TO ('10');


--
-- Name: book book_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.book
    ADD CONSTRAINT book_pkey PRIMARY KEY (id);


--
-- Name: child child_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.child
    ADD CONSTRAINT child_pkey PRIMARY KEY (id);


--
-- Name: edge edge_d_unique; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.edge
    ADD CONSTRAINT edge_d_unique UNIQUE NULLS NOT DISTINCT (d);


--
-- Name: edge edge_nv_not_null; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE extra.edge
    ADD CONSTRAINT edge_nv_not_null NOT NULL nv NOT VALID;


--
-- Name: edge edge_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.edge
    ADD CONSTRAINT edge_pkey PRIMARY KEY (id);


--
-- Name: edge edge_t_unique; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.edge
    ADD CONSTRAINT edge_t_unique UNIQUE (t);


--
-- Name: ledger_done ledger_done_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger_done
    ADD CONSTRAINT ledger_done_pkey PRIMARY KEY (id);


--
-- Name: ledger_done_1 ledger_done_1_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger_done_1
    ADD CONSTRAINT ledger_done_1_pkey PRIMARY KEY (id);


--
-- Name: ledger ledger_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger
    ADD CONSTRAINT ledger_pkey PRIMARY KEY (id);


--
-- Name: ledger_high ledger_high_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.ledger_high
    ADD CONSTRAINT ledger_high_pkey PRIMARY KEY (id);


--
-- Name: parent parent_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.parent
    ADD CONSTRAINT parent_pkey PRIMARY KEY (id);


--
-- Name: parent parent_u_key; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.parent
    ADD CONSTRAINT parent_u_key UNIQUE (u);


--
-- Name: shelf shelf_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.shelf
    ADD CONSTRAINT shelf_pkey PRIMARY KEY (id);


--
-- Name: shelf_high shelf_high_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.shelf_high
    ADD CONSTRAINT shelf_high_pkey PRIMARY KEY (id);


--
-- Name: shelf_low shelf_low_pkey; Type: CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.shelf_low
    ADD CONSTRAINT shelf_low_pkey PRIMARY KEY (id);


--
-- Name: customer customer_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.customer
    ADD CONSTRAINT customer_pkey PRIMARY KEY (c_custkey);


--
-- Name: lineitem lineitem_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.lineitem
    ADD CONSTRAINT lineitem_pkey PRIMARY KEY (l_orderkey, l_linenumber);


--
-- Name: nation nation_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.nation
    ADD CONSTRAINT nation_pkey PRIMARY KEY (n_nationkey);


--
-- Name: orders orders_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT orders_pkey PRIMARY KEY (o_orderkey);


--
-- Name: part part_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.part
    ADD CONSTRAINT part_pkey PRIMARY KEY (p_partkey);


--
-- Name: partsupp partsupp_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.partsupp
    ADD CONSTRAINT partsupp_pkey PRIMARY KEY (ps_partkey, ps_suppkey);


--
-- Name: region region_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.region
    ADD CONSTRAINT region_pkey PRIMARY KEY (r_regionkey);


--
-- Name: supplier supplier_pkey; Type: CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.supplier
    ADD CONSTRAINT supplier_pkey PRIMARY KEY (s_suppkey);


--
-- Name: edge_incl; Type: INDEX; Schema: extra; Owner: postgres
--

CREATE UNIQUE INDEX edge_incl ON extra.edge USING btree (i4) INCLUDE (i2);


--
-- Name: edge_k_partial; Type: INDEX; Schema: extra; Owner: postgres
--

CREATE UNIQUE INDEX edge_k_partial ON extra.edge USING btree (k) WHERE (id > 0);


--
-- Name: edge_lower; Type: INDEX; Schema: extra; Owner: postgres
--

CREATE UNIQUE INDEX edge_lower ON extra.edge USING btree (lower(t));


--
-- Name: ledger_done_1_pkey; Type: INDEX ATTACH; Schema: extra; Owner: postgres
--

ALTER INDEX extra.ledger_done_pkey ATTACH PARTITION extra.ledger_done_1_pkey;


--
-- Name: ledger_high_pkey; Type: INDEX ATTACH; Schema: extra; Owner: postgres
--

ALTER INDEX extra.ledger_pkey ATTACH PARTITION extra.ledger_high_pkey;


--
-- Name: shelf_high_pkey; Type: INDEX ATTACH; Schema: extra; Owner: postgres
--

ALTER INDEX extra.shelf_pkey ATTACH PARTITION extra.shelf_high_pkey;


--
-- Name: shelf_low_pkey; Type: INDEX ATTACH; Schema: extra; Owner: postgres
--

ALTER INDEX extra.shelf_pkey ATTACH PARTITION extra.shelf_low_pkey;


--
-- Name: book book_shelf_id_fkey; Type: FK CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.book
    ADD CONSTRAINT book_shelf_id_fkey FOREIGN KEY (shelf_id) REFERENCES extra.shelf(id);


--
-- Name: child child_edge_ne; Type: FK CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.child
    ADD CONSTRAINT child_edge_ne FOREIGN KEY (edge_t) REFERENCES extra.edge(t) NOT ENFORCED;


--
-- Name: child child_edge_nv; Type: FK CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.child
    ADD CONSTRAINT child_edge_nv FOREIGN KEY (edge_id) REFERENCES extra.edge(id) NOT VALID;


--
-- Name: parent parent_r_fkey; Type: FK CONSTRAINT; Schema: extra; Owner: postgres
--

ALTER TABLE ONLY extra.parent
    ADD CONSTRAINT parent_r_fkey FOREIGN KEY (r) REFERENCES extra.edge(id);


--
-- Name: customer fk_customer_c_nationkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.customer
    ADD CONSTRAINT fk_customer_c_nationkey FOREIGN KEY (c_nationkey) REFERENCES public.nation(n_nationkey);


--
-- Name: lineitem fk_lineitem_l_orderkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.lineitem
    ADD CONSTRAINT fk_lineitem_l_orderkey FOREIGN KEY (l_orderkey) REFERENCES public.orders(o_orderkey);


--
-- Name: lineitem fk_lineitem_l_partkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.lineitem
    ADD CONSTRAINT fk_lineitem_l_partkey FOREIGN KEY (l_partkey) REFERENCES public.part(p_partkey);


--
-- Name: lineitem fk_lineitem_l_partkey_l_suppkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.lineitem
    ADD CONSTRAINT fk_lineitem_l_partkey_l_suppkey FOREIGN KEY (l_partkey, l_suppkey) REFERENCES public.partsupp(ps_partkey, ps_suppkey);


--
-- Name: lineitem fk_lineitem_l_suppkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.lineitem
    ADD CONSTRAINT fk_lineitem_l_suppkey FOREIGN KEY (l_suppkey) REFERENCES public.supplier(s_suppkey);


--
-- Name: nation fk_nation_n_regionkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.nation
    ADD CONSTRAINT fk_nation_n_regionkey FOREIGN KEY (n_regionkey) REFERENCES public.region(r_regionkey);


--
-- Name: orders fk_orders_o_custkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.orders
    ADD CONSTRAINT fk_orders_o_custkey FOREIGN KEY (o_custkey) REFERENCES public.customer(c_custkey);


--
-- Name: partsupp fk_partsupp_ps_partkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.partsupp
    ADD CONSTRAINT fk_partsupp_ps_partkey FOREIGN KEY (ps_partkey) REFERENCES public.part(p_partkey);


--
-- Name: partsupp fk_partsupp_ps_suppkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.partsupp
    ADD CONSTRAINT fk_partsupp_ps_suppkey FOREIGN KEY (ps_suppkey) REFERENCES public.supplier(s_suppkey);


--
-- Name: supplier fk_supplier_s_nationkey; Type: FK CONSTRAINT; Schema: public; Owner: postgres
--

ALTER TABLE ONLY public.supplier
    ADD CONSTRAINT fk_supplier_s_nationkey FOREIGN KEY (s_nationkey) REFERENCES public.nation(n_nationkey);


--
-- PostgreSQL database dump complete
--

\unrestrict uC1BDRaeHInwKbInlGGg7jsKs4RjPSu7mhCKOmXOt9U96gwGoQz4qRMvaIJ2iS5


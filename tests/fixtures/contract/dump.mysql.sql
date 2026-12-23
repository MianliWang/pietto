-- MySQL dump 10.13  Distrib 8.4.12, for Linux (x86_64)
--
-- Host: localhost    Database: tpch
-- ------------------------------------------------------
-- Server version	8.4.12

/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;
/*!40101 SET @OLD_CHARACTER_SET_RESULTS=@@CHARACTER_SET_RESULTS */;
/*!40101 SET @OLD_COLLATION_CONNECTION=@@COLLATION_CONNECTION */;
/*!50503 SET NAMES utf8mb4 */;
/*!40103 SET @OLD_TIME_ZONE=@@TIME_ZONE */;
/*!40103 SET TIME_ZONE='+00:00' */;
/*!40014 SET @OLD_UNIQUE_CHECKS=@@UNIQUE_CHECKS, UNIQUE_CHECKS=0 */;
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;
/*!40101 SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO' */;
/*!40111 SET @OLD_SQL_NOTES=@@SQL_NOTES, SQL_NOTES=0 */;

--
-- Current Database: `tpch`
--

CREATE DATABASE /*!32312 IF NOT EXISTS*/ `tpch` /*!40100 DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci */ /*!80016 DEFAULT ENCRYPTION='N' */;

USE `tpch`;

--
-- Table structure for table `customer`
--

DROP TABLE IF EXISTS `customer`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `customer` (
  `c_custkey` bigint NOT NULL,
  `c_name` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `c_address` varchar(40) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `c_nationkey` bigint NOT NULL,
  `c_phone` varchar(15) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `c_acctbal` decimal(15,2) NOT NULL,
  `c_mktsegment` varchar(10) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `c_comment` varchar(117) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`c_custkey`),
  KEY `fk_customer_c_nationkey` (`c_nationkey`),
  CONSTRAINT `fk_customer_c_nationkey` FOREIGN KEY (`c_nationkey`) REFERENCES `nation` (`n_nationkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `lineitem`
--

DROP TABLE IF EXISTS `lineitem`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `lineitem` (
  `l_orderkey` bigint NOT NULL,
  `l_partkey` bigint NOT NULL,
  `l_suppkey` bigint NOT NULL,
  `l_linenumber` bigint NOT NULL,
  `l_quantity` decimal(15,2) NOT NULL,
  `l_extendedprice` decimal(15,2) NOT NULL,
  `l_discount` decimal(15,2) NOT NULL,
  `l_tax` decimal(15,2) NOT NULL,
  `l_returnflag` varchar(1) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `l_linestatus` varchar(1) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `l_shipdate` date NOT NULL,
  `l_commitdate` date NOT NULL,
  `l_receiptdate` date NOT NULL,
  `l_shipinstruct` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `l_shipmode` varchar(10) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `l_comment` varchar(44) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`l_orderkey`,`l_linenumber`),
  KEY `fk_lineitem_l_suppkey` (`l_suppkey`),
  KEY `fk_lineitem_l_partkey_l_suppkey` (`l_partkey`,`l_suppkey`),
  CONSTRAINT `fk_lineitem_l_orderkey` FOREIGN KEY (`l_orderkey`) REFERENCES `orders` (`o_orderkey`),
  CONSTRAINT `fk_lineitem_l_partkey` FOREIGN KEY (`l_partkey`) REFERENCES `part` (`p_partkey`),
  CONSTRAINT `fk_lineitem_l_partkey_l_suppkey` FOREIGN KEY (`l_partkey`, `l_suppkey`) REFERENCES `partsupp` (`ps_partkey`, `ps_suppkey`),
  CONSTRAINT `fk_lineitem_l_suppkey` FOREIGN KEY (`l_suppkey`) REFERENCES `supplier` (`s_suppkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `nation`
--

DROP TABLE IF EXISTS `nation`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `nation` (
  `n_nationkey` bigint NOT NULL,
  `n_name` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `n_regionkey` bigint NOT NULL,
  `n_comment` varchar(152) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`n_nationkey`),
  KEY `fk_nation_n_regionkey` (`n_regionkey`),
  CONSTRAINT `fk_nation_n_regionkey` FOREIGN KEY (`n_regionkey`) REFERENCES `region` (`r_regionkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `orders`
--

DROP TABLE IF EXISTS `orders`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `orders` (
  `o_orderkey` bigint NOT NULL,
  `o_custkey` bigint NOT NULL,
  `o_orderstatus` varchar(1) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `o_totalprice` decimal(15,2) NOT NULL,
  `o_orderdate` date NOT NULL,
  `o_orderpriority` varchar(15) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `o_clerk` varchar(15) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `o_shippriority` bigint NOT NULL,
  `o_comment` varchar(79) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`o_orderkey`),
  KEY `fk_orders_o_custkey` (`o_custkey`),
  CONSTRAINT `fk_orders_o_custkey` FOREIGN KEY (`o_custkey`) REFERENCES `customer` (`c_custkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `part`
--

DROP TABLE IF EXISTS `part`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `part` (
  `p_partkey` bigint NOT NULL,
  `p_name` varchar(55) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `p_mfgr` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `p_brand` varchar(10) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `p_type` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `p_size` bigint NOT NULL,
  `p_container` varchar(10) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `p_retailprice` decimal(15,2) NOT NULL,
  `p_comment` varchar(23) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`p_partkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `partsupp`
--

DROP TABLE IF EXISTS `partsupp`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `partsupp` (
  `ps_partkey` bigint NOT NULL,
  `ps_suppkey` bigint NOT NULL,
  `ps_availqty` bigint NOT NULL,
  `ps_supplycost` decimal(15,2) NOT NULL,
  `ps_comment` varchar(199) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`ps_partkey`,`ps_suppkey`),
  KEY `fk_partsupp_ps_suppkey` (`ps_suppkey`),
  CONSTRAINT `fk_partsupp_ps_partkey` FOREIGN KEY (`ps_partkey`) REFERENCES `part` (`p_partkey`),
  CONSTRAINT `fk_partsupp_ps_suppkey` FOREIGN KEY (`ps_suppkey`) REFERENCES `supplier` (`s_suppkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `region`
--

DROP TABLE IF EXISTS `region`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `region` (
  `r_regionkey` bigint NOT NULL,
  `r_name` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `r_comment` varchar(152) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`r_regionkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `supplier`
--

DROP TABLE IF EXISTS `supplier`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `supplier` (
  `s_suppkey` bigint NOT NULL,
  `s_name` varchar(25) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `s_address` varchar(40) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `s_nationkey` bigint NOT NULL,
  `s_phone` varchar(15) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `s_acctbal` decimal(15,2) NOT NULL,
  `s_comment` varchar(101) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  PRIMARY KEY (`s_suppkey`),
  KEY `fk_supplier_s_nationkey` (`s_nationkey`),
  CONSTRAINT `fk_supplier_s_nationkey` FOREIGN KEY (`s_nationkey`) REFERENCES `nation` (`n_nationkey`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Current Database: `extra`
--

CREATE DATABASE /*!32312 IF NOT EXISTS*/ `extra` /*!40100 DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci */ /*!80016 DEFAULT ENCRYPTION='N' */;

USE `extra`;

--
-- Table structure for table `child`
--

DROP TABLE IF EXISTS `child`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `child` (
  `id` bigint NOT NULL,
  `edge_id` bigint DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `child_edge` (`edge_id`),
  CONSTRAINT `child_ibfk_1` FOREIGN KEY (`edge_id`) REFERENCES `edge` (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Table structure for table `edge`
--

DROP TABLE IF EXISTS `edge`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `edge` (
  `id` bigint NOT NULL,
  `t` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  `d` varchar(10) DEFAULT NULL,
  `c` char(3) DEFAULT NULL,
  `tx` text,
  `ti` tinyint(1) DEFAULT NULL,
  `b` tinyint(1) DEFAULT NULL,
  `si` smallint DEFAULT NULL,
  `i` int DEFAULT NULL,
  `mi` mediumint DEFAULT NULL,
  `bu` bigint unsigned DEFAULT NULL,
  `f` float DEFAULT NULL,
  `db` double DEFAULT NULL,
  `n` decimal(10,3) DEFAULT NULL,
  `dt` date DEFAULT NULL,
  `d6` datetime(6) DEFAULT NULL,
  `d0` datetime DEFAULT NULL,
  `ts` timestamp(6) NULL DEFAULT NULL,
  `j` json DEFAULT NULL,
  `bl` blob,
  `vb` varbinary(32) DEFAULT NULL,
  `bn` binary(16) DEFAULT NULL,
  `g` int GENERATED ALWAYS AS ((`i` * 2)) VIRTUAL,
  `k` varchar(40) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin DEFAULT NULL,
  `l1` varchar(10) CHARACTER SET latin1 COLLATE latin1_swedish_ci DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk` (`k`),
  UNIQUE KEY `utwo` (`si`,`i`),
  UNIQUE KEY `uexpr` (((`i` + 1))),
  UNIQUE KEY `upre` (`k`(5))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Temporary view structure for view `v_edge`
--

DROP TABLE IF EXISTS `v_edge`;
/*!50001 DROP VIEW IF EXISTS `v_edge`*/;
SET @saved_cs_client     = @@character_set_client;
/*!50503 SET character_set_client = utf8mb4 */;
/*!50001 CREATE VIEW `v_edge` AS SELECT 
 1 AS `id`,
 1 AS `ci`,
 1 AS `t`*/;
SET character_set_client = @saved_cs_client;

--
-- Current Database: `tpch`
--

USE `tpch`;

--
-- Current Database: `extra`
--

USE `extra`;

--
-- Final view structure for view `v_edge`
--

/*!50001 DROP VIEW IF EXISTS `v_edge`*/;
/*!50001 SET @saved_cs_client          = @@character_set_client */;
/*!50001 SET @saved_cs_results         = @@character_set_results */;
/*!50001 SET @saved_col_connection     = @@collation_connection */;
/*!50001 SET character_set_client      = utf8mb4 */;
/*!50001 SET character_set_results     = utf8mb4 */;
/*!50001 SET collation_connection      = utf8mb4_0900_ai_ci */;
/*!50001 CREATE ALGORITHM=UNDEFINED */
/*!50013 DEFINER=`root`@`localhost` SQL SECURITY DEFINER */
/*!50001 VIEW `v_edge` AS select `edge`.`id` AS `id`,coalesce(`edge`.`i`,0) AS `ci`,`edge`.`t` AS `t` from `edge` */;
/*!50001 SET character_set_client      = @saved_cs_client */;
/*!50001 SET character_set_results     = @saved_cs_results */;
/*!50001 SET collation_connection      = @saved_col_connection */;
/*!40103 SET TIME_ZONE=@OLD_TIME_ZONE */;

/*!40101 SET SQL_MODE=@OLD_SQL_MODE */;
/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */;
/*!40014 SET UNIQUE_CHECKS=@OLD_UNIQUE_CHECKS */;
/*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;
/*!40101 SET CHARACTER_SET_RESULTS=@OLD_CHARACTER_SET_RESULTS */;
/*!40101 SET COLLATION_CONNECTION=@OLD_COLLATION_CONNECTION */;
/*!40111 SET SQL_NOTES=@OLD_SQL_NOTES */;

-- Dump completed on 2026-12-22  4:17:50

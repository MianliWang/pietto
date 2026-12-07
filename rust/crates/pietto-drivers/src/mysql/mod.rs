//! The `mysql_rows` route's driver: mysql-connector-python 26.10.0's pure
//! `MySQLConnection` as Pietto uses it.

pub mod conn;
pub mod conversion;
pub mod errors;
pub mod protocol;
pub mod tls;
#[rustfmt::skip]
pub mod tables;

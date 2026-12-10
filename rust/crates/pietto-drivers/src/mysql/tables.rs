// Generated from mysql-connector-python 26.10.0, the driver 0.2.3 ran, and kept by hand since.

/// `mysql.connector.errors._ERROR_EXCEPTIONS`: errno -> exception class name, sorted.
pub const ERROR_EXCEPTIONS: &[(u16, &str)] = &[
    (1210, "ProgrammingError"),
    (1243, "ProgrammingError"),
    (2002, "InterfaceError"),
    (2013, "OperationalError"),
    (2026, "InterfaceError"),
    (2049, "NotSupportedError"),
    (2055, "OperationalError"),
    (2061, "InterfaceError"),
];

/// `_SQLSTATE_CLASS_EXCEPTION`: SQLSTATE class -> exception class name.
pub const SQLSTATE_CLASS_EXCEPTION: &[(&str, &str)] = &[
    ("02", "DataError"),
    ("07", "DatabaseError"),
    ("08", "OperationalError"),
    ("0A", "NotSupportedError"),
    ("21", "DataError"),
    ("22", "DataError"),
    ("23", "IntegrityError"),
    ("24", "ProgrammingError"),
    ("25", "ProgrammingError"),
    ("26", "ProgrammingError"),
    ("27", "ProgrammingError"),
    ("28", "ProgrammingError"),
    ("2A", "ProgrammingError"),
    ("2B", "DatabaseError"),
    ("2C", "ProgrammingError"),
    ("2D", "DatabaseError"),
    ("2E", "DatabaseError"),
    ("33", "DatabaseError"),
    ("34", "ProgrammingError"),
    ("35", "ProgrammingError"),
    ("37", "ProgrammingError"),
    ("3C", "ProgrammingError"),
    ("3D", "ProgrammingError"),
    ("3F", "ProgrammingError"),
    ("40", "InternalError"),
    ("42", "ProgrammingError"),
    ("44", "InternalError"),
    ("HZ", "OperationalError"),
    ("XA", "IntegrityError"),
    ("0K", "OperationalError"),
    ("HY", "DatabaseError"),
];

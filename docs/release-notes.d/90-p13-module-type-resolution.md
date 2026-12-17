### Check module type resolution before using declarations

The project checker now reports an internal resolution error if a type alias
loses its symbol or declaration during analysis. It also checks the module
records used to resolve source shapes. Source diagnostics for unknown types,
ambiguous declarations and alias cycles keep their order and locations.

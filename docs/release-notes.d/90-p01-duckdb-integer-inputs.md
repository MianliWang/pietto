### Check full-range DuckDB integers without a second scan

After checking the Arrow type, array validity and nullability, the DuckDB
reader can establish the full signed 64-bit range from the type itself.
Each source that declares a narrower range still checks its values, even
when several sources use the same input column. Input copying and key
verification are unchanged.

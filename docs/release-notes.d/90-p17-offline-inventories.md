### Review dependency inventories offline

The source checkout can generate and recheck CycloneDX 1.6 inventories for
both Rust workspaces, the Python lock and each native wheel target. The
target graphs are projections. Supplied wheel hashes are recorded separately
and do not verify native features.
Use `scripts/supply_chain.py --compare BEFORE AFTER` to review dependency,
version and digest changes separately for each lock and target. See
`docs/supply-chain.md` for the scope of each graph. The release file set
stays unchanged.

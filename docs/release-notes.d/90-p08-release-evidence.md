### Check the local validation record before publication

The release operator supplies `--gate2-run` alongside `--gate2-wheel`.
The offline preflight checks the commit, tree, installed wheel, test
counts and final result. A successful check writes a local `gate2.json`
for review. The published wheels and checksums are unchanged.

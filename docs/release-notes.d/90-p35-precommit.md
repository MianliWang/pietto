### Check Python types and query replay before committing

`make precommit` now runs the full validation commands for Python package
and test typing. It also exercises compiled query replay on the development
wheel, including integer sort keys and the recovery boundary. It checks
the conformance register, the CI sample and synthetic target receipts before
the full corpus run.

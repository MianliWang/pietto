### ADBC without adbc-driver-manager

`pietto[execute-postgres-adbc]` no longer pins `adbc-driver-manager`: the
`postgres_adbc` route loads the driver library of the pinned
`adbc-driver-postgresql==1.13.0` with the ADBC driver manager built into the
wheel, finds the driver package without importing it, and neither checks
nor imports `adbc_driver_manager`. The driver package still installs its
own `adbc-driver-manager` dependency, of whatever version it accepts, where
`0.2.3` refused any version but `1.13.0` with `PIE-R2002`
`POSTGRES_ADBC_DRIVER_PROFILE`. A shadowing `adbc_driver_postgresql` package
is still refused with that code, now before it is imported, and the driver
library must still be the file that the pinned distribution's `RECORD`
lists.

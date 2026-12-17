### Check ADBC handle types at compile time

Rust now derives which PostgreSQL ADBC handles can move between threads
from their fields and the pinned driver bindings. This removes five manual
`unsafe` implementations. Connection ownership, cancellation and the driver
interface are unchanged. The crate graph check also flags module-wide
exceptions to the unsafe code lint in the three FFI crates.

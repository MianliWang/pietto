//! `pietto-emit`: generated skeleton (tools/skeleton, Pietto 191f0eed).
#![forbid(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

/// `Debug` that names the type only, for nodes holding plan objects (the plan's types have
/// none); declared before the modules so every one of them can use it.
macro_rules! name_debug {
    ($($t:ty),* $(,)?) => {
        $(impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($t))
            }
        })*
    };
}

pub mod _project;
pub mod frames;
pub mod moved;
pub mod ports;
pub mod py;

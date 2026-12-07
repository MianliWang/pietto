//! `pietto-interop`: `pietto.interop` (Pietto 191f0eed), the alpha adapters from one open
//! `ResultBatch` to one pandas, Polars, NumPy, SciPy or Matplotlib object.
//!
//! This crate holds every check, its fixed order and every refusal text. The PyO3 shell
//! implements [`interop::_common::Host`]: the one PyArrow read of the batch, the target
//! imports and the library calls, which only the interpreter can make (blueprint 2.7a:
//! interop as today, the data path stays PyArrow's).
#![forbid(unsafe_code)]

pub mod interop;
pub mod pyarrow;

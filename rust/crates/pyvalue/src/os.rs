//! `os.urandom`: bytes from the OS CSPRNG (`getrandom(2)` on Linux, `ProcessPrng` on Windows),
//! the sources CPython 3.13 reads.

/// `os.urandom(size)`.
///
/// ```
/// assert_eq!(pyvalue::os::urandom(16).unwrap().len(), 16);
/// ```
///
/// # Errors
/// The OS error (`OSError`) when the CSPRNG fails.
pub fn urandom(size: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0_u8; size];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

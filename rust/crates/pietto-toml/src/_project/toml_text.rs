//! `pietto._project.toml_text`: the one tomllib boundary of project
//! configurations and package manifests.

use crate::tomllib;
use crate::value::Table;

/// What `load_toml_text` raises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// `TomlTextError`; the message is `str(error)`.
    TomlText(String),
    /// `RecursionError`, which callers report as a resource limit.
    Recursion,
}

/// `load_toml_text(text)`: parse TOML text, refusing every refusal of its
/// value as `TomlTextError`.
///
/// tomllib reports invalid TOML as `TOMLDecodeError`, but a decimal integer
/// longer than 4300 digits as the plain `ValueError` of `int()`, whose advice
/// to call a Python function is cut. Nesting deeper than the recursion limit
/// stays `RecursionError`. `frames` is how many Python frames this call may
/// push, its own included (see [`crate::RECURSION_LIMIT`]).
///
/// # Errors
/// [`Error::TomlText`] for a refused text, [`Error::Recursion`] when the
/// parse needs more than `frames` frames.
///
/// ```
/// use pietto_toml::_project::toml_text::{load_toml_text, Error};
/// let digits = format!("a = {}", "9".repeat(5000));
/// assert_eq!(
///     load_toml_text(&digits, 1000).unwrap_err(),
///     Error::TomlText(
///         "Exceeds the limit (4300 digits) for integer string conversion: value has 5000 digits".into()
///     )
/// );
/// assert_eq!(load_toml_text("a = [", 1000).unwrap_err(), Error::TomlText("Invalid value (at end of document)".into()));
/// ```
pub fn load_toml_text(text: &str, frames: u32) -> Result<Table, Error> {
    let Some(frames) = frames.checked_sub(1) else {
        return Err(Error::Recursion);
    };
    tomllib::loads(text, frames).map_err(|error| match error {
        tomllib::Error::Decode(message) => Error::TomlText(message),
        tomllib::Error::Value(message) => Error::TomlText(
            message
                .split_once(';')
                .map_or(message.as_str(), |(head, _)| head)
                .to_owned(),
        ),
        tomllib::Error::Recursion => Error::Recursion,
    })
}

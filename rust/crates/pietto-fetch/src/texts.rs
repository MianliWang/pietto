//! Fetch's own texts (addendum section 5, draft section 1.7): each authored slot escaped as the
//! CLI escapes every authored string; no text carries a computed digest or an OS message.

use pietto_cli_core::cli;
use pietto_package::_project::package_manifest::{
    _URI_SCHEME, _https_location_refusal, HttpsLocationAuthor,
};
use pyvalue::PyStr;

use crate::{Refusal, refusal};

/// An authored slot of a text, escaped.
fn slot(text: &str) -> PyStr {
    PyStr::from(cli::_escape_cli_text(text))
}

fn slot_py(text: &PyStr) -> PyStr {
    cli::_escape_cli_text_py(text)
}

fn s(text: &str) -> PyStr {
    PyStr::from(text)
}

/// TL1
pub(crate) fn no_location(coordinate: &str) -> Refusal {
    refusal(
        "fetch_location",
        &[
            &s("No --from location and no source holds the pinned stream of "),
            &slot(coordinate),
            &s("."),
        ],
    )
}

/// TL2
pub(crate) fn unreadable(location: &PyStr) -> Refusal {
    refusal(
        "fetch_location",
        &[
            &s("Location "),
            &slot_py(location),
            &s(" could not be read."),
        ],
    )
}

/// TL3
fn malformed_location(location: &PyStr, reason: &str) -> Refusal {
    refusal(
        "fetch_location",
        &[
            &s("Location "),
            &slot_py(location),
            &s(" is not a local directory or a valid https location: "),
            &s(reason),
            &s("."),
        ],
    )
}

/// TL4
pub(crate) fn not_regular(coordinate: &str, location: &PyStr) -> Refusal {
    refusal(
        "fetch_location",
        &[
            &s("The stream of "),
            &slot(coordinate),
            &s(" at "),
            &slot_py(location),
            &s(" is not a regular file."),
        ],
    )
}

/// TL5
fn needs_ca_file(location: &PyStr) -> Refusal {
    refusal(
        "fetch_location",
        &[
            &s("Location "),
            &slot_py(location),
            &s(" is an https location; pass --ca-file."),
        ],
    )
}

/// TL6
pub(crate) fn needs_sources(coordinate: &str, source: &str) -> Refusal {
    refusal(
        "fetch_location",
        &[
            &slot(coordinate),
            &s(" is in no --from location; pass --sources to fetch it from its source "),
            &slot(source),
            &s("."),
        ],
    )
}

/// TC1, TC2 and TC3: `problem` follows "The stream of NS/NAME@VER at LOCATION".
pub(crate) fn bad_stream(coordinate: &str, location: &PyStr, problem: &str) -> Refusal {
    refusal(
        "fetch_content",
        &[
            &s("The stream of "),
            &slot(coordinate),
            &s(" at "),
            &slot_py(location),
            &s(problem),
        ],
    )
}

/// TC4: `limit` is `packages` or `bytes`.
pub(crate) fn over_limit(limit: &str) -> Refusal {
    refusal(
        "fetch_content",
        &[
            &s("The project's dependencies exceed fetch's limit on "),
            &s(limit),
            &s("."),
        ],
    )
}

/// TD1
pub(crate) fn outside(mount: &str, coordinate: &str, parent: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[
            &s("Mount "),
            &slot(mount),
            &s(" of "),
            &slot(coordinate),
            &s(" is outside "),
            &slot(parent),
            &s(", the directory of the dependency the project declares."),
        ],
    )
}

/// TD2
pub(crate) fn bad_name(path: &str, coordinate: &str, reason: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[
            &s("Path "),
            &slot(path),
            &s(" of "),
            &slot(coordinate),
            &s(" has a name that fetch does not create: "),
            &s(reason),
            &s("."),
        ],
    )
}

/// TD3
pub(crate) fn changed(path: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[
            &s("Path "),
            &slot(path),
            &s(" changed while fetch wrote it."),
        ],
    )
}

/// TD4
pub(crate) fn not_created(path: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[&s("Path "), &slot(path), &s(" could not be created.")],
    )
}

/// TD6
pub(crate) fn left_behind(path: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[
            &s("Fetch could not remove "),
            &slot(path),
            &s(", which it created; remove it by hand."),
        ],
    )
}

/// TL3 or TL5 for one `--from` that names a URL; `None` for a local directory. There is no
/// `--ca-file` before the https transport, so every valid https location is TL5.
pub(crate) fn location_refusal(location: &PyStr) -> Option<Refusal> {
    // The scheme is ASCII, so a location with a lone surrogate past it is still a URL.
    let prefix: String = location
        .code_points()
        .map_while(char::from_u32)
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-' | ':'))
        .collect();
    let scheme_end = prefix.find(':')?;
    if !_URI_SCHEME(&prefix[..=scheme_end]) {
        return None;
    }
    let Some(text) = location.as_str() else {
        return Some(malformed_location(location, "character"));
    };
    Some(
        match _https_location_refusal(text, HttpsLocationAuthor::CommandLine) {
            Some(reason) => malformed_location(location, reason),
            None => needs_ca_file(location),
        },
    )
}

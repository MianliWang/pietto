//! Fetch's own texts (addendum section 5, draft section 1.7): each authored slot escaped as the
//! CLI escapes every authored string; no text carries a computed digest, an OS message, a TLS
//! alert or a server's reason phrase.

use pietto_cli_core::cli;
use pietto_package::_project::package_manifest::{
    _URI_SCHEME, _https_location_refusal, HttpsLocationAuthor,
};
use pyvalue::PyStr;

use crate::https::{CaFileProblem, Failure, Url};
use crate::{Refusal, refusal};

/// An authored slot of a text, escaped.
pub(crate) fn slot(text: &str) -> PyStr {
    PyStr::from(cli::_escape_cli_text(text))
}

pub(crate) fn slot_py(text: &PyStr) -> PyStr {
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

/// Where TD6 would be bad advice: what is at `path` or in it can be another program's.
pub(crate) fn left_alone(path: &str) -> Refusal {
    refusal(
        "fetch_destination",
        &[
            &s("Fetch left "),
            &slot(path),
            &s(", which another program may have changed; look at it before you remove it."),
        ],
    )
}

/// TT1 to TT6 for a GET from `url` (the location as given, never a request target) for
/// `coordinate`; `host` is the location's host.
pub(crate) fn transport(url: &str, host: &str, coordinate: &str, failure: &Failure) -> Refusal {
    let (lead, subject, middle, end) = match failure {
        Failure::Resolve => (
            "Fetch could not resolve ",
            host,
            String::new(),
            String::new(),
        ),
        Failure::Connect => (
            "Fetch could not connect to ",
            host,
            String::new(),
            String::new(),
        ),
        Failure::Tls(reason) => (
            "TLS with ",
            host,
            " failed".to_owned(),
            format!(": {reason}"),
        ),
        Failure::Status(status) => (
            "",
            url,
            format!(" answered HTTP status {status:03}"),
            String::new(),
        ),
        Failure::Malformed(stage) => (
            "",
            url,
            " sent a malformed response".to_owned(),
            format!(": {stage}"),
        ),
        Failure::TimedOut => (
            "",
            url,
            " did not finish within fetch's time limit".to_owned(),
            String::new(),
        ),
        Failure::TooLarge | Failure::Interrupted => unreachable!("not a transport text"),
    };
    refusal(
        "fetch_transport",
        &[
            &s(lead),
            &slot(subject),
            &s(&middle),
            &s(" for "),
            &slot(coordinate),
            &s(&end),
            &s("."),
        ],
    )
}

/// TT7: `problem` is the CA file's.
pub(crate) fn unusable_ca_file(file: &PyStr, problem: &CaFileProblem) -> Refusal {
    let reason = match problem {
        CaFileProblem::Read => "read".to_owned(),
        CaFileProblem::Size => "size".to_owned(),
        CaFileProblem::NoCertificate => "no certificate".to_owned(),
        CaFileProblem::Certificate(index) => format!("certificate {index}"),
    };
    refusal(
        "fetch_transport",
        &[
            &s("CA file "),
            &slot_py(file),
            &s(" is unusable: "),
            &s(&reason),
            &s("."),
        ],
    )
}

/// One `--from` at run start: `Ok(None)` for a local directory, `Ok(Some(url))` for a valid
/// https location when a CA file is given, TL3 for a malformed URL and TL5 for an https one
/// without a CA file.
pub(crate) fn location_url(location: &PyStr, ca_file: bool) -> Result<Option<Url>, Refusal> {
    // The scheme is ASCII, so a location with a lone surrogate past it is still a URL.
    let prefix: String = location
        .code_points()
        .map_while(char::from_u32)
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-' | ':'))
        .collect();
    let Some(scheme_end) = prefix.find(':') else {
        return Ok(None);
    };
    if !_URI_SCHEME(&prefix[..=scheme_end]) {
        return Ok(None);
    }
    let Some(text) = location.as_str() else {
        return Err(malformed_location(location, "character"));
    };
    match _https_location_refusal(text, HttpsLocationAuthor::CommandLine) {
        Some(reason) => Err(malformed_location(location, reason)),
        None if ca_file => Ok(Some(Url::parse(text))),
        None => Err(needs_ca_file(location)),
    }
}

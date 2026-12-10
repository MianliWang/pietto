//! Test seam (feature `forge-hooks`, L5 rulings 2026-12-07 09:18Z and 10:37Z): the
//! `parser_api.parse_source` that Python's tests monkeypatch on `package_loader`, which imports
//! this wrapper under the feature; it runs the real parse unless a test set [`PARSE`]
//! (thread-local). The feature is enabled only from `[dev-dependencies]`.

use std::cell::RefCell;

type Parse = dyn FnMut(bool);

thread_local! {
    /// `parser_api.parse_source` wrapped: called before (`false`) and after (`true`) the real
    /// parse; a panic is the Python stand-in's `AssertionError`.
    pub static PARSE: RefCell<Option<Box<Parse>>> = const { RefCell::new(None) };
}

pub(crate) mod parser_api {
    pub(crate) use pietto_syntax::parser_api::*;

    use pietto_diag::errors::StrOrPath;
    use pietto_syntax::parser_api::ParseResult;

    pub(crate) fn parse_source(source: &str, path: Option<StrOrPath<'_>>) -> ParseResult {
        let around = |parsed| {
            if let Some(mut hook) = super::PARSE.take() {
                hook(parsed);
                super::PARSE.set(Some(hook));
            }
        };
        around(false);
        let result = pietto_syntax::parser_api::parse_source(source, path);
        around(true);
        result
    }
}

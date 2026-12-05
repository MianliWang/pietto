//! Mirror of `pietto._plain_argparse` (`src/pietto/_plain_argparse.py`, 33 lines; Pietto 191f0eed).
//!
//! Argparse parsers whose help, usage and errors are never coloured. Python turns colour off only
//! from 3.14 (`color=False` on the parser and on `_PlainHelpFormatter`); on CPython 3.13.13, the
//! oracle, both are plain `argparse`, and `pietto_argparse` never colours, so
//! `_PlainHelpFormatter` (py line 29) is its `HelpFormatter` and has no Rust item of its own.

use pietto_argparse::argparse::ArgumentParser;

/// py: `_plain_argparse.py:10` — the parser class Pietto's parsers subclass; an implementor is
/// such a subclass.
pub trait PlainArgumentParser: Send + Sync {
    /// py: line 22 — `PlainArgumentParser(prog=prog)`: `formatter_class=_PlainHelpFormatter`,
    /// which on 3.13 is `argparse.ArgumentParser(prog=prog)`.
    fn plain(prog: &str) -> ArgumentParser
    where
        Self: Sized,
    {
        ArgumentParser::new(prog)
    }
}

/// The base class's own instances.
#[derive(Clone)]
pub struct PlainArgumentParserBase {}
impl PlainArgumentParser for PlainArgumentParserBase {}

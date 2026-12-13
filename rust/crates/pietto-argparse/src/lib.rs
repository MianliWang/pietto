//! CPython 3.13.13's `argparse` as Pietto's CLI uses it (crate-dag 3.1: the
//! argparse emulation, a leaf crate with no Pietto module). Pietto builds its
//! parsers through `pietto._plain_argparse.PlainArgumentParser`, which only
//! turns 3.14's colour off; on 3.13.13 that is plain `argparse`.
//!
//! | CPython 3.13.13 | Rust |
//! |---|---|
//! | `argparse.py` (`ArgumentParser`, the actions Pietto uses, `HelpFormatter`) | [`argparse`] |
//! | `textwrap.py` (`wrap`, `fill` with default options) | [`textwrap`] |
//! | `shutil.get_terminal_size().columns` | [`shutil`] |
//!
//! Supported: positionals and options with `nargs` `None`, `'?'`, `'*'`,
//! `'+'`, `N` and subparsers; `store`, `store_true`, `append`, `help`,
//! `version`, custom actions; `type` callables, `choices`, `required`,
//! `metavar`, `default`, `set_defaults`; mutually exclusive groups;
//! `usage`, `description`, `epilog`, `allow_abbrev`; `parse_args` and
//! `parse_known_args`. Not supported (Pietto uses none): `REMAINDER`,
//! `SUPPRESS` help or nargs, argument groups beyond the two default ones,
//! parents, `prefix_chars` other than `-`, `fromfile_prefix_chars`,
//! conflict resolution, intermixed parsing, deprecation warnings and tuple
//! metavars.

#![forbid(unsafe_code)]
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

pub mod argparse;
pub mod shutil;
pub mod textwrap;
#[rustfmt::skip] // generated (tools/argparse/unicode_delta.py)
mod unicode_delta;

/// `sys.version_info[:3]` of the interpreter whose `argparse` and `textwrap`
/// text to print (lead ruling R-W9-45: the native prints what the running
/// interpreter's own `argparse` prints). [`Version::ANCHOR`], CPython 3.13.13,
/// is the default for callers that have no interpreter. Each method is one row
/// of the version table in `stage2/progress/argparsever.md`, read from
/// CPython's `Lib/argparse.py` and `Lib/textwrap.py` at every 3.12.13+,
/// 3.13.12+ and 3.14 tag; a version past the newest tag reads as that tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u8, pub u8, pub u8);

impl Version {
    /// The parity anchor, CPython 3.13.13.
    pub const ANCHOR: Self = Self(3, 13, 13);

    /// The micros of each minor whose `argparse.py` and `textwrap.py` this table was read from,
    /// first and last. Another micro reads as its branch unverified: a new CPython release is
    /// an R-LAG row until it is read (`api.cli`'s micro guard).
    pub const READ: [(Self, Self); 3] =
        [(Self(3, 12, 8), Self(3, 12, 16)), (Self(3, 13, 12), Self(3, 13, 18)), (Self(3, 14, 0), Self(3, 14, 10))];

    /// A1: `_check_value` lists the choices as `repr(str(choice))` (3.13.14,
    /// 3.14.5; never on 3.12) where older ones print `str(choice)`.
    #[must_use]
    pub fn quotes_choices(self) -> bool {
        self >= Self(3, 14, 5) || (Self(3, 13, 14)..Self(3, 14, 0)).contains(&self)
    }

    /// A2 and A3 (3.14.0): `_negative_number_matcher` is `-\.?\d` (was
    /// `^-\d+$|^-\d*\.\d+$`; U2: `\d` is Unicode 16.0's there), and
    /// `_get_values` no longer checks a default it falls back to against the
    /// choices.
    #[must_use]
    pub fn is_314(self) -> bool {
        self >= Self(3, 14, 0)
    }

    /// T1: `TextWrapper._handle_long_word` breaks a word only while space is
    /// left on the line (3.13.10, 3.14.1; never on 3.12); before, a full line
    /// took an empty piece, so the whitespace before the long word stayed.
    #[must_use]
    pub fn breaks_only_with_space_left(self) -> bool {
        self >= Self(3, 14, 1) || (Self(3, 13, 10)..Self(3, 14, 0)).contains(&self)
    }

    /// N1 (3.12): a usage too long for the line is split for wrapping by
    /// `_format_usage`'s `part_regexp` over the optionals' and the
    /// positionals' usage text (3.13.0 split it into per-action parts).
    #[must_use]
    pub fn splits_usage_by_regexp(self) -> bool {
        self < Self(3, 13, 0)
    }

    /// N1 (3.14.3): `_get_actions_usage_parts` lists each mutually exclusive
    /// group whole at its first member: the optionals' groups first, then the
    /// positionals, each with its group's options in front.
    #[must_use]
    pub fn regroups_usage(self) -> bool {
        self >= Self(3, 14, 3)
    }
}

impl Version {
    /// U1: the code points whose `repr()` escaping differs from 3.13's, whose
    /// tables pyvalue holds (Unicode 15.1; 3.12 has 15.0, 3.14 has 16.0).
    pub(crate) fn printable_flips(self) -> &'static [(u32, u32)] {
        if self < Self(3, 13, 0) {
            unicode_delta::ESCAPED_ON_312
        } else if self < Self(3, 14, 0) {
            &[]
        } else {
            unicode_delta::PRINTABLE_ON_314
        }
    }
}

impl Default for Version {
    fn default() -> Self {
        Self::ANCHOR
    }
}

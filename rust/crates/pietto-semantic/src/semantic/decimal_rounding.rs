//! The six ways in which `round` takes a Decimal between two neighbours (rule T10 of the
//! 2026-12-21 decision Q2 in `docs/decisions.md`).

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// How a value between two neighbours is rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rounding {
    HalfAwayFromZero,
    HalfEven,
    TowardZero,
    AwayFromZero,
    Floor,
    Ceiling,
}

/// Each mode with the name that the third argument of `round` writes, the default first.
pub const ROUNDINGS: [(&str, Rounding); 6] = [
    ("half_away_from_zero", Rounding::HalfAwayFromZero),
    ("half_even", Rounding::HalfEven),
    ("toward_zero", Rounding::TowardZero),
    ("away_from_zero", Rounding::AwayFromZero),
    ("floor", Rounding::Floor),
    ("ceiling", Rounding::Ceiling),
];

impl Rounding {
    /// The mode that `name` writes; None for any other text.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        ROUNDINGS
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, mode)| *mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_is_read_by_its_exact_name() {
        for (name, mode) in ROUNDINGS {
            assert_eq!(Rounding::named(name), Some(mode));
        }
        for other in ["half_up", "HALF_EVEN", "", " floor"] {
            assert_eq!(Rounding::named(other), None);
        }
    }
}

//! Closed project vocabularies. Reports enumerate members in declaration
//! order, while Python's StrEnum compares their string values.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// Keep the variant, its position in `ALL` and its serialized value together.
/// Only the verification vocabularies expose a positional `index`.
#[macro_export]
macro_rules! project_str_enum {
    ($(#[$meta:meta])* indexed $name:ident $body:tt) => {
        $crate::project_str_enum! { $(#[$meta])* $name $body }
        impl $name {
            /// Position in declaration order. The macro emits unit variants
            /// without explicit discriminants, so each position is exact.
            pub fn index(self) -> usize {
                self as usize
            }
        }
    };
    ($(#[$meta:meta])* $name:ident {
        $($(#[$doc:meta])* $member:ident = $value:literal),+ $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$doc])* $member,)+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$member),+];
            pub fn value(self) -> &'static str {
                match self { $(Self::$member => $value,)+ }
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.value().cmp(other.value())
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::super::project_ir_verification::ProjectIRAnalysisKind;

    #[test]
    fn vocabulary_order_distinguishes_report_positions_from_string_comparisons() {
        use ProjectIRAnalysisKind::{Reachability, ReverseUseIndex};

        assert!(Reachability.index() > ReverseUseIndex.index());
        assert!(Reachability < ReverseUseIndex);
        for (position, member) in ProjectIRAnalysisKind::ALL.iter().enumerate() {
            assert_eq!(position, member.index());
        }
    }
}

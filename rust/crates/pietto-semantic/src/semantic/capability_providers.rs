//! Mirror of `pietto.semantic.capability_providers` (`src/pietto/semantic/capability_providers.py`, 90 lines; Pietto 191f0eed).

use std::sync::Arc;

use pyvalue::PyError;

use crate::semantic::capability_aggregates::aggregate_lookup_inputs;
use crate::semantic::capability_contexts::stage_clause_lookup_inputs;
use crate::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, CapabilityReasonCode, value_error,
};
use crate::semantic::capability_inventory::inventory_lookup_inputs;
use crate::semantic::capability_lookup::inadmissible_unknown;
use crate::semantic::capability_signatures::signature_lookup_inputs;
use crate::semantic::capability_windows::window_lookup_inputs;

/// py: `semantic/capability_providers.py:23`: exact ordered inputs for the existing lookup.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CanonicalCapabilityProviderInputs {
    pub key: Arc<CapabilityKey>,
    pub facts: Vec<Arc<CapabilityFact>>,
    pub domain_complete: bool,
    pub unknown_reason: Option<CapabilityReasonCode>,
}
impl CanonicalCapabilityProviderInputs {
    pub fn new(
        key: Arc<CapabilityKey>,
        facts: Vec<Arc<CapabilityFact>>,
        domain_complete: bool,
        unknown_reason: Option<CapabilityReasonCode>,
    ) -> Result<Self, PyError> {
        if unknown_reason.is_some_and(inadmissible_unknown) {
            return Err(value_error(
                "canonical provider forbids an inadmissible unknown reason",
            ));
        }
        if domain_complete && unknown_reason.is_some() {
            return Err(value_error(
                "complete canonical provider inputs forbid an unknown reason",
            ));
        }
        Ok(Self {
            key,
            facts,
            domain_complete,
            unknown_reason,
        })
    }
}

/// py: `semantic/capability_providers.py:56`: select one existing provider by exact domain
/// without fallback.
pub fn canonical_capability_provider_inputs(
    key: &Arc<CapabilityKey>,
) -> CanonicalCapabilityProviderInputs {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit(
        "semantic.capability_providers.canonical_capability_provider_inputs",
    );
    let (facts, complete, reason) = match key.domain {
        CapabilityDomain::LogicalType | CapabilityDomain::Literal | CapabilityDomain::Parameter => {
            let (facts, complete) = inventory_lookup_inputs(key);
            (facts, complete, None)
        }
        CapabilityDomain::ScalarFunction
        | CapabilityDomain::UnaryOperator
        | CapabilityDomain::BinaryOperator
        | CapabilityDomain::Comparison
        | CapabilityDomain::NullTest
        | CapabilityDomain::Conversion => signature_lookup_inputs(key),
        CapabilityDomain::ExpressionStage | CapabilityDomain::Clause => {
            stage_clause_lookup_inputs(key)
        }
        CapabilityDomain::Aggregate => aggregate_lookup_inputs(key),
        CapabilityDomain::WindowFunction => window_lookup_inputs(key),
        CapabilityDomain::DialectLowering | CapabilityDomain::ExtensionSignature => {
            (&[][..], false, None)
        }
    };
    // Every provider keeps `reason` None when `complete` and never returns an inadmissible reason.
    CanonicalCapabilityProviderInputs {
        key: key.clone(),
        facts: facts.to_vec(),
        domain_complete: complete,
        unknown_reason: reason,
    }
}

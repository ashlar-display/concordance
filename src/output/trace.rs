//! Reasoning trace types attached to negotiated configurations.

use alloc::string::String;
use alloc::vec::Vec;

use display_types::{MatchKind, ModeSource, OrderKind};

use crate::output::warning::{TaggedViolation, Violation};
use crate::resolver::Derived;

/// A single step in the reasoning trace for a negotiated configuration.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub enum DecisionStep<V = TaggedViolation<Violation>> {
    /// The mode stands for the sink's declarations of one mode, grouped by the enumerator.
    #[non_exhaustive]
    Grouped {
        /// The rule that called the declarations one mode.
        rule: MatchKind,
        /// The order that picked the declaration that is driven.
        order: OrderKind,
        /// How many declarations the group holds.
        declarations: usize,
    },
    /// A declaration of the mode does not permit this configuration, so it is not among
    /// [`NegotiatedConfig::sources`][crate::NegotiatedConfig::sources].
    #[non_exhaustive]
    DeclarationLeftOut {
        /// The declaration's source; `None` if it has none.
        source: Option<ModeSource>,
        /// Why the declaration on its own is rejected. Empty where it is not rejected but is
        /// past the 128th of the mode's declarations, which the permitting set does not hold.
        violations: Vec<V>,
    },
    /// Why a derived value of the configuration is what it is, where it had a choice.
    Derived(Derived),
    /// A ranking preference was applied.
    PreferenceApplied {
        /// Description of the preference rule applied.
        rule: String,
    },
}

/// A full record of the decisions made during negotiation of one configuration.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct ReasoningTrace<V = TaggedViolation<Violation>> {
    /// Ordered sequence of decision steps.
    pub steps: Vec<DecisionStep<V>>,
}

impl<V> ReasoningTrace<V> {
    /// Returns an empty trace.
    pub fn new() -> Self {
        Self { steps: Vec::new() }
    }
}

impl<V> Default for ReasoningTrace<V> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "trace_tests.rs"]
mod tests;

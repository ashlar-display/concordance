//! Reasoning trace types attached to negotiated configurations.

use display_types::{MatchKind, ModeSource, OrderKind};

use crate::bounded::Bounded;
use crate::engine::Violations;
use crate::output::warning::{TaggedViolation, Violation};
use crate::ranker::Preference;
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
        /// Why the declaration on its own is rejected. `None` where it is not rejected but is
        /// past the 128th of the mode's declarations, which the permitting set does not hold.
        violations: Option<Violations<V>>,
    },
    /// Why a derived value of the configuration is what it is, where it had a choice.
    Derived(Derived),
    /// A ranking preference was applied.
    PreferenceApplied {
        /// The preference.
        preference: Preference,
    },
}

/// The grouping step of one configuration.
const GROUPING_STEPS: usize = 1;

/// The values the resolver derives, each with one step at most: range, pixel repetition,
/// picture aspect, transfer function, colorimetry, VRR and ALLM.
const DERIVED_STEPS: usize = 7;

/// The preferences [`DefaultRanker`][crate::ranker::DefaultRanker] can apply to one
/// configuration: compressed and unverified, DSC penalized, FRL deprioritized, the two of the
/// native size, the preferred refresh rate, estimated timing, requests not met, variable
/// refresh, below the depth floor, the quality dimension and progressive. Taller than native
/// comes only without the two of the native size.
const PREFERENCE_STEPS: usize = 12;

/// The most steps a [`ReasoningTrace`] stores without alloc: what one configuration can have
/// where no declaration is left out.
///
/// Further ones are not stored; [`ReasoningTrace::dropped`] counts them. Each declaration
/// left out is a step more, before the resolver's and the ranker's, so a mode with several
/// can lose the last of those.
pub const MAX_TRACE_STEPS: usize = GROUPING_STEPS + DERIVED_STEPS + PREFERENCE_STEPS;

/// A full record of the decisions made during negotiation of one configuration, in the order
/// they were made.
///
/// With alloc it holds every step; without, the first [`MAX_TRACE_STEPS`], and counts the
/// rest.
#[derive(Debug, Clone)]
pub struct ReasoningTrace<V = TaggedViolation<Violation>> {
    steps: Bounded<DecisionStep<V>, MAX_TRACE_STEPS>,
}

impl<V> ReasoningTrace<V> {
    /// Returns an empty trace.
    pub fn new() -> Self {
        Self {
            steps: Bounded::new(),
        }
    }

    /// Adds a step. Without alloc, one beyond [`MAX_TRACE_STEPS`] is counted and not stored.
    pub fn push(&mut self, step: DecisionStep<V>) {
        self.steps.push(step);
    }

    /// The stored steps, in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &DecisionStep<V>> {
        self.steps.iter()
    }

    /// The number of stored steps.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Whether no step is stored (and none was dropped).
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// The number of steps that did not fit (saturating). Always 0 with alloc, except as read
    /// from a serialized value that states it.
    pub fn dropped(&self) -> u16 {
        self.steps.dropped()
    }
}

impl<V> Default for ReasoningTrace<V> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "serde")]
mod wire {
    //! The wire form `{ "steps": [..], "dropped": n }`.

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{DecisionStep, MAX_TRACE_STEPS, ReasoningTrace};
    use crate::bounded::Bounded;

    #[derive(Serialize)]
    #[serde(rename = "ReasoningTrace")]
    struct Out<'a, V> {
        steps: &'a Bounded<DecisionStep<V>, MAX_TRACE_STEPS>,
        dropped: u16,
    }

    #[derive(Deserialize)]
    #[serde(rename = "ReasoningTrace")]
    struct In<V> {
        steps: Bounded<DecisionStep<V>, MAX_TRACE_STEPS>,
        #[serde(default)]
        dropped: u16,
    }

    impl<V: Serialize> Serialize for ReasoningTrace<V> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            Out {
                steps: &self.steps,
                dropped: self.dropped(),
            }
            .serialize(serializer)
        }
    }

    impl<'de, V: Deserialize<'de>> Deserialize<'de> for ReasoningTrace<V> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let In { mut steps, dropped } = In::<V>::deserialize(deserializer)?;
            steps.add_dropped(dropped);
            Ok(Self { steps })
        }
    }
}

#[cfg(test)]
#[path = "trace_tests.rs"]
mod tests;

//! The result of a negotiation.

use alloc::vec::Vec;

use crate::output::config::NegotiatedConfig;
use crate::output::summary::Summary;
use crate::output::warning::{TaggedViolation, Violation, Warning};

/// What [`NegotiatorBuilder::negotiate`][crate::NegotiatorBuilder::negotiate] returns.
///
/// Generic over the warning and violation types, defaulting to those of the default engine.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct Negotiation<W = Warning, V = TaggedViolation<Violation>> {
    /// The viable configurations, the most preferred first.
    pub configs: Vec<NegotiatedConfig<W, V>>,
    /// How many candidates were accepted and rejected, and what became of the sink's
    /// preferred mode.
    pub summary: Summary<V>,
}

//! What [`NegotiatorBuilder::best_after`][crate::NegotiatorBuilder::best_after] returns.

use display_types::ResolvedDisplayConfig;

use crate::diagnostic::RankFacts;
use crate::output::config::NegotiatedConfig;
use crate::output::summary::Summary;
use crate::output::warning::{TaggedViolation, Violation, Warning};
use crate::ranker::NativeSizeFound;

/// One step down the order: a configuration, if one is left, and what became of all the
/// candidates.
///
/// Generic over the warning and violation types, defaulting to those of the default engine.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct BestAfter<W = Warning, V = TaggedViolation<Violation>> {
    /// The configuration that follows the cursor given, or the first, with the cursor that
    /// asks for the one after it. `None` where none is left.
    pub next: Option<(NegotiatedConfig<W, V>, Cursor)>,
    /// How many candidates were accepted and rejected, and what became of the sink's
    /// preferred mode.
    pub summary: Summary<V>,
}

/// A place in the order of a negotiation, which
/// [`NegotiatorBuilder::best_after`][crate::NegotiatorBuilder::best_after] continues from.
///
/// It belongs to the inputs and the negotiator it was made with: with others, start again
/// without one.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    /// What the configuration at this place drives.
    pub(crate) config: ResolvedDisplayConfig,
    /// What ranking knows of its warnings.
    pub(crate) facts: RankFacts,
    /// Its candidate's place in the enumeration, which orders it among equal ones.
    pub(crate) position: usize,
    /// The native size of the accepted candidates, which ranking reads.
    pub(crate) native: Option<NativeSizeFound>,
}

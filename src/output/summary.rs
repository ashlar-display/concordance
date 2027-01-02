//! What a negotiation says beside its configurations: how many candidates it accepted and
//! refused, and what became of the sink's preferred mode.

use crate::output::warning::{TaggedViolation, Violation};

/// What became of a negotiation's candidates.
///
/// The counts are of candidates as the enumerator yields them, so several can be accepted
/// that give one configuration.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary<V = TaggedViolation<Violation>> {
    /// The candidates the engine accepted.
    pub accepted: usize,
    /// The candidates the engine rejected.
    pub rejected: usize,
    /// What became of the sink's preferred mode.
    pub preferred: PreferredMode<V>,
}

/// What became of the mode the sink states it prefers
/// ([`SinkPreference::preferred`][crate::SinkPreference::preferred]).
///
/// Its candidates are those whose mode is one mode with it under the enumerator's grouping
/// rule ([`CandidateEnumerator::one_mode`][crate::enumerator::CandidateEnumerator::one_mode]),
/// the preferred mode taken as it would be driven.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreferredMode<V = TaggedViolation<Violation>> {
    /// The sink states no preferred mode.
    NotDeclared,
    /// A candidate of it is accepted.
    Accepted,
    /// Every candidate of it is rejected.
    #[non_exhaustive]
    Rejected {
        /// The first violation of the least demanding candidate.
        ///
        /// That candidate is, among those whose encoding and depth the sink takes for the
        /// mode (among all, if none), the one with: the fewest bits per pixel, uncompressed;
        /// then RGB, YCbCr 4:4:4, 4:2:2, 4:2:0; then the lower depth; the higher FRL rate,
        /// TMDS last; uncompressed; and of several such, the first enumerated. The ranker
        /// and the order of enumeration change it only in that last tie.
        violation: V,
    },
    /// No candidate is of it: the enumerator offered none, whether the sink lists the mode or
    /// not. A sink that takes no colour format at a depth HDMI sends is offered none.
    NotOffered,
}

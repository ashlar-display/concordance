//! The [`Diagnostic`] bound shared by all warning and violation types.

use core::fmt;

/// Bound required on all warning and violation types, built-in or custom.
///
/// Blanket-implemented for any type that is [`fmt::Display`] + [`fmt::Debug`].
pub trait Diagnostic: fmt::Display + fmt::Debug {}

impl<T: fmt::Display + fmt::Debug> Diagnostic for T {}

bitflags::bitflags! {
    /// What ranking must know about a warning: the only thing a
    /// [`ConfigRanker`][crate::ranker::ConfigRanker] reads of a configuration's warnings.
    ///
    /// A warning type states them through [`ConfigWarning::facts`]. The facts of a
    /// configuration are the union of its warnings', so two warnings with the same fact count
    /// once.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct RankFacts: u32 {
        /// The FRL rate is marginal for the timing.
        const FRL_MARGINAL = 1 << 0;
        /// The FRL capacity could not be checked, or not fully.
        const FRL_UNVERIFIED = 1 << 1;
        /// The FRL rate does not carry the audio counted against it.
        const AUDIO_EXCEEDS_LINK = 1 << 2;
        /// The rates were checked at an estimate of the timing, or, with none to be made, not
        /// checked.
        const TIMING_ESTIMATED = 1 << 3;
        /// The colorimetry asked for is not met.
        const COLORIMETRY_NOT_MET = 1 << 4;
        /// The HDR transfer function asked for is not met.
        const HDR_NOT_MET = 1 << 5;
        /// ALLM was asked for and is off.
        const ALLM_NOT_MET = 1 << 6;
        /// VRR was asked for and is not possible.
        const VRR_NOT_MET = 1 << 7;
        /// The audio asked for is not met.
        const AUDIO_NOT_MET = 1 << 8;
        /// The bits reserved for a custom warning type, which a ranker of the caller's own can
        /// read. No built-in part sets or reads them.
        const CUSTOM = 0xff00_0000;
    }
}

impl RankFacts {
    /// How many of the requests are not met: the number of `_NOT_MET` facts.
    #[must_use]
    pub const fn requests_not_met(self) -> u32 {
        let requests = Self::COLORIMETRY_NOT_MET
            .union(Self::HDR_NOT_MET)
            .union(Self::ALLM_NOT_MET)
            .union(Self::VRR_NOT_MET)
            .union(Self::AUDIO_NOT_MET);
        self.intersection(requests).bits().count_ones()
    }
}

/// A warning a constraint engine or a resolver attaches to a configuration.
///
/// A type that wraps [`Warning`][crate::Warning] forwards [`facts`][Self::facts] to it, or the
/// built-in warnings stop counting in the order.
pub trait ConfigWarning: Diagnostic {
    /// What ranking must know about this warning. [`RankFacts::empty`] for one that does not
    /// bear on the order.
    fn facts(&self) -> RankFacts;
}

#[cfg(test)]
#[path = "diagnostic_tests.rs"]
mod tests;

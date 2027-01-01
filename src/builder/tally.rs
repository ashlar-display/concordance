//! What a [`Summary`] is made of, gathered candidate by candidate with no storage.

use core::cmp::Reverse;

use display_types::cea861::HdmiForumFrl;
use display_types::{LinkMode, VideoMode};

use crate::checked_mode::Driven;
use crate::engine::Violations;
use crate::engine::checks::{BitDepthCheck, ColorEncodingCheck};
use crate::engine::rule::ConstraintRule;
use crate::frl::bits_per_pixel;
use crate::output::summary::{PreferredMode, Summary};
use crate::output::warning::Violation;
use crate::ranker::color_format_quality;
use crate::types::{CandidateConfig, Inputs, ModeSlot};

/// How much a candidate asks of the link and the sink; the least demanding is the smallest.
/// The fields are in the order they are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Demand {
    /// The sink does not take the encoding or the depth for the mode.
    not_taken: bool,
    bits_per_pixel: u32,
    /// RGB, then YCbCr 4:4:4, 4:2:2 and 4:2:0.
    encoding: Reverse<u8>,
    depth: u8,
    /// The higher rate first, TMDS last.
    frl_rate: Reverse<HdmiForumFrl>,
    compressed: bool,
}

impl Demand {
    fn of(inputs: Inputs<'_>, candidate: &CandidateConfig<'_>) -> Self {
        // Asked of the built-in checks, so that one place says what a sink takes.
        let takes = |rule: &dyn ConstraintRule<Violation>| rule.check(inputs, candidate).is_none();
        Self {
            not_taken: !(takes(&ColorEncodingCheck) && takes(&BitDepthCheck)),
            bits_per_pixel: bits_per_pixel(candidate.color_encoding, candidate.bit_depth),
            encoding: Reverse(color_format_quality(candidate.color_encoding)),
            depth: candidate.bit_depth.bits_per_primary(),
            frl_rate: Reverse(HdmiForumFrl::from(candidate.link)),
            compressed: matches!(candidate.link, LinkMode::Frl { dsc: Some(_), .. }),
        }
    }
}

/// The counts of a negotiation and what it has seen of the sink's preferred mode.
pub(super) struct Tally<V> {
    /// The preferred mode as it would be driven.
    preferred: Option<VideoMode>,
    accepted: usize,
    rejected: usize,
    preferred_accepted: bool,
    /// The least demanding rejected candidate of the preferred mode, with its first
    /// violation.
    least: Option<(Demand, V)>,
}

impl<V> Tally<V> {
    /// An empty tally for the sink of `inputs`, whose list `slots` were filled for.
    pub(super) fn new(
        inputs: Inputs<'_>,
        slots: &[ModeSlot],
        one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> Self {
        let sink = inputs.sink;
        let preferred = sink.preference.preferred.map(|mode| {
            let driven = Driven::of(sink.modes, Some(slots), mode, one_mode);
            driven.mode(mode).clone()
        });
        Self {
            preferred,
            accepted: 0,
            rejected: 0,
            preferred_accepted: false,
            least: None,
        }
    }

    /// Whether `mode` is the preferred one.
    fn is_preferred(
        &self,
        mode: &VideoMode,
        one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> bool {
        self.preferred
            .as_ref()
            .is_some_and(|preferred| preferred == mode || one_mode(preferred, mode))
    }

    /// Counts an accepted candidate of `mode`.
    pub(super) fn accept(
        &mut self,
        mode: &VideoMode,
        one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) {
        self.accepted += 1;
        self.preferred_accepted = self.preferred_accepted || self.is_preferred(mode, one_mode);
    }

    /// Counts a rejected candidate. Returns its demand where it is the least demanding of the
    /// preferred mode so far: the caller then gives [`keep`][Self::keep] its violations.
    pub(super) fn reject(
        &mut self,
        inputs: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
        one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> Option<Demand> {
        self.rejected += 1;
        if !self.is_preferred(candidate.mode, one_mode) {
            return None;
        }
        let demand = Demand::of(inputs, candidate);
        // Strictly less, so that the first enumerated of equal ones stands.
        self.least
            .as_ref()
            .is_none_or(|(least, _)| demand < *least)
            .then_some(demand)
    }

    /// Takes the violations of the candidate [`reject`][Self::reject] returned `demand` for.
    pub(super) fn keep(&mut self, demand: Demand, violations: Violations<V>) {
        self.least = Some((demand, violations.into_first()));
    }

    pub(super) fn summary(self) -> Summary<V> {
        let preferred = if self.preferred.is_none() {
            PreferredMode::NotDeclared
        } else if self.preferred_accepted {
            PreferredMode::Accepted
        } else {
            match self.least {
                Some((_, violation)) => PreferredMode::Rejected { violation },
                None => PreferredMode::NotListed,
            }
        };
        Summary {
            accepted: self.accepted,
            rejected: self.rejected,
            preferred,
        }
    }
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
#[path = "summary_tests.rs"]
mod tests;

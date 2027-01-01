//! What is worked out for an accepted candidate: the values that have no list of
//! alternatives to enumerate.
//!
//! A [`ConfigResolver`] turns a [`CandidateConfig`] that the constraint engine accepted into
//! a [`ResolvedDisplayConfig`]. [`DefaultResolver`] is the built-in one, and
#![cfg_attr(
    any(feature = "alloc", feature = "std"),
    doc = "[`NegotiatorBuilder::with_resolver`][crate::NegotiatorBuilder::with_resolver] puts another"
)]
#![cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    doc = "`NegotiatorBuilder::with_resolver` puts another"
)]
//! in its place.

use core::marker::PhantomData;

use display_types::ResolvedDisplayConfig;

use crate::checked_mode::added_copies;
use crate::diagnostic::ConfigWarning;
use crate::output::warning::Warning;
use crate::repetition::link_form;
use crate::types::slot::VicPair;
use crate::types::{CandidateConfig, Declarations, Inputs};

mod allm;
mod aspect;
mod colorimetry;
mod derived;
mod range;
mod repetition;
mod transfer;
pub(crate) mod vrr;

pub use allm::{AllmFollowsVrr, AllmReason};
pub use aspect::{AspectChoice, AspectReason};
pub use colorimetry::{Bt2020Gate, ColorimetryReason, HdrColorimetry};
pub use derived::Derived;
pub use range::{DviCeRange, RangeReason, RgbRange, YcbcrRange};
pub use repetition::RepetitionReason;
pub use transfer::{HdrAt8Bits, HdrBt2020, HdrEotfGate, HdrMetadataType1, TransferReason};
pub use vrr::{
    VrrAboveMaximum, VrrAtMinimum, VrrBelow50Hz, VrrBelow720Lines, VrrInterlaced, VrrMargin,
    VrrMinimum, VrrNoMaximum, VrrOnTmds, VrrRangeValues, VrrReason,
};
// The negotiator needs `alloc`, and asks.
#[cfg(any(feature = "alloc", feature = "std"))]
pub(crate) use repetition::allows;

/// Works out the values of a configuration that are not enumerated.
pub trait ConfigResolver {
    /// The warnings it records.
    type Warning: ConfigWarning;

    /// The configuration of `candidate`, which the constraint engine accepted.
    ///
    /// `candidate.mode` is the mode that is driven. `permitting` holds the sink's
    /// declarations of the mode that each permit the candidate on their own; it can be empty
    /// ([`Declarations`]). What there is to warn about, and why a value is what it is, goes to
    /// `record`.
    fn resolve(
        &self,
        inputs: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
        permitting: Declarations<'_>,
        record: &mut dyn Recorder<Self::Warning>,
    ) -> ResolvedDisplayConfig;
}

/// Where a [`ConfigResolver`] puts its warnings and its reasons.
pub trait Recorder<W> {
    /// Adds a warning about the configuration.
    fn warn(&mut self, warning: W);

    /// Says why a derived value is what it is. Recorded only where the value had a choice.
    fn derived(&mut self, step: Derived);
}

/// The built-in resolver.
///
/// - **Range:** the one asked for
///   ([`SignalRequest::range`][crate::SignalRequest::range]). A limited range asked of a DVI
///   sink is kept, with [`Warning::RangeNotSignallable`]. Else the default of the mode and
///   encoding on the sink's interface
///   ([`format_default_range`][display_types::format_default_range]), unless
///   [`RuleOptions::rgb_range`][crate::RuleOptions::rgb_range],
///   [`dvi_ce_range`][crate::RuleOptions::dvi_ce_range] or
///   [`ycbcr_range`][crate::RuleOptions::ycbcr_range] says otherwise.
/// - **Pixel repetition:** always stated. The one asked for
///   ([`SignalRequest::pixel_repetition`][crate::SignalRequest::pixel_repetition]), with
///   [`Warning::RepetitionNotAllowed`] where the mode's VIC does not allow it, or where it is
///   above 0 without a VIC. Else the fewest the VIC allows
///   ([`vic_pixel_repetitions`][display_types::vic_pixel_repetitions], with
///   [`RuleOptions::repetition_vic35`][crate::RuleOptions::repetition_vic35]), 0 without a
///   VIC, or what widening the mode added
///   ([`CandidateConfig::widened_repetition`]) where that is more.
/// - **Picture aspect,** in the configuration's mode: the one asked for
///   ([`SignalRequest::picture_aspect`][crate::SignalRequest::picture_aspect]), with
///   [`Warning::AspectNotListed`] where no member of the mode's VIC pair has it. Else the one
///   the permitting declarations state, the one of
///   [`RuleOptions::aspect_choice`][crate::RuleOptions::aspect_choice] where they state
///   several, and none where they state none. What `candidate.mode` itself states is not read,
///   except as one of those declarations.
/// - **Transfer function:** SDR, unless an HDR one is asked for
///   ([`SignalRequest::transfer`][crate::SignalRequest::transfer]). That one is kept where
///   the sink is an HDMI one, and
///   [`RuleOptions::hdr_eotf_gate`][crate::RuleOptions::hdr_eotf_gate],
///   [`hdr_bt2020`][crate::RuleOptions::hdr_bt2020],
///   [`hdr_metadata_type1`][crate::RuleOptions::hdr_metadata_type1] and
///   [`hdr_at_8_bits`][crate::RuleOptions::hdr_at_8_bits] permit it; else SDR, with
///   [`Warning::HdrNotPermitted`] naming each condition that fails.
/// - **Colorimetry:** standard, unless one is asked for
///   ([`SignalRequest::colorimetry`][crate::SignalRequest::colorimetry]), or
///   [`RuleOptions::hdr_colorimetry`][crate::RuleOptions::hdr_colorimetry] asks for BT.2020
///   with a kept HDR transfer function. BT.2020 is kept where
///   [`RuleOptions::bt2020_gate`][crate::RuleOptions::bt2020_gate] permits it, else standard,
///   with [`Warning::ColorimetryRefused`]. Another one is kept as asked, with
///   [`Warning::ColorimetryUndeclared`] where the sink's Colorimetry block has a bit for it
///   that is not set, and [`Warning::ColorimetryNotOfFormat`] where it is not one of the
///   encoding's. To a DVI sink, a kept one gets [`Warning::ColorimetryNotSignallable`]
///   instead of those two.
///
///   The transfer function and the colorimetry are two requests: where the transfer function
///   is refused, a BT.2020 that is permitted stays, and the configuration is SDR in BT.2020.
///   A caller that wants both or neither reads [`Warning::HdrNotPermitted`] and asks again
///   without the colorimetry, or leaves the colorimetry standard and sets
///   [`HdrColorimetry::Bt2020`], which follows a kept transfer function only.
/// - **VRR:** worked out whether or not asked for. Where the configuration can run with a
///   variable refresh rate, [`Vrr::Enabled`][display_types::Vrr::Enabled] if asked for
///   ([`SignalRequest::vrr`][crate::SignalRequest::vrr]), else
///   [`Vrr::Permitted`][display_types::Vrr::Permitted], each with the range; where it cannot,
///   [`Vrr::No`][display_types::Vrr::No], with [`Warning::VrrNotPossible`] if asked for. The
///   conditions are those of [`VrrObstacle`][crate::VrrObstacle]; the range is from the
///   sink's lowest rate, or what `vrr_minimum` makes of it, to the mode's rate. A source
///   whose [`vrr`][crate::SourceCapabilities::vrr] is unknown is taken to have it, so
///   `Permitted` says nothing of the source and comes with no warning; only `Enabled` carries
///   [`Warning::SourceUnknown`].
/// - **ALLM:** off, unless it is asked for
///   ([`SignalRequest::allm`][crate::SignalRequest::allm]) and an HDMI sink declares it
///   ([`ForumFacts::allm`][crate::ForumFacts::allm]); asked for and not declared, off with
///   [`Warning::AllmNotDeclared`]. Where VRR is enabled and
///   [`RuleOptions::allm_follows_vrr`][crate::RuleOptions::allm_follows_vrr] says ALLM follows
///   it, it is on too where the sink declares it, with no warning where it does not.
///
/// # Without `alloc`
///
/// A negotiation and `resolve` prepare what the resolver is given. A caller that has neither
/// does so itself:
///
/// - `candidate.mode` is the mode that is driven: where the caller's mode states no pixel
///   clock, with the timing of a declaration that matches it. The resolver repeats the pixels
///   of an unrepeated form itself; where the caller already did,
///   [`CandidateConfig::widened_repetition`] says how many copies that added.
/// - `candidate.declarations` is [`Declarations::matching`] the sink's list;
///   [`CandidateConfig::new`] holds the mode alone.
/// - The aspect the caller's own mode states goes into the request, where the request has
///   none: the resolver does not read it from the mode.
/// - `permitting` can only be the whole of `candidate.declarations`, since no filtered set can
///   be built. The aspect is then read from every declaration of the mode, so it can be one
///   that only a declaration states which does not permit the configuration, or be chosen
///   among more aspects than the permitting declarations state.
///
/// It records warnings of the type `W`, which is the engine's: any type that is
/// `From<`[`Warning`]`>`.
pub struct DefaultResolver<W = Warning> {
    warning: PhantomData<fn() -> W>,
}

impl<W> DefaultResolver<W> {
    /// The resolver.
    pub const fn new() -> Self {
        Self {
            warning: PhantomData,
        }
    }
}

impl<W> Default for DefaultResolver<W> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W> Clone for DefaultResolver<W> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<W> Copy for DefaultResolver<W> {}

impl<W> core::fmt::Debug for DefaultResolver<W> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DefaultResolver")
    }
}

impl<W: ConfigWarning + From<Warning>> ConfigResolver for DefaultResolver<W> {
    type Warning = W;

    fn resolve(
        &self,
        inputs: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
        permitting: Declarations<'_>,
        record: &mut dyn Recorder<W>,
    ) -> ResolvedDisplayConfig {
        // The mode in the form the link carries, which the values are derived from.
        let mut mode = link_form(candidate.mode).unwrap_or_else(|| candidate.mode.clone());
        // A mode widened only here states what that added.
        let widened = candidate
            .widened_repetition
            .max(added_copies(candidate.mode, &mode));
        let range = range::derive(inputs, &mode, candidate.color_encoding, record);
        // One lookup for the values that are read off the VIC.
        let vics = VicPair::of(&mode);
        let repetition = repetition::derive(inputs, vics.vic(), widened, record);
        mode.picture_aspect = aspect::derive(inputs, vics, permitting, record);
        let transfer = transfer::derive(
            inputs,
            candidate.color_encoding,
            candidate.bit_depth,
            record,
        );
        let colorimetry = colorimetry::derive(inputs, candidate.color_encoding, transfer, record);
        let vrr = vrr::derive(inputs, &mode, candidate.link, record);
        let allm = allm::derive(inputs, vrr, record);
        ResolvedDisplayConfig::new(
            mode,
            candidate.color_encoding,
            candidate.bit_depth,
            candidate.link,
            range,
        )
        .with_transfer(transfer)
        .with_colorimetry(colorimetry)
        .with_allm(allm)
        .with_vrr(vrr)
        .with_pixel_repetition(repetition)
    }
}

#[cfg(test)]
mod tests;

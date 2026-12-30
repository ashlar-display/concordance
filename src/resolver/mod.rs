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

use display_types::{ResolvedDisplayConfig, SignalRange};

use crate::output::warning::Warning;
use crate::types::slot::VicPair;
use crate::types::{CandidateConfig, Declarations, Inputs};

mod aspect;
mod derived;
mod range;
mod repetition;

pub use aspect::{AspectChoice, AspectReason};
pub use derived::Derived;
pub use range::{DviCeRange, RangeReason, RgbRange, YcbcrRange};
pub use repetition::RepetitionReason;
// The negotiator needs `alloc`, and asks.
#[cfg(any(feature = "alloc", feature = "std"))]
pub(crate) use repetition::allows;

/// Works out the values of a configuration that are not enumerated.
pub trait ConfigResolver {
    /// The warnings it records.
    type Warning;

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

impl<W: From<Warning>> ConfigResolver for DefaultResolver<W> {
    type Warning = W;

    fn resolve(
        &self,
        inputs: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
        permitting: Declarations<'_>,
        record: &mut dyn Recorder<W>,
    ) -> ResolvedDisplayConfig {
        // The mode in the form the link carries, which the values are derived from. Its range
        // is derived next.
        let mut config = ResolvedDisplayConfig::new(
            candidate.mode.clone(),
            candidate.color_encoding,
            candidate.bit_depth,
            candidate.link,
            SignalRange::Full,
        );
        config.range = range::derive(inputs, config.mode(), candidate.color_encoding, record);
        // A mode widened only here states what that added.
        let widened = candidate.widened_repetition.max(config.pixel_repetition);
        // One lookup for the values that are read off the VIC.
        let vics = VicPair::of(config.mode());
        let repetition = repetition::derive(inputs, vics.vic(), widened, record);
        let aspect = aspect::derive(inputs, vics, permitting, record);
        // `with_mode` brings the mode into the form the link carries again, which costs a
        // lookup, and the repetition is stated after it.
        if aspect != config.mode().picture_aspect {
            let mut mode = config.mode().clone();
            mode.picture_aspect = aspect;
            config = config.with_mode(mode);
        }
        config.with_pixel_repetition(repetition)
    }
}

#[cfg(test)]
mod tests;

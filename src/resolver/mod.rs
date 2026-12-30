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

use display_types::{ResolvedDisplayConfig, format_default_range};

use crate::output::warning::Warning;
use crate::types::{CandidateConfig, Declarations, Inputs};

mod derived;

pub use derived::{Derived, RangeReason};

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
/// - **Range:** [`format_default_range`] of the mode, the encoding and the sink's interface.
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
        _: Declarations<'_>,
        _: &mut dyn Recorder<W>,
    ) -> ResolvedDisplayConfig {
        ResolvedDisplayConfig::new(
            candidate.mode.clone(),
            candidate.color_encoding,
            candidate.bit_depth,
            candidate.link,
            format_default_range(
                candidate.mode,
                candidate.color_encoding,
                inputs.sink.interface,
            ),
        )
    }
}

#[cfg(test)]
mod tests;

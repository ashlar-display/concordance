//! Candidate configuration type used as input to the constraint engine.

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::sync::Arc;

use display_types::{ColorBitDepth, ColorFormat, LinkMode, VideoMode};

/// The declarations a candidate stands for: the entries of the sink's mode list that are one
/// mode, the driven one among them. Never empty.
///
/// A sink can declare one timing several times (a detailed timing descriptor, a Short Video
/// Descriptor, the YCbCr 4:2:0 Video Data Block), each entry with its own
/// [`ModeSource`][display_types::ModeSource].
#[derive(Debug, Clone)]
pub struct Declarations<'a>(Members<'a>);

#[derive(Debug, Clone)]
enum Members<'a> {
    One(&'a VideoMode),
    /// Shared, so that cloning a candidate does not copy the list.
    #[cfg(any(feature = "alloc", feature = "std"))]
    Shared(Arc<[&'a VideoMode]>),
}

impl<'a> Declarations<'a> {
    /// A mode declared once.
    pub fn of(mode: &'a VideoMode) -> Self {
        Self(Members::One(mode))
    }

    /// The declarations of one group, in the sink's list order; `None` if `members` is empty.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub fn group(members: Arc<[&'a VideoMode]>) -> Option<Self> {
        (!members.is_empty()).then_some(Self(Members::Shared(members)))
    }

    /// The declarations, in the sink's list order.
    pub fn iter(&self) -> impl Iterator<Item = &'a VideoMode> + Clone + '_ {
        let members: &[&'a VideoMode] = match &self.0 {
            Members::One(mode) => core::slice::from_ref(mode),
            #[cfg(any(feature = "alloc", feature = "std"))]
            Members::Shared(members) => members,
        };
        members.iter().copied()
    }
}

impl PartialEq for Declarations<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Declarations<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

/// A specific configuration candidate to be evaluated by the constraint engine.
///
/// Produced by the [`CandidateEnumerator`][crate::enumerator::CandidateEnumerator] during
/// full pipeline runs, or supplied directly by the caller to [`is_config_viable`][crate::is_config_viable].
///
/// Borrows the [`VideoMode`] from the sink's mode list rather than owning a copy —
/// most candidates are rejected, so deferring the copy to acceptance time (in
#[cfg_attr(
    any(feature = "alloc", feature = "std"),
    doc = " [`NegotiatedConfig`][crate::output::config::NegotiatedConfig]) avoids redundant"
)]
#[cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    doc = " `NegotiatedConfig`) avoids redundant"
)]
/// allocation. Pixel clock information is accessed via `config.mode.pixel_clock_khz`.
///
/// # Serde
///
/// Only `Serialize` is derived (behind the `serde` feature flag). Deserialization is not
/// supported for borrowed types; construct `CandidateConfig` programmatically.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateConfig<'a> {
    /// The video mode being evaluated: the timing that would be driven.
    pub mode: &'a VideoMode,

    /// What the sink declared, being judged: from the enumerator, every declaration of
    /// [`mode`][Self::mode] in the sink's list, `mode` itself included. While the pipeline
    /// works out which of them permit an accepted configuration, it checks each alone:
    /// `declarations` then holds that one, and `mode` is still the timing to be driven. A
    /// rule reads `mode` for what is sent on the link and `declarations` for what the
    /// display said.
    pub declarations: Declarations<'a>,

    /// Color encoding format.
    pub color_encoding: ColorFormat,

    /// Color bit depth per channel.
    pub bit_depth: ColorBitDepth,

    /// The link: TMDS, or FRL at a rate, with or without compression.
    pub link: LinkMode,
}

impl<'a> CandidateConfig<'a> {
    /// Constructs a `CandidateConfig` for a mode declared once.
    pub fn new(
        mode: &'a VideoMode,
        color_encoding: ColorFormat,
        bit_depth: ColorBitDepth,
        link: LinkMode,
    ) -> Self {
        Self {
            mode,
            declarations: Declarations::of(mode),
            color_encoding,
            bit_depth,
            link,
        }
    }

    /// Whether `declaration` says anything about the signal [`mode`][Self::mode] drives:
    /// one without a timing says nothing about a driven timing.
    pub(crate) fn describes_signal(&self, declaration: &VideoMode) -> bool {
        self.mode.pixel_clock_khz.is_none() || declaration.pixel_clock_khz.is_some()
    }

    /// The declarations that decide what the sink takes: those describing the signal the
    /// candidate drives, or all of them if none does.
    pub(crate) fn deciding(&self) -> impl Iterator<Item = &'a VideoMode> + Clone + '_ {
        let any = self
            .declarations
            .iter()
            .any(|declaration| self.describes_signal(declaration));
        self.declarations
            .iter()
            .filter(move |&declaration| !any || self.describes_signal(declaration))
    }
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;

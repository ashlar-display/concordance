//! The `NegotiatedConfig` output type.

use alloc::vec::Vec;

use display_types::{ModeSource, ResolvedDisplayConfig};

use crate::output::trace::ReasoningTrace;
use crate::output::warning::{TaggedViolation, Violation, Warning};

/// A resolved, accepted configuration produced by the negotiation pipeline.
///
/// `NegotiatedConfig` is a pure data struct — it holds resolved values. Helpers
/// that compute derived results (compatibility checks, ranking utilities, mode
/// filters) are free functions in separate modules, not methods on this struct.
///
/// The hardware-relevant fields (video mode, color encoding, transport, DSC, VRR)
/// are grouped in [`resolved`][NegotiatedConfig::resolved] as a [`ResolvedDisplayConfig`].
/// This lets drivers, InfoFrame encoders, and compositors depend only on `display-types`
/// for the programming interface without a hard dependency on `concordance`.
///
/// Generic over the warning and violation types, defaulting to those of the default engine.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct NegotiatedConfig<W = Warning, V = TaggedViolation<Violation>> {
    /// The resolved hardware configuration.
    ///
    /// Contains the video mode, color encoding, bit depth, link (with compression) and
    /// quantization range, and the signalling fields. The range is the default of the mode and
    /// encoding on the sink's interface (HDMI where the sink has an HDMI VSDB, else DVI). The
    /// signalling fields stay at their defaults: VRR (`resolved.vrr`) is always `Vrr::No` in the
    /// current release; see the roadmap.
    pub resolved: ResolvedDisplayConfig,

    /// The sources of the mode's declarations that permit this configuration, in the sink's
    /// list order.
    ///
    /// A VIC to send with this configuration is one these name; a declaration that does not
    /// permit it (a VIC the sink takes only in YCbCr 4:2:0, for an RGB configuration) is
    /// not listed. A declaration without a timing, beside a driven mode that has one, decides
    /// nothing about the color format and is listed. A declaration without a source names
    /// nothing and is not listed, so the list is empty for modes filled in without sources.
    /// Of a mode's declarations only the first 128 are counted as permitting.
    pub sources: Vec<ModeSource>,

    /// Non-fatal warnings about this accepted configuration.
    pub warnings: Vec<W>,

    /// Reasoning trace recording the decisions made during negotiation.
    pub trace: ReasoningTrace<V>,
}

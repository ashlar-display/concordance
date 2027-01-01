//! The `NegotiatedConfig` output type.

use display_types::ResolvedDisplayConfig;

use crate::engine::Warnings;
use crate::output::sources::PermittingSources;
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
///
/// # Size
///
/// It is the same type in every build. Without alloc its lists are arrays inside it, so with
/// the built-in types it is large: about 1.2 KiB on a 32-bit target (1172 bytes on
/// `thumbv7em-none-eabi`) and 1.4 KiB on a 64-bit one. Firmware chooses how many it keeps.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct NegotiatedConfig<W = Warning, V = TaggedViolation<Violation>> {
    /// The resolved hardware configuration.
    ///
    /// Contains the video mode, color encoding, bit depth, link (with compression) and
    /// quantization range, and the signalling fields. The resolver works out the values that
    /// are not enumerated ([`DefaultResolver`][crate::DefaultResolver]), among them whether
    /// the configuration could run with a variable refresh rate (`resolved.vrr`).
    pub resolved: ResolvedDisplayConfig,

    /// The sources of the mode's declarations that permit this configuration, in the sink's
    /// list order.
    ///
    /// A VIC to send with this configuration is one these name; a declaration that does not
    /// permit it (a VIC the sink takes only in YCbCr 4:2:0, for an RGB configuration) is
    /// not listed. A declaration without a timing, beside a driven mode that has one, decides
    /// nothing about the color format and is listed. A declaration without a source names
    /// nothing and is not listed, so the list is empty for modes filled in without sources.
    /// Of a mode's declarations only the first 128 are counted as permitting. Without alloc
    /// it stores the first [`MAX_PERMITTING_SOURCES`][crate::MAX_PERMITTING_SOURCES] and
    /// counts the rest.
    pub sources: PermittingSources,

    /// Non-fatal warnings about this accepted configuration, and what ranking knows of them
    /// ([`Warnings::facts`]).
    pub warnings: Warnings<W>,

    /// Reasoning trace recording the decisions made during negotiation.
    pub trace: ReasoningTrace<V>,
}

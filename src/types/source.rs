//! Source (GPU / transmitter) capability input types.

use display_types::ColorCapabilities;
use display_types::cea861::HdmiForumFrl;

/// A limit of the source: what it is, or that the caller does not know it.
///
/// An unknown limit rejects no candidate and ranks none; a candidate that depends on it
/// carries [`Warning::SourceUnknown`][crate::Warning::SourceUnknown].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit<T> {
    /// The source's limit, as stated.
    Known(T),
    /// Not known.
    Unknown,
}

impl<T> Limit<T> {
    /// The limit, `None` if it is unknown.
    pub fn known(self) -> Option<T> {
        match self {
            Self::Known(limit) => Some(limit),
            Self::Unknown => None,
        }
    }
}

/// Whether a source has an ability it can be without.
///
/// An unknown one is treated as [`Limit::Unknown`] is: it rejects no candidate, and one that
/// depends on it carries [`Warning::SourceUnknown`][crate::Warning::SourceUnknown].
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support<T> {
    /// The source does not have it.
    No,
    /// The source has it.
    Yes(T),
    /// Not known.
    Unknown,
}

bitflags::bitflags! {
    /// Source quirk flags that relax specific constraint checks.
    ///
    /// Flags are defined by concordance and correspond to known cases where a
    /// source or its driver diverges from HDMI in a predictable
    /// way. Pass `QuirkFlags::empty()` (the default) when no quirks apply.
    ///
    /// Callers cannot define their own bits; use
    /// [`NegotiatorBuilder::with_extra_rule`][crate::NegotiatorBuilder::with_extra_rule]
    /// to express constraints that fall outside the built-in rule set.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct QuirkFlags: u32 {
        /// Ignore the sink's declared vertical refresh rate range.
        ///
        /// Some TVs and variable-rate panels declare a narrow `min_v_rate`/`max_v_rate`
        /// window in their EDID range limits descriptor that does not reflect their true
        /// operating range. Setting this flag suppresses
        /// [`Violation::RefreshRateOutOfRange`][crate::output::warning::Violation::RefreshRateOutOfRange]
        /// so that modes outside the declared range are still considered. The range bounds
        /// only unlisted modes unless
        /// [`RuleOptions::refresh_rate_scope`][crate::RuleOptions::refresh_rate_scope] says
        /// otherwise, so the flag matters for those.
        const IGNORE_REFRESH_RATE_RANGE = 1 << 0;
        /// Accept a mode the sink does not list: a custom mode, a fallback for a sink with
        /// no readable EDID, or a caller's own list. Without it,
        /// [`ModeListedCheck`][crate::engine::checks::ModeListedCheck] refuses the mode with
        /// [`Violation::ModeNotListed`][crate::output::warning::Violation::ModeNotListed].
        /// The sink's range limits still bound an unlisted mode.
        const ACCEPT_UNLISTED_MODES = 1 << 1;
    }
}

/// Display Stream Compression capabilities of the source.
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DscCapabilities {
    /// Supports VESA DSC 1.2a.
    pub dsc_1p2: bool,
    /// Maximum number of slices the source encoder can produce. Nothing reads it yet: no
    /// compressed configuration is held to it.
    pub max_slices: u8,
    /// Maximum bits per pixel (in 1/16 increments) the source can encode. Nothing reads it
    /// yet: no compressed configuration is held to it.
    pub max_bpp_x16: u16,
}

impl DscCapabilities {
    /// Constructs a `DscCapabilities` with explicit values.
    pub const fn new(dsc_1p2: bool, max_slices: u8, max_bpp_x16: u16) -> Self {
        Self {
            dsc_1p2,
            max_slices,
            max_bpp_x16,
        }
    }
}

/// How a source runs a variable refresh rate (VRR).
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceVrr {
    /// The most lines a frame can have, which bounds how low the rate of a mode can go.
    /// `None` and `Some(0)` state no limit.
    pub max_v_total: Option<u32>,
}

impl SourceVrr {
    /// VRR with frames of up to `max_v_total` lines, `None` for no stated limit.
    pub const fn new(max_v_total: Option<u32>) -> Self {
        Self { max_v_total }
    }
}

/// Capabilities of the source (GPU or other HDMI transmitter).
///
/// The caller fills this struct in. Populating it from actual GPU hardware is the concern
/// of the source capability discovery library in the integration layer, not this library.
///
/// What a caller does not know it leaves unknown, rather than inventing a limit:
/// [`unknown`][Self::unknown] states nothing, and [`new`][Self::new] the two link rates.
///
/// Serialized data without a field takes that field's default, the one
/// [`unknown`][Self::unknown] has: what is not stated is unknown.
///
/// ```
/// use concordance::{Limit, SourceCapabilities, Support};
/// use display_types::cea861::HdmiForumFrl;
///
/// // A source whose limits are known.
/// let source = SourceCapabilities::new(600_000, HdmiForumFrl::Rate6Gbps4Lanes)
///     .with_dsc(Support::No);
/// assert_eq!(source.max_tmds_clock_khz, Limit::Known(600_000));
/// assert_eq!(source.formats, Limit::Unknown);
///
/// // A source of which nothing is known, as a compositor's often is.
/// let source = SourceCapabilities::unknown();
/// assert_eq!(source, SourceCapabilities::default());
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
pub struct SourceCapabilities {
    /// Maximum TMDS character rate the source can output, in kHz.
    ///
    /// A known 0 is a limit of 0: a source that sends no TMDS.
    /// [`CableCapabilities::max_tmds_clock`][crate::CableCapabilities::max_tmds_clock]
    /// differs: there a 0 states no limit.
    pub max_tmds_clock_khz: Limit<u32>,

    /// Maximum FRL rate the source supports.
    ///
    /// FRL rates are cumulative — this implies support for all lower tiers.
    /// [`HdmiForumFrl::NotSupported`] indicates a TMDS-only source.
    pub max_frl_rate: Limit<HdmiForumFrl>,

    /// The color encodings and bit depths the source outputs.
    pub formats: Limit<ColorCapabilities>,

    /// Source Display Stream Compression capabilities.
    pub dsc: Support<DscCapabilities>,

    /// Whether the source can run a variable refresh rate, and how far.
    ///
    /// An [`Unknown`][Support::Unknown] one is taken to have it: a configuration's
    /// `resolved.vrr` can be [`Vrr::Permitted`][display_types::Vrr::Permitted] with no warning.
    /// Only where VRR is asked for, and the configuration is
    /// [`Vrr::Enabled`][display_types::Vrr::Enabled], does it carry
    /// [`Warning::SourceUnknown`][crate::Warning::SourceUnknown]. A caller that offers VRR for
    /// a configuration that is `Permitted` has to know that its source has it.
    pub vrr: Support<SourceVrr>,

    /// Whether the source can scramble a TMDS link. `true` unless stated otherwise.
    pub scrambling: bool,

    /// Whether the source signals a stereo timing's 3D itself. `false` unless stated
    /// otherwise.
    pub stereo: bool,

    /// Whether the source can output interlaced modes. `true` unless stated otherwise.
    pub interlace: bool,

    /// Vendor-specific quirk overrides.
    pub quirks: QuirkFlags,
}

/// The same as [`SourceCapabilities::unknown`].
impl Default for SourceCapabilities {
    fn default() -> Self {
        Self::unknown()
    }
}

impl SourceCapabilities {
    /// A source with the two link rates known, and its formats, DSC and VRR unknown. It
    /// scrambles, outputs interlaced modes, signals no stereo and has no quirks.
    pub const fn new(max_tmds_clock_khz: u32, max_frl_rate: HdmiForumFrl) -> Self {
        let mut source = Self::unknown();
        source.max_tmds_clock_khz = Limit::Known(max_tmds_clock_khz);
        source.max_frl_rate = Limit::Known(max_frl_rate);
        source
    }

    /// A source of which nothing is known: every limit, DSC and VRR are unknown. It is taken to
    /// scramble and to output interlaced modes, and to signal no stereo.
    ///
    /// Nothing is refused for a limit that is unknown, so **the first entry of a ranked list
    /// may not be programmable**: an old source and a sink that takes 4K at 60 Hz, say. A
    /// caller tries the entries in order (a KMS caller with a test commit) until one is
    /// taken, or states the limits it knows.
    pub const fn unknown() -> Self {
        Self {
            max_tmds_clock_khz: Limit::Unknown,
            max_frl_rate: Limit::Unknown,
            formats: Limit::Unknown,
            dsc: Support::Unknown,
            vrr: Support::Unknown,
            scrambling: true,
            stereo: false,
            interlace: true,
            quirks: QuirkFlags::empty(),
        }
    }

    /// This source with `formats` in place of the ones it has.
    pub const fn with_formats(mut self, formats: Limit<ColorCapabilities>) -> Self {
        self.formats = formats;
        self
    }

    /// This source with `dsc` in place of what it has.
    pub const fn with_dsc(mut self, dsc: Support<DscCapabilities>) -> Self {
        self.dsc = dsc;
        self
    }

    /// This source with `vrr` in place of what it has.
    pub const fn with_vrr(mut self, vrr: Support<SourceVrr>) -> Self {
        self.vrr = vrr;
        self
    }

    /// This source with `scrambling` in place of what it has.
    pub const fn with_scrambling(mut self, scrambling: bool) -> Self {
        self.scrambling = scrambling;
        self
    }

    /// This source with `stereo` in place of what it has.
    pub const fn with_stereo(mut self, stereo: bool) -> Self {
        self.stereo = stereo;
        self
    }

    /// This source with `interlace` in place of what it has.
    pub const fn with_interlace(mut self, interlace: bool) -> Self {
        self.interlace = interlace;
        self
    }

    /// This source with `quirks` in place of the ones it has.
    pub const fn with_quirks(mut self, quirks: QuirkFlags) -> Self {
        self.quirks = quirks;
        self
    }

    /// Whether the source may compress: it declares DSC 1.2, or its DSC is unknown.
    pub(crate) fn may_compress(&self) -> bool {
        match self.dsc {
            Support::No => false,
            Support::Yes(dsc) => dsc.dsc_1p2,
            Support::Unknown => true,
        }
    }
}

/// A source that states everything and restricts nothing over TMDS: no TMDS limit, no FRL,
/// no DSC, every format at every depth. It accepts unlisted modes, for tests of the other
/// rules.
#[cfg(test)]
pub(crate) fn tmds_only_source() -> SourceCapabilities {
    use display_types::{ColorBitDepth, ColorBitDepths};

    let every_depth = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth6)
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12)
        .with(ColorBitDepth::Depth14)
        .with(ColorBitDepth::Depth16);
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = every_depth;
    formats.ycbcr444 = every_depth;
    formats.ycbcr422 = every_depth;
    formats.ycbcr420 = every_depth;
    let mut source = SourceCapabilities::new(u32::MAX, HdmiForumFrl::NotSupported)
        .with_formats(Limit::Known(formats))
        .with_dsc(Support::No);
    source.quirks = QuirkFlags::ACCEPT_UNLISTED_MODES;
    source
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;

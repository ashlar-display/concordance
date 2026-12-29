use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{Violation, Warning};
use crate::types::source::QuirkFlags;
use crate::types::{CableCapabilities, CandidateConfig, SinkCapabilities, SourceCapabilities};
#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::VideoMode;
use display_types::{pixel_clock_khz, repeated_form};

/// How a mode's refresh rate is compared with a sink's range limits, which are whole hertz.
///
/// Decoders that report exact rates (a DTD's 144.028 Hz) meet limits written in whole hertz
/// (144), and the implementations that read EDID compare them differently, so the
/// comparison is a setting of [`RefreshRateCheck`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeRateComparison {
    /// The rate rounded to the nearest hertz, compared inclusively: `min ≤ round(rate) ≤ max`.
    /// Linux rounds the rate to the nearest hertz (`4dce97c6c265`,
    /// `drivers/gpu/drm/drm_modes.c:1294`–`:1308`) and compares it inclusively
    /// (`drivers/gpu/drm/drm_edid.c:3676`–`:3691`); edid-decode accepts a rate up to half a
    /// hertz over a limit as rounding (v4l-utils `d2e89246cefc`,
    /// `utils/edid-decode/parse-base-block.cpp:1872`–`:1891`).
    #[default]
    RoundedHz,
    /// The exact rate within 1 % of the limits: `rate ≥ min × 0.99` and `rate ≤ max × 1.01`.
    /// The X server allows 1 % at both ends (`3e446104fe60`,
    /// `hw/xfree86/modes/xf86Modes.c:486`–`:489`, with `SYNC_TOLERANCE` 0.01 at
    /// `hw/xfree86/common/xf86str.h:753`); so does NVIDIA (open-gpu-kernel-modules
    /// `a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-modepool.c:1469`–`:1484`).
    OnePercent,
    /// The rate truncated to whole hertz, compared inclusively, as fbdev does (Linux
    /// `4dce97c6c265`, `drivers/video/fbdev/core/fbmon.c:1468`–`:1488`).
    TruncatedHz,
}

impl RangeRateComparison {
    /// Whether `rate` lies within `min_hz..=max_hz` under this comparison. An end that is
    /// `None` bounds nothing.
    pub fn contains(
        self,
        rate: display_types::RefreshRate,
        min_hz: Option<u16>,
        max_hz: Option<u16>,
    ) -> bool {
        let (numer, denom) = (u64::from(rate.numer()), u64::from(rate.denom()));
        let meets_min = |min: u16| {
            let min = u64::from(min);
            match self {
                Self::RoundedHz => min <= u64::from(rate.rounded_hz()),
                // Exact, in integers: 100 × rate ≥ 99 × min.
                Self::OnePercent => 100 * numer >= 99 * min * denom,
                Self::TruncatedHz => min <= numer / denom,
            }
        };
        let meets_max = |max: u16| {
            let max = u64::from(max);
            match self {
                Self::RoundedHz => u64::from(rate.rounded_hz()) <= max,
                // Exact, in integers: 100 × rate ≤ 101 × max.
                Self::OnePercent => 100 * numer <= 101 * max * denom,
                Self::TruncatedHz => numer / denom <= max,
            }
        };
        min_hz.is_none_or(meets_min) && max_hz.is_none_or(meets_max)
    }
}

/// What [`RefreshRateCheck`] does with a range whose minimum is above its maximum.
///
/// Implementations differ, so it is a setting of the check, and the default is a choice.
///
/// It acts only on the modes the range bounds. Under the default
/// [`RangeLimitScope::Unlisted`] that leaves out every mode the sink lists, so to hold those to
/// an inverted range as one of these says, set [`RefreshRateCheck::scope`] to
/// [`RangeLimitScope::All`] too.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InvertedRange {
    /// The range is not applied, and an accepted configuration carries
    /// [`Warning::RefreshRateRangeInverted`][crate::output::warning::Warning::RefreshRateRangeInverted].
    ///
    /// For a mode the sink lists, this is what libdisplay-info leads to, by dropping the
    /// descriptor (`548330bca9bd`, `edid.c:555`–`:561`); what NVIDIA's open modules do with a
    /// mode the EDID's range would exclude (`a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-modepool.c:1521`–`:1535`); and what the X server's RandR
    /// mode list does, which holds the sink's modes to a configured range only (`3e446104fe60`,
    /// `hw/xfree86/modes/xf86Crtc.c:1796`–`:1806`).
    #[default]
    NotApplied,
    /// The two limits are compared as the sink states them, so no rate passes, or only one
    /// within the comparison's tolerance.
    ///
    /// The X server's older mode validation does this to the modes it takes from the EDID
    /// (`3e446104fe60`, `hw/xfree86/common/xf86Mode.c:743`–`:755`, with the range from
    /// `hw/xfree86/modes/xf86EdidModes.c:1144`–`:1153`). Its RandR mode list
    /// (`hw/xfree86/modes/xf86Crtc.c:1806`) and Linux (`4dce97c6c265`,
    /// `drivers/gpu/drm/drm_edid.c:3676`–`:3691`) do it to the modes they add themselves.
    AsWritten,
    /// The range is replaced with 60 Hz alone, as Linux's fbdev does when it validates a mode
    /// (`4dce97c6c265`, `drivers/video/fbdev/core/fbmon.c:1448`–`:1455`). An accepted
    /// configuration carries [`Warning::RefreshRateRangeInverted`][crate::output::warning::Warning::RefreshRateRangeInverted].
    SixtyHz,
}

/// Which modes a sink's range limits bound.
///
/// The mode the candidate drives is listed if it matches an entry of
/// [`SinkCapabilities::supported_modes`]: the same size, scan, stereo mode and refresh rate to
/// the whole hertz. Where the mode gives a pixel clock, the entry must give one too, with the
/// same blanking and a clock within 1000/1001 of it, so that 59.94 Hz matches 60 Hz; an entry
/// without a timing lists no particular one.
///
/// Without an allocator there is no list, and a mode that names where in the EDID it came from
/// ([`VideoMode::source`]) is taken as listed: the check trusts that the caller has not changed
/// its timing.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeLimitScope {
    /// Only modes the sink does not list: a limit never removes a mode the sink declares.
    /// The enumerator offers only listed modes, so in a negotiation over a sink's own list the
    /// limits reject nothing and an inverted range is not reported; they act on a caller's own
    /// modes.
    /// Linux applies the limits to the modes it infers (`4dce97c6c265`,
    /// `drivers/gpu/drm/drm_edid.c:3708`, `:3765`); NVIDIA ignores a range that would exclude
    /// a mode of the EDID's (`a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-modepool.c:1346`–`:1358`,
    /// `:1521`–`:1535`).
    #[default]
    Unlisted,
    /// Every mode, listed or not, as the X server's older validation does (`3e446104fe60`,
    /// `hw/xfree86/common/xf86Mode.c:743`–`:775`), and NVIDIA on request.
    All,
}

impl RangeLimitScope {
    /// Whether the limits bound the mode `config` asks for.
    fn applies(self, sink: &SinkCapabilities, config: &CandidateConfig<'_>) -> bool {
        match self {
            Self::Unlisted => !is_listed(sink, config),
            Self::All => true,
        }
    }
}

/// Whether the sink lists the mode, as [`RangeLimitScope`] says.
#[cfg(any(feature = "alloc", feature = "std"))]
fn is_listed(sink: &SinkCapabilities, config: &CandidateConfig<'_>) -> bool {
    sink.supported_modes
        .as_slice()
        .iter()
        .any(|entry| same_mode(entry, config.mode))
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
fn is_listed(_: &SinkCapabilities, config: &CandidateConfig<'_>) -> bool {
    config.mode.source.is_some()
}

/// The step, in kHz, of a detailed timing's pixel clock field.
#[cfg(any(feature = "alloc", feature = "std"))]
const PIXEL_CLOCK_STEP_KHZ: u32 = 10;

/// Whether widths `a` and `b` differ as a pixel-repeated mode's two widths do.
#[cfg(any(feature = "alloc", feature = "std"))]
fn may_repeat(a: u16, b: u16) -> bool {
    let (narrow, wide) = (a.min(b), a.max(b));
    narrow != wide && narrow != 0 && wide % narrow == 0
}

/// Whether `mode` is the mode the sink's `entry` lists.
#[cfg(any(feature = "alloc", feature = "std"))]
fn same_mode(entry: &VideoMode, mode: &VideoMode) -> bool {
    if entry.height != mode.height {
        return false;
    }
    // A pixel-repeated mode matches its entry at either width: a negotiated configuration
    // holds the one the link carries, whatever the sink lists. Widening looks the timing up,
    // and this runs for every candidate against every entry, so it is done only where one
    // width is a multiple of the other.
    let widened =
        may_repeat(entry.width, mode.width).then(|| (repeated_form(entry), repeated_form(mode)));
    let (entry, mode) = widened
        .as_ref()
        .map_or((entry, mode), |(entry, mode)| (entry, mode));
    let shape = |m: &VideoMode| {
        (
            m.width,
            m.height,
            m.is_interlaced(),
            m.stereo,
            m.refresh_rate.map(|rate| rate.rounded_hz()),
        )
    };
    let blanking = |m: &VideoMode| {
        (
            (m.h_front_porch, m.h_sync_width, m.h_border, m.h_blank),
            (m.v_front_porch, m.v_sync_width, m.v_border, m.v_blank),
        )
    };
    // The 1000/1001 pair of one clock, each rounded to the field's step.
    let same_clock = |a: u32, b: u32| a.abs_diff(b) <= a.max(b) / 1000 + PIXEL_CLOCK_STEP_KHZ;
    let same_timing = match (entry.pixel_clock_khz, mode.pixel_clock_khz) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(a), Some(b)) => same_clock(a, b) && blanking(entry) == blanking(mode),
    };
    shape(entry) == shape(mode) && same_timing
}

/// The rate fbdev takes as both limits in place of an inverted range (`fbmon.c:1454`).
const FBDEV_FALLBACK_HZ: u16 = 60;

/// The sink's range where its minimum is above its maximum.
fn inverted_range_of(sink: &SinkCapabilities) -> Option<(u16, u16)> {
    let range = (sink.min_v_rate?, sink.max_v_rate?);
    (range.0 > range.1).then_some(range)
}

/// Checks that the requested refresh rate falls within the sink's supported range.
///
/// By default the range bounds only a mode the sink does not list; [`scope`][Self::scope]
/// says which modes it bounds.
///
/// Each end of the range is checked by itself: a sink that declares a maximum and no
/// minimum is held to the maximum, and the other way round.
///
/// A range whose minimum is above its maximum is by default not applied, and an accepted
/// configuration carries [`Warning::RefreshRateRangeInverted`]. [`InvertedRange`] says what
/// implementations do with one, and sets it.
///
/// [`Warning::RefreshRateRangeInverted`]: crate::output::warning::Warning::RefreshRateRangeInverted
///
/// The rate is compared with the limits as [`comparison`][Self::comparison] says; the default
/// rounds it to the nearest hertz.
///
/// [`DEFAULT_CHECKS`][super::DEFAULT_CHECKS] uses the default comparison. To choose another,
/// replace the check in a copy of the list:
///
/// ```
/// use concordance::engine::checks::{
///     BitDepthCheck, ColorEncodingCheck, DscCheck, FrlCapacityCheck, FrlCeilingCheck,
///     PixelClockCheck, RangeRateComparison, RefreshRateCheck, TmdsClockCheck,
/// };
/// use concordance::engine::rule::CheckList;
/// use concordance::engine::DefaultConstraintEngine;
/// use concordance::output::warning::Violation;
///
/// static LENIENT_CHECKS: CheckList<Violation> = &[
///     &FrlCeilingCheck::new(),
///     &RefreshRateCheck::new().with_comparison(RangeRateComparison::OnePercent),
///     &PixelClockCheck::new(),
///     &TmdsClockCheck::new(),
///     &ColorEncodingCheck::new(),
///     &BitDepthCheck::new(),
///     &DscCheck,
///     &FrlCapacityCheck,
/// ];
///
/// let engine = DefaultConstraintEngine::with_checks(LENIENT_CHECKS);
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RefreshRateCheck {
    /// How the rate is compared with the limits.
    pub comparison: RangeRateComparison,
    /// What is done with a range whose minimum is above its maximum.
    pub inverted_range: InvertedRange,
    /// Which modes the range bounds.
    pub scope: RangeLimitScope,
}

impl RefreshRateCheck {
    /// The check with the default comparison, [`RangeRateComparison::RoundedHz`], the
    /// default for an inverted range, [`InvertedRange::NotApplied`], and the default scope,
    /// [`RangeLimitScope::Unlisted`].
    pub const fn new() -> Self {
        Self {
            comparison: RangeRateComparison::RoundedHz,
            inverted_range: InvertedRange::NotApplied,
            scope: RangeLimitScope::Unlisted,
        }
    }

    /// Sets the comparison, returning the updated check.
    pub const fn with_comparison(mut self, comparison: RangeRateComparison) -> Self {
        self.comparison = comparison;
        self
    }

    /// Sets what is done with an inverted range, returning the updated check.
    pub const fn with_inverted_range(mut self, inverted_range: InvertedRange) -> Self {
        self.inverted_range = inverted_range;
        self
    }

    /// Sets which modes the range bounds, returning the updated check.
    pub const fn with_scope(mut self, scope: RangeLimitScope) -> Self {
        self.scope = scope;
        self
    }

    /// The limits a rate is compared with: the sink's, or what
    /// [`inverted_range`][Self::inverted_range] makes of an inverted range.
    fn limits(&self, sink: &SinkCapabilities) -> (Option<u16>, Option<u16>) {
        let declared = (sink.min_v_rate, sink.max_v_rate);
        if inverted_range_of(sink).is_none() {
            return declared;
        }
        match self.inverted_range {
            InvertedRange::NotApplied => (None, None),
            InvertedRange::AsWritten => declared,
            InvertedRange::SixtyHz => (Some(FBDEV_FALLBACK_HZ), Some(FBDEV_FALLBACK_HZ)),
        }
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for RefreshRateCheck {
    fn display_name(&self) -> &'static str {
        "refresh_rate_range"
    }

    fn warnings(
        &self,
        sink: &SinkCapabilities,
        source: &SourceCapabilities,
        _: &CableCapabilities,
        config: &CandidateConfig<'_>,
        warn: &mut dyn FnMut(Warning),
    ) {
        if source
            .quirks
            .contains(QuirkFlags::IGNORE_REFRESH_RATE_RANGE)
            || !self.scope.applies(sink, config)
        {
            return;
        }
        if self.inverted_range == InvertedRange::AsWritten {
            return;
        }
        if let Some((min_hz, max_hz)) = inverted_range_of(sink) {
            warn(Warning::RefreshRateRangeInverted { min_hz, max_hz });
        }
    }

    fn check(
        &self,
        sink: &SinkCapabilities,
        source: &SourceCapabilities,
        _cable: &CableCapabilities,
        config: &CandidateConfig<'_>,
    ) -> Option<V> {
        if source
            .quirks
            .contains(QuirkFlags::IGNORE_REFRESH_RATE_RANGE)
            || !self.scope.applies(sink, config)
        {
            return None;
        }
        let (min_hz, max_hz) = self.limits(sink);
        let rate_hz = config.mode.refresh_rate?;
        if !self.comparison.contains(rate_hz, min_hz, max_hz) {
            Some(
                Violation::RefreshRateOutOfRange {
                    rate_hz,
                    min_hz,
                    max_hz,
                }
                .into(),
            )
        } else {
            None
        }
    }
}

/// Checks that the pixel clock does not exceed the sink's declared maximum.
///
/// Reads `sink.max_pixel_clock_mhz`, which is populated from the EDID range limits
/// descriptor (descriptor type `0xFD`, byte 9). Applies to all link types — the pixel
/// clock ceiling is independent of encoding, bit depth, and whether the link is TMDS
/// or FRL.
///
/// By default the maximum bounds only a mode the sink does not list; [`scope`][Self::scope]
/// says which modes it bounds.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelClockCheck {
    /// Which modes the maximum bounds.
    pub scope: RangeLimitScope,
}

impl PixelClockCheck {
    /// The check with the default scope, [`RangeLimitScope::Unlisted`].
    pub const fn new() -> Self {
        Self {
            scope: RangeLimitScope::Unlisted,
        }
    }

    /// Sets which modes the maximum bounds, returning the updated check.
    pub const fn with_scope(mut self, scope: RangeLimitScope) -> Self {
        self.scope = scope;
        self
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for PixelClockCheck {
    fn display_name(&self) -> &'static str {
        "pixel_clock_ceiling"
    }

    fn warnings(
        &self,
        _: &crate::types::SinkCapabilities,
        _: &crate::types::SourceCapabilities,
        _: &crate::types::CableCapabilities,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(
        &self,
        sink: &SinkCapabilities,
        _source: &SourceCapabilities,
        _cable: &CableCapabilities,
        config: &CandidateConfig<'_>,
    ) -> Option<V> {
        let limit_mhz = sink.max_pixel_clock_mhz? as u32;
        if !self.scope.applies(sink, config) {
            return None;
        }
        // A mode sent with its pixels repeated counts the copies.
        let pixel_clock_khz = pixel_clock_khz(&repeated_form(config.mode));
        let required_mhz = pixel_clock_khz / 1000;
        if required_mhz > limit_mhz {
            use crate::output::warning::LimitSource;
            Some(
                Violation::PixelClockExceeded {
                    required_mhz,
                    limit_mhz,
                    limit_source: LimitSource::Sink,
                }
                .into(),
            )
        } else {
            None
        }
    }
}

/// The TMDS rate above which a link is scrambled, which a sink is told over SCDC.
// Linux `intel_hdmi.c` (4dce97c6c265) 2437 and `nouveau_connector.c` 1126-1132.
const SCRAMBLED_ABOVE_MHZ: u16 = 340;

/// The ceiling of a DVI sink that states none: the single link's. A source that drives a dual
/// link is not modelled.
// Linux `intel_hdmi.c` (4dce97c6c265) 1875-1880 and NVIDIA `nvkms-dpy.c` (open-gpu-kernel-modules
// a4b95f6a2db0) 1021-1031.
const DVI_SINGLE_LINK_MHZ: u16 = 165;

/// What [`TmdsClockCheck`] asks of a sink before allowing it a rate above 340 MHz, where the
/// link is scrambled and the sink is told so over SCDC.
///
/// Drivers differ on whether the sink's limit depends on it, so it is a setting of the check.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScdcRequirement {
    /// The rate the sink states is its limit, with or without SCDC, as Linux's EDID parser
    /// (`4dce97c6c265`, `drivers/gpu/drm/drm_edid.c:6352`–`:6360`) and Qualcomm (msm8998
    /// `d152ec623891`, `drivers/video/fbdev/msm/mdss_hdmi_edid.c:1453`–`:1473`) take it, and
    /// NVIDIA where there is an HDMI Forum block (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_edidext_861.c:1488`–`:1508`).
    #[default]
    NotRequired,
    /// A sink is held to 340 MHz unless its HDMI Forum block declares SCDC and states a
    /// rate, as nouveau holds a sink it cannot scramble (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/nouveau/nouveau_connector.c:1126`–`:1132`).
    Above340Mhz,
}

/// Which of a sink's two TMDS rates [`TmdsClockCheck`] takes as its limit: the HDMI VSDB's
/// maximum TMDS clock or the HDMI Forum block's maximum TMDS character rate. A value of 0
/// states no rate.
///
/// Drivers differ where the two disagree, so it is a setting of the check.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TmdsRateChoice {
    /// The Forum block's rate where it states one, else the VSDB's, as Qualcomm does
    /// (msm8998 `d152ec623891`, `drivers/video/fbdev/msm/mdss_hdmi_edid.c:1453`–`:1473`).
    /// Without an HDMI VSDB Qualcomm reads no Forum block (`:1449`); this takes its rate.
    #[default]
    ForumWhereStated,
    /// The Forum block's rate where it is above 340 MHz, else the VSDB's, as Linux's EDID
    /// parser does where the Forum block follows the VSDB (`4dce97c6c265`,
    /// `drivers/gpu/drm/drm_edid.c:6352`–`:6360` and `:6478`–`:6479`). Linux lets the later
    /// block win, and [`SinkCapabilities`] does not record their order.
    ForumAbove340Mhz,
    /// With a Forum block, the larger of the two and at least 340 MHz; without one, 340 MHz
    /// whatever the VSDB states, so
    /// [`unstated_hdmi_tmds_mhz`][TmdsClockCheck::unstated_hdmi_tmds_mhz] never applies.
    ///
    /// NVIDIA does this (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_edidext_861.c:1488`–`:1508` and
    /// `src/nvidia-modeset/src/nvkms-hdmi.c:2447`–`:2457`), with two differences that
    /// [`SinkCapabilities`] cannot express: it takes an HF-SCDB's rate alone, and gives an
    /// HF-VSDB without an HDMI VSDB 340 MHz, where this takes its rate.
    Nvidia,
    /// The Forum block's value wherever there is a Forum block, so that a 0 there leaves no
    /// rate stated, else the VSDB's. HiSilicon does this where the Forum block follows the
    /// VSDB (`1ee91262fff0`, `drv_hdmi_edid.c:989`–`:991` and `:1187`–`:1189`).
    ForumIncludingZero,
}

/// The rate [`TmdsClockCheck`] holds against the sink's limit for YCbCr 4:2:2.
///
/// 4:2:2 is sent at the 8-bit character rate whatever its depth, up to 12 bits (Linux
/// `4dce97c6c265`, `drivers/gpu/drm/display/drm_hdmi_helper.c:235`–`:259`; amdgpu
/// `drivers/gpu/drm/amd/display/dc/core/dc_resource.c:4064`–`:4094`), and the source's and
/// cable's limits are compared with that rate. Drivers differ on the sink's limit, so that is
/// a setting of the check. At 16 bits, which has no 4:2:2 rate and which no EDID yields, the
/// rate is multiplied by the depth under either setting.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ycbcr422SinkRate {
    /// The rate sent: the 8-bit one.
    #[default]
    AsSent,
    /// The rate multiplied by the depth, as amdgpu's mode validation does
    /// (`4dce97c6c265`, `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:846`–`:871`,
    /// `:985`–`:986`), which lowers the depth a sink near its limit is given.
    ByDepth,
}

/// Checks that the TMDS character rate does not exceed the ceiling for the link: the lowest
/// of the sink's, the source's and the cable's.
///
/// [`ycbcr422_sink_rate`][Self::ycbcr422_sink_rate] says which rate the sink's ceiling is
/// held against for YCbCr 4:2:2. The 340 MHz of a sink that cannot be scrambled is always
/// held against the rate sent, since scrambling is a matter of that rate.
///
/// The sink's ceiling is taken from its HDMI VSDB and HDMI Forum block as
/// [`rate_choice`][Self::rate_choice] says. An HDMI sink that states none is held to
/// [`unstated_hdmi_tmds_mhz`][Self::unstated_hdmi_tmds_mhz] (except under
/// [`TmdsRateChoice::Nvidia`]), and with
/// [`ScdcRequirement::Above340Mhz`] a sink that cannot be scrambled is held to 340 MHz. Both
/// are reported by [`Violation::TmdsClockExceeded`] as the sink's limit. A
/// [DVI sink][SinkCapabilities::interface] that states no rate is held to 165 MHz, a single
/// link's. Any other sink with neither block has no ceiling of its own unless SCDC is
/// required.
///
/// [`DEFAULT_CHECKS`][super::DEFAULT_CHECKS] uses [`new`][Self::new]. To set it otherwise,
/// replace the check in a copy of the list, as [`RefreshRateCheck`] shows, with one such as
/// `TmdsClockCheck::new().with_scdc(ScdcRequirement::Above340Mhz)`.
/// [`is_config_viable`][crate::is_config_viable] always uses the default checks: for other
/// settings, call [`check`][crate::engine::ConstraintEngine::check] on an engine built from
/// that list.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TmdsClockCheck {
    /// Whether a rate above 340 MHz needs the sink's SCDC.
    pub scdc: ScdcRequirement,
    /// The ceiling of an HDMI sink that states no maximum TMDS rate: its HDMI VSDB has no
    /// value or a 0, and its HDMI Forum block
    /// ([`HdmiForumSinkCap::max_tmds_rate_mhz`][display_types::cea861::HdmiForumSinkCap::max_tmds_rate_mhz])
    /// is absent or says 0. `None` sets no ceiling, and so does `Some(0)`: 0 states no value,
    /// as in the EDID.
    ///
    /// [`TmdsRateChoice::Nvidia`] leaves no such sink, so this has no effect under it. Under
    /// [`ScdcRequirement::Above340Mhz`] such a sink cannot be scrambled and is sent at most
    /// 340 MHz, whatever is set here. Under [`Ycbcr422SinkRate::ByDepth`] the value set here
    /// is still held against the multiplied rate.
    ///
    /// Implementations do not agree, and `Some(340)` is chosen: nouveau (Linux
    /// `4dce97c6c265`, `drivers/gpu/drm/nouveau/nouveau_connector.c:1126`–`:1132`, without
    /// scrambling support), NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-hdmi.c:2444`–`:2458`) and Rockchip (rockchip-linux
    /// `1ba51b059f25`, `drivers/gpu/drm/rockchip/dw_hdmi-rockchip.c:1968`–`:1976`) hold such
    /// a sink to 340 MHz, HiSilicon (`1ee91262fff0`, `drv_hdmi_intf.c:653`–`:658`) to 300,
    /// and i915, amdgpu, meson, Linux's DRM helper and Qualcomm set no limit.
    pub unstated_hdmi_tmds_mhz: Option<u16>,
    /// Which of the HDMI VSDB's and the HDMI Forum block's rates is the sink's limit.
    pub rate_choice: TmdsRateChoice,
    /// The rate held against the sink's limit for YCbCr 4:2:2.
    pub ycbcr422_sink_rate: Ycbcr422SinkRate,
}

impl Default for TmdsClockCheck {
    fn default() -> Self {
        Self::new()
    }
}

impl TmdsClockCheck {
    /// The check with the defaults: [`ScdcRequirement::NotRequired`],
    /// [`TmdsRateChoice::ForumWhereStated`], [`Ycbcr422SinkRate::AsSent`], and 340 MHz for an
    /// HDMI sink that states no rate.
    pub const fn new() -> Self {
        Self {
            scdc: ScdcRequirement::NotRequired,
            unstated_hdmi_tmds_mhz: Some(SCRAMBLED_ABOVE_MHZ),
            rate_choice: TmdsRateChoice::ForumWhereStated,
            ycbcr422_sink_rate: Ycbcr422SinkRate::AsSent,
        }
    }

    /// Sets the rate held against the sink's limit for YCbCr 4:2:2, returning the updated
    /// check.
    pub const fn with_ycbcr422_sink_rate(mut self, rate: Ycbcr422SinkRate) -> Self {
        self.ycbcr422_sink_rate = rate;
        self
    }

    /// Sets which of the sink's two rates is its limit, returning the updated check.
    pub const fn with_rate_choice(mut self, rate_choice: TmdsRateChoice) -> Self {
        self.rate_choice = rate_choice;
        self
    }

    /// Sets the SCDC requirement, returning the updated check.
    pub const fn with_scdc(mut self, scdc: ScdcRequirement) -> Self {
        self.scdc = scdc;
        self
    }

    /// Sets the ceiling of an HDMI sink that states none, returning the updated check.
    pub const fn with_unstated_hdmi_tmds_mhz(mut self, mhz: Option<u16>) -> Self {
        self.unstated_hdmi_tmds_mhz = mhz;
        self
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for TmdsClockCheck {
    fn display_name(&self) -> &'static str {
        "tmds_clock_ceiling"
    }

    fn warnings(
        &self,
        _: &crate::types::SinkCapabilities,
        _: &crate::types::SourceCapabilities,
        _: &crate::types::CableCapabilities,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(
        &self,
        sink: &SinkCapabilities,
        source: &SourceCapabilities,
        cable: &CableCapabilities,
        config: &CandidateConfig<'_>,
    ) -> Option<V> {
        // Skip FRL candidates — TMDS clock is not relevant for FRL links.
        use display_types::cea861::HdmiForumFrl;
        if config.frl_rate != HdmiForumFrl::NotSupported {
            return None;
        }

        // A mode sent with its pixels repeated counts the copies.
        let pixel_clock_khz = pixel_clock_khz(&repeated_form(config.mode));

        // TMDS character clock depends on color encoding and bit depth.
        // YCbCr 4:2:0 halves the pixel rate; deep color multiplies it.
        let encoding_denom = match config.color_encoding {
            display_types::ColorFormat::YCbCr420 => 2u32,
            _ => 1u32,
        };
        let depth_numer = match config.bit_depth {
            display_types::ColorBitDepth::Depth10 => 5u32,
            display_types::ColorBitDepth::Depth12 => 6u32,
            display_types::ColorBitDepth::Depth16 => 8u32,
            _ => 4u32, // 8 bpc: clock × 1
        };
        // tmds_clock = pixel_clock × depth_numer / (4 × encoding_denom)
        // Computed in u64: the pixel clock comes from sink-supplied EDID data and can be
        // anywhere in u32 range, so the deep-color multiply would overflow u32.
        let by_depth_khz =
            u64::from(pixel_clock_khz) * u64::from(depth_numer) / u64::from(4 * encoding_denom);
        // 4:2:2 up to 12 bits is sent at the 8-bit rate.
        let tmds_khz = if config.color_encoding == display_types::ColorFormat::YCbCr422
            && config.bit_depth != display_types::ColorBitDepth::Depth16
        {
            u64::from(pixel_clock_khz)
        } else {
            by_depth_khz
        };
        let sink_tmds_khz = match self.ycbcr422_sink_rate {
            Ycbcr422SinkRate::AsSent => tmds_khz,
            // Only 4:2:2 is sent at another rate than the depth gives.
            Ycbcr422SinkRate::ByDepth => by_depth_khz,
        };

        // Find the binding ceiling across sink, source, and cable.
        // A sink may state its TMDS ceiling in the HDMI VSDB, the HDMI Forum block, or
        // both (an HDMI 2.0 sink commonly states 300 MHz in the VSDB and 600 MHz in the
        // Forum block), and `rate_choice` says which is its limit. A 0 in either states no
        // value, and an HDMI sink that states none is held to `unstated_hdmi_tmds_mhz`. A
        // sink with neither block gets no limit from them.
        // A VSDB value of 0: i915 `intel_hdmi.c` (4dce97c6c265) 1875-1878 and NVIDIA
        // `nvt_edidext_861.c` (open-gpu-kernel-modules a4b95f6a2db0) 1506-1508 do not take
        // it as a limit of 0.
        let forum = sink.hdmi_forum.as_ref();
        let forum_mhz = forum.map(|hf| hf.max_tmds_rate_mhz).filter(|&mhz| mhz > 0);
        let vsdb_mhz = sink
            .hdmi_vsdb
            .as_ref()
            .and_then(|v| v.max_tmds_clock_mhz)
            .filter(|&mhz| mhz > 0);
        let hdmi_sink = sink.hdmi_vsdb.is_some() || forum.is_some();
        let chosen_mhz = match self.rate_choice {
            TmdsRateChoice::ForumWhereStated => forum_mhz.or(vsdb_mhz),
            TmdsRateChoice::ForumAbove340Mhz => forum_mhz
                .filter(|&mhz| mhz > SCRAMBLED_ABOVE_MHZ)
                .or(vsdb_mhz),
            // `None` orders below every rate, so `max` keeps whichever rates are stated.
            TmdsRateChoice::Nvidia if forum.is_some() => {
                forum_mhz.max(vsdb_mhz).max(Some(SCRAMBLED_ABOVE_MHZ))
            }
            TmdsRateChoice::Nvidia => sink.hdmi_vsdb.is_some().then_some(SCRAMBLED_ABOVE_MHZ),
            TmdsRateChoice::ForumIncludingZero if forum.is_some() => forum_mhz,
            TmdsRateChoice::ForumIncludingZero => vsdb_mhz,
        };
        let stated_mhz = chosen_mhz.or(if sink.is_dvi() {
            Some(DVI_SINGLE_LINK_MHZ)
        } else if hdmi_sink {
            self.unstated_hdmi_tmds_mhz.filter(|&mhz| mhz > 0)
        } else {
            None
        });
        let can_be_scrambled = forum_mhz.is_some() && forum.is_some_and(|hf| hf.scdc_present);
        // Scrambling is a matter of the rate sent, so this cap is apart from the sink's ceiling.
        let unscrambled_limit = match self.scdc {
            ScdcRequirement::Above340Mhz if !can_be_scrambled => {
                u32::from(SCRAMBLED_ABOVE_MHZ) * 1000
            }
            _ => u32::MAX,
        };
        let sink_limit = stated_mhz.map_or(u32::MAX, |mhz| u32::from(mhz) * 1000);
        let source_limit = if source.max_tmds_clock > 0 {
            source.max_tmds_clock
        } else {
            u32::MAX
        };
        let cable_limit = if cable.max_tmds_clock > 0 {
            cable.max_tmds_clock
        } else {
            u32::MAX
        };
        // Each limit the rate compared with it exceeds; the lowest of them is reported. Cable
        // takes priority over source over sink where they share it: cable replacement is the
        // most actionable fix.
        use crate::output::warning::LimitSource;
        [
            (cable_limit, tmds_khz, LimitSource::Cable),
            (source_limit, tmds_khz, LimitSource::Source),
            (unscrambled_limit, tmds_khz, LimitSource::Sink),
            (sink_limit, sink_tmds_khz, LimitSource::Sink),
        ]
        .into_iter()
        .filter(|&(limit_khz, required_khz, _)| {
            limit_khz != u32::MAX && required_khz > u64::from(limit_khz)
        })
        .min_by_key(|&(limit_khz, ..)| limit_khz)
        .map(|(limit_khz, required_khz, limit_source)| {
            Violation::TmdsClockExceeded {
                required_mhz: u32::try_from(required_khz / 1000).unwrap_or(u32::MAX),
                limit_mhz: limit_khz / 1000,
                limit_source,
            }
            .into()
        })
    }
}

#[cfg(test)]
#[path = "timing_tests.rs"]
mod tests;

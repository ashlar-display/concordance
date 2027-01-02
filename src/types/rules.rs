//! The settings of the built-in rules.

use crate::audio::{AudioLimits, CompressedFormats, PcmChannels};
use crate::engine::checks::{
    DscSinkFlags, DviFrl, FrlAudioLoad, FrlAudioOverflow, InvertedRange, RangeLimitScope,
    RangeRateComparison, SCRAMBLING_THRESHOLD_MHZ, ScdcRequirement, TmdsRateChoice, Ycbcr422Depth,
    Ycbcr422SdInterlaced, Ycbcr422SinkRate,
};
use crate::resolver::{
    AllmFollowsVrr, AspectChoice, Bt2020Gate, DviCeRange, HdrAt8Bits, HdrBt2020, HdrColorimetry,
    HdrEotfGate, HdrMetadataType1, RgbRange, VrrAboveMaximum, VrrAtMinimum, VrrBelow50Hz,
    VrrBelow720Lines, VrrInterlaced, VrrMargin, VrrMinimum, VrrNoMaximum, VrrOnTmds,
    VrrRangeValues, YcbcrRange,
};
use display_types::Vic35Repetitions;

/// The settings of the built-in constraint rules and resolver, for behaviour on which
/// implementations differ.
///
/// [`Inputs`][crate::Inputs] borrows one, so every check, probe and negotiation of the same
/// inputs reads the same settings. [`Inputs::new`][crate::Inputs::new] takes the defaults;
/// [`Inputs::with_rules`][crate::Inputs::with_rules] sets others. A rule reads
/// `inputs.rules`.
///
/// Serialized data without a field takes that field's default.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
pub struct RuleOptions {
    /// How a mode's refresh rate is compared with the sink's vertical refresh range.
    ///
    /// [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck] reads it.
    pub refresh_rate_comparison: RangeRateComparison,
    /// What is done with a sink's vertical refresh range whose minimum is above its
    /// maximum.
    ///
    /// [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck] reads it. It acts only on
    /// the modes [`refresh_rate_scope`][Self::refresh_rate_scope] says the range bounds.
    pub inverted_range: InvertedRange,
    /// Which modes the sink's vertical refresh range bounds.
    ///
    /// [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck] reads it.
    pub refresh_rate_scope: RangeLimitScope,
    /// Which modes the sink's maximum pixel clock bounds.
    ///
    /// [`PixelClockCheck`][crate::engine::checks::PixelClockCheck] reads it. It is apart from
    /// [`refresh_rate_scope`][Self::refresh_rate_scope]: the two can differ.
    pub pixel_clock_scope: RangeLimitScope,
    /// Whether a TMDS character rate above 340 MHz needs the sink's SCDC.
    ///
    /// [`TmdsClockCheck`][crate::engine::checks::TmdsClockCheck] reads it.
    pub scdc_requirement: ScdcRequirement,
    /// The ceiling of the TMDS character rate for an HDMI sink
    /// ([`interface`][crate::SinkCapabilities::interface]) that states no maximum: its HDMI
    /// VSDB is absent or has no value or a 0, and its HDMI Forum block
    /// ([`HdmiForumSinkCap::max_tmds_rate_mhz`][display_types::cea861::HdmiForumSinkCap::max_tmds_rate_mhz])
    /// is absent or says 0. `None` sets no ceiling, and so does `Some(0)`: 0 states no value,
    /// as in the EDID.
    ///
    /// Under [`TmdsRateChoice::Nvidia`] only a sink with neither block is such a one. Under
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
    ///
    /// [`TmdsClockCheck`][crate::engine::checks::TmdsClockCheck] reads it.
    pub unstated_hdmi_tmds_mhz: Option<u16>,
    /// Which of the HDMI VSDB's and the HDMI Forum block's maximum rates is the sink's limit
    /// on the TMDS character rate.
    ///
    /// [`TmdsClockCheck`][crate::engine::checks::TmdsClockCheck] reads it. Under
    /// [`TmdsRateChoice::Nvidia`],
    /// [`unstated_hdmi_tmds_mhz`][Self::unstated_hdmi_tmds_mhz] applies only to a sink with
    /// neither block.
    pub tmds_rate_choice: TmdsRateChoice,
    /// The TMDS character rate held against the sink's limit for YCbCr 4:2:2.
    ///
    /// [`TmdsClockCheck`][crate::engine::checks::TmdsClockCheck] reads it.
    pub ycbcr422_sink_rate: Ycbcr422SinkRate,
    /// Whether YCbCr 4:2:2 is offered on standard-definition interlaced modes.
    ///
    /// [`ColorEncodingCheck`][crate::engine::checks::ColorEncodingCheck] reads it.
    pub ycbcr422_sd_interlaced: Ycbcr422SdInterlaced,
    /// The bit depths at which a sink that takes YCbCr 4:2:2 is taken to take it.
    ///
    /// [`BitDepthCheck`][crate::engine::checks::BitDepthCheck] reads it.
    pub ycbcr422_depth: Ycbcr422Depth,
    /// Whether a [DVI sink][crate::SinkCapabilities::interface] that has an HDMI Forum block
    /// may use the FRL rates it states.
    ///
    /// [`FrlCeilingCheck`][crate::engine::checks::FrlCeilingCheck] reads it.
    pub dvi_frl: DviFrl,
    /// Which of the sink's DSC flags a compressed format needs.
    ///
    /// [`DscCheck`][crate::engine::checks::DscCheck] reads it.
    pub dsc_sink_flags: DscSinkFlags,
    /// The audio counted against an FRL rate.
    ///
    /// [`FrlCapacityCheck`][crate::engine::checks::FrlCapacityCheck] reads it.
    pub frl_audio_load: FrlAudioLoad,
    /// What is done where an FRL rate carries the video and not the video with the audio
    /// counted.
    ///
    /// [`FrlCapacityCheck`][crate::engine::checks::FrlCapacityCheck] reads it.
    pub frl_audio_overflow: FrlAudioOverflow,
    /// How the sink's audio descriptors bound a stream's channels and sample rate.
    ///
    /// [`pcm_capabilities`][crate::pcm_capabilities] and
    /// [`check_audio`][crate::check_audio] read it.
    pub audio_limits: AudioLimits,
    /// Which descriptors bound a PCM stream's channels.
    ///
    /// [`pcm_capabilities`][crate::pcm_capabilities] and
    /// [`check_audio`][crate::check_audio] read it.
    pub pcm_channels: PcmChannels,
    /// Whether the sink's descriptors say which compressed formats it takes.
    ///
    /// [`check_audio`][crate::check_audio] reads it.
    pub compressed_formats: CompressedFormats,
    /// Which aspect is taken where a mode's permitting declarations state several and none
    /// is asked for.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub aspect_choice: AspectChoice,
    /// How often VICs 35 to 38, 2880×480p and 2880×576p, may send each pixel.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it, and the negotiator for a
    /// requested repetition. [`Vic35Repetitions`] cites the sources.
    pub repetition_vic35: Vic35Repetitions,
    /// The range of RGB when none is asked for.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub rgb_range: RgbRange,
    /// The range of an RGB CE mode to a DVI sink when none is asked for.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub dvi_ce_range: DviCeRange,
    /// The range of YCbCr when none is asked for.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub ycbcr_range: YcbcrRange,
    /// What the sink's HDR static metadata block has to declare for an HDR transfer function.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub hdr_eotf_gate: HdrEotfGate,
    /// Which HDR transfer functions need the sink to declare BT.2020 as well.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub hdr_bt2020: HdrBt2020,
    /// Whether an HDR transfer function needs static metadata type 1.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub hdr_metadata_type1: HdrMetadataType1,
    /// Whether an HDR transfer function is kept at 8 bits per component or fewer.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub hdr_at_8_bits: HdrAt8Bits,
    /// Where BT.2020 is permitted, and how the sink's declaration of it is read.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub bt2020_gate: Bt2020Gate,
    /// The colorimetry of an HDR transfer function for which none is asked for.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub hdr_colorimetry: HdrColorimetry,
    /// What a sink's VRR range with a value out of the usual range does.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_range_values: VrrRangeValues,
    /// Whether a TMDS link takes VRR.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_on_tmds: VrrOnTmds,
    /// Whether an interlaced mode gets VRR.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_interlaced: VrrInterlaced,
    /// Whether a mode with fewer than 720 active lines gets VRR.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_below_720_lines: VrrBelow720Lines,
    /// Whether a mode below 50 Hz gets VRR.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_below_50_hz: VrrBelow50Hz,
    /// Whether a mode at the sink's lowest rate gets VRR.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_at_minimum: VrrAtMinimum,
    /// Whether a mode above the sink's highest rate gets VRR.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_above_maximum: VrrAboveMaximum,
    /// How wide a VRR range has to be.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_margin: VrrMargin,
    /// The highest rate of a sink whose HDMI Forum block states none.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_no_maximum: VrrNoMaximum,
    /// The lowest rate of a VRR range.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub vrr_minimum: VrrMinimum,
    /// Whether ALLM is on where VRR is enabled and ALLM was not asked for.
    ///
    /// [`DefaultResolver`][crate::DefaultResolver] reads it.
    pub allm_follows_vrr: AllmFollowsVrr,
}

impl RuleOptions {
    /// The defaults of every setting.
    pub const fn new() -> Self {
        Self {
            refresh_rate_comparison: RangeRateComparison::RoundedHz,
            inverted_range: InvertedRange::NotApplied,
            refresh_rate_scope: RangeLimitScope::Unlisted,
            pixel_clock_scope: RangeLimitScope::Unlisted,
            scdc_requirement: ScdcRequirement::NotRequired,
            unstated_hdmi_tmds_mhz: Some(SCRAMBLING_THRESHOLD_MHZ),
            tmds_rate_choice: TmdsRateChoice::ForumWhereStated,
            ycbcr422_sink_rate: Ycbcr422SinkRate::AsSent,
            ycbcr422_sd_interlaced: Ycbcr422SdInterlaced::Allowed,
            ycbcr422_depth: Ycbcr422Depth::AsDeclared,
            dvi_frl: DviFrl::Refused,
            dsc_sink_flags: DscSinkFlags::Required,
            frl_audio_load: FrlAudioLoad::Stated,
            frl_audio_overflow: FrlAudioOverflow::RejectStated,
            audio_limits: AudioLimits::PerDescriptor,
            pcm_channels: PcmChannels::AnyDescriptor,
            compressed_formats: CompressedFormats::NotGated,
            aspect_choice: AspectChoice::Widescreen,
            repetition_vic35: Vic35Repetitions::OneTwoOrFour,
            rgb_range: RgbRange::FormatDefault,
            dvi_ce_range: DviCeRange::Full,
            ycbcr_range: YcbcrRange::Limited,
            hdr_eotf_gate: HdrEotfGate::Declared,
            hdr_bt2020: HdrBt2020::ForPq,
            hdr_metadata_type1: HdrMetadataType1::Required,
            hdr_at_8_bits: HdrAt8Bits::Permitted,
            bt2020_gate: Bt2020Gate::Declared,
            hdr_colorimetry: HdrColorimetry::AsAsked,
            vrr_range_values: VrrRangeValues::AsStated,
            vrr_on_tmds: VrrOnTmds::Permitted,
            vrr_interlaced: VrrInterlaced::Refused,
            vrr_below_720_lines: VrrBelow720Lines::Permitted,
            vrr_below_50_hz: VrrBelow50Hz::Permitted,
            vrr_at_minimum: VrrAtMinimum::Permitted,
            vrr_above_maximum: VrrAboveMaximum::Permitted,
            vrr_margin: VrrMargin::Over10Hz,
            vrr_no_maximum: VrrNoMaximum::ModeRate,
            vrr_minimum: VrrMinimum::Declared,
            allm_follows_vrr: AllmFollowsVrr::No,
        }
    }

    /// Sets [`refresh_rate_comparison`][Self::refresh_rate_comparison].
    pub const fn with_refresh_rate_comparison(
        mut self,
        refresh_rate_comparison: RangeRateComparison,
    ) -> Self {
        self.refresh_rate_comparison = refresh_rate_comparison;
        self
    }

    /// Sets [`inverted_range`][Self::inverted_range].
    pub const fn with_inverted_range(mut self, inverted_range: InvertedRange) -> Self {
        self.inverted_range = inverted_range;
        self
    }

    /// Sets [`refresh_rate_scope`][Self::refresh_rate_scope].
    pub const fn with_refresh_rate_scope(mut self, refresh_rate_scope: RangeLimitScope) -> Self {
        self.refresh_rate_scope = refresh_rate_scope;
        self
    }

    /// Sets [`pixel_clock_scope`][Self::pixel_clock_scope].
    pub const fn with_pixel_clock_scope(mut self, pixel_clock_scope: RangeLimitScope) -> Self {
        self.pixel_clock_scope = pixel_clock_scope;
        self
    }

    /// Sets [`scdc_requirement`][Self::scdc_requirement].
    pub const fn with_scdc_requirement(mut self, scdc_requirement: ScdcRequirement) -> Self {
        self.scdc_requirement = scdc_requirement;
        self
    }

    /// Sets [`unstated_hdmi_tmds_mhz`][Self::unstated_hdmi_tmds_mhz].
    pub const fn with_unstated_hdmi_tmds_mhz(
        mut self,
        unstated_hdmi_tmds_mhz: Option<u16>,
    ) -> Self {
        self.unstated_hdmi_tmds_mhz = unstated_hdmi_tmds_mhz;
        self
    }

    /// Sets [`tmds_rate_choice`][Self::tmds_rate_choice].
    pub const fn with_tmds_rate_choice(mut self, tmds_rate_choice: TmdsRateChoice) -> Self {
        self.tmds_rate_choice = tmds_rate_choice;
        self
    }

    /// Sets [`ycbcr422_sink_rate`][Self::ycbcr422_sink_rate].
    pub const fn with_ycbcr422_sink_rate(mut self, ycbcr422_sink_rate: Ycbcr422SinkRate) -> Self {
        self.ycbcr422_sink_rate = ycbcr422_sink_rate;
        self
    }

    /// Sets [`ycbcr422_sd_interlaced`][Self::ycbcr422_sd_interlaced].
    pub const fn with_ycbcr422_sd_interlaced(
        mut self,
        ycbcr422_sd_interlaced: Ycbcr422SdInterlaced,
    ) -> Self {
        self.ycbcr422_sd_interlaced = ycbcr422_sd_interlaced;
        self
    }

    /// Sets [`ycbcr422_depth`][Self::ycbcr422_depth].
    pub const fn with_ycbcr422_depth(mut self, ycbcr422_depth: Ycbcr422Depth) -> Self {
        self.ycbcr422_depth = ycbcr422_depth;
        self
    }

    /// Sets [`dvi_frl`][Self::dvi_frl].
    pub const fn with_dvi_frl(mut self, dvi_frl: DviFrl) -> Self {
        self.dvi_frl = dvi_frl;
        self
    }

    /// Sets [`dsc_sink_flags`][Self::dsc_sink_flags].
    pub const fn with_dsc_sink_flags(mut self, dsc_sink_flags: DscSinkFlags) -> Self {
        self.dsc_sink_flags = dsc_sink_flags;
        self
    }

    /// Sets [`frl_audio_load`][Self::frl_audio_load].
    pub const fn with_frl_audio_load(mut self, frl_audio_load: FrlAudioLoad) -> Self {
        self.frl_audio_load = frl_audio_load;
        self
    }

    /// Sets [`frl_audio_overflow`][Self::frl_audio_overflow].
    pub const fn with_frl_audio_overflow(mut self, frl_audio_overflow: FrlAudioOverflow) -> Self {
        self.frl_audio_overflow = frl_audio_overflow;
        self
    }

    /// Sets [`audio_limits`][Self::audio_limits].
    pub const fn with_audio_limits(mut self, audio_limits: AudioLimits) -> Self {
        self.audio_limits = audio_limits;
        self
    }

    /// Sets [`pcm_channels`][Self::pcm_channels].
    pub const fn with_pcm_channels(mut self, pcm_channels: PcmChannels) -> Self {
        self.pcm_channels = pcm_channels;
        self
    }

    /// Sets [`compressed_formats`][Self::compressed_formats].
    pub const fn with_compressed_formats(mut self, compressed_formats: CompressedFormats) -> Self {
        self.compressed_formats = compressed_formats;
        self
    }

    /// Sets [`aspect_choice`][Self::aspect_choice].
    pub const fn with_aspect_choice(mut self, aspect_choice: AspectChoice) -> Self {
        self.aspect_choice = aspect_choice;
        self
    }

    /// Sets [`repetition_vic35`][Self::repetition_vic35].
    pub const fn with_repetition_vic35(mut self, repetition_vic35: Vic35Repetitions) -> Self {
        self.repetition_vic35 = repetition_vic35;
        self
    }

    /// Sets [`rgb_range`][Self::rgb_range].
    pub const fn with_rgb_range(mut self, rgb_range: RgbRange) -> Self {
        self.rgb_range = rgb_range;
        self
    }

    /// Sets [`dvi_ce_range`][Self::dvi_ce_range].
    pub const fn with_dvi_ce_range(mut self, dvi_ce_range: DviCeRange) -> Self {
        self.dvi_ce_range = dvi_ce_range;
        self
    }

    /// Sets [`ycbcr_range`][Self::ycbcr_range].
    pub const fn with_ycbcr_range(mut self, ycbcr_range: YcbcrRange) -> Self {
        self.ycbcr_range = ycbcr_range;
        self
    }

    /// Sets [`hdr_eotf_gate`][Self::hdr_eotf_gate].
    pub const fn with_hdr_eotf_gate(mut self, hdr_eotf_gate: HdrEotfGate) -> Self {
        self.hdr_eotf_gate = hdr_eotf_gate;
        self
    }

    /// Sets [`hdr_bt2020`][Self::hdr_bt2020].
    pub const fn with_hdr_bt2020(mut self, hdr_bt2020: HdrBt2020) -> Self {
        self.hdr_bt2020 = hdr_bt2020;
        self
    }

    /// Sets [`hdr_metadata_type1`][Self::hdr_metadata_type1].
    pub const fn with_hdr_metadata_type1(mut self, hdr_metadata_type1: HdrMetadataType1) -> Self {
        self.hdr_metadata_type1 = hdr_metadata_type1;
        self
    }

    /// Sets [`hdr_at_8_bits`][Self::hdr_at_8_bits].
    pub const fn with_hdr_at_8_bits(mut self, hdr_at_8_bits: HdrAt8Bits) -> Self {
        self.hdr_at_8_bits = hdr_at_8_bits;
        self
    }

    /// Sets [`bt2020_gate`][Self::bt2020_gate].
    pub const fn with_bt2020_gate(mut self, bt2020_gate: Bt2020Gate) -> Self {
        self.bt2020_gate = bt2020_gate;
        self
    }

    /// Sets [`hdr_colorimetry`][Self::hdr_colorimetry].
    pub const fn with_hdr_colorimetry(mut self, hdr_colorimetry: HdrColorimetry) -> Self {
        self.hdr_colorimetry = hdr_colorimetry;
        self
    }

    /// Sets [`vrr_range_values`][Self::vrr_range_values].
    pub const fn with_vrr_range_values(mut self, vrr_range_values: VrrRangeValues) -> Self {
        self.vrr_range_values = vrr_range_values;
        self
    }

    /// Sets [`vrr_on_tmds`][Self::vrr_on_tmds].
    pub const fn with_vrr_on_tmds(mut self, vrr_on_tmds: VrrOnTmds) -> Self {
        self.vrr_on_tmds = vrr_on_tmds;
        self
    }

    /// Sets [`vrr_interlaced`][Self::vrr_interlaced].
    pub const fn with_vrr_interlaced(mut self, vrr_interlaced: VrrInterlaced) -> Self {
        self.vrr_interlaced = vrr_interlaced;
        self
    }

    /// Sets [`vrr_below_720_lines`][Self::vrr_below_720_lines].
    pub const fn with_vrr_below_720_lines(mut self, vrr_below_720_lines: VrrBelow720Lines) -> Self {
        self.vrr_below_720_lines = vrr_below_720_lines;
        self
    }

    /// Sets [`vrr_below_50_hz`][Self::vrr_below_50_hz].
    pub const fn with_vrr_below_50_hz(mut self, vrr_below_50_hz: VrrBelow50Hz) -> Self {
        self.vrr_below_50_hz = vrr_below_50_hz;
        self
    }

    /// Sets [`vrr_at_minimum`][Self::vrr_at_minimum].
    pub const fn with_vrr_at_minimum(mut self, vrr_at_minimum: VrrAtMinimum) -> Self {
        self.vrr_at_minimum = vrr_at_minimum;
        self
    }

    /// Sets [`vrr_above_maximum`][Self::vrr_above_maximum].
    pub const fn with_vrr_above_maximum(mut self, vrr_above_maximum: VrrAboveMaximum) -> Self {
        self.vrr_above_maximum = vrr_above_maximum;
        self
    }

    /// Sets [`vrr_margin`][Self::vrr_margin].
    pub const fn with_vrr_margin(mut self, vrr_margin: VrrMargin) -> Self {
        self.vrr_margin = vrr_margin;
        self
    }

    /// Sets [`vrr_no_maximum`][Self::vrr_no_maximum].
    pub const fn with_vrr_no_maximum(mut self, vrr_no_maximum: VrrNoMaximum) -> Self {
        self.vrr_no_maximum = vrr_no_maximum;
        self
    }

    /// Sets [`vrr_minimum`][Self::vrr_minimum].
    pub const fn with_vrr_minimum(mut self, vrr_minimum: VrrMinimum) -> Self {
        self.vrr_minimum = vrr_minimum;
        self
    }

    /// Sets [`allm_follows_vrr`][Self::allm_follows_vrr].
    pub const fn with_allm_follows_vrr(mut self, allm_follows_vrr: AllmFollowsVrr) -> Self {
        self.allm_follows_vrr = allm_follows_vrr;
        self
    }
}

impl Default for RuleOptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;

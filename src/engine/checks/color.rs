use display_types::cea861::{VicSet, vic_to_mode};
use display_types::{Vic, VideoMode};

use display_types::{ColorBitDepth, ColorFormat, DigitalColorEncoding};

use crate::checked_mode::stated_clock_khz;
use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::{CandidateConfig, Inputs, SinkCapabilities};

/// The VIC `declaration` is: the one its source names, or for a declaration that names none
/// (a detailed timing descriptor, say) the lowest VIC the sink lists with its timing.
fn vic_of(sink: &SinkCapabilities<'_>, declaration: &VideoMode) -> Option<Vic> {
    let named = |mode: &VideoMode| mode.source.and_then(|source| source.vic());
    named(declaration).or_else(|| {
        sink.modes
            .iter()
            .filter_map(named)
            .chain(
                sink.ycbcr420_only
                    .iter()
                    .chain(sink.ycbcr420_capable.iter())
                    .map(|vic| Vic::new(vic.into())),
            )
            .filter(|&vic| has_timing_of(declaration, vic))
            .min()
    })
}

/// Whether `mode` has the timing of `vic`: size, scan, porches, sync widths, borders,
/// blanking, and the refresh rate to the nearest hertz, so that 59.94 Hz is the 60 Hz VIC.
/// Sync polarities are not compared, and the pixel clock follows from the totals and rate.
/// A mode without a timing matches by size, scan and rate.
fn has_timing_of(mode: &VideoMode, vic: Vic) -> bool {
    let Some(of_vic) = u8::try_from(vic.get()).ok().and_then(vic_to_mode) else {
        return false;
    };
    let size_and_rate = |m: &VideoMode| {
        (
            m.width,
            m.height,
            m.is_interlaced(),
            m.refresh_rate.map(|rate| rate.rounded_hz()),
        )
    };
    let blanking = |m: &VideoMode| {
        (
            (m.h_front_porch, m.h_sync_width, m.h_border, m.h_blank),
            (m.v_front_porch, m.v_sync_width, m.v_border, m.v_blank),
        )
    };
    size_and_rate(mode) == size_and_rate(&of_vic)
        && (stated_clock_khz(mode).is_none() || blanking(mode) == blanking(&of_vic))
}

/// Whether `set` holds `vic`.
fn holds(set: VicSet, vic: Vic) -> bool {
    u8::try_from(vic.get()).is_ok_and(|vic| set.contains(vic))
}

/// Whether `declaration` takes YCbCr 4:2:0 and nothing else.
fn only_ycbcr420(sink: &SinkCapabilities<'_>, declaration: &VideoMode) -> bool {
    vic_of(sink, declaration).is_some_and(|vic| holds(sink.ycbcr420_only, vic))
}

/// Whether `declaration` takes YCbCr 4:2:0, alone or beside other encodings.
pub(crate) fn takes_ycbcr420(sink: &SinkCapabilities<'_>, declaration: &VideoMode) -> bool {
    declaration.y420
        || vic_of(sink, declaration)
            .is_some_and(|vic| holds(sink.ycbcr420_only, vic) || holds(sink.ycbcr420_capable, vic))
}

/// The widths of a standard-definition interlaced mode: as listed, and as the link carries it.
const SD_WIDTHS: [u16; 2] = [720, 1440];

/// The standard-definition interlaced signals: active height and refresh rate in whole hertz.
const SD_INTERLACED: [(u16, u32); 2] = [(480, 60), (576, 50)];

/// Whether [`ColorEncodingCheck`] offers YCbCr 4:2:2 on 480i at 60 Hz and 576i at 50 Hz, 720
/// or 1440 wide. The 2880-wide forms are not covered.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Ycbcr422SdInterlaced {
    /// As on any other mode. Linux (`4dce97c6c265`,
    /// `drivers/gpu/drm/display/drm_hdmi_state_helper.c:511`–`:529`), NVIDIA
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-dpy.c:3809`–`:3812`) and Rockchip (`1ba51b059f25`,
    /// `drivers/gpu/drm/rockchip/dw_hdmi-rockchip.c:2478`–`:2480`) do not ask the scan.
    #[default]
    Allowed,
    /// Refused: Amlogic's driver rejects it (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_check_valid.c:303`–`:309`), and HiSilicon's
    /// fails or sends RGB instead (`device_soc_hisilicon` `1ee91262fff0`,
    /// `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:592`–`:613`).
    Refused,
}

/// Whether `mode` is 480i at 60 Hz or 576i at 50 Hz.
fn is_sd_interlaced(mode: &display_types::VideoMode) -> bool {
    mode.is_interlaced()
        && SD_WIDTHS.contains(&mode.width)
        && mode
            .refresh_rate
            .is_some_and(|rate| SD_INTERLACED.contains(&(mode.height, rate.rounded_hz())))
}

/// Checks that the requested color encoding is supported by the sink at any bit depth. A
/// [DVI sink][SinkCapabilities::interface] takes RGB only.
///
/// [`RuleOptions::ycbcr422_sd_interlaced`][crate::RuleOptions::ycbcr422_sd_interlaced] says
/// whether YCbCr 4:2:2 is offered on standard-definition interlaced modes.
///
/// YCbCr 4:2:0 is taken only for a mode the sink marks as taking it: by its VIC in
/// [`ycbcr420_only`][SinkCapabilities::ycbcr420_only] or
/// [`ycbcr420_capable`][SinkCapabilities::ycbcr420_capable], or by the mode's own
/// `VideoMode::y420`. The 4:2:0 depths of
/// [`color_capabilities`][SinkCapabilities::color_capabilities] mark no mode, and a marked
/// mode is taken whatever they state. So do Linux
/// (torvalds/linux `4dce97c6c265`, `drivers/gpu/drm/drm_modes.c:2734`–`:2761`), NVIDIA
/// (open-gpu-kernel-modules `a4b95f6a2db0`,
/// `src/common/modeset/timing/nvt_edidext_861.c:666`–`:688`, `:785`–`:791`,
/// `:896`–`:906`), Amlogic (`CoreELEC/common_drivers` `44c281f03228`,
/// `drivers/media/vout/hdmitx_common/hdmitx_check_valid.c:239`–`:253`), HiSilicon
/// (`device_soc_hisilicon` `1ee91262fff0`,
/// `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:223`–`:246`) and
/// Qualcomm (`android_kernel_qcom_msm8998` `d152ec623891`,
/// `drivers/video/fbdev/msm/mdss_hdmi_edid.c:1049`–`:1052`, `:1939`–`:1951`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ColorEncodingCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for ColorEncodingCheck {
    fn display_name(&self) -> &'static str {
        "color_encoding"
    }

    fn warnings(
        &self,
        _: Inputs<'_>,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let Inputs { sink, rules, .. } = inputs;
        if sink.is_dvi() && config.color_encoding != ColorFormat::Rgb444 {
            return Some(Violation::ColorEncodingUnsupported.into());
        }
        if config.color_encoding == ColorFormat::YCbCr422
            && rules.ycbcr422_sd_interlaced == Ycbcr422SdInterlaced::Refused
            && is_sd_interlaced(config.mode)
        {
            return Some(Violation::ColorEncodingUnsupported.into());
        }
        // A format is offered for a mode if any of the deciding declarations permits it.
        if config.color_encoding != ColorFormat::YCbCr420 {
            let restricted_vic = config
                .deciding()
                .all(|declaration| only_ycbcr420(sink, declaration))
                .then(|| {
                    config
                        .deciding()
                        .filter_map(|declaration| vic_of(sink, declaration))
                        .min()
                })
                .flatten();
            if let Some(vic) = restricted_vic {
                return Some(Violation::EncodingRestrictedToYCbCr420 { vic }.into());
            }
        } else {
            return if config
                .deciding()
                .any(|declaration| takes_ycbcr420(sink, declaration))
            {
                None
            } else {
                Some(Violation::ColorEncodingUnsupported.into())
            };
        }

        // The display-level depths say which of the other formats the sink takes.
        if sink
            .color_capabilities
            .for_format(config.color_encoding)
            .is_empty()
        {
            Some(Violation::ColorEncodingUnsupported.into())
        } else {
            None
        }
    }
}

/// Whether `config` is YCbCr 4:2:0 at 8 bits, on a mode an HDMI sink marks as taking 4:2:0.
fn marked_at_8_bits(sink: &SinkCapabilities<'_>, config: &CandidateConfig<'_>) -> bool {
    !sink.is_dvi()
        && config.color_encoding == ColorFormat::YCbCr420
        && config.bit_depth == ColorBitDepth::Depth8
        && config
            .deciding()
            .any(|declaration| takes_ycbcr420(sink, declaration))
}

/// The bit depths HDMI sends. There is no character rate at 6 or 14 bits: no HDMI path of
/// amdgpu (torvalds/linux `4dce97c6c265`,
/// `drivers/gpu/drm/amd/display/dc/dio/dcn10/dcn10_link_encoder.c:632`–`:636`), of Amlogic
/// (`CoreELEC/common_drivers` `44c281f03228`,
/// `include/linux/amlogic/media/vout/hdmitx_common/hdmitx_mode.h:318`–`:324`) or of Xilinx
/// (embeddedsw `5aebf0defbcc`,
/// `XilinxProcessorIPLib/drivers/v_hdmitx/src/xv_hdmitx.c:722`–`:725`) sends either.
pub(crate) const HDMI_DEPTHS: [ColorBitDepth; 4] = [
    ColorBitDepth::Depth8,
    ColorBitDepth::Depth10,
    ColorBitDepth::Depth12,
    ColorBitDepth::Depth16,
];

/// How deep [`BitDepthCheck`] takes a sink that takes YCbCr 4:2:2 to take it. 8 bits always,
/// and never above 12.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Ycbcr422Depth {
    /// As the sink declares: on EDID 1.4 no deeper than the base block's depth, 8 where it
    /// states none; on an older or unknown version no deeper than it takes RGB. The sources
    /// are under "YCbCr 4:2:2 depths" at
    /// [`color_capabilities_from_edid`][display_types::color_capabilities_from_edid].
    #[default]
    AsDeclared,
    /// 12 bits whatever the sink declares, on any version: Amlogic's driver accepts any depth
    /// it is asked for (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_check_valid.c:423`–`:425`), and HiSilicon's
    /// comment says 4:2:2 goes out at 12 bits by default (`device_soc_hisilicon`
    /// `1ee91262fff0`, `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:592`–`:619`).
    Twelve,
    /// The source's own limit, as NVIDIA's driver does (open-gpu-kernel-modules
    /// `a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-dpy.c:3603`–`:3617` and
    /// `:3633`–`:3652`): without an EDID 1.4 base block the limit alone decides, whatever the
    /// sink declares; with one, the lower of the limit and the base block's depth. NVIDIA's
    /// limit is 10 unless raised to 12
    /// (`kernel-open/nvidia-modeset/nvidia-modeset-linux.c:95`).
    ///
    /// On EDID 1.4 that driver also sends 4:2:2 only where the base block itself declares it
    /// (`nvkms-dpy.c:3633`–`:3636`), so this refuses it at every depth, 8 included, where
    /// the sink's [`base_encoding`][crate::SinkCapabilities::base_encoding] is known and
    /// lacks it.
    SourceLimit(ColorBitDepth),
}

/// Whether a sink that takes YCbCr 4:2:2 takes it at `depth`, by `rule`.
fn takes_ycbcr422_at(
    sink: &SinkCapabilities<'_>,
    depth: ColorBitDepth,
    rule: Ycbcr422Depth,
) -> bool {
    use ColorBitDepth::{Depth8, Depth10, Depth12, Depth14, Depth16};

    let needed = depth.bits_per_primary();
    let edid_1_4 = sink
        .edid_version
        .is_some_and(|v| (v.version, v.revision) >= (1, 4));
    let declared = || {
        if edid_1_4 {
            sink.base_depth
                .is_some_and(|base| base.bits_per_primary() >= needed)
        } else {
            let rgb = sink.color_capabilities.rgb444;
            [Depth10, Depth12, Depth14, Depth16]
                .into_iter()
                .any(|deep| rgb.supports(deep) && deep.bits_per_primary() >= needed)
        }
    };
    // NVIDIA's driver asks the base block of an EDID 1.4 sink.
    let base_lacks_it = sink.base_encoding.is_some_and(|base| {
        !matches!(
            base,
            DigitalColorEncoding::Rgb444YCbCr422 | DigitalColorEncoding::Rgb444YCbCr444YCbCr422
        )
    });
    if matches!(rule, Ycbcr422Depth::SourceLimit(_)) && edid_1_4 && base_lacks_it {
        return false;
    }
    match depth {
        Depth8 => true,
        Depth10 | Depth12 => match rule {
            Ycbcr422Depth::AsDeclared => declared(),
            Ycbcr422Depth::Twelve => true,
            Ycbcr422Depth::SourceLimit(limit) => {
                limit.bits_per_primary() >= needed && (!edid_1_4 || declared())
            }
        },
        _ => false,
    }
}

/// Checks that the requested bit depth is supported by the sink for the requested color encoding.
///
/// For YCbCr 4:2:2, [`ColorCapabilities::ycbcr422`](display_types::ColorCapabilities) says only
/// whether the sink takes it, and
/// [`RuleOptions::ycbcr422_depth`][crate::RuleOptions::ycbcr422_depth] how deep. By default
/// that is read from the sink's [`edid_version`][SinkCapabilities::edid_version],
/// [`base_depth`][SinkCapabilities::base_depth] and RGB depths.
///
/// A mode marked as taking YCbCr 4:2:0 (see [`ColorEncodingCheck`]) takes it at 8 bits,
/// whatever the 4:2:0 depths state, as a sink from `SinkCapabilities::from_display` has it.
/// The depths say what it takes above 8.
///
/// A [DVI sink][SinkCapabilities::interface] takes 8 bits only. 6 and 14 bits are refused on
/// every link, whatever the sink declares, as HDMI sends neither.
///
/// Note: `BitDepthCheck` does not gate on encoding support. Run [`ColorEncodingCheck`] first
/// so that an unsupported format is rejected before the depth check runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BitDepthCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for BitDepthCheck {
    fn display_name(&self) -> &'static str {
        "bit_depth"
    }

    fn warnings(
        &self,
        _: Inputs<'_>,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let Inputs { sink, rules, .. } = inputs;
        let depths = sink.color_capabilities.for_format(config.color_encoding);
        let supported = if config.color_encoding == ColorFormat::YCbCr422 {
            !depths.is_empty() && takes_ycbcr422_at(sink, config.bit_depth, rules.ycbcr422_depth)
        } else {
            depths.supports(config.bit_depth) || marked_at_8_bits(sink, config)
        };
        if !supported
            || !HDMI_DEPTHS.contains(&config.bit_depth)
            || (sink.is_dvi() && config.bit_depth != ColorBitDepth::Depth8)
        {
            Some(Violation::BitDepthUnsupported.into())
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "color_tests.rs"]
mod tests;

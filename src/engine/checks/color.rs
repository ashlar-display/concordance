#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::cea861::vic_to_mode;
#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::{Vic, VideoMode};

use display_types::{ColorBitDepth, ColorFormat};

use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::{CableCapabilities, CandidateConfig, SinkCapabilities, SourceCapabilities};

/// The VIC `declaration` is: the one its source names, or for a declaration that names none
/// (a detailed timing descriptor, say) the lowest VIC the sink lists with its timing.
#[cfg(any(feature = "alloc", feature = "std"))]
fn vic_of(sink: &SinkCapabilities, declaration: &VideoMode) -> Option<Vic> {
    let named = |mode: &VideoMode| mode.source.and_then(|source| source.vic());
    named(declaration).or_else(|| {
        sink.supported_modes
            .as_slice()
            .iter()
            .filter_map(named)
            .chain(sink.ycbcr420_only_vics.iter().copied())
            .chain(sink.ycbcr420_capable_vics.iter().copied())
            .filter(|&vic| has_timing_of(declaration, vic))
            .min()
    })
}

/// Whether `mode` has the timing of `vic`: size, scan, porches, sync widths, borders,
/// blanking, and the refresh rate to the nearest hertz, so that 59.94 Hz is the 60 Hz VIC.
/// Sync polarities are not compared, and the pixel clock follows from the totals and rate.
/// A mode without a timing matches by size, scan and rate.
#[cfg(any(feature = "alloc", feature = "std"))]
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
        && (mode.pixel_clock_khz.is_none() || blanking(mode) == blanking(&of_vic))
}

/// Whether `declaration` takes YCbCr 4:2:0 and nothing else.
#[cfg(any(feature = "alloc", feature = "std"))]
fn only_ycbcr420(sink: &SinkCapabilities, declaration: &VideoMode) -> bool {
    vic_of(sink, declaration).is_some_and(|vic| sink.ycbcr420_only_vics.contains(&vic))
}

/// Whether `declaration` takes YCbCr 4:2:0, alone or beside other encodings.
#[cfg(any(feature = "alloc", feature = "std"))]
fn takes_ycbcr420(sink: &SinkCapabilities, declaration: &VideoMode) -> bool {
    declaration.y420
        || vic_of(sink, declaration).is_some_and(|vic| {
            sink.ycbcr420_only_vics.contains(&vic) || sink.ycbcr420_capable_vics.contains(&vic)
        })
}

/// Whether the sink says per mode what takes YCbCr 4:2:0; if not, the display-level colour
/// capabilities decide.
#[cfg(any(feature = "alloc", feature = "std"))]
fn says_which_modes_take_ycbcr420(sink: &SinkCapabilities) -> bool {
    !sink.ycbcr420_only_vics.is_empty()
        || !sink.ycbcr420_capable_vics.is_empty()
        || sink.supported_modes.as_slice().iter().any(|mode| mode.y420)
}

/// The declarations that decide the candidate's colour formats: those describing the signal
/// it drives, or all of them if none does.
#[cfg(any(feature = "alloc", feature = "std"))]
fn deciding<'c, 'a: 'c>(
    config: &'c CandidateConfig<'a>,
) -> impl Iterator<Item = &'a VideoMode> + Clone + 'c {
    let any = config
        .declarations
        .iter()
        .any(|declaration| config.describes_signal(declaration));
    config
        .declarations
        .iter()
        .filter(move |&declaration| !any || config.describes_signal(declaration))
}

/// The widths of a standard-definition interlaced mode: as listed, and as the link carries it.
const SD_WIDTHS: [u16; 2] = [720, 1440];

/// The standard-definition interlaced signals: active height and refresh rate in whole hertz.
const SD_INTERLACED: [(u16, u32); 2] = [(480, 60), (576, 50)];

/// Whether [`ColorEncodingCheck`] offers YCbCr 4:2:2 on 480i at 60 Hz and 576i at 50 Hz, 720
/// or 1440 wide. The 2880-wide forms are not covered.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default)]
pub struct ColorEncodingCheck {
    /// Whether YCbCr 4:2:2 is offered on standard-definition interlaced modes.
    pub ycbcr422_sd_interlaced: Ycbcr422SdInterlaced,
}

impl ColorEncodingCheck {
    /// The check with its default settings.
    pub const fn new() -> Self {
        Self {
            ycbcr422_sd_interlaced: Ycbcr422SdInterlaced::Allowed,
        }
    }

    /// Sets whether YCbCr 4:2:2 is offered on standard-definition interlaced modes.
    pub const fn with_ycbcr422_sd_interlaced(mut self, rule: Ycbcr422SdInterlaced) -> Self {
        self.ycbcr422_sd_interlaced = rule;
        self
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for ColorEncodingCheck {
    fn display_name(&self) -> &'static str {
        "color_encoding"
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
        if sink.is_dvi() && config.color_encoding != ColorFormat::Rgb444 {
            return Some(Violation::ColorEncodingUnsupported.into());
        }
        if config.color_encoding == ColorFormat::YCbCr422
            && self.ycbcr422_sd_interlaced == Ycbcr422SdInterlaced::Refused
            && is_sd_interlaced(config.mode)
        {
            return Some(Violation::ColorEncodingUnsupported.into());
        }
        // A format is offered for a mode if any of the deciding declarations permits it.
        #[cfg(any(feature = "alloc", feature = "std"))]
        {
            use display_types::ColorFormat;
            if config.color_encoding != ColorFormat::YCbCr420 {
                let restricted_vic = deciding(config)
                    .all(|declaration| only_ycbcr420(sink, declaration))
                    .then(|| {
                        deciding(config)
                            .filter_map(|declaration| vic_of(sink, declaration))
                            .min()
                    })
                    .flatten();
                if let Some(vic) = restricted_vic {
                    return Some(Violation::EncodingRestrictedToYCbCr420 { vic }.into());
                }
            } else if says_which_modes_take_ycbcr420(sink) {
                return if deciding(config).any(|declaration| takes_ycbcr420(sink, declaration)) {
                    None
                } else {
                    Some(Violation::ColorEncodingUnsupported.into())
                };
            }
        }

        // Display-level check: covers non-YCbCr420 formats, the no-alloc path,
        // and the fallback for manually-constructed SinkCapabilities that say
        // nothing about 4:2:0 per mode.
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

/// How deep [`BitDepthCheck`] takes a sink that takes YCbCr 4:2:2 to take it. 8 bits always,
/// and never above 12.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
    /// (`nvkms-dpy.c:3633`–`:3636`). This setting does not ask that: the sink capabilities do
    /// not say whether the base block or the CTA extension declared it.
    SourceLimit(ColorBitDepth),
}

/// Whether a sink that takes YCbCr 4:2:2 takes it at `depth`, by `rule`.
fn takes_ycbcr422_at(sink: &SinkCapabilities, depth: ColorBitDepth, rule: Ycbcr422Depth) -> bool {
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
/// whether the sink takes it, and [`ycbcr422_depth`][Self::ycbcr422_depth] how deep. By default
/// that is read from the sink's [`edid_version`][SinkCapabilities::edid_version],
/// [`base_depth`][SinkCapabilities::base_depth] and RGB depths.
///
/// [`DEFAULT_CHECKS`][super::DEFAULT_CHECKS] uses [`new`][Self::new]. To set it otherwise,
/// replace the check in a copy of the list, as
/// [`RefreshRateCheck`][super::RefreshRateCheck] shows.
///
/// A [DVI sink][SinkCapabilities::interface] takes 8 bits only.
///
/// Note: `BitDepthCheck` does not gate on encoding support. Run [`ColorEncodingCheck`] first
/// so that an unsupported format is rejected before the depth check runs.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BitDepthCheck {
    /// How deep a sink takes YCbCr 4:2:2.
    pub ycbcr422_depth: Ycbcr422Depth,
}

impl BitDepthCheck {
    /// The check with the defaults: [`Ycbcr422Depth::AsDeclared`].
    pub const fn new() -> Self {
        Self {
            ycbcr422_depth: Ycbcr422Depth::AsDeclared,
        }
    }

    /// Sets how deep a sink takes YCbCr 4:2:2, returning the updated check.
    pub const fn with_ycbcr422_depth(mut self, ycbcr422_depth: Ycbcr422Depth) -> Self {
        self.ycbcr422_depth = ycbcr422_depth;
        self
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for BitDepthCheck {
    fn display_name(&self) -> &'static str {
        "bit_depth"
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
        let depths = sink.color_capabilities.for_format(config.color_encoding);
        let supported = if config.color_encoding == ColorFormat::YCbCr422 {
            !depths.is_empty() && takes_ycbcr422_at(sink, config.bit_depth, self.ycbcr422_depth)
        } else {
            depths.supports(config.bit_depth)
        };
        if !supported || (sink.is_dvi() && config.bit_depth != ColorBitDepth::Depth8) {
            Some(Violation::BitDepthUnsupported.into())
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "color_tests.rs"]
mod tests;

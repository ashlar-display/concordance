//! The quantization range: what is asked for, else the format's default unless a setting of
//! [`RuleOptions`][crate::RuleOptions] says otherwise.

use display_types::{ColorFormat, SignalRange, SinkInterface, VideoMode, format_default_range};

use crate::output::warning::Warning;
use crate::resolver::{Derived, Recorder};
use crate::types::Inputs;

/// The range sent for RGB when none is asked for: [`RuleOptions::rgb_range`].
///
/// A *CE mode* is one whose VIC is above 1, as
/// [`format_default_range`][display_types::format_default_range] finds it.
///
/// One driver's behaviour is not a value here: amdgpu sends full range for the CE modes whose
/// VIC Linux leaves out of the AVI InfoFrame (torvalds/linux `4dce97c6c265`,
/// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:941`,
/// `drivers/gpu/drm/drm_edid.c:7526`–`:7527`, `:7542`–`:7549`). A caller that wants that
/// asks for the range ([`SignalRequest::range`][crate::SignalRequest::range]).
///
/// [`RuleOptions::rgb_range`]: crate::RuleOptions::rgb_range
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RgbRange {
    /// The default of the mode on the sink's interface, as
    /// [`format_default_range`][display_types::format_default_range] gives it, with the
    /// drivers it cites: limited for a CE mode to an HDMI sink, else full.
    /// [`RuleOptions::dvi_ce_range`][crate::RuleOptions::dvi_ce_range] can make a CE mode to
    /// a DVI sink limited.
    #[default]
    FormatDefault,
    /// Full for every RGB mode: nouveau (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/nouveau/dispnv50/disp.c:828`–`:830`, `head907d.c:72`), and unless
    /// asked otherwise NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-dpy.c:2706`–`:2707`, `nvkms-modeset.c:332`–`:336`) and
    /// radeon (`drivers/gpu/drm/radeon/radeon_connectors.c:1946`,
    /// `radeon_audio.c:470`–`:475`).
    Full,
    /// Limited for every RGB mode, a DVI sink's included: HiSilicon unless asked otherwise
    /// (`device_soc_hisilicon` `1ee91262fff0`,
    /// `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:582`–`:586`,
    /// `:1196`, `:2011`–`:2012`).
    Limited,
    /// As [`FormatDefault`][Self::FormatDefault], but full for a CE mode where the sink's RGB
    /// range is selectable
    /// ([`SinkCapabilities::rgb_range_selectable`][crate::SinkCapabilities::rgb_range_selectable]):
    /// Tegra (`OE4T/linux-tegra-4.9` `ea4853708c52`,
    /// `nvidia/drivers/video/tegra/dc/edid.c:925`) and tda998x (torvalds/linux
    /// `4dce97c6c265`, `drivers/gpu/drm/bridge/tda998x_drv.c:1467`–`:1470`).
    FullWhenSelectable,
}

/// The range sent for an RGB CE mode to a DVI sink when none is asked for:
/// [`RuleOptions::dvi_ce_range`][crate::RuleOptions::dvi_ce_range]. It decides under
/// [`RgbRange::FormatDefault`] and [`RgbRange::FullWhenSelectable`] only.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DviCeRange {
    /// Full, as for every mode to a DVI sink: Linux's HDMI helper (torvalds/linux
    /// `4dce97c6c265`,
    /// `drivers/gpu/drm/display/drm_hdmi_state_helper.c:394`–`:397`) and amdgpu
    /// (`drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:749`–`:751`).
    #[default]
    Full,
    /// Limited: Tegra (`OE4T/linux-tegra-4.9` `ea4853708c52`,
    /// `nvidia/drivers/video/tegra/dc/edid.c:924`–`:934`, `hdmi2.0.c:1794`–`:1798`), tda998x
    /// (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/bridge/tda998x_drv.c:1467`–`:1470`, `:1587`–`:1601`) and Exynos
    /// (`drivers/gpu/drm/exynos/exynos_mixer.c:429`–`:452`, `:510`).
    Limited,
}

/// The range sent for YCbCr when none is asked for:
/// [`RuleOptions::ycbcr_range`][crate::RuleOptions::ycbcr_range].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum YcbcrRange {
    /// Limited: Linux's HDMI helper (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/display/drm_hdmi_state_helper.c:385`–`:386`) and NVIDIA
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-evo.c:2666`–`:2670`).
    #[default]
    Limited,
    /// Full for a mode that is not a CE mode, else limited: Qualcomm
    /// (`LineageOS/android_kernel_qcom_msm8998` `d152ec623891`,
    /// `drivers/video/fbdev/msm/mdss_hdmi_panel.c:216`–`:225`).
    FullNonCe,
    /// Full where the sink's YCbCr range is selectable
    /// ([`SinkCapabilities::ycc_range_selectable`][crate::SinkCapabilities::ycc_range_selectable]),
    /// else limited: Tegra (`OE4T/linux-tegra-4.9` `ea4853708c52`,
    /// `nvidia/drivers/video/tegra/dc/edid.c:936`–`:938`).
    FullWhenSelectable,
}

/// Why a configuration's quantization range is what it is.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeReason {
    /// It was asked for.
    Requested,
    /// The rule's default, that of
    /// [`format_default_range`][display_types::format_default_range].
    FormatDefault,
    /// [`RuleOptions::rgb_range`][crate::RuleOptions::rgb_range] decided.
    RgbRange,
    /// [`RuleOptions::dvi_ce_range`][crate::RuleOptions::dvi_ce_range] decided.
    DviCeRange,
    /// [`RuleOptions::ycbcr_range`][crate::RuleOptions::ycbcr_range] decided.
    YcbcrRange,
}

/// The range of `mode` in `encoding`, with what there is to say about it recorded.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    mode: &VideoMode,
    encoding: ColorFormat,
    record: &mut dyn Recorder<W>,
) -> SignalRange {
    let sink = inputs.sink;
    let dvi = sink.interface == SinkInterface::Dvi;
    if let Some(value) = inputs.request.range {
        if dvi && value == SignalRange::Limited {
            record.warn(Warning::RangeNotSignallable.into());
        }
        record.derived(Derived::Range {
            value,
            reason: RangeReason::Requested,
        });
        return value;
    }
    // A CE mode is one whose RGB an HDMI sink reads as limited by default.
    let hdmi_rgb = format_default_range(mode, ColorFormat::Rgb444, SinkInterface::Hdmi);
    let ce = hdmi_rgb == SignalRange::Limited;
    // The call above looks the mode's VIC up, so its answer is not asked for again.
    let default = if encoding == ColorFormat::Rgb444 && !dvi {
        hdmi_rgb
    } else {
        format_default_range(mode, encoding, sink.interface)
    };
    let decided = |value, reason| (value, reason, true);
    let kept = |choice| (default, RangeReason::FormatDefault, choice);
    let rules = inputs.rules;
    // Whether a setting other than the default is about this mode and encoding, so that the
    // value had a choice.
    let (value, reason, choice) = if encoding == ColorFormat::Rgb444 {
        let dvi_ce = dvi && ce && rules.dvi_ce_range == DviCeRange::Limited;
        match rules.rgb_range {
            RgbRange::Full => decided(SignalRange::Full, RangeReason::RgbRange),
            RgbRange::Limited => decided(SignalRange::Limited, RangeReason::RgbRange),
            RgbRange::FullWhenSelectable if ce && sink.rgb_range_selectable => {
                decided(SignalRange::Full, RangeReason::RgbRange)
            }
            RgbRange::FullWhenSelectable | RgbRange::FormatDefault if dvi_ce => {
                decided(SignalRange::Limited, RangeReason::DviCeRange)
            }
            RgbRange::FullWhenSelectable => kept(ce),
            RgbRange::FormatDefault => kept(false),
        }
    } else {
        match rules.ycbcr_range {
            YcbcrRange::FullNonCe if !ce => decided(SignalRange::Full, RangeReason::YcbcrRange),
            YcbcrRange::FullWhenSelectable if sink.ycc_range_selectable => {
                decided(SignalRange::Full, RangeReason::YcbcrRange)
            }
            YcbcrRange::FullWhenSelectable => kept(true),
            YcbcrRange::Limited | YcbcrRange::FullNonCe => kept(false),
        }
    };
    if choice {
        record.derived(Derived::Range { value, reason });
    }
    value
}

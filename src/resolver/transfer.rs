//! The transfer function: SDR, or the HDR one that is asked for where the sink permits it.

use display_types::cea861::{HdrEotf, HdrStaticMetadata};
use display_types::{ColorBitDepth, ColorFormat, Eotf};

use super::colorimetry::declares_bt2020;
use crate::output::warning::{HdrMissing, Warning};
use crate::resolver::{Derived, Recorder};
use crate::types::Inputs;

/// The transfer functions of a sink's HDR static metadata block that are HDR ones.
const HDR_EOTFS: HdrEotf = HdrEotf::HDR.union(HdrEotf::ST2084).union(HdrEotf::HLG);

/// The bit of the HDR static metadata block's descriptor byte that declares static metadata
/// type 1: Amlogic's parser (`CoreELEC/common_drivers` `44c281f03228`,
/// `drivers/media/vout/hdmitx_common/hdmitx_edid_parse.c:1003`).
const STATIC_METADATA_TYPE_1: u8 = 0b0000_0001;

/// The deepest a configuration is that [`HdrAt8Bits::Refused`] refuses.
const SHALLOW_BITS: u8 = 8;

/// What the sink's HDR static metadata block has to declare for an HDR transfer function:
/// [`RuleOptions::hdr_eotf_gate`][crate::RuleOptions::hdr_eotf_gate].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HdrEotfGate {
    /// The transfer function that is asked for: KWin, for PQ, the one it sends
    /// (`f9b251517456`, `src/backends/drm/drm_output.cpp:232`–`:234`), Mutter (`9214ce77d527`,
    /// `src/backends/native/meta-output-kms.c:661`–`:680`), gamescope, for PQ
    /// (`7b1e43e0d713`, `src/Backends/DRMBackend.cpp:3603`–`:3609`), Weston (`f97bfe5ca6f6`,
    /// `libweston/backend-drm/modes.c:246`–`:256`, `frontend/main.c:2241`–`:2246`), Kodi
    /// (`c633fcce2394`, `xbmc/windowing/gbm/WinSystemGbm.cpp:885`–`:886`) and Amlogic, for PQ
    /// and HLG (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_main.c:1081`–`:1096`).
    #[default]
    Declared,
    /// Any of traditional HDR, PQ and HLG, whichever is asked for: a sink that declares it
    /// takes HDR. No driver takes exactly this set. NVIDIA takes a sink that declares PQ or
    /// HLG (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-dpy.c:3927`–`:3931`), and Qualcomm one that declares
    /// traditional SDR, traditional HDR or PQ
    /// (`LineageOS/android_kernel_qcom_msm8998` `d152ec623891`,
    /// `drivers/video/fbdev/msm/mdss_hdmi_tx.c:295`–`:303`).
    AnyHdrEotf,
    /// Nothing: Linux's helper, which only logs a transfer function the sink does not declare
    /// (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/display/drm_hdmi_helper.c:55`–`:58`), and HiSilicon
    /// (`device_soc_hisilicon` `1ee91262fff0`,
    /// `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:2874`–`:2922`).
    /// The other conditions are settings of their own, so a caller after these drivers'
    /// behaviour sets those too.
    NotRequired,
}

/// Which HDR transfer functions need the sink to declare BT.2020 as well:
/// [`RuleOptions::hdr_bt2020`][crate::RuleOptions::hdr_bt2020]. The declaration is read in the
/// Colorimetry block as [`Bt2020Gate`][super::Bt2020Gate] says.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HdrBt2020 {
    /// PQ: KWin (`f9b251517456`, `src/backends/drm/drm_output.cpp:221`–`:234`), Mutter
    /// (`9214ce77d527`, `src/backends/meta-monitor.c:235`–`:243`) and gamescope
    /// (`7b1e43e0d713`, `src/Backends/DRMBackend.cpp:3603`–`:3609`). These send no other HDR
    /// transfer function, so that the others need none is chosen.
    #[default]
    ForPq,
    /// Traditional HDR, PQ and HLG: the condition of [`ForPq`][Self::ForPq] carried over to
    /// the others. No driver is known to do this.
    ForEveryHdr,
    /// None: Weston, which holds the colorimetry to its own condition (`f97bfe5ca6f6`,
    /// `frontend/main.c:2241`–`:2246`, `:2300`–`:2305`), and Kodi (`c633fcce2394`,
    /// `xbmc/windowing/gbm/WinSystemGbm.cpp:885`–`:886`).
    NotRequired,
}

/// Whether an HDR transfer function needs the sink to declare static metadata type 1:
/// [`RuleOptions::hdr_metadata_type1`][crate::RuleOptions::hdr_metadata_type1].
///
/// Most implementations that hold HDR to what the sink declares ask for it, and
/// [`Required`][Self::Required] is the default. Linux's helper (torvalds/linux
/// `4dce97c6c265`, `drivers/gpu/drm/display/drm_hdmi_helper.c:55`–`:65`) and HiSilicon
/// (`device_soc_hisilicon` `1ee91262fff0`,
/// `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:2874`–`:2922`)
/// refuse nothing for what the sink declares, the descriptor type included
/// ([`HdrEotfGate::NotRequired`]).
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HdrMetadataType1 {
    /// It does: Mutter (`9214ce77d527`,
    /// `src/backends/native/meta-output-kms.c:653`–`:656`), Weston (`f97bfe5ca6f6`,
    /// `libweston/backend-drm/modes.c:242`–`:244`), Kodi (`c633fcce2394`,
    /// `xbmc/windowing/gbm/WinSystemGbm.cpp:885`–`:886`) and NVIDIA
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-dpy.c:3933`–`:3939`).
    #[default]
    Required,
    /// It does not: KWin (`f9b251517456`, `src/utils/edid.cpp:241`,
    /// `src/backends/drm/drm_output.cpp:232`–`:234`) and gamescope (`7b1e43e0d713`,
    /// `src/Backends/DRMBackend.cpp:3603`–`:3609`).
    NotRequired,
}

/// Whether an HDR transfer function is kept at 8 bits per component or fewer:
/// [`RuleOptions::hdr_at_8_bits`][crate::RuleOptions::hdr_at_8_bits].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HdrAt8Bits {
    /// It is: NVIDIA asks for no more than 8 bits for HDR (open-gpu-kernel-modules
    /// `a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-evo.c:2588`–`:2596`), and the drivers
    /// and compositors read tie no depth to HDR.
    #[default]
    Permitted,
    /// It is not: Amlogic, unless a setting of its caller allows it, sends SDR at 8 bits
    /// where it cannot switch to 4:2:2 at 12 (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_main.c:901`–`:916`). Here the configuration is
    /// sent SDR, and a deeper one of the same mode can be HDR.
    Refused,
}

/// Why a configuration's transfer function is what it is.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferReason {
    /// It was asked for.
    Requested,
    /// The HDR one that was asked for is not permitted
    /// ([`Warning::HdrNotPermitted`]).
    Refused,
}

/// Whether the sink's HDR static metadata block declares static metadata type 1.
pub(super) fn declares_type_1(hdr: &HdrStaticMetadata) -> bool {
    hdr.static_metadata_descriptors & STATIC_METADATA_TYPE_1 != 0
}

/// The conditions of an HDR transfer function that `asked` fails in `encoding` at `depth`.
fn missing(
    inputs: Inputs<'_>,
    asked: Eotf,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> HdrMissing {
    let sink = inputs.sink;
    let rules = inputs.rules;
    let hdr = sink.hdr_static;
    let eotf = match rules.hdr_eotf_gate {
        HdrEotfGate::Declared => hdr.is_some_and(|hdr| hdr.eotf.declares(asked)),
        HdrEotfGate::AnyHdrEotf => hdr.is_some_and(|hdr| hdr.eotf.intersects(HDR_EOTFS)),
        HdrEotfGate::NotRequired => true,
    };
    let needs_bt2020 = match rules.hdr_bt2020 {
        HdrBt2020::ForPq => asked == Eotf::Pq,
        HdrBt2020::ForEveryHdr => true,
        HdrBt2020::NotRequired => false,
    };
    let bt2020 = !needs_bt2020 || declares_bt2020(inputs, encoding);
    let type_1 = rules.hdr_metadata_type1 == HdrMetadataType1::NotRequired
        || hdr.is_some_and(declares_type_1);
    let deep =
        rules.hdr_at_8_bits == HdrAt8Bits::Permitted || depth.bits_per_primary() > SHALLOW_BITS;
    [
        (HdrMissing::EOTF, eotf),
        (HdrMissing::BT2020, bt2020),
        (HdrMissing::METADATA_TYPE_1, type_1),
        (HdrMissing::DEPTH, deep),
        // No frame says it to a DVI sink.
        (HdrMissing::HDMI, !sink.is_dvi()),
    ]
    .into_iter()
    .filter_map(|(condition, met)| (!met).then_some(condition))
    .collect()
}

/// The transfer function of a configuration in `encoding` at `depth`, with what there is to
/// say about it recorded.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    record: &mut dyn Recorder<W>,
) -> Eotf {
    let asked = inputs.request.transfer;
    if asked == Eotf::TraditionalGammaSdr {
        return asked;
    }
    let missing = missing(inputs, asked, encoding, depth);
    let (value, reason) = if missing.is_empty() {
        (asked, TransferReason::Requested)
    } else {
        record.warn(Warning::HdrNotPermitted { missing }.into());
        (Eotf::TraditionalGammaSdr, TransferReason::Refused)
    };
    record.derived(Derived::Transfer { value, reason });
    value
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;

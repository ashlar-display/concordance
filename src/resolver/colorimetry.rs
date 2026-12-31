//! The colorimetry: what is asked for, with BT.2020 kept only where the sink permits it.

use display_types::cea861::{ColorimetryFlags, HdrEotf};
use display_types::{ColorFormat, Eotf, SignalColorimetry};

use super::transfer::declares_type_1;
use crate::output::warning::Warning;
use crate::resolver::{Derived, Recorder};
use crate::types::Inputs;

/// The Colorimetry block's bits of BT.2020.
const BT2020_BITS: ColorimetryFlags = ColorimetryFlags::BT2020RGB
    .union(ColorimetryFlags::BT2020YCC)
    .union(ColorimetryFlags::BT2020CYCC);

/// The transfer functions of which [`Bt2020Gate::HdrBlock`] asks for one.
const PQ_OR_HLG: HdrEotf = HdrEotf::ST2084.union(HdrEotf::HLG);

/// Where BT.2020 that is asked for, as RGB, YCbCr or constant luminance, is permitted:
/// [`RuleOptions::bt2020_gate`][crate::RuleOptions::bt2020_gate]. A DVI sink never permits
/// it.
///
/// [`RuleOptions::hdr_bt2020`][crate::RuleOptions::hdr_bt2020] reads the Colorimetry block by
/// [`Declared`][Self::Declared], [`RgbBit`][Self::RgbBit] or [`AnyBit`][Self::AnyBit], and
/// under the other values, which do not read that block, by `Declared`.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Bt2020Gate {
    /// The sink's Colorimetry block declares it for the encoding: Weston offers each form the
    /// block declares (`f97bfe5ca6f6`, `libweston/backend-drm/modes.c:271`–`:278`,
    /// `frontend/main.c:2300`–`:2305`). That the form has to be the encoding's is chosen:
    /// constant luminance asked with RGB is refused.
    #[default]
    Declared,
    /// The block declares it for RGB, whatever the encoding: Mutter (`9214ce77d527`,
    /// `src/backends/native/meta-output-kms.c:648`–`:650`) and gamescope (`7b1e43e0d713`,
    /// `src/Backends/DRMBackend.cpp:3603`–`:3609`).
    RgbBit,
    /// The block has any BT.2020 bit: KWin (`f9b251517456`, `src/utils/edid.cpp:242`,
    /// `src/backends/drm/drm_output.cpp:221`–`:231`).
    AnyBit,
    /// The sink's HDR static metadata block declares PQ or HLG, and static metadata type 1:
    /// NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-modeset.c:1331`–`:1347`,
    /// `nvkms-dpy.c:3927`–`:3941`).
    HdrBlock,
    /// The HDR static metadata block declares any transfer function, traditional SDR
    /// included: Amlogic (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_main.c:970`–`:978`, `:1058`–`:1075`).
    HdrDeclared,
    /// Always: Kodi (`c633fcce2394`, `xbmc/windowing/gbm/WinSystemGbm.cpp:726`–`:772`), and
    /// the drivers that carry their caller's value, among them Linux's helper (torvalds/linux
    /// `4dce97c6c265`, `drivers/gpu/drm/display/drm_hdmi_helper.c:139`–`:157`), Tegra
    /// (`OE4T/linux-tegra-4.9` `ea4853708c52`,
    /// `nvidia/drivers/video/tegra/dc/hdmi2.0.c:2154`–`:2158`) and HiSilicon
    /// (`device_soc_hisilicon` `1ee91262fff0`,
    /// `hi3516dv300/sdk_linux/drv/mpp/component/hdmi/src/mkp/drv_hdmi_intf.c:2897`–`:2899`).
    Ungated,
}

/// The colorimetry of an HDR transfer function for which none is asked for:
/// [`RuleOptions::hdr_colorimetry`][crate::RuleOptions::hdr_colorimetry].
///
/// Implementations do not agree, and [`AsAsked`][Self::AsAsked] is chosen.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HdrColorimetry {
    /// Standard, as asked: the transfer function and the colorimetry are two requests, as
    /// they are in Weston (`f97bfe5ca6f6`, `frontend/main.c:2216`–`:2225`,
    /// `:2300`–`:2305`) and Kodi (`c633fcce2394`,
    /// `xbmc/windowing/gbm/WinSystemGbm.cpp:726`–`:772`, `:874`–`:886`).
    #[default]
    AsAsked,
    /// BT.2020, where [`Bt2020Gate`] permits it: Mutter (`9214ce77d527`,
    /// `src/backends/meta-color-device.c:700`–`:704`), gamescope (`7b1e43e0d713`,
    /// `src/Backends/DRMBackend.cpp:4328`–`:4335`), Amlogic (`CoreELEC/common_drivers`
    /// `44c281f03228`,
    /// `drivers/media/enhancement/amdolby_vision/amdv.c:7011`–`:7018`) and Qualcomm
    /// (`LineageOS/android_kernel_qcom_msm8998` `d152ec623891`,
    /// `drivers/video/fbdev/msm/mdss_hdmi_tx.c:1363`–`:1368`,
    /// `mdss_hdmi_panel.c:887`–`:889`).
    Bt2020,
}

/// Why a configuration's colorimetry is what it is.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorimetryReason {
    /// It was asked for.
    Requested,
    /// BT.2020 is not permitted ([`Warning::ColorimetryRefused`]).
    Refused,
    /// [`HdrColorimetry::Bt2020`] asks for BT.2020 with the HDR transfer function that is
    /// kept.
    FollowsTransfer,
}

/// The bit of the Colorimetry block for `colorimetry`, BT.2020 apart, which the gate reads;
/// `None` where the block has no bit for it.
fn gamut_bit(colorimetry: SignalColorimetry) -> Option<ColorimetryFlags> {
    match colorimetry {
        SignalColorimetry::XvYcc601 => Some(ColorimetryFlags::XVYCC601),
        SignalColorimetry::XvYcc709 => Some(ColorimetryFlags::XVYCC709),
        SignalColorimetry::SYcc601 => Some(ColorimetryFlags::SYCC601),
        SignalColorimetry::OpYcc601 => Some(ColorimetryFlags::OPYCC601),
        SignalColorimetry::OpRgb => Some(ColorimetryFlags::OPRGB),
        _ => None,
    }
}

/// The bits of which the Colorimetry block has to have one to declare BT.2020 in the form
/// `form` in `encoding`, as `gate` reads the block. None for constant luminance in RGB where
/// the form has to be the encoding's.
fn bt2020_bits(
    gate: Bt2020Gate,
    form: SignalColorimetry,
    encoding: ColorFormat,
) -> ColorimetryFlags {
    let rgb = encoding == ColorFormat::Rgb444;
    let constant = form == SignalColorimetry::Bt2020ConstantLuminance;
    match gate {
        Bt2020Gate::RgbBit => ColorimetryFlags::BT2020RGB,
        Bt2020Gate::AnyBit => BT2020_BITS,
        _ if constant && rgb => ColorimetryFlags::empty(),
        _ if constant => ColorimetryFlags::BT2020CYCC,
        _ if rgb => ColorimetryFlags::BT2020RGB,
        _ => ColorimetryFlags::BT2020YCC,
    }
}

/// Whether the sink's Colorimetry block has one of `bits`.
fn block_has(inputs: Inputs<'_>, bits: ColorimetryFlags) -> bool {
    inputs
        .sink
        .colorimetry
        .is_some_and(|block| block.colorimetry.intersects(bits))
}

/// Whether the sink declares BT.2020 for an HDR transfer function in `encoding`: the form that
/// goes with it is constant luminance where that is asked for in a YCbCr encoding, else the
/// encoding's.
pub(super) fn declares_bt2020(inputs: Inputs<'_>, encoding: ColorFormat) -> bool {
    let asked = inputs.request.colorimetry;
    let form =
        if asked == SignalColorimetry::Bt2020ConstantLuminance && encoding != ColorFormat::Rgb444 {
            asked
        } else {
            SignalColorimetry::Bt2020
        };
    block_has(
        inputs,
        bt2020_bits(inputs.rules.bt2020_gate, form, encoding),
    )
}

/// Whether BT.2020 in the form `form` is permitted in `encoding`.
fn permits_bt2020(inputs: Inputs<'_>, form: SignalColorimetry, encoding: ColorFormat) -> bool {
    let hdr = inputs.sink.hdr_static;
    let permitted = match inputs.rules.bt2020_gate {
        gate @ (Bt2020Gate::Declared | Bt2020Gate::RgbBit | Bt2020Gate::AnyBit) => {
            block_has(inputs, bt2020_bits(gate, form, encoding))
        }
        Bt2020Gate::HdrBlock => {
            hdr.is_some_and(|hdr| hdr.eotf.intersects(PQ_OR_HLG) && declares_type_1(hdr))
        }
        Bt2020Gate::HdrDeclared => hdr.is_some_and(|hdr| !hdr.eotf.is_empty()),
        Bt2020Gate::Ungated => true,
    };
    permitted && !inputs.sink.is_dvi()
}

/// The colorimetry of a configuration in `encoding` with the transfer function `transfer`,
/// with what there is to say about it recorded.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    encoding: ColorFormat,
    transfer: Eotf,
    record: &mut dyn Recorder<W>,
) -> SignalColorimetry {
    let standard = SignalColorimetry::Standard;
    let follows = transfer != Eotf::TraditionalGammaSdr
        && inputs.rules.hdr_colorimetry == HdrColorimetry::Bt2020;
    let (asked, reason) = match inputs.request.colorimetry {
        SignalColorimetry::Standard if follows => (
            SignalColorimetry::Bt2020,
            ColorimetryReason::FollowsTransfer,
        ),
        SignalColorimetry::Standard => return standard,
        named => (named, ColorimetryReason::Requested),
    };
    let bt2020 = matches!(
        asked,
        SignalColorimetry::Bt2020 | SignalColorimetry::Bt2020ConstantLuminance
    );
    let (value, reason) = if bt2020 && !permits_bt2020(inputs, asked, encoding) {
        record.warn(Warning::ColorimetryRefused.into());
        (standard, ColorimetryReason::Refused)
    } else {
        // No frame says it to a DVI sink, so nothing else about it matters.
        if inputs.sink.is_dvi() {
            record.warn(Warning::ColorimetryNotSignallable.into());
        } else {
            if gamut_bit(asked).is_some_and(|bit| !block_has(inputs, bit)) {
                record.warn(Warning::ColorimetryUndeclared.into());
            }
            if !asked.fits(encoding) {
                record.warn(Warning::ColorimetryNotOfFormat.into());
            }
        }
        (asked, reason)
    };
    record.derived(Derived::Colorimetry { value, reason });
    value
}

#[cfg(test)]
#[path = "colorimetry_tests.rs"]
mod tests;

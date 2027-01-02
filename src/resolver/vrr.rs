//! The variable refresh rate (VRR): whether a configuration could run with one, and between
//! which rates.

use display_types::{LinkMode, RefreshRate, VideoMode, Vrr, VrrRange};

use crate::output::warning::{VrrObstacle, Warning};
use crate::resolver::{Derived, Recorder};
use crate::types::source::SourceVrr;
use crate::types::{ForumFacts, Inputs, Support};

/// The highest minimum of a range in the usual range, in Hz.
const USUAL_HIGHEST_MINIMUM_HZ: u16 = 48;

/// The lowest maximum of a range in the usual range, in Hz. A lower one is not used as the
/// sink's maximum.
const USUAL_LOWEST_MAXIMUM_HZ: u16 = 100;

/// The fewest active lines of a mode that [`VrrBelow720Lines::Refused`] gives VRR.
const FEWEST_LINES: u16 = 720;

/// The lowest refresh rate, in Hz, of a mode that [`VrrBelow50Hz::Refused`] gives VRR.
const LOWEST_RATE_HZ: u64 = 50;

/// [`VrrMargin::Over10Hz`] needs the maximum more than this above the minimum, in Hz.
const MARGIN_HZ: u32 = 10;

/// [`VrrMargin::Rate110Percent`] needs the rate to be at least this share of the minimum.
const MARGIN_PERCENT: u64 = 110;

/// Why a configuration runs with a variable refresh rate, could, or cannot.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VrrReason {
    /// It was asked for, and it does.
    Requested,
    /// It could, and it was not asked for.
    NotRequested,
    /// It cannot.
    Refused(VrrObstacle),
}

/// What a range with a value out of the usual range does: a minimum above 48 Hz, or a
/// maximum of 1 to 99 Hz. [`RuleOptions::vrr_range_values`][crate::RuleOptions::vrr_range_values].
///
/// Implementations do not agree, and [`AsStated`][Self::AsStated] is chosen: Linux refuses,
/// NVIDIA accepts, and Amlogic's two paths disagree with each other, its packet path testing
/// neither value (`CoreELEC/common_drivers` `44c281f03228`,
/// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`), so there is no majority.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrRangeValues {
    /// The range stands, and a maximum below 100 Hz is not used: NVIDIA, which reads the
    /// minimum as it is stated (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_util.c:565`–`:570`).
    #[default]
    AsStated,
    /// No VRR, where either value is out of the range: Linux (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/drm_edid.c:6243`–`:6250`).
    UsualOnly,
    /// No VRR, where either value is out of the range or there is no maximum (none, or 0):
    /// Amlogic's encoder path (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1668`–`:1671`).
    UsualAndStated,
}

/// Whether a TMDS link takes VRR from the HDMI Forum block's range.
/// [`RuleOptions::vrr_on_tmds`][crate::RuleOptions::vrr_on_tmds].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrOnTmds {
    /// It does: NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-hdmi.c:1592`–`:1613`,
    /// `src/nvidia-modeset/src/nvkms-vrr.c:141`–`:209`) and Amlogic (`CoreELEC/common_drivers`
    /// `44c281f03228`, `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1647`–`:1675`), which test
    /// no link where they decide on VRR.
    #[default]
    Permitted,
    /// It does not, only an FRL link does: amdgpu, which on a TMDS HDMI link drops VRR for a
    /// sink without its vendor's block (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:3913`–`:3917`).
    FrlOnly,
}

/// Whether an interlaced mode gets VRR.
/// [`RuleOptions::vrr_interlaced`][crate::RuleOptions::vrr_interlaced].
///
/// Implementations do not agree. The majority, amdgpu and NVIDIA, is
/// [`Refused`][Self::Refused].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrInterlaced {
    /// It does not: amdgpu, which takes no interlaced mode on any connector (torvalds/linux
    /// `4dce97c6c265`, `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:2514`,
    /// `:3245`), and NVIDIA, which refuses every interlaced mode where it validates a mode,
    /// with VRR or without (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-modepool.c:1185`–`:1187`).
    #[default]
    Refused,
    /// It does: Amlogic, which sends interlaced modes and tests for none on its packet path
    /// or its encoder path (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`, `:1647`–`:1675`).
    Permitted,
}

/// Whether a mode with fewer than 720 active lines gets VRR.
/// [`RuleOptions::vrr_below_720_lines`][crate::RuleOptions::vrr_below_720_lines].
///
/// Implementations do not agree. The majority, amdgpu and Amlogic, is
/// [`Permitted`][Self::Permitted].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrBelow720Lines {
    /// It does: amdgpu, which has no test of the size (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_freesync.c:130`–`:132`), and
    /// Amlogic, which tests it on neither its packet path for a game's VRR nor its encoder
    /// path (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`, `:1647`–`:1675`).
    #[default]
    Permitted,
    /// It does not: NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-vrr.c:169`–`:176`).
    Refused,
}

/// Whether a mode below 50 Hz gets VRR.
/// [`RuleOptions::vrr_below_50_hz`][crate::RuleOptions::vrr_below_50_hz]. The rate is compared
/// exactly, so 50/1.001 Hz is below.
///
/// Implementations do not agree.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrBelow50Hz {
    /// It does: amdgpu, which has no such test (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_freesync.c:130`–`:132`), and
    /// Amlogic, which tests for 50 Hz on neither its packet path nor its encoder path
    /// (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`, `:1647`–`:1675`).
    #[default]
    Permitted,
    /// It does not: NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-vrr.c:169`–`:176`).
    Refused,
}

/// Whether a mode whose rate is the range's minimum gets VRR.
/// [`RuleOptions::vrr_at_minimum`][crate::RuleOptions::vrr_at_minimum]. Both rates are in
/// whole hertz.
///
/// Implementations do not agree. The majority, amdgpu and Amlogic, is
/// [`Permitted`][Self::Permitted].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrAtMinimum {
    /// It does, and the range is then the one rate, as 48 to 48 Hz: amdgpu (torvalds/linux
    /// `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_freesync.c:130`–`:132`), and
    /// Amlogic, which compares with the sink's minimum on neither its packet path nor its
    /// encoder path (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`, `:1647`–`:1675`).
    #[default]
    Permitted,
    /// It does not: the rate has to be above the minimum. NVIDIA asks for more still
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-vrr.c:308`–`:312`).
    Refused,
}

/// Whether a mode whose rate is above the sink's maximum gets VRR.
/// [`RuleOptions::vrr_above_maximum`][crate::RuleOptions::vrr_above_maximum]. Both rates are
/// in whole hertz, and the maximum is the one [`VrrNoMaximum`] describes.
///
/// Implementations do not agree. The majority, NVIDIA and Amlogic, is
/// [`Permitted`][Self::Permitted].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrAboveMaximum {
    /// It does, with a range up to the mode's rate: NVIDIA, which reads no maximum
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_util.c:565`–`:570`), and Amlogic, neither of whose
    /// paths compares the mode's rate with the sink's maximum: the packet's takes no rate
    /// above the mode's, and the encoder's makes no frame shorter than the mode's
    /// (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`, `:1647`–`:1675`).
    #[default]
    Permitted,
    /// It does not: amdgpu (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_freesync.c:130`–`:132`).
    Refused,
}

/// How wide a range has to be. [`RuleOptions::vrr_margin`][crate::RuleOptions::vrr_margin].
///
/// Where the sink has no usable maximum ([`VrrNoMaximum`]), the mode's rate stands for it.
/// Implementations do not agree, and [`Over10Hz`][Self::Over10Hz] is chosen.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrMargin {
    /// The maximum is more than 10 Hz above the minimum: amdgpu (torvalds/linux
    /// `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:3875`–`:3877`).
    #[default]
    Over10Hz,
    /// The mode's exact rate is at least 110 % of the minimum: NVIDIA
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-vrr.c:308`–`:312`).
    Rate110Percent,
    /// No test: Amlogic (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1655`–`:1671`).
    None,
}

/// The maximum of a sink whose HDMI Forum block states none that is used: none, 0, or one
/// below 100 Hz. [`RuleOptions::vrr_no_maximum`][crate::RuleOptions::vrr_no_maximum].
///
/// Implementations do not agree. Two of the three read, Amlogic and NVIDIA, take
/// [`ModeRate`][Self::ModeRate]; amdgpu does otherwise.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrNoMaximum {
    /// The sink has none, and the mode's rate stands for it: Amlogic (`CoreELEC/common_drivers`
    /// `44c281f03228`, `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1274`–`:1279`) and NVIDIA,
    /// which reads no maximum (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_util.c:565`–`:570`).
    #[default]
    ModeRate,
    /// The maximum of the sink's range limits, where they state one and their minimum is not
    /// above it; else the mode's rate, which is chosen: amdgpu (torvalds/linux
    /// `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:3853`–`:3873`). Without
    /// range limits amdgpu takes the highest rate of the preferred size instead.
    RangeLimits,
}

/// The lowest rate of a range. [`RuleOptions::vrr_minimum`][crate::RuleOptions::vrr_minimum].
///
/// Each is in whole hertz and at most the mode's rate.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VrrMinimum {
    /// The sink's, raised to the source's lowest rate for the mode
    /// ([`SourceVrr::max_v_total`][crate::types::source::SourceVrr::max_v_total]): amdgpu,
    /// apart from its halving (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/modules/freesync/freesync.c:1021`–`:1032`), and NVIDIA,
    /// which takes the block's minimum unless its caller sets another (open-gpu-kernel-modules
    /// `a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-vrr.c:283`–`:306`).
    #[default]
    Declared,
    /// [`Declared`][Self::Declared], but where the sink's maximum is twice its block's minimum
    /// and equals the mode's rate rounded to 0.1 Hz, half the mode's rate: amdgpu
    /// (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/modules/freesync/freesync.c:1034`–`:1039`). In whole
    /// hertz that half is the block's minimum again. What it changes is that the source's
    /// lowest rate no longer raises it, so it can be below what the source states.
    HalvedAtDouble,
    /// [`Declared`][Self::Declared], but where the block's maximum is 100 Hz or more and not
    /// below its minimum, the mode's rate divided by the number of whole times the minimum
    /// goes into the maximum: Amlogic (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1661`–`:1662`). It can be below the
    /// block's minimum and below the source's lowest rate.
    DividedByRatio,
}

/// The range in which `mode` on `link` could run, or the first condition that fails.
///
/// The mode is read for its rate, its lines and its scan, which repeating its pixels does not
/// change.
pub(crate) fn possible(
    inputs: Inputs<'_>,
    mode: &VideoMode,
    link: LinkMode,
) -> Result<VrrRange, VrrObstacle> {
    let (sink, rules) = (inputs.sink, inputs.rules);
    if sink.is_dvi() {
        return Err(VrrObstacle::Dvi);
    }
    if inputs.source.vrr == Support::No {
        return Err(VrrObstacle::Source);
    }
    let (minimum, stated) = sink_range(sink.forum).ok_or(VrrObstacle::NoRange)?;
    let out_of_range = minimum > USUAL_HIGHEST_MINIMUM_HZ;
    let unusable = |maximum: u16| maximum < USUAL_LOWEST_MAXIMUM_HZ;
    let refused = match rules.vrr_range_values {
        VrrRangeValues::AsStated => false,
        VrrRangeValues::UsualOnly => {
            out_of_range || stated.is_some_and(|maximum| maximum > 0 && unusable(maximum))
        }
        VrrRangeValues::UsualAndStated => out_of_range || unusable(stated.unwrap_or(0)),
    };
    if refused {
        return Err(VrrObstacle::RangeValues);
    }
    if rules.vrr_on_tmds == VrrOnTmds::FrlOnly && link == LinkMode::Tmds {
        return Err(VrrObstacle::TmdsLink);
    }
    if rules.vrr_interlaced == VrrInterlaced::Refused && mode.is_interlaced() {
        return Err(VrrObstacle::Interlaced);
    }
    if rules.vrr_below_720_lines == VrrBelow720Lines::Refused && mode.height < FEWEST_LINES {
        return Err(VrrObstacle::FewLines);
    }
    let rate = mode.refresh_rate.ok_or(VrrObstacle::NoRate)?;
    let (numer, denom) = (u64::from(rate.numer()), u64::from(rate.denom()));
    if rules.vrr_below_50_hz == VrrBelow50Hz::Refused && numer < LOWEST_RATE_HZ * denom {
        return Err(VrrObstacle::LowRate);
    }
    let hertz = rate.rounded_hz();
    let at_minimum = hertz == u32::from(minimum) && rules.vrr_at_minimum == VrrAtMinimum::Refused;
    if hertz < u32::from(minimum) || at_minimum {
        return Err(VrrObstacle::AtMinimum);
    }
    // The sink's maximum, where it has one that is used.
    let maximum = stated
        .filter(|&maximum| !unusable(maximum))
        .or_else(|| match rules.vrr_no_maximum {
            VrrNoMaximum::ModeRate => None,
            VrrNoMaximum::RangeLimits => range_limits_maximum(inputs),
        })
        .map(u32::from);
    if rules.vrr_above_maximum == VrrAboveMaximum::Refused
        && maximum.is_some_and(|maximum| hertz > maximum)
    {
        return Err(VrrObstacle::AboveMaximum);
    }
    let narrow = match rules.vrr_margin {
        VrrMargin::Over10Hz => {
            maximum.unwrap_or(hertz).saturating_sub(u32::from(minimum)) <= MARGIN_HZ
        }
        VrrMargin::Rate110Percent => numer * 100 < MARGIN_PERCENT * u64::from(minimum) * denom,
        VrrMargin::None => false,
    };
    if narrow {
        return Err(VrrObstacle::Narrow);
    }

    let declared = u64::from(minimum).max(source_lowest(inputs, mode, rate));
    let lowest = match rules.vrr_minimum {
        VrrMinimum::Declared => declared,
        VrrMinimum::HalvedAtDouble => {
            // The mode's rate in tenths of a hertz.
            let tenths = (numer * 20 + denom) / (2 * denom);
            let double = maximum.is_some_and(|maximum| {
                maximum == 2 * u32::from(minimum) && u64::from(maximum) * 10 == tenths
            });
            if double {
                rounded(numer, denom * 2)
            } else {
                declared
            }
        }
        VrrMinimum::DividedByRatio => stated
            .filter(|&maximum| !unusable(maximum) && maximum >= minimum)
            .map_or(declared, |maximum| {
                rounded(numer, denom * u64::from(maximum / minimum))
            }),
    };
    Ok(VrrRange::new(
        saturated(lowest.min(u64::from(hertz))),
        saturated(u64::from(hertz)),
    ))
}

/// The minimum, not 0, and the maximum of the HDMI Forum block's range.
fn sink_range(forum: Option<ForumFacts>) -> Option<(u16, Option<u16>)> {
    let forum = forum?;
    let minimum = forum.vrr_min_hz.filter(|&minimum| minimum > 0)?;
    Some((u16::from(minimum), forum.vrr_max_hz))
}

/// The maximum of the sink's range limits, where they state one that is not below their
/// minimum.
fn range_limits_maximum(inputs: Inputs<'_>) -> Option<u16> {
    let sink = inputs.sink;
    sink.max_v_rate
        .filter(|&maximum| maximum > 0 && sink.min_v_rate.is_none_or(|minimum| minimum <= maximum))
}

/// The lowest rate the source reaches for `mode`, in Hz and rounded up: the rate at which a
/// frame has the most lines the source can give it. 0 where the source states no such limit,
/// or the mode no totals.
///
/// amdgpu's limit is such a number of lines (torvalds/linux `4dce97c6c265`,
/// `drivers/gpu/drm/amd/display/modules/freesync/freesync.c:126`–`:135`, `:1017`–`:1023`).
/// Rounding up is chosen: the result is never below what the source reaches.
fn source_lowest(inputs: Inputs<'_>, mode: &VideoMode, rate: RefreshRate) -> u64 {
    let Support::Yes(SourceVrr {
        max_v_total: Some(most @ 1..),
    }) = inputs.source.vrr
    else {
        return 0;
    };
    mode.frame_total_lines().map_or(0, |lines| {
        (u64::from(rate.numer()) * u64::from(lines))
            .div_ceil(u64::from(rate.denom()) * u64::from(most))
    })
}

/// `numer / denom` to the nearest whole number, halves up.
fn rounded(numer: u64, denom: u64) -> u64 {
    (2 * numer + denom) / (2 * denom)
}

/// `hertz` as a range holds it, the largest it holds where it is more.
fn saturated(hertz: u64) -> u16 {
    u16::try_from(hertz).unwrap_or(u16::MAX)
}

/// Whether the configuration's refresh rate varies or could, with what there is to say about
/// it recorded.
///
/// It is worked out whether or not asked for. A step is recorded where it is asked for, or the
/// sink's HDMI Forum block states a range.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    mode: &VideoMode,
    link: LinkMode,
    record: &mut dyn Recorder<W>,
) -> Vrr {
    let asked = inputs.request.vrr;
    let (value, reason) = match possible(inputs, mode, link) {
        Ok(range) if asked => (Vrr::Enabled(range), VrrReason::Requested),
        Ok(range) => (Vrr::Permitted(range), VrrReason::NotRequested),
        Err(why) => {
            if asked {
                record.warn(Warning::VrrNotPossible { why }.into());
            }
            (Vrr::No, VrrReason::Refused(why))
        }
    };
    if asked || sink_range(inputs.sink.forum).is_some() {
        record.derived(Derived::Vrr { value, reason });
    }
    value
}

#[cfg(test)]
#[path = "vrr_tests.rs"]
mod tests;

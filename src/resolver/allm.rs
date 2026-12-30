//! ALLM, the sink's low latency mode: on where it is asked for, or follows VRR by the setting,
//! and the sink declares it.

use display_types::Vrr;

use crate::output::warning::Warning;
use crate::resolver::{Derived, Recorder};
use crate::types::Inputs;

/// Why a configuration asks for ALLM, or does not.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllmReason {
    /// It was asked for.
    Requested,
    /// The sink does not declare it ([`Warning::AllmNotDeclared`]).
    Refused,
    /// It was not asked for, VRR is enabled and
    /// [`RuleOptions::allm_follows_vrr`][crate::RuleOptions::allm_follows_vrr] turns ALLM on
    /// with it. It is on where the sink declares it, with no warning where it does not.
    FollowsVrr,
}

/// Whether ALLM is on where VRR is enabled and nobody asked for it:
/// [`RuleOptions::allm_follows_vrr`][crate::RuleOptions::allm_follows_vrr].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AllmFollowsVrr {
    /// It is not: ALLM is on only where asked for.
    #[default]
    No,
    /// It is: amdgpu (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_freesync.c:314`–`:320`), and NVIDIA
    /// as a mode its caller can set (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-hdmi.c:558`–`:564`).
    Enabled,
}

/// Whether a configuration asks the sink for ALLM, with what there is to say about it
/// recorded.
///
/// It is on only where an HDMI sink's HDMI Forum block declares it, and then where it is asked
/// for, or where `vrr` is enabled and
/// [`RuleOptions::allm_follows_vrr`][crate::RuleOptions::allm_follows_vrr] says it follows.
/// Sources refuse it to a sink that does not declare it: NVIDIA (open-gpu-kernel-modules
/// `a4b95f6a2db0`, `kernel-open/nvidia-drm/nvidia-drm-connector.c:467`–`:474`,
/// `src/nvidia-modeset/src/nvkms-hdmi.c:550`–`:553`), amdgpu (torvalds/linux `4dce97c6c265`,
/// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_freesync.c:314`–`:317`) and Amlogic
/// (`CoreELEC/common_drivers` `44c281f03228`,
/// `drivers/media/vout/hdmitx21/hdmi_tx_main.c:2309`–`:2326`).
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    vrr: Vrr,
    record: &mut dyn Recorder<W>,
) -> bool {
    let asked = inputs.request.allm;
    let follows =
        inputs.rules.allm_follows_vrr == AllmFollowsVrr::Enabled && matches!(vrr, Vrr::Enabled(_));
    if !asked && !follows {
        return false;
    }
    let sink = inputs.sink;
    // A DVI sink gets no frame that could ask for it.
    let value = !sink.is_dvi() && sink.forum.is_some_and(|forum| forum.allm);
    let reason = if !asked {
        AllmReason::FollowsVrr
    } else if value {
        AllmReason::Requested
    } else {
        record.warn(Warning::AllmNotDeclared.into());
        AllmReason::Refused
    };
    record.derived(Derived::Allm { value, reason });
    value
}

#[cfg(test)]
#[path = "allm_tests.rs"]
mod tests;

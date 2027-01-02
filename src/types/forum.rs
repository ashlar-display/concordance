//! One view of a sink's HDMI Forum blocks.

use display_types::cea861::{ForumBlocks, HdmiForumDsc, HdmiForumFrl, HdmiForumSinkCap};

/// What concordance reads from a sink's HDMI Forum blocks: the Forum's VSDB (HF-VSDB) and its
/// Sink Capability Data Block (HF-SCDB), which hold the same structure.
///
/// Built from the blocks by [`from_blocks`][Self::from_blocks], or by hand from
/// [`new`][Self::new].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
pub struct ForumFacts {
    /// The maximum TMDS character rate in MHz. `None`: no block that counts states one.
    pub max_tmds_mhz: Option<u16>,

    /// The HF-SCDB's own maximum TMDS character rate, whatever [`ForumBlocks`] says:
    /// [`TmdsRateChoice::Nvidia`][crate::engine::checks::TmdsRateChoice::Nvidia] reads it.
    /// `None`: there is no HF-SCDB. `Some(0)`: there is one and it states no rate.
    pub scdb_tmds_mhz: Option<u16>,

    /// The highest FRL rate of an uncompressed link.
    pub max_frl_rate: HdmiForumFrl,

    /// The sink has a Status and Control Data Channel.
    pub scdc_present: bool,

    /// The DSC section, where a block has one.
    pub dsc: Option<HdmiForumDsc>,

    /// The sink has a low latency mode a source can ask for (ALLM).
    pub allm: bool,

    /// The lowest rate of the sink's VRR range, in Hz. `None` or `Some(0)`: no VRR.
    pub vrr_min_hz: Option<u8>,

    /// The highest rate of the sink's VRR range, in Hz, from the same block as
    /// [`vrr_min_hz`][Self::vrr_min_hz].
    pub vrr_max_hz: Option<u16>,
}

impl ForumFacts {
    /// The facts of a Forum block that declares nothing.
    pub const fn new() -> Self {
        Self {
            max_tmds_mhz: None,
            scdb_tmds_mhz: None,
            max_frl_rate: HdmiForumFrl::NotSupported,
            scdc_present: false,
            dsc: None,
            allm: false,
            vrr_min_hz: None,
            vrr_max_hz: None,
        }
    }

    /// The facts of the blocks a sink has, or `None` where it has neither.
    ///
    /// `rule` says which blocks count where there are both
    /// ([`ForumBlocks::select`]); one block alone always counts.
    /// [`scdb_tmds_mhz`][Self::scdb_tmds_mhz] is the HF-SCDB's under every rule.
    ///
    /// Where both count:
    ///
    /// - SCDC and ALLM are there if either block declares them;
    /// - the TMDS rate and the FRL rate are the larger of the two;
    /// - the DSC section is the HF-SCDB's where that declares DSC 1.2, else the HF-VSDB's
    ///   where that does, else whichever block has one, the HF-SCDB's first;
    /// - the VRR range, minimum and maximum, is the HF-SCDB's where that states a minimum
    ///   above 0, else the HF-VSDB's where that does, else the HF-SCDB's.
    ///
    /// Drivers differ here, and these four are chosen. Linux (`4dce97c6c265`) decodes both
    /// blocks in EDID order into the same fields
    /// (`drivers/gpu/drm/drm_edid.c:6654`–`:6662`): it keeps SCDC from either, but otherwise
    /// takes the later block, except that it keeps an earlier block's TMDS rate, FRL rate and
    /// DSC where the later one's byte is zero (`:6358`–`:6382`). NVIDIA
    /// (open-gpu-kernel-modules `a4b95f6a2db0`) decodes the HF-VSDB over the HF-SCDB
    /// (`src/common/modeset/timing/nvt_edid.c:1053`–`:1054`). Linux's "later block" is not
    /// offered: the order of the two blocks is not kept.
    pub fn from_blocks(
        hf_scdb: Option<&HdmiForumSinkCap>,
        hf_vsdb: Option<&HdmiForumSinkCap>,
        rule: ForumBlocks,
    ) -> Option<Self> {
        let (scdb, vsdb) = rule.select(hf_scdb, hf_vsdb);
        let counting = [scdb, vsdb].into_iter().flatten();
        // Nothing counts only where there is no block.
        counting.clone().next()?;
        let sections = [scdb, vsdb].map(|block| block.and_then(|block| block.dsc.as_ref()));
        let mut present = sections.into_iter().flatten();
        let dsc = present
            .clone()
            .find(|dsc| dsc.dsc_1p2)
            .or_else(|| present.next());
        // Both ends of the range are read from one block.
        let range = counting
            .clone()
            .find(|block| block.vrr_min_hz.is_some_and(|hz| hz > 0))
            .or_else(|| counting.clone().next());
        Some(Self {
            max_tmds_mhz: counting
                .clone()
                .map(|block| block.max_tmds_rate_mhz)
                .filter(|&mhz| mhz > 0)
                .max(),
            scdb_tmds_mhz: hf_scdb.map(|block| block.max_tmds_rate_mhz),
            max_frl_rate: counting
                .clone()
                .map(|block| block.max_frl_rate)
                .fold(HdmiForumFrl::NotSupported, HdmiForumFrl::max),
            scdc_present: counting.clone().any(|block| block.scdc_present),
            dsc: dsc.cloned(),
            allm: counting.clone().any(|block| block.allm),
            vrr_min_hz: range.and_then(|block| block.vrr_min_hz),
            vrr_max_hz: range.and_then(|block| block.vrr_max_hz),
        })
    }
}

impl Default for ForumFacts {
    fn default() -> Self {
        Self::new()
    }
}

/// The facts of a sink whose one Forum block is this HF-VSDB.
#[cfg(test)]
pub(crate) fn hf_vsdb_facts(block: HdmiForumSinkCap) -> Option<ForumFacts> {
    ForumFacts::from_blocks(None, Some(&block), ForumBlocks::Merge)
}

#[cfg(test)]
#[path = "forum_tests.rs"]
mod tests;

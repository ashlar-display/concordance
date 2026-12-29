//! Sink (display) capability input type.

use core::fmt;

use crate::types::ForumFacts;

#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::cea861::ForumBlocks;
use display_types::cea861::{ColorimetryBlock, HdrStaticMetadata, VicSet};
use display_types::{
    ColorCapabilities, DISPLAYID_PREFERRED_CAPACITY, DigitalColorEncoding, SinkInterface,
    SourceList, VideoMode,
};

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;
#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::Vic;

/// The modes a sink lists, borrowed, in the order given.
///
/// One entry per declaration, so one timing can be listed several times: grouping them is the
/// enumerator's. The list is a slice of modes, or a slice of slots of which some are empty,
/// as a parser without an allocator fills them; the empty ones are skipped.
///
/// ```
/// use concordance::SinkModes;
/// use display_types::cea861::vic_to_mode;
///
/// let listed = [vic_to_mode(16).unwrap()];
/// let slots = [None, vic_to_mode(16), None];
/// assert_eq!(SinkModes::from(&listed[..]), SinkModes::from(&slots[..]));
/// ```
#[derive(Clone, Copy, Default)]
pub struct SinkModes<'a>(Modes<'a>);

#[derive(Clone, Copy)]
enum Modes<'a> {
    Listed(&'a [VideoMode]),
    Slots(&'a [Option<VideoMode>]),
}

impl Default for Modes<'_> {
    fn default() -> Self {
        Self::Listed(&[])
    }
}

impl<'a> SinkModes<'a> {
    /// The modes of a slice.
    pub const fn listed(modes: &'a [VideoMode]) -> Self {
        Self(Modes::Listed(modes))
    }

    /// The modes in the filled slots of a slice.
    pub const fn slots(slots: &'a [Option<VideoMode>]) -> Self {
        Self(Modes::Slots(slots))
    }

    /// The modes, in the order given.
    pub fn iter(&self) -> impl Iterator<Item = &'a VideoMode> + Clone + use<'a> {
        let (listed, slots): (&'a [VideoMode], &'a [Option<VideoMode>]) = match self.0 {
            Modes::Listed(modes) => (modes, &[]),
            Modes::Slots(slots) => (&[], slots),
        };
        listed.iter().chain(slots.iter().flatten())
    }

    /// How many modes there are; empty slots are none.
    pub fn len(&self) -> usize {
        match self.0 {
            Modes::Listed(modes) => modes.len(),
            Modes::Slots(slots) => slots.iter().flatten().count(),
        }
    }

    /// Whether there is no mode.
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
}

impl<'a> From<&'a [VideoMode]> for SinkModes<'a> {
    fn from(modes: &'a [VideoMode]) -> Self {
        Self::listed(modes)
    }
}

impl<'a> From<&'a [Option<VideoMode>]> for SinkModes<'a> {
    fn from(slots: &'a [Option<VideoMode>]) -> Self {
        Self::slots(slots)
    }
}

/// The same modes in the same order, however they are held.
impl PartialEq for SinkModes<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl fmt::Debug for SinkModes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// What a sink states about the mode or size it prefers. The ranker reads it; no rule does.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SinkPreference<'a> {
    /// The mode the sink states it prefers: the EDID base block's preferred timing.
    ///
    /// It is one timing, chosen by the maker, and need not be of the panel's size: a 4K
    /// television may state a 1920×1080 one.
    pub preferred: Option<&'a VideoMode>,

    /// The declarations the sink's DisplayID data marks preferred, as
    /// [`DisplayCapabilities`][display_types::DisplayCapabilities] holds them. The entries of
    /// [`SinkCapabilities::modes`] with such a source are the marked modes. They can differ
    /// from [`preferred`][Self::preferred]: a 4K television may state a 2560×1440 mode there
    /// and mark a 3840×2160 one here.
    pub displayid_preferred: SourceList<DISPLAYID_PREFERRED_CAPACITY>,

    /// The panel's native size `(width, height)` in pixels, where the sink states one
    /// (DisplayID's display device data). Most sinks state none.
    pub native: Option<(u16, u16)>,
}

impl<'a> SinkPreference<'a> {
    /// A sink that states no preference.
    pub const fn new() -> Self {
        Self {
            preferred: None,
            displayid_preferred: SourceList::new(),
            native: None,
        }
    }

    /// This preference with `preferred` in place of the one it has.
    pub const fn with_preferred(mut self, preferred: Option<&'a VideoMode>) -> Self {
        self.preferred = preferred;
        self
    }

    /// This preference with `marked` in place of the DisplayID marks it has.
    pub const fn with_displayid_preferred(
        mut self,
        marked: SourceList<DISPLAYID_PREFERRED_CAPACITY>,
    ) -> Self {
        self.displayid_preferred = marked;
        self
    }

    /// This preference with `native` in place of the native size it has.
    pub const fn with_native(mut self, native: Option<(u16, u16)>) -> Self {
        self.native = native;
        self
    }
}

/// From which CTA extension revision the YCbCr 4:4:4 and 4:2:2 flags of the extension's
/// header are read: [`SinkConversion::ycbcr_flags`].
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum YcbcrFlagsRevision {
    /// From revision 2, as Amlogic's driver (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_edid_parse.c:1896`) and NVIDIA's
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_edidext_861.c:1675`–`:1682`) read them.
    #[default]
    FromRevision2,
    /// At any revision, as Linux reads them (torvalds/linux `4dce97c6c265`,
    /// `drivers/gpu/drm/drm_edid.c:6643`–`:6646`).
    AnyRevision,
}

/// The first CTA extension revision whose YCbCr flags
/// [`YcbcrFlagsRevision::FromRevision2`] reads.
#[cfg(any(feature = "alloc", feature = "std"))]
const YCBCR_FLAGS_REVISION: u8 = 2;

/// The CTA header flags [`YcbcrFlagsRevision`] is about.
#[cfg(any(feature = "alloc", feature = "std"))]
const YCBCR_FLAGS: display_types::cea861::Cea861Flags =
    display_types::cea861::Cea861Flags::YCBCR_444
        .union(display_types::cea861::Cea861Flags::YCBCR_422);

/// Which colour depth of the EDID the sink's depths come from:
/// [`SinkConversion::color_depth`].
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ColorDepthSource {
    /// The base block's,
    /// [`base_color_bit_depth`](display_types::DisplayCapabilities::base_color_bit_depth),
    /// whatever a DisplayID block states, as Linux takes it: it reads the base block's after
    /// DisplayID (torvalds/linux `4dce97c6c265`, `drivers/gpu/drm/drm_edid.c:6970`,
    /// `:6991`–`:7012`).
    #[default]
    BaseBlock,
    /// A DisplayID 2.x Display Parameters block's, where there is one, a block that states
    /// none leaving the depth unknown; else the base block's. NVIDIA's parser replaces the
    /// base block's so (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/timing/nvt_edidext_displayid20.c:314`). The depths of DisplayID 1.x
    /// blocks are not read, as it does not put them there.
    DisplayId,
}

/// The extension tag DisplayID data is stored under.
#[cfg(any(feature = "alloc", feature = "std"))]
const DISPLAYID_EXTENSION: u8 = 0x70;

/// The depth [`ColorDepthSource::DisplayId`] takes.
#[cfg(any(feature = "alloc", feature = "std"))]
fn displayid_depth(
    caps: &display_types::DisplayCapabilities,
) -> Option<display_types::ColorBitDepth> {
    use display_types::ColorBitDepth::{Depth6, Depth8, Depth10, Depth12, Depth14, Depth16};

    let params = caps
        .get_extension_data::<display_types::DisplayIdCapabilities>(DISPLAYID_EXTENSION)
        .and_then(|did| did.display_params_v2.as_ref());
    let Some(params) = params else {
        return caps.base_color_bit_depth;
    };
    let bits = params.color_bit_depth?;
    [Depth6, Depth8, Depth10, Depth12, Depth14, Depth16]
        .into_iter()
        .find(|depth| depth.bits_per_primary() == bits)
}

/// The choices [`SinkCapabilities::from_display`] leaves to the caller.
///
/// Serialized data without a field takes that field's default.
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct SinkConversion {
    /// From which CTA extension revision the YCbCr flags are read.
    pub ycbcr_flags: YcbcrFlagsRevision,
    /// Which colour depth the sink's depths come from.
    pub color_depth: ColorDepthSource,
    /// Which of a sink's two HDMI Forum blocks count, where it has both
    /// ([`ForumFacts::from_blocks`]).
    pub forum_blocks: ForumBlocks,
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl SinkConversion {
    /// The defaults of every choice.
    pub const fn new() -> Self {
        Self {
            ycbcr_flags: YcbcrFlagsRevision::FromRevision2,
            color_depth: ColorDepthSource::BaseBlock,
            forum_blocks: ForumBlocks::Merge,
        }
    }
}

/// Warning produced by [`SinkCapabilities::from_display`].
///
/// Returned alongside [`SinkCapabilities`] to surface construction-time anomalies
/// without making them fatal. The list is empty for well-formed EDIDs.
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SinkBuildWarning {
    /// A Short Audio Descriptor declares no sample rate, so it bounds no audio load; it is
    /// left out of [`SinkCapabilities::audio_loads`].
    #[error("audio descriptor without a sample rate ignored: {0:?}")]
    AudioDescriptorWithoutSampleRate(display_types::cea861::ShortAudioDescriptor),
    /// A VIC is listed both as a normal Short Video Descriptor, which declares it in any
    /// encoding, and in the Y420 Video Data Block, which declares it 4:2:0-only. It is
    /// taken as 4:2:0-only.
    #[error("VIC {} is declared both 4:2:0-only and unrestricted; taken as 4:2:0-only", .0.get())]
    ContradictoryYcbcr420(Vic),
    /// The parser kept only some of the DisplayID timings marked preferred, so
    /// [`SinkPreference::displayid_preferred`] may lack a larger one. The number is
    /// how many marks it did not keep.
    #[error("{0} DisplayID preferred mark(s) not kept")]
    DisplayIdPreferredDropped(u16),
    /// The sink declares YCbCr 4:2:0 deep color and nothing says which modes take 4:2:0, so
    /// [`ColorCapabilities::ycbcr420`](display_types::ColorCapabilities) is left empty. The
    /// depths are those declared. A caller that knows a mode takes it lists the mode's VIC
    /// in [`SinkCapabilities::ycbcr420_capable`] and sets the depths.
    #[error("4:2:0 deep color declared, but no mode takes 4:2:0; not offered")]
    Ycbcr420DepthsWithoutModes(display_types::ColorBitDepths),
}

/// Capabilities of the connected display.
///
/// Borrows its lists from the caller, so that it needs no allocator and every build holds the
/// same fields. The caller fills it in, or with `alloc` converts a parsed
/// `DisplayCapabilities` with `SinkCapabilities::from_display`. `OwnedSinkCapabilities` holds
/// the lists itself, for dumps and fixtures.
///
/// There is no default: the interface has to be stated. A sink made with [`new`][Self::new]
/// takes no format until its colours are stated
/// ([`with_color_capabilities`][Self::with_color_capabilities]), and states nothing else.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct SinkCapabilities<'a> {
    /// Whether the sink is driven as DVI or as HDMI: the caller's to say.
    ///
    /// A [`Dvi`][SinkInterface::Dvi] sink takes RGB at 8 bits and nothing else, on TMDS only
    /// unless [`RuleOptions::dvi_frl`][crate::RuleOptions::dvi_frl] gives it the FRL rates a
    /// Forum block states (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/display/drm_hdmi_state_helper.c:425`–`:429`; NVIDIA
    /// open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-dpy.c:3782`–`:3795`).
    ///
    /// `SinkCapabilities::from_display` says how drivers tell it from an EDID.
    pub interface: SinkInterface,

    /// Video modes declared by the display.
    pub modes: SinkModes<'a>,

    /// Maximum pixel clock in MHz (from EDID range limits descriptor). By default it bounds
    /// only modes the sink does not list
    /// ([`RangeLimitScope`][crate::engine::checks::RangeLimitScope]), as the vertical rates do.
    pub max_pixel_clock_mhz: Option<u16>,

    /// Minimum vertical rate in Hz.
    pub min_v_rate: Option<u16>,

    /// Maximum vertical rate in Hz.
    pub max_v_rate: Option<u16>,

    /// VICs the sink takes *only* in YCbCr 4:2:0 (the CTA Y420 Video Data Block).
    ///
    /// The restriction is the VIC's: every declaration that is this VIC takes YCbCr 4:2:0
    /// and no other encoding.
    pub ycbcr420_only: VicSet,

    /// VICs the sink *also* takes in YCbCr 4:2:0 (the CTA Y420 Capability Map Data Block).
    ///
    /// Other encodings remain valid for them.
    pub ycbcr420_capable: VicSet,

    /// Supported color format and bit-depth combinations.
    ///
    /// Derived from the EDID base block color encoding field, the Deep Color flags
    /// in the HDMI VSDB and HF-SCDB, and the CEA/CTA extension YCbCr 4:2:0 blocks.
    /// The integration layer is responsible for assembling this from those sources. The
    /// depths under `ycbcr422` say only that 4:2:2 is taken: how deep,
    /// [`BitDepthCheck`][crate::engine::checks::BitDepthCheck] reads from
    /// [`edid_version`][Self::edid_version], [`base_depth`][Self::base_depth] and the RGB
    /// depths.
    pub color_capabilities: ColorCapabilities,

    /// The EDID's version, or `None` where it is unknown. It decides how deep the sink takes
    /// YCbCr 4:2:2, with [`base_depth`][Self::base_depth].
    pub edid_version: Option<display_types::EdidVersion>,

    /// The colour depth the EDID base block states, or `None` where it states none. Under
    /// `ColorDepthSource::DisplayId` the conversion puts a DisplayID 2.x Display Parameters
    /// block's here instead, where there is one.
    pub base_depth: Option<display_types::ColorBitDepth>,

    /// The encodings the base block itself declares, apart from any the CTA extension adds,
    /// which [`color_capabilities`][Self::color_capabilities] holds with them. `None`: not
    /// known, or the base block declares none (an EDID before 1.4).
    ///
    /// [`Ycbcr422Depth::SourceLimit`][crate::engine::checks::Ycbcr422Depth::SourceLimit]
    /// reads it.
    pub base_encoding: Option<DigitalColorEncoding>,

    /// The sink has an HDMI VSDB, the block HDMI 1.x sinks declare themselves with.
    pub hdmi_vsdb: bool,

    /// The maximum TMDS clock the HDMI VSDB states, in MHz. `None` or `Some(0)`: it states
    /// none.
    pub vsdb_max_tmds_mhz: Option<u16>,

    /// What the sink's HDMI Forum blocks say. `None`: it has none.
    pub forum: Option<ForumFacts>,

    /// HDR static metadata capabilities.
    pub hdr_static: Option<&'a HdrStaticMetadata>,

    /// Colorimetry standards supported.
    pub colorimetry: Option<ColorimetryBlock>,

    /// The heaviest audio load a source may send for each format the sink accepts, or
    /// `None` when the sink's audio is unknown.
    ///
    /// `SinkCapabilities::from_display` always fills it: one load per Short Audio
    /// Descriptor of the CTA Audio Data Block, mapped by
    /// [`AudioLoad::from_descriptor`][crate::frl::AudioLoad::from_descriptor], plus
    /// [`AudioLoad::BASIC`][crate::frl::AudioLoad::BASIC] when the sink declares basic audio;
    /// `Some` and empty when it declares no audio. A sink built by hand starts with `None`
    /// (from `Default`), which the FRL
    /// capacity check reports as unknown audio rather than counting none.
    ///
    /// Absent in bare `no_std` builds: there the sink's audio is always unknown, and FRL
    /// candidates are reported unverified for audio (see [`FrlAudio`][crate::frl::FrlAudio]).
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub audio_loads: Option<Vec<crate::frl::AudioLoad>>,

    /// Audio the sink accepts whose packet load no public implementation models: One Bit
    /// Audio, DST, extended and reserved formats, HDMI Multi-Stream Audio and HDMI 3D Audio.
    /// It cannot be bounded; the FRL capacity check reports it. Absent in bare `no_std`
    /// builds.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub unmodelled_audio: Vec<crate::frl::UnmodelledAudio>,

    /// What the sink states about the mode or size it prefers.
    pub preference: SinkPreference<'a>,
}

impl<'a> SinkCapabilities<'a> {
    /// A sink driven as `interface` that lists `modes` and states nothing else.
    pub fn new(interface: SinkInterface, modes: SinkModes<'a>) -> Self {
        Self {
            interface,
            modes,
            max_pixel_clock_mhz: None,
            min_v_rate: None,
            max_v_rate: None,
            ycbcr420_only: VicSet::new(),
            ycbcr420_capable: VicSet::new(),
            color_capabilities: ColorCapabilities::default(),
            edid_version: None,
            base_depth: None,
            base_encoding: None,
            hdmi_vsdb: false,
            vsdb_max_tmds_mhz: None,
            forum: None,
            hdr_static: None,
            colorimetry: None,
            #[cfg(any(feature = "alloc", feature = "std"))]
            audio_loads: None,
            #[cfg(any(feature = "alloc", feature = "std"))]
            unmodelled_audio: Vec::new(),
            preference: SinkPreference::new(),
        }
    }

    /// This sink with `max_pixel_clock_mhz` in place of [`max_pixel_clock_mhz`][Self::max_pixel_clock_mhz].
    pub const fn with_max_pixel_clock_mhz(mut self, max_pixel_clock_mhz: Option<u16>) -> Self {
        self.max_pixel_clock_mhz = max_pixel_clock_mhz;
        self
    }

    /// This sink with `min_v_rate` in place of [`min_v_rate`][Self::min_v_rate].
    pub const fn with_min_v_rate(mut self, min_v_rate: Option<u16>) -> Self {
        self.min_v_rate = min_v_rate;
        self
    }

    /// This sink with `max_v_rate` in place of [`max_v_rate`][Self::max_v_rate].
    pub const fn with_max_v_rate(mut self, max_v_rate: Option<u16>) -> Self {
        self.max_v_rate = max_v_rate;
        self
    }

    /// This sink with `ycbcr420_only` in place of [`ycbcr420_only`][Self::ycbcr420_only].
    pub const fn with_ycbcr420_only(mut self, ycbcr420_only: VicSet) -> Self {
        self.ycbcr420_only = ycbcr420_only;
        self
    }

    /// This sink with `ycbcr420_capable` in place of [`ycbcr420_capable`][Self::ycbcr420_capable].
    pub const fn with_ycbcr420_capable(mut self, ycbcr420_capable: VicSet) -> Self {
        self.ycbcr420_capable = ycbcr420_capable;
        self
    }

    /// This sink with `color_capabilities` in place of [`color_capabilities`][Self::color_capabilities].
    pub const fn with_color_capabilities(mut self, color_capabilities: ColorCapabilities) -> Self {
        self.color_capabilities = color_capabilities;
        self
    }

    /// This sink with `edid_version` in place of [`edid_version`][Self::edid_version].
    pub const fn with_edid_version(
        mut self,
        edid_version: Option<display_types::EdidVersion>,
    ) -> Self {
        self.edid_version = edid_version;
        self
    }

    /// This sink with `base_depth` in place of [`base_depth`][Self::base_depth].
    pub const fn with_base_depth(
        mut self,
        base_depth: Option<display_types::ColorBitDepth>,
    ) -> Self {
        self.base_depth = base_depth;
        self
    }

    /// This sink with `base_encoding` in place of [`base_encoding`][Self::base_encoding].
    pub const fn with_base_encoding(mut self, base_encoding: Option<DigitalColorEncoding>) -> Self {
        self.base_encoding = base_encoding;
        self
    }

    /// This sink with `hdmi_vsdb` in place of [`hdmi_vsdb`][Self::hdmi_vsdb].
    pub const fn with_hdmi_vsdb(mut self, hdmi_vsdb: bool) -> Self {
        self.hdmi_vsdb = hdmi_vsdb;
        self
    }

    /// This sink with `vsdb_max_tmds_mhz` in place of [`vsdb_max_tmds_mhz`][Self::vsdb_max_tmds_mhz].
    pub const fn with_vsdb_max_tmds_mhz(mut self, vsdb_max_tmds_mhz: Option<u16>) -> Self {
        self.vsdb_max_tmds_mhz = vsdb_max_tmds_mhz;
        self
    }

    /// This sink with `forum` in place of [`forum`][Self::forum].
    pub fn with_forum(mut self, forum: Option<ForumFacts>) -> Self {
        self.forum = forum;
        self
    }

    /// This sink with `hdr_static` in place of [`hdr_static`][Self::hdr_static].
    pub const fn with_hdr_static(mut self, hdr_static: Option<&'a HdrStaticMetadata>) -> Self {
        self.hdr_static = hdr_static;
        self
    }

    /// This sink with `colorimetry` in place of [`colorimetry`][Self::colorimetry].
    pub const fn with_colorimetry(mut self, colorimetry: Option<ColorimetryBlock>) -> Self {
        self.colorimetry = colorimetry;
        self
    }

    /// This sink with `audio_loads` in place of [`audio_loads`][Self::audio_loads].
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub fn with_audio_loads(mut self, audio_loads: Option<Vec<crate::frl::AudioLoad>>) -> Self {
        self.audio_loads = audio_loads;
        self
    }

    /// This sink with `unmodelled_audio` in place of [`unmodelled_audio`][Self::unmodelled_audio].
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub fn with_unmodelled_audio(
        mut self,
        unmodelled_audio: Vec<crate::frl::UnmodelledAudio>,
    ) -> Self {
        self.unmodelled_audio = unmodelled_audio;
        self
    }

    /// This sink with `preference` in place of [`preference`][Self::preference].
    pub const fn with_preference(mut self, preference: SinkPreference<'a>) -> Self {
        self.preference = preference;
        self
    }
}

impl SinkCapabilities<'_> {
    /// Whether the sink is DVI.
    pub(crate) fn is_dvi(&self) -> bool {
        self.interface == SinkInterface::Dvi
    }
}

/// An HDMI sink that declares nothing: what a test then sets is all it relies on. Being HDMI,
/// its TMDS rate is held to [`RuleOptions::unstated_hdmi_tmds_mhz`][crate::RuleOptions].
#[cfg(test)]
pub(crate) fn hdmi_sink() -> SinkCapabilities<'static> {
    SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default())
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl SinkCapabilities<'_> {
    /// The sink's audio as a bound for the FRL capacity computation:
    /// [`FrlAudio::AtMost`][crate::frl::FrlAudio::AtMost] over
    /// [`audio_loads`][Self::audio_loads], or `None` when the audio is unknown.
    pub fn frl_audio(&self) -> Option<crate::frl::FrlAudio<'_>> {
        self.audio_loads
            .as_deref()
            .map(crate::frl::FrlAudio::AtMost)
    }
}

/// Whether an entry of `vics` or `y420_vics` is a VIC. A parser also keeps an entry for a
/// descriptor byte that names none, as the byte itself, for its position
/// ([`SvdByte`][display_types::cea861::SvdByte]).
#[cfg(any(feature = "alloc", feature = "std"))]
fn is_vic(entry: u8) -> bool {
    use display_types::cea861::SvdByte;
    matches!(SvdByte::from_byte(entry), SvdByte::Vic { vic, .. } if vic == entry)
}

/// The preference of an [`OwnedSinkCapabilities`]: [`SinkPreference`] holding its mode.
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct OwnedSinkPreference {
    /// [`SinkPreference::preferred`].
    pub preferred: Option<VideoMode>,
    /// [`SinkPreference::displayid_preferred`].
    pub displayid_preferred: SourceList<DISPLAYID_PREFERRED_CAPACITY>,
    /// [`SinkPreference::native`].
    pub native: Option<(u16, u16)>,
}

/// A [`SinkCapabilities`] that holds its own lists, for dumps and fixtures.
///
/// Made from a sink with `From`, and lent as one with [`as_sink`][Self::as_sink]. Each field
/// is the one of the same name there. In serialized data a field that is absent takes its
/// default, except [`interface`][Self::interface], which has none.
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct OwnedSinkCapabilities {
    /// [`SinkCapabilities::interface`], which serialized data has to state.
    pub interface: SinkInterface,
    /// [`SinkCapabilities::modes`]; empty slots are not kept.
    #[cfg_attr(feature = "serde", serde(default))]
    pub modes: Vec<VideoMode>,
    /// [`SinkCapabilities::max_pixel_clock_mhz`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub max_pixel_clock_mhz: Option<u16>,
    /// [`SinkCapabilities::min_v_rate`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub min_v_rate: Option<u16>,
    /// [`SinkCapabilities::max_v_rate`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub max_v_rate: Option<u16>,
    /// [`SinkCapabilities::ycbcr420_only`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub ycbcr420_only: VicSet,
    /// [`SinkCapabilities::ycbcr420_capable`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub ycbcr420_capable: VicSet,
    /// [`SinkCapabilities::color_capabilities`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub color_capabilities: ColorCapabilities,
    /// [`SinkCapabilities::edid_version`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub edid_version: Option<display_types::EdidVersion>,
    /// [`SinkCapabilities::base_depth`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub base_depth: Option<display_types::ColorBitDepth>,
    /// [`SinkCapabilities::base_encoding`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub base_encoding: Option<DigitalColorEncoding>,
    /// [`SinkCapabilities::hdmi_vsdb`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub hdmi_vsdb: bool,
    /// [`SinkCapabilities::vsdb_max_tmds_mhz`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub vsdb_max_tmds_mhz: Option<u16>,
    /// [`SinkCapabilities::forum`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub forum: Option<ForumFacts>,
    /// [`SinkCapabilities::hdr_static`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub hdr_static: Option<HdrStaticMetadata>,
    /// [`SinkCapabilities::colorimetry`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub colorimetry: Option<ColorimetryBlock>,
    /// [`SinkCapabilities::audio_loads`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub audio_loads: Option<Vec<crate::frl::AudioLoad>>,
    /// [`SinkCapabilities::unmodelled_audio`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub unmodelled_audio: Vec<crate::frl::UnmodelledAudio>,
    /// [`SinkCapabilities::preference`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub preference: OwnedSinkPreference,
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl OwnedSinkCapabilities {
    /// The sink, borrowing the lists held here.
    pub fn as_sink(&self) -> SinkCapabilities<'_> {
        SinkCapabilities {
            modes: SinkModes::listed(&self.modes),
            max_pixel_clock_mhz: self.max_pixel_clock_mhz,
            min_v_rate: self.min_v_rate,
            max_v_rate: self.max_v_rate,
            ycbcr420_only: self.ycbcr420_only,
            ycbcr420_capable: self.ycbcr420_capable,
            color_capabilities: self.color_capabilities,
            edid_version: self.edid_version,
            base_depth: self.base_depth,
            base_encoding: self.base_encoding,
            interface: self.interface,
            hdmi_vsdb: self.hdmi_vsdb,
            vsdb_max_tmds_mhz: self.vsdb_max_tmds_mhz,
            forum: self.forum.clone(),
            hdr_static: self.hdr_static.as_ref(),
            colorimetry: self.colorimetry,
            audio_loads: self.audio_loads.clone(),
            unmodelled_audio: self.unmodelled_audio.clone(),
            preference: SinkPreference {
                preferred: self.preference.preferred.as_ref(),
                displayid_preferred: self.preference.displayid_preferred,
                native: self.preference.native,
            },
        }
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl From<SinkCapabilities<'_>> for OwnedSinkCapabilities {
    fn from(sink: SinkCapabilities<'_>) -> Self {
        Self {
            modes: sink.modes.iter().cloned().collect(),
            max_pixel_clock_mhz: sink.max_pixel_clock_mhz,
            min_v_rate: sink.min_v_rate,
            max_v_rate: sink.max_v_rate,
            ycbcr420_only: sink.ycbcr420_only,
            ycbcr420_capable: sink.ycbcr420_capable,
            color_capabilities: sink.color_capabilities,
            edid_version: sink.edid_version,
            base_depth: sink.base_depth,
            base_encoding: sink.base_encoding,
            interface: sink.interface,
            hdmi_vsdb: sink.hdmi_vsdb,
            vsdb_max_tmds_mhz: sink.vsdb_max_tmds_mhz,
            forum: sink.forum,
            hdr_static: sink.hdr_static.cloned(),
            colorimetry: sink.colorimetry,
            audio_loads: sink.audio_loads,
            unmodelled_audio: sink.unmodelled_audio,
            preference: OwnedSinkPreference {
                preferred: sink.preference.preferred.cloned(),
                displayid_preferred: sink.preference.displayid_preferred,
                native: sink.preference.native,
            },
        }
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl<'a> SinkCapabilities<'a> {
    /// The sink a parsed [`DisplayCapabilities`][display_types::DisplayCapabilities]
    /// describes, borrowing its lists, with what the conversion could not take as it stood.
    ///
    /// Everything comes from the EDID data, the CTA extension's (stored at extension tag
    /// `0x02`) included, as `choices` says where implementations differ.
    ///
    /// The HDMI Forum Sink Capability Data Block is preferred over the HDMI Forum
    /// Vendor-Specific Data Block when both are present. Where
    /// [`Cea861Capabilities::revision`](display_types::cea861::Cea861Capabilities::revision)
    /// is `None`, as in a value built by hand, the YCbCr flags are read as they stand.
    ///
    /// # The interface
    ///
    /// `interface` is the caller's: this does not guess it. Drivers take a sink for HDMI
    /// where the EDID has an HDMI VSDB, and else for DVI. An HDMI Forum block does not make a
    /// sink HDMI: Linux (`4dce97c6c265`,
    /// `drivers/gpu/drm/drm_edid.c:6467`–`:6472`), NVIDIA (open-gpu-kernel-modules
    /// `a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-hdmi.c:222`–`:227`) and Amlogic
    /// (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_edid_parse.c:1501`–`:1509`) each take that
    /// from the VSDB alone. A caller that drives a DisplayPort monitor's HDMI input knows
    /// more than the EDID says.
    pub fn from_display(
        caps: &'a display_types::DisplayCapabilities,
        interface: SinkInterface,
        choices: SinkConversion,
    ) -> (Self, Vec<SinkBuildWarning>) {
        use display_types::cea861::Cea861Capabilities;
        use display_types::{ColorBitDepth, ColorBitDepths, color_capabilities_from_edid};

        let cea = caps.get_extension_data::<Cea861Capabilities>(0x02);

        let hdmi_vsdb = cea.and_then(|c| c.hdmi_vsdb.as_ref());
        let hf_scdb = cea.and_then(|c| c.hf_scdb.as_ref());
        let hf_vsdb = cea.and_then(|c| c.hf_vsdb.as_ref());
        let forum = ForumFacts::from_blocks(hf_scdb, hf_vsdb, choices.forum_blocks);
        // The 4:2:0 deep colour of every block that counts.
        let (scdb, vsdb) = choices.forum_blocks.select(hf_scdb, hf_vsdb);
        let dc_420 = [scdb, vsdb]
            .into_iter()
            .flatten()
            .fold(ColorBitDepths::NONE, |depths, block| {
                depths.union(block.dc_420())
            });

        let flags = cea.map(|c| {
            let too_old = choices.ycbcr_flags == YcbcrFlagsRevision::FromRevision2
                && c.revision.is_some_and(|r| r < YCBCR_FLAGS_REVISION);
            if too_old {
                c.flags - YCBCR_FLAGS
            } else {
                c.flags
            }
        });
        let depth = match choices.color_depth {
            ColorDepthSource::BaseBlock => caps.base_color_bit_depth,
            ColorDepthSource::DisplayId => displayid_depth(caps),
        };
        let mut color_capabilities = color_capabilities_from_edid(
            caps.digital_color_encoding,
            depth,
            flags,
            hdmi_vsdb,
            dc_420,
        );

        // VICs that take *only* YCbCr 4:2:0: the Y420 VDB's.
        let ycbcr420_only: VicSet = cea
            .map(|c| c.y420_vics.iter().copied().collect())
            .unwrap_or_default();

        // VICs that *also* take YCbCr 4:2:0: bitmap × SVD list from the Y420 CMB.
        // Bit N of the bitmap corresponds to vics[N]; a map without a bitmap names every SVD.
        let ycbcr420_capable: VicSet = cea
            .and_then(|c| {
                let map = c.y420_capability_map.as_ref()?;
                let named = |i: usize| {
                    map.is_empty()
                        || map
                            .get(i / 8)
                            .is_some_and(|byte| byte & (1 << (i % 8)) != 0)
                };
                Some(
                    c.vics
                        .iter()
                        .enumerate()
                        // Positions count every entry; only the VICs among them are named.
                        .filter(|&(i, _)| named(i))
                        .map(|(_, &(vic, _))| vic)
                        .collect(),
                )
            })
            .unwrap_or_default();

        // YCbCr 4:2:0 is offered only where something says which modes take it: a VIC in either
        // list, or a declaration's own mark. A listed mode takes 8 bpc at least. With nothing
        // listed the display-level depths would apply to every mode, so they are dropped.
        let lists_y420 = !ycbcr420_only.is_empty()
            || !ycbcr420_capable.is_empty()
            || caps.supported_modes().iter().any(|mode| mode.y420);
        let mut unlisted_y420_depths = None;
        if lists_y420 {
            color_capabilities.ycbcr420 = color_capabilities.ycbcr420.with(ColorBitDepth::Depth8);
        } else if color_capabilities.ycbcr420 != ColorBitDepths::NONE {
            unlisted_y420_depths = Some(color_capabilities.ycbcr420);
            color_capabilities.ycbcr420 = ColorBitDepths::NONE;
        }

        let mut warnings = Vec::new();
        if caps.displayid_preferred.dropped() > 0 {
            warnings.push(SinkBuildWarning::DisplayIdPreferredDropped(
                caps.displayid_preferred.dropped(),
            ));
        }
        if let Some(depths) = unlisted_y420_depths {
            warnings.push(SinkBuildWarning::Ycbcr420DepthsWithoutModes(depths));
        }

        // A VIC declared both 4:2:0-only and unrestricted: one warning per VIC.
        if let Some(cea) = cea {
            for (i, &vic) in cea.y420_vics.iter().enumerate() {
                if is_vic(vic)
                    && !cea.y420_vics[..i].contains(&vic)
                    && cea.vics.iter().any(|&(svd, _)| svd == vic)
                {
                    warnings.push(SinkBuildWarning::ContradictoryYcbcr420(Vic::new(
                        vic.into(),
                    )));
                }
            }
        }

        // Audio: every descriptor of the CTA Audio Data Block, and basic audio. The HDMI Audio
        // Data Block's multi-stream and 3D audio have no packet model: reported, not mapped.
        // Without a CTA extension the sink declares no audio (`Some`, empty).
        use crate::frl::{AudioLoad, AudioMapping, UnmodelledAudio};
        let mut audio_loads = Vec::new();
        let mut unmodelled_audio = Vec::new();
        if let Some(c) = cea {
            if c.flags
                .contains(display_types::cea861::Cea861Flags::BASIC_AUDIO)
            {
                audio_loads.push(AudioLoad::BASIC);
            }
            for sad in &c.audio_descriptors {
                match AudioLoad::from_descriptor(sad) {
                    AudioMapping::Load(load) => {
                        if !audio_loads.contains(&load) {
                            audio_loads.push(load);
                        }
                    }
                    AudioMapping::Unmodelled(audio) => {
                        if !unmodelled_audio.contains(&audio) {
                            unmodelled_audio.push(audio);
                        }
                    }
                    AudioMapping::NoSampleRate => warnings.push(
                        SinkBuildWarning::AudioDescriptorWithoutSampleRate(sad.clone()),
                    ),
                }
            }
            if let Some(b) = &c.hdmi_audio {
                if b.multi_stream() {
                    unmodelled_audio.push(UnmodelledAudio::MultiStream {
                        max_streams: b.max_streams,
                    });
                }
                if !b.audio_3d_descriptors.is_empty() {
                    unmodelled_audio.push(UnmodelledAudio::Audio3d {
                        descriptors: u8::try_from(b.audio_3d_descriptors.len()).unwrap_or(u8::MAX),
                    });
                }
            }
        }

        (
            SinkCapabilities {
                interface,
                modes: SinkModes::listed(caps.supported_modes()),
                ycbcr420_only,
                ycbcr420_capable,
                max_pixel_clock_mhz: caps.max_pixel_clock_mhz,
                min_v_rate: caps.min_v_rate,
                max_v_rate: caps.max_v_rate,
                color_capabilities,
                edid_version: caps.edid_version,
                base_depth: depth,
                base_encoding: caps.digital_color_encoding,
                hdmi_vsdb: hdmi_vsdb.is_some(),
                vsdb_max_tmds_mhz: hdmi_vsdb.and_then(|v| v.max_tmds_clock_mhz),
                forum,
                hdr_static: cea.and_then(|c| c.hdr_static_metadata.as_ref()),
                colorimetry: cea.and_then(|c| c.colorimetry),
                audio_loads: Some(audio_loads),
                unmodelled_audio,
                preference: SinkPreference {
                    preferred: caps.preferred_timing.as_ref(),
                    displayid_preferred: caps.displayid_preferred,
                    native: caps.native_pixels,
                },
            },
            warnings,
        )
    }
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
#[path = "sink_tests.rs"]
mod tests;

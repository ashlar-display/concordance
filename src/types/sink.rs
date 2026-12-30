//! Sink (display) capability input type.

use display_types::cea861::{ColorimetryBlock, HdmiForumSinkCap, HdmiVsdb, HdrStaticMetadata};
use display_types::{ColorCapabilities, SinkInterface};

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;
#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::{Vic, VideoMode};

/// A list of video modes without exact duplicates, in the order given.
///
/// Constructed via [`SupportedModes::from_vec`], which removes entries equal in every
/// field. Declarations of one timing from different sources differ in their source, so
/// each stays; grouping them is the enumerator's.
///
/// Available in `alloc` and `std` tiers only.
#[cfg(any(feature = "alloc", feature = "std"))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SupportedModes(Vec<VideoMode>);

#[cfg(any(feature = "alloc", feature = "std"))]
impl SupportedModes {
    /// Deduplicates `modes`, returning the normalised list and any duplicate
    /// entries that were removed. Insertion order of the first occurrence of
    /// each mode is preserved.
    pub fn from_vec(modes: Vec<VideoMode>) -> (Self, Vec<VideoMode>) {
        let mut seen: Vec<VideoMode> = Vec::with_capacity(modes.len());
        let mut duplicates = Vec::new();
        for mode in modes {
            // Linear scan is O(n²), but EDID mode lists are small (< 100 entries)
            // and `HashSet` is not available in `alloc`-only builds.
            if seen.contains(&mode) {
                duplicates.push(mode);
            } else {
                seen.push(mode);
            }
        }
        (SupportedModes(seen), duplicates)
    }

    /// Returns the modes as a slice.
    pub fn as_slice(&self) -> &[VideoMode] {
        &self.0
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

/// The choices [`sink_capabilities_from_display_with`] leaves to the caller.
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
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl SinkConversion {
    /// The defaults, as [`sink_capabilities_from_display`] applies them.
    pub const fn new() -> Self {
        Self {
            ycbcr_flags: YcbcrFlagsRevision::FromRevision2,
            color_depth: ColorDepthSource::BaseBlock,
        }
    }
}

/// Warning produced by [`sink_capabilities_from_display`] during EDID parsing.
///
/// Returned alongside [`SinkCapabilities`] to surface construction-time anomalies
/// without making them fatal. The list is empty for well-formed EDIDs.
#[cfg(any(feature = "alloc", feature = "std"))]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SinkBuildWarning {
    /// One or more video modes appeared more than once in the EDID and were removed.
    #[error("{} duplicate video mode(s) removed", .0.len())]
    DuplicateModes(Vec<VideoMode>),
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
    /// [`SinkCapabilities::displayid_preferred_modes`] may lack a larger one. The number is
    /// how many marks it did not keep.
    #[error("{0} DisplayID preferred mark(s) not kept")]
    DisplayIdPreferredDropped(u16),
    /// The sink declares YCbCr 4:2:0 deep color and nothing says which modes take 4:2:0, so
    /// [`ColorCapabilities::ycbcr420`](display_types::ColorCapabilities) is left empty. The
    /// depths are those declared. A caller that knows a mode takes it lists the mode's VIC
    /// in [`SinkCapabilities::ycbcr420_capable_vics`] and sets the depths.
    #[error("4:2:0 deep color declared, but no mode takes 4:2:0; not offered")]
    Ycbcr420DepthsWithoutModes(display_types::ColorBitDepths),
}

/// Capabilities of the connected display.
///
/// The caller fills this struct manually, or constructs it from a parsed
#[cfg_attr(
    any(feature = "alloc", feature = "std"),
    doc = " [`DisplayCapabilities`][display_types::DisplayCapabilities] via"
)]
#[cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    doc = " `DisplayCapabilities` via"
)]
#[cfg_attr(
    any(feature = "alloc", feature = "std"),
    doc = " [`sink_capabilities_from_display`]."
)]
#[cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    doc = " `sink_capabilities_from_display`."
)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SinkCapabilities {
    /// Video modes declared by the display.
    ///
    /// Absent in bare `no_std` builds; [`is_config_viable`][crate::is_config_viable]
    /// validates a caller-supplied candidate rather than enumerating one.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub supported_modes: SupportedModes,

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
    /// and no other encoding. Populated by [`sink_capabilities_from_display`]; defaults to
    /// empty when constructing [`SinkCapabilities`] manually.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub ycbcr420_only_vics: Vec<Vic>,

    /// VICs the sink *also* takes in YCbCr 4:2:0 (the CTA Y420 Capability Map Data Block).
    ///
    /// Other encodings remain valid for them. Populated by
    /// [`sink_capabilities_from_display`]; defaults to empty when constructing
    /// [`SinkCapabilities`] manually.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub ycbcr420_capable_vics: Vec<Vic>,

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
    #[cfg_attr(feature = "serde", serde(default))]
    pub edid_version: Option<display_types::EdidVersion>,

    /// The colour depth the EDID base block states, or `None` where it states none. Under
    /// `ColorDepthSource::DisplayId` the conversion puts a DisplayID 2.x Display Parameters
    /// block's here instead, where there is one.
    #[cfg_attr(feature = "serde", serde(default))]
    pub base_depth: Option<display_types::ColorBitDepth>,

    /// Whether the sink is driven as DVI or as HDMI, or `None` where that is not stated.
    ///
    /// A [`Dvi`][display_types::SinkInterface::Dvi] sink takes RGB at 8 bits and nothing else, on
    /// TMDS only unless [`RuleOptions::dvi_frl`][crate::RuleOptions::dvi_frl]
    /// gives it the FRL rates a Forum block states (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/display/drm_hdmi_state_helper.c:425`–`:429`; NVIDIA
    /// open-gpu-kernel-modules `a4b95f6a2db0`, `src/nvidia-modeset/src/nvkms-dpy.c:3782`–`:3795`).
    /// `None` restricts nothing, and the quantization range then takes a sink with an HDMI
    /// VSDB for HDMI and any other for DVI.
    ///
    /// `sink_capabilities_from_display` states it: HDMI for an EDID with an HDMI VSDB; nothing
    /// for one without it whose base block states DisplayPort; else DVI. An HDMI Forum block
    /// does not make a sink HDMI: Linux (`drivers/gpu/drm/drm_edid.c:6467`–`:6472`), NVIDIA
    /// (`src/nvidia-modeset/src/nvkms-hdmi.c:222`–`:227`) and Amlogic (`CoreELEC/common_drivers`
    /// `44c281f03228`, `drivers/media/vout/hdmitx_common/hdmitx_edid_parse.c:1501`–`:1509`)
    /// each take that from the VSDB alone.
    #[cfg_attr(feature = "serde", serde(default))]
    pub interface: Option<display_types::SinkInterface>,

    /// HDMI 1.x capabilities (from HDMI VSDB; `None` if not present).
    pub hdmi_vsdb: Option<HdmiVsdb>,

    /// HDMI 2.1 capabilities (from HF-SCDB; `None` for pre-HDMI-2.1 sinks).
    pub hdmi_forum: Option<HdmiForumSinkCap>,

    /// HDR static metadata capabilities.
    pub hdr_static: Option<HdrStaticMetadata>,

    /// Colorimetry standards supported.
    pub colorimetry: Option<ColorimetryBlock>,

    /// The heaviest audio load a source may send for each format the sink accepts, or
    /// `None` when the sink's audio is unknown.
    ///
    /// [`sink_capabilities_from_display`] always fills it: one load per Short Audio
    /// Descriptor of the CTA Audio Data Block, mapped by
    /// [`AudioLoad::from_descriptor`][crate::frl::AudioLoad::from_descriptor], plus
    /// [`AudioLoad::BASIC`][crate::frl::AudioLoad::BASIC] when the sink declares basic audio;
    /// `Some` and empty when it declares no audio. A sink built by hand starts with `None`
    /// (from `Default`, and when deserializing data without the field), which the FRL
    /// capacity check reports as unknown audio rather than counting none.
    ///
    /// Absent in bare `no_std` builds: there the sink's audio is always unknown, and FRL
    /// candidates are reported unverified for audio (see [`FrlAudio`][crate::frl::FrlAudio]).
    #[cfg(any(feature = "alloc", feature = "std"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub audio_loads: Option<Vec<crate::frl::AudioLoad>>,

    /// Audio the sink accepts whose packet load no public implementation models: One Bit
    /// Audio, DST, extended and reserved formats, HDMI Multi-Stream Audio and HDMI 3D Audio.
    /// It cannot be bounded; the FRL capacity check reports it. Absent in bare `no_std`
    /// builds.
    #[cfg(any(feature = "alloc", feature = "std"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub unmodelled_audio: Vec<crate::frl::UnmodelledAudio>,

    /// The mode the sink states it prefers: the EDID base block's preferred timing.
    ///
    /// It is one timing, chosen by the maker, and need not be of the panel's size: a 4K
    /// television may state a 1920×1080 one.
    #[cfg_attr(feature = "serde", serde(default))]
    pub preferred_mode: Option<display_types::VideoMode>,

    /// The modes the sink's DisplayID data marks preferred, in the order of
    /// [`supported_modes`][Self::supported_modes]. They can differ from
    /// [`preferred_mode`][Self::preferred_mode]: a 4K television may state a 2560×1440 mode
    /// there and mark a 3840×2160 one here. Absent in bare `no_std` builds.
    #[cfg(any(feature = "alloc", feature = "std"))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub displayid_preferred_modes: Vec<VideoMode>,

    /// The panel's native size `(width, height)` in pixels, where the sink states one
    /// (DisplayID's display device data). Most sinks state none.
    #[cfg_attr(feature = "serde", serde(default))]
    pub native_pixels: Option<(u16, u16)>,
}

impl SinkCapabilities {
    /// Whether the sink is stated to be DVI.
    pub(crate) fn is_dvi(&self) -> bool {
        self.interface == Some(SinkInterface::Dvi)
    }

    /// The interface the sink's blocks show: HDMI with an HDMI VSDB, else DVI.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub(crate) fn interface_by_blocks(vsdb: bool) -> SinkInterface {
        if vsdb {
            SinkInterface::Hdmi
        } else {
            SinkInterface::Dvi
        }
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl SinkCapabilities {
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

/// Derives [`SinkCapabilities`] from a parsed [`DisplayCapabilities`][display_types::DisplayCapabilities].
///
/// Extracts all fields that can be determined from the parsed EDID data, including
/// the CEA-861 extension block (stored at extension tag `0x02`). Fields that cannot
/// be derived from EDID data — specifically [`SinkCapabilities::hdmi_vsdb`]'s quirk
/// overrides — default to their zero values and can be set after the call.
///
/// The HDMI Forum Sink Capability Data Block is preferred over the HDMI Forum
/// Vendor-Specific Data Block when both are present (the former is the HDMI 2.1
/// mechanism; the latter is the older HDMI 2.0 mechanism for the same data).
///
/// The CTA extension's YCbCr flags are read from revision 2
/// ([`YcbcrFlagsRevision::FromRevision2`]); [`sink_capabilities_from_display_with`] takes
/// another choice ([`SinkConversion`]).
///
/// The colour depth is the EDID base block's ([`ColorDepthSource::BaseBlock`]), also a
/// choice [`sink_capabilities_from_display_with`] takes.
#[cfg(any(feature = "alloc", feature = "std"))]
pub fn sink_capabilities_from_display(
    caps: &display_types::DisplayCapabilities,
) -> (SinkCapabilities, Vec<SinkBuildWarning>) {
    sink_capabilities_from_display_with(caps, SinkConversion::new())
}

/// [`sink_capabilities_from_display`] with the caller's choices. Where
/// [`Cea861Capabilities::revision`](display_types::cea861::Cea861Capabilities::revision) is
/// `None`, as in a value built by hand, the flags are read as they stand.
#[cfg(any(feature = "alloc", feature = "std"))]
pub fn sink_capabilities_from_display_with(
    caps: &display_types::DisplayCapabilities,
    choices: SinkConversion,
) -> (SinkCapabilities, Vec<SinkBuildWarning>) {
    use display_types::cea861::Cea861Capabilities;
    use display_types::{
        ColorBitDepth, ColorBitDepths, VideoInterface, color_capabilities_from_edid,
    };

    let cea = caps.get_extension_data::<Cea861Capabilities>(0x02);

    let hdmi_vsdb = cea.and_then(|c| c.hdmi_vsdb.as_ref());
    // Prefer HF-SCDB (HDMI 2.1) over HF-VSDB (HDMI 2.0); both carry the same structure.
    let hdmi_forum = cea.and_then(|c| c.hf_scdb.as_ref().or(c.hf_vsdb.as_ref()));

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
        hdmi_forum.map_or(ColorBitDepths::NONE, |forum| forum.dc_420()),
    );

    // VICs that take *only* YCbCr 4:2:0: the Y420 VDB's.
    let ycbcr420_only_vics: Vec<Vic> = cea
        .map(|c| {
            c.y420_vics
                .iter()
                .filter(|&&vic| is_vic(vic))
                .map(|&vic| Vic::new(vic.into()))
                .collect()
        })
        .unwrap_or_default();

    // VICs that *also* take YCbCr 4:2:0: bitmap × SVD list from the Y420 CMB.
    // Bit N of the bitmap corresponds to vics[N]; a map without a bitmap names every SVD.
    let ycbcr420_capable_vics: Vec<Vic> = cea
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
                    .filter(|&(i, &(vic, _))| named(i) && is_vic(vic))
                    .map(|(_, &(vic, _))| Vic::new(vic.into()))
                    .collect(),
            )
        })
        .unwrap_or_default();

    // YCbCr 4:2:0 is offered only where something says which modes take it: a VIC in either
    // list, or a declaration's own mark. A listed mode takes 8 bpc at least. With nothing
    // listed the display-level depths would apply to every mode, so they are dropped.
    let lists_y420 = !ycbcr420_only_vics.is_empty()
        || !ycbcr420_capable_vics.is_empty()
        || caps.supported_modes().iter().any(|mode| mode.y420);
    let mut unlisted_y420_depths = None;
    if lists_y420 {
        color_capabilities.ycbcr420 = color_capabilities.ycbcr420.with(ColorBitDepth::Depth8);
    } else if color_capabilities.ycbcr420 != ColorBitDepths::NONE {
        unlisted_y420_depths = Some(color_capabilities.ycbcr420);
        color_capabilities.ycbcr420 = ColorBitDepths::NONE;
    }

    let (supported_modes, duplicates) = SupportedModes::from_vec(caps.supported_modes().to_vec());
    let displayid_preferred_modes = supported_modes
        .as_slice()
        .iter()
        .filter(|mode| {
            mode.source
                .is_some_and(|source| caps.displayid_preferred.contains(&source))
        })
        .cloned()
        .collect();
    let mut warnings = Vec::new();
    if caps.displayid_preferred.dropped() > 0 {
        warnings.push(SinkBuildWarning::DisplayIdPreferredDropped(
            caps.displayid_preferred.dropped(),
        ));
    }
    if let Some(depths) = unlisted_y420_depths {
        warnings.push(SinkBuildWarning::Ycbcr420DepthsWithoutModes(depths));
    }
    if !duplicates.is_empty() {
        warnings.push(SinkBuildWarning::DuplicateModes(duplicates));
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
            supported_modes,
            ycbcr420_only_vics,
            ycbcr420_capable_vics,
            max_pixel_clock_mhz: caps.max_pixel_clock_mhz,
            min_v_rate: caps.min_v_rate,
            max_v_rate: caps.max_v_rate,
            color_capabilities,
            interface: match SinkCapabilities::interface_by_blocks(hdmi_vsdb.is_some()) {
                // Without an HDMI VSDB, a DisplayPort monitor is no DVI one.
                SinkInterface::Dvi if caps.video_interface == Some(VideoInterface::DisplayPort) => {
                    None
                }
                by_blocks => Some(by_blocks),
            },
            edid_version: caps.edid_version,
            base_depth: depth,
            hdmi_vsdb: cea.and_then(|c| c.hdmi_vsdb.clone()),
            hdmi_forum: cea.and_then(|c| c.hf_scdb.clone().or_else(|| c.hf_vsdb.clone())),
            hdr_static: cea.and_then(|c| c.hdr_static_metadata.clone()),
            colorimetry: cea.and_then(|c| c.colorimetry),
            audio_loads: Some(audio_loads),
            unmodelled_audio,
            preferred_mode: caps.preferred_timing.clone(),
            displayid_preferred_modes,
            native_pixels: caps.native_pixels,
        },
        warnings,
    )
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
#[path = "sink_tests.rs"]
mod tests;

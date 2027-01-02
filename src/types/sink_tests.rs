use super::*;
use crate::types::sink::hdmi_sink;
use alloc::vec;
use display_types::DisplayCapabilities;
use display_types::cea861::{
    Cea861Capabilities, Cea861Flags, ForumBlocks, HdmiForumFrl, HdmiForumSinkCap, HdmiVsdb,
    HdmiVsdbFlags,
};
use display_types::{ColorBitDepth, SinkInterface, VideoMode};

// ── helpers ───────────────────────────────────────────────────────────────

/// Minimal `HdmiForumSinkCap` identified by its `max_tmds_rate_mhz` for easy
/// equality checks in tests.
fn hf_sink(max_tmds_rate_mhz: u16) -> HdmiForumSinkCap {
    HdmiForumSinkCap::new(
        1,
        max_tmds_rate_mhz,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        HdmiForumFrl::NotSupported,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        None,
        None,
        None,
    )
}

/// Minimal `HdmiVsdb`.
fn vsdb() -> HdmiVsdb {
    HdmiVsdb::new(0, HdmiVsdbFlags::empty(), None, None, None, None, None)
}

/// Attaches a `Cea861Capabilities` to a `DisplayCapabilities` at tag `0x02`.
fn with_cea(caps: &mut DisplayCapabilities, cea: Cea861Capabilities) {
    caps.set_extension_data(0x02, cea);
}

// ── tests ─────────────────────────────────────────────────────────────────

/// With no CEA extension block attached, the function returns defaults with no warnings.
#[test]
fn no_cea_extension_yields_defaults() {
    let caps = DisplayCapabilities::default();
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(warnings.is_empty());
    assert!(sink.forum.is_none());
    assert!(!sink.hdmi_vsdb);
    assert!(sink.hdr_static.is_none());
    assert!(sink.colorimetry.is_none());
}

/// Scalar range-limit fields are copied directly from the input.
#[test]
fn scalar_fields_are_copied() {
    let mut caps = DisplayCapabilities::default();
    caps.max_pixel_clock_mhz = Some(300);
    caps.min_v_rate = Some(24);
    caps.max_v_rate = Some(144);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(sink.max_pixel_clock_mhz, Some(300));
    assert_eq!(sink.min_v_rate, Some(24));
    assert_eq!(sink.max_v_rate, Some(144));
}

/// The preferred timing and the stated native size are copied, and are absent where the
/// display states none.
#[test]
fn preferred_mode_and_native_pixels_are_copied() {
    let mut caps = DisplayCapabilities::default();
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(sink.preference, SinkPreference::new());

    let preferred = VideoMode::new(1920, 1080, 60u32, false);
    caps.preferred_timing = Some(preferred.clone());
    caps.native_pixels = Some((3840, 2160));
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(sink.preference.preferred, Some(&preferred));
    assert_eq!(sink.preference.native, Some((3840, 2160)));
}

/// The DisplayID marks are copied as the parser holds them.
#[test]
fn the_displayid_preferred_marks_are_copied() {
    use display_types::{DisplayIdContainer, DisplayIdTiming, ModeSource};
    let source = |index| ModeSource::DisplayId {
        block: 1,
        container: DisplayIdContainer::Section,
        timing: DisplayIdTiming::TypeI,
        index,
        code: None,
    };
    let mut marked = VideoMode::new(3840, 2160, 144u32, false);
    marked.source = Some(source(0));
    let mut other = VideoMode::new(1920, 1080, 60u32, false);
    other.source = Some(source(1));
    let mut caps = DisplayCapabilities::default();
    caps.set_modes(vec![other, marked]);
    caps.displayid_preferred.push(source(0));
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.preference.displayid_preferred.iter().eq([&source(0)]));
}

/// Marks the parser had no room for are reported.
#[test]
fn dropped_displayid_preferred_marks_are_warned_about() {
    use display_types::{DisplayIdContainer, DisplayIdTiming, ModeSource};
    let mut caps = DisplayCapabilities::default();
    let marks = display_types::DISPLAYID_PREFERRED_CAPACITY as u16 + 2;
    for index in 0..marks {
        caps.displayid_preferred.push(ModeSource::DisplayId {
            block: 1,
            container: DisplayIdContainer::Section,
            timing: DisplayIdTiming::TypeI,
            index: index.try_into().unwrap(),
            code: None,
        });
    }
    let (_, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(
        warnings,
        vec![SinkBuildWarning::DisplayIdPreferredDropped(2)]
    );
}

/// Unique modes are accepted without any warning.
#[test]
fn unique_modes_produce_no_warning() {
    let mut caps = DisplayCapabilities::default();
    caps.set_modes(alloc::vec![
        VideoMode::new(1920, 1080, 60u16, false),
        VideoMode::new(3840, 2160, 60u16, false),
    ]);
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(warnings.is_empty());
    assert_eq!(sink.modes.len(), 2);
}

/// The list is borrowed as it stands: equal entries stay, for grouping to merge.
#[test]
fn equal_entries_stay_in_the_list() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let mut caps = DisplayCapabilities::default();
    caps.set_modes(alloc::vec![mode.clone(), mode.clone()]);
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(warnings.is_empty());
    assert!(sink.modes.iter().eq([&mode, &mode]));
    assert!(core::ptr::eq(
        sink.modes.iter().next().unwrap(),
        &caps.supported_modes()[0]
    ));
}

/// Either Forum block gives the sink its facts; only the HF-SCDB gives its own rate.
#[test]
fn either_forum_block_populates_the_facts() {
    for scdb in [true, false] {
        let mut caps = DisplayCapabilities::default();
        let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
        if scdb {
            cea.hf_scdb = Some(hf_sink(600));
        } else {
            cea.hf_vsdb = Some(hf_sink(600));
        }
        with_cea(&mut caps, cea);
        let (sink, _) =
            SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
        let forum = sink.forum.unwrap();
        assert_eq!(forum.max_tmds_mhz, Some(600));
        assert_eq!(forum.scdb_tmds_mhz, scdb.then_some(600));
    }
}

/// Where a sink has both blocks, `forum_blocks` says which count, for the facts and for the
/// 4:2:0 deep colour.
#[test]
fn the_choice_of_forum_blocks_reaches_the_facts_and_the_420_depths() {
    use ColorBitDepth::{Depth8, Depth10, Depth12};

    let mut scdb = hf_sink(350);
    scdb.dc_30bit_420 = true;
    let mut vsdb_block = hf_sink(600);
    vsdb_block.dc_36bit_420 = true;
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.hf_scdb = Some(scdb);
    cea.hf_vsdb = Some(vsdb_block);
    // A mode that takes 4:2:0, without which no depth of it is kept.
    cea.y420_vics = vec![97];
    with_cea(&mut caps, cea);

    let read = |rule| {
        let mut choices = SinkConversion::new();
        choices.forum_blocks = rule;
        let (sink, _) = SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, choices);
        let taken = sink.color_capabilities.ycbcr420;
        let depths: alloc::vec::Vec<_> = [Depth8, Depth10, Depth12]
            .into_iter()
            .filter(|&depth| taken.supports(depth))
            .collect();
        (sink.forum.unwrap().max_tmds_mhz, depths)
    };
    assert_eq!(
        read(ForumBlocks::Merge),
        (Some(600), vec![Depth8, Depth10, Depth12])
    );
    assert_eq!(
        read(ForumBlocks::PreferScdb),
        (Some(350), vec![Depth8, Depth10])
    );
    assert_eq!(
        read(ForumBlocks::PreferVsdb),
        (Some(600), vec![Depth8, Depth12])
    );
    assert_eq!(SinkConversion::new().forum_blocks, ForumBlocks::Merge);
}

/// An HDMI 1.x VSDB in the CEA block is copied to `hdmi_vsdb`.
#[test]
fn cea_hdmi_vsdb_is_propagated() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.hdmi_vsdb = Some(vsdb());
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.hdmi_vsdb);
}

/// A non-empty `y420_vics` list causes YCbCr 4:2:0 at 8 bpc to be added to
/// the color capabilities, even when no HF-SCDB deep-color flags are set.
#[test]
fn y420_vics_adds_baseline_ycbcr420() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = alloc::vec![96]; // 4K@60 VIC
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(
        sink.color_capabilities
            .ycbcr420
            .supports(ColorBitDepth::Depth8),
        "y420_vics must add YCbCr 4:2:0 8 bpc baseline"
    );
}

/// A `y420_capability_map` that names a VIC also triggers the baseline addition.
#[test]
fn y420_capability_map_adds_baseline_ycbcr420() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = alloc::vec![(97, false)];
    cea.y420_capability_map = Some(alloc::vec![0xFF]);
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(
        sink.color_capabilities
            .ycbcr420
            .supports(ColorBitDepth::Depth8),
        "y420_capability_map must add YCbCr 4:2:0 8 bpc baseline"
    );
}

/// Deep color flags with no list and no map that names a mode give no 4:2:0 at all, and say
/// so: offered at display level it would apply to every mode.
#[test]
fn y420_depths_without_a_listed_mode_are_dropped_with_a_warning() {
    use display_types::ColorBitDepths;
    for map in [None, Some(alloc::vec![0x00])] {
        let mut caps = DisplayCapabilities::default();
        let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
        let mut forum = hf_sink(600);
        forum.dc_30bit_420 = true;
        cea.hf_vsdb = Some(forum);
        cea.vics = alloc::vec![(97, false)];
        cea.y420_capability_map = map;
        with_cea(&mut caps, cea);
        let (sink, warnings) =
            SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
        assert_eq!(sink.color_capabilities.ycbcr420, ColorBitDepths::NONE);
        assert_eq!(
            warnings,
            [SinkBuildWarning::Ycbcr420DepthsWithoutModes(
                ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10)
            )]
        );
    }
}

/// A mode that marks itself as taking 4:2:0 is listed enough for the depths to stay.
#[test]
fn a_mode_marked_420_keeps_the_depths() {
    use display_types::ColorBitDepths;
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    let mut forum = hf_sink(600);
    forum.dc_30bit_420 = true;
    cea.hf_vsdb = Some(forum);
    with_cea(&mut caps, cea);
    let mut mode = VideoMode::new(3840, 2160, 60u16, false);
    mode.y420 = true;
    caps.set_modes(alloc::vec![mode]);
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(
        sink.color_capabilities.ycbcr420,
        ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10)
    );
    assert!(warnings.is_empty());
}

/// Entries that are not VICs (reserved bytes, and 129 where a parser gave it no VIC) take
/// their positions in the Capability Map and are otherwise skipped: no VIC list names them,
/// they contradict nothing, and a 4:2:0 list holding only them declares no 4:2:0.
#[test]
fn entries_that_are_not_vics_are_skipped() {
    let not_vics = alloc::vec![0, 128, 129, 254, 255];
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = not_vics.clone();
    with_cea(&mut caps, cea.clone());
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.ycbcr420_only.is_empty());
    assert!(
        !sink
            .color_capabilities
            .ycbcr420
            .supports(ColorBitDepth::Depth8)
    );
    assert!(warnings.is_empty());

    cea.vics = not_vics.iter().map(|&entry| (entry, false)).collect();
    cea.vics.push((97, false));
    cea.y420_capability_map = Some(alloc::vec![0b0010_0001]); // entries 0 and 5
    with_cea(&mut caps, cea);
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.ycbcr420_capable.iter().eq([97]));
    assert!(warnings.is_empty());
}

/// HDR static metadata in the CEA block is propagated to `hdr_static`.
#[test]
fn hdr_static_metadata_is_propagated() {
    use display_types::cea861::{HdrEotf, HdrStaticMetadata};
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.hdr_static_metadata = Some(HdrStaticMetadata::new(
        HdrEotf::empty(),
        0,
        None,
        None,
        None,
    ));
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.hdr_static.is_some());
}

/// The VICs in `y420_vics` are the sink's only-4:2:0 VICs. VIC 97 is 4K@60 Hz.
#[test]
fn y420_vics_are_the_only_420_vics() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = alloc::vec![97]; // 4K@60 Hz
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.ycbcr420_only.iter().eq([97]));
    assert!(sink.ycbcr420_capable.is_empty());
}

/// A set bit N in `y420_capability_map` makes `vics[N]` 4:2:0-capable.
#[test]
fn y420_capability_map_names_the_capable_vics() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    // Put VIC 16 (1080p@60) at index 0 in the SVD list.
    cea.vics = alloc::vec![(16, true)];
    // Bit 0 of byte 0 set → vics[0] = VIC 16 supports 4:2:0 additionally.
    cea.y420_capability_map = Some(alloc::vec![0b0000_0001]);
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.ycbcr420_capable.iter().eq([16]));
    assert!(sink.ycbcr420_only.is_empty());
}

/// A clear bit in `y420_capability_map` must not produce an entry.
#[test]
fn y420_capability_map_clear_bit_excluded() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = alloc::vec![(16, true), (97, false)];
    // Bit 0 clear, bit 1 set → only vics[1] = VIC 97 is 4:2:0 capable.
    cea.y420_capability_map = Some(alloc::vec![0b0000_0010]);
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.ycbcr420_capable.iter().eq([97]));
}

/// Colorimetry data in the CEA block is propagated to `colorimetry`.
#[test]
fn colorimetry_is_propagated() {
    use display_types::cea861::{ColorimetryBlock, ColorimetryFlags};
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.colorimetry = Some(ColorimetryBlock::new(ColorimetryFlags::empty(), 0));
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.colorimetry.is_some());
}

/// `color_capabilities` reflects the VSDB deep-color flags when a VSDB is present.
#[test]
fn vsdb_deep_color_flags_populate_color_capabilities() {
    let mut caps = DisplayCapabilities::default();
    caps.digital_color_encoding = Some(display_types::DigitalColorEncoding::Rgb444);
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.hdmi_vsdb = Some(HdmiVsdb::new(
        0,
        HdmiVsdbFlags::DC_30BIT | HdmiVsdbFlags::DC_36BIT,
        None,
        None,
        None,
        None,
        None,
    ));
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(
        sink.color_capabilities
            .rgb444
            .supports(ColorBitDepth::Depth10)
    );
    assert!(
        sink.color_capabilities
            .rgb444
            .supports(ColorBitDepth::Depth12)
    );
    assert!(
        !sink
            .color_capabilities
            .rgb444
            .supports(ColorBitDepth::Depth16)
    );
}

#[test]
fn audio_comes_from_the_audio_data_blocks_and_basic_audio() {
    use crate::frl::{AudioLoad, AudioPacketType, FrlAudio};
    use display_types::cea861::{
        AudioFormat, AudioFormatInfo, AudioSampleRates as Rates, HdmiAudioBlock,
        ShortAudioDescriptor,
    };
    let sad = |format, channels, rates| {
        ShortAudioDescriptor::new(format, channels, rates, AudioFormatInfo::Raw(0))
    };
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::BASIC_AUDIO);
    cea.audio_descriptors = Vec::from([
        sad(AudioFormat::Lpcm, 8, Rates::HZ_48000 | Rates::HZ_192000),
        sad(AudioFormat::Lpcm, 2, Rates::HZ_48000), // same load as basic audio
        sad(AudioFormat::Dst, 6, Rates::HZ_44100),
        sad(AudioFormat::Ac3, 6, Rates::empty()),
        sad(AudioFormat::MlpTrueHd, 8, Rates::empty()), // HBR whatever the rate
    ]);
    // Multi-stream and 3D audio: no packet model, reported rather than mapped.
    cea.hdmi_audio = Some(HdmiAudioBlock::new(
        2,
        false,
        Vec::from([sad(AudioFormat::Lpcm, 10, Rates::HZ_48000)]),
        None,
    ));
    with_cea(&mut caps, cea);
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    let descriptors = sink.audio.unwrap();
    assert_eq!(descriptors.len(), 5);
    assert_eq!(descriptors[0].max_channels, 8);
    assert!(sink.basic_audio);
    assert_eq!(sink.multi_streams, 2);
    assert_eq!(sink.audio_3d_descriptors, 1);
    assert_eq!(
        warnings,
        [SinkBuildWarning::AudioDescriptorWithoutSampleRate(sad(
            AudioFormat::Ac3,
            6,
            Rates::empty()
        ))]
    );
    // The engine counts them as they are borrowed.
    let audio = FrlAudio::Descriptors {
        descriptors,
        basic_audio: sink.basic_audio,
    };
    assert!(audio.loads().eq([
        AudioLoad::BASIC,
        AudioLoad::new(AudioPacketType::Sample, 192_000, 8),
        AudioLoad::BASIC,
        AudioLoad::new(AudioPacketType::HighBitRate, 192_000, 8),
    ]));
}

#[test]
fn no_cta_block_means_no_audio() {
    let caps = DisplayCapabilities::default();
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(sink.audio, Some(&[][..]));
    assert!(!sink.basic_audio);
    assert_eq!((sink.multi_streams, sink.audio_3d_descriptors), (0, 0));
}

#[test]
fn a_hand_built_sink_has_unknown_audio() {
    assert_eq!(hdmi_sink().audio, None);
}

/// An HDMI Audio Data Block with one stream declares no multi-stream audio.
#[test]
fn one_stream_is_not_multi_stream_audio() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.hdmi_audio = Some(display_types::cea861::HdmiAudioBlock::new(
        1,
        false,
        alloc::vec![],
        None,
    ));
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(sink.multi_streams, 0);
}

#[cfg(feature = "serde")]
#[test]
fn sink_without_audio_fields_deserializes_as_unknown_audio() {
    let owned = OwnedSinkCapabilities::from(hdmi_sink());
    let mut json = serde_json::to_value(owned).unwrap();
    let fields = json.as_object_mut().unwrap();
    fields.remove("audio");
    let sink: OwnedSinkCapabilities = serde_json::from_value(json).unwrap();
    assert_eq!(sink.audio, None);
}

/// Each VIC in both the Y420 VDB and the SVDs is reported once, and stays 4:2:0-only.
#[test]
fn a_vic_both_only_420_and_unrestricted_is_reported() {
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = alloc::vec![(16, false), (97, false), (102, false)];
    // 97 twice over, 102 once; 96 has no SVD.
    cea.y420_vics = alloc::vec![97, 97, 96, 102];
    with_cea(&mut caps, cea);
    let (sink, warnings) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert_eq!(
        warnings,
        [97, 102].map(|vic| SinkBuildWarning::ContradictoryYcbcr420(Vic::new(vic)))
    );
    assert!(sink.ycbcr420_only.contains(97));
    assert!(sink.ycbcr420_only.contains(102));
}

#[test]
fn the_cta_flags_declare_ycbcr_444_and_422() {
    let mut caps = DisplayCapabilities::default();
    with_cea(
        &mut caps,
        Cea861Capabilities::new(Cea861Flags::YCBCR_444 | Cea861Flags::YCBCR_422),
    );

    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());

    let eight = display_types::ColorBitDepths::BPC_8;
    assert_eq!(sink.color_capabilities.ycbcr444, eight);
    assert_eq!(sink.color_capabilities.ycbcr422, eight);
}

/// The YCbCr flags of an extension older than revision 2 are read only on request; an unknown
/// revision's are read as they stand.
#[test]
fn the_ycbcr_flags_are_read_from_revision_2() {
    use crate::{SinkConversion, YcbcrFlagsRevision};

    let read = |revision: Option<u8>, rule: YcbcrFlagsRevision| {
        let mut caps = DisplayCapabilities::default();
        let mut cea = Cea861Capabilities::new(Cea861Flags::YCBCR_444 | Cea861Flags::YCBCR_422);
        cea.revision = revision;
        with_cea(&mut caps, cea);
        let mut choices = SinkConversion::new();
        choices.ycbcr_flags = rule;
        let (sink, _) = SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, choices);
        let colors = sink.color_capabilities;
        (!colors.ycbcr444.is_empty(), !colors.ycbcr422.is_empty())
    };
    let from_2 = YcbcrFlagsRevision::FromRevision2;
    let any = YcbcrFlagsRevision::AnyRevision;

    assert_eq!(read(Some(1), from_2), (false, false));
    assert_eq!(read(Some(2), from_2), (true, true));
    assert_eq!(read(Some(3), from_2), (true, true));
    assert_eq!(read(None, from_2), (true, true));
    assert_eq!(read(Some(1), any), (true, true));

    // The plain conversion takes the default.
    let mut caps = DisplayCapabilities::default();
    let mut cea = Cea861Capabilities::new(Cea861Flags::YCBCR_444);
    cea.revision = Some(1);
    with_cea(&mut caps, cea);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(sink.color_capabilities.ycbcr444.is_empty());
}

/// A DisplayID 2.x block's depth is read only on request, for the RGB depths and the base
/// depth. The depth a parser mirrors into `color_bit_depth` is not: it may be a 1.x block's.
#[test]
fn the_colour_depth_is_the_base_blocks_unless_displayid_is_chosen() {
    use crate::{ColorDepthSource, SinkConversion};
    use display_types::DisplayIdCapabilities;
    use display_types::displayid::DisplayParamsV2;

    // A base block stating 10 bits, another block's 12 mirrored beside it, and the 2.x block.
    let read = |choices, params: Option<Option<u8>>| {
        let mut caps = DisplayCapabilities::default();
        caps.base_color_bit_depth = Some(ColorBitDepth::Depth10);
        caps.color_bit_depth = Some(ColorBitDepth::Depth12);
        if let Some(bits) = params {
            let mut block = DisplayParamsV2::default();
            block.color_bit_depth = bits;
            let mut did = DisplayIdCapabilities::new(0x20, 0);
            did.display_params_v2 = Some(block);
            caps.set_extension_data(0x70, did);
        }
        let (sink, _) = SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, choices);
        let rgb = sink.color_capabilities.rgb444;
        let deepest = [
            ColorBitDepth::Depth16,
            ColorBitDepth::Depth12,
            ColorBitDepth::Depth10,
            ColorBitDepth::Depth8,
        ]
        .into_iter()
        .find(|&depth| rgb.supports(depth));
        (sink.base_depth, deepest.unwrap())
    };
    let base = SinkConversion::new();
    let mut displayid = SinkConversion::new();
    displayid.color_depth = ColorDepthSource::DisplayId;
    assert_eq!(base, SinkConversion::default());

    let ten = (Some(ColorBitDepth::Depth10), ColorBitDepth::Depth10);
    assert_eq!(read(base, Some(Some(8))), ten);
    assert_eq!(read(displayid, None), ten);
    assert_eq!(
        read(displayid, Some(Some(8))),
        (Some(ColorBitDepth::Depth8), ColorBitDepth::Depth8)
    );
    assert_eq!(
        read(displayid, Some(Some(16))),
        (Some(ColorBitDepth::Depth16), ColorBitDepth::Depth16)
    );
    assert_eq!(read(displayid, Some(None)), (None, ColorBitDepth::Depth8));
}

/// The deepest of `depths`, in bits; 0 for none.
fn deepest(depths: display_types::ColorBitDepths) -> u8 {
    [
        ColorBitDepth::Depth16,
        ColorBitDepth::Depth14,
        ColorBitDepth::Depth12,
        ColorBitDepth::Depth10,
        ColorBitDepth::Depth8,
    ]
    .into_iter()
    .find(|&depth| depths.supports(depth))
    .map_or(0, |depth| depth.bits_per_primary())
}

/// A sink of EDID 1.`revision` whose base block states `base`, which declares 4:4:4, and
/// whose blocks declare `flags` and 10 and 12 bits of 4:2:0.
fn deep_sink(
    revision: Option<u8>,
    base: Option<ColorBitDepth>,
    flags: HdmiVsdbFlags,
) -> DisplayCapabilities {
    let mut caps = DisplayCapabilities::default();
    caps.edid_version = revision.map(|revision| display_types::EdidVersion {
        version: 1,
        revision,
    });
    caps.base_color_bit_depth = base;
    let mut cea = Cea861Capabilities::new(Cea861Flags::YCBCR_444);
    cea.hdmi_vsdb = Some(HdmiVsdb::new(0, flags, None, None, None, None, None));
    let mut forum = hf_sink(600);
    forum.dc_30bit_420 = true;
    forum.dc_36bit_420 = true;
    cea.hf_scdb = Some(forum);
    // A 4:2:0 mode, so that the 4:2:0 depths are kept.
    cea.y420_vics = vec![97];
    with_cea(&mut caps, cea);
    caps
}

/// The deepest RGB, 4:4:4 and 4:2:0 of the sink of `caps` read with `choices`.
fn deep_of(caps: &DisplayCapabilities, choices: SinkConversion) -> (u8, u8, u8) {
    let (sink, _) = SinkCapabilities::from_display(caps, SinkInterface::Hdmi, choices);
    let colors = sink.color_capabilities;
    (
        deepest(colors.rgb444),
        deepest(colors.ycbcr444),
        deepest(colors.ycbcr420),
    )
}

#[test]
fn the_base_depth_bounds_deep_colour_only_where_chosen() {
    use ColorBitDepth::{Depth6, Depth8, Depth10, Depth16};
    let all = HdmiVsdbFlags::DC_30BIT | HdmiVsdbFlags::DC_36BIT | HdmiVsdbFlags::DC_Y444;
    let flags_alone = SinkConversion::new();
    let mut bound = SinkConversion::new();
    bound.deep_color_bound = DeepColorBound::BaseDepth;
    assert_eq!(flags_alone.deep_color_bound, DeepColorBound::FlagsAlone);

    for (revision, base, expected) in [
        (Some(4), Some(Depth10), (10, 10, 10)),
        (Some(4), Some(Depth16), (12, 12, 12)),
        (Some(4), Some(Depth8), (8, 8, 8)),
        // Below 8 and unstated: 8 bits.
        (Some(4), Some(Depth6), (8, 8, 8)),
        (Some(4), None, (8, 8, 8)),
        // No bound before EDID 1.4, or with the version unknown.
        (Some(3), Some(Depth8), (12, 12, 12)),
        (None, Some(Depth8), (12, 12, 12)),
    ] {
        let caps = deep_sink(revision, base, all);
        assert_eq!(
            deep_of(&caps, flags_alone),
            (12, 12, 12),
            "{revision:?} {base:?}"
        );
        assert_eq!(deep_of(&caps, bound), expected, "{revision:?} {base:?}");
    }

    // The bound is the depth the chosen block gives.
    let mut displayid = bound;
    displayid.color_depth = ColorDepthSource::DisplayId;
    let mut caps = deep_sink(Some(4), Some(Depth8), all);
    let mut params = display_types::displayid::DisplayParamsV2::default();
    params.color_bit_depth = Some(10);
    let mut did = display_types::DisplayIdCapabilities::new(0x20, 0);
    did.display_params_v2 = Some(params);
    caps.set_extension_data(0x70, did);
    assert_eq!(deep_of(&caps, bound), (8, 8, 8));
    assert_eq!(deep_of(&caps, displayid), (10, 10, 10));
}

#[test]
fn ycbcr444_goes_as_deep_as_rgb_without_its_flag_only_where_chosen() {
    use ColorBitDepth::{Depth8, Depth10};
    let rgb_flags = HdmiVsdbFlags::DC_30BIT | HdmiVsdbFlags::DC_36BIT;
    let flag = SinkConversion::new();
    let mut as_rgb = SinkConversion::new();
    as_rgb.ycbcr444_deep_color = Ycbcr444DeepColor::AsRgb;
    let mut bound = SinkConversion::new();
    bound.deep_color_bound = DeepColorBound::BaseDepth;
    let mut both = as_rgb;
    both.deep_color_bound = DeepColorBound::BaseDepth;
    assert_eq!(flag.ycbcr444_deep_color, Ycbcr444DeepColor::Y444Flag);

    let without = deep_sink(Some(4), Some(Depth10), rgb_flags);
    assert_eq!(deep_of(&without, flag), (12, 8, 12));
    assert_eq!(deep_of(&without, as_rgb), (12, 12, 12));
    assert_eq!(deep_of(&without, bound), (10, 8, 10));
    assert_eq!(deep_of(&without, both), (10, 10, 10));

    let with = deep_sink(Some(4), Some(Depth10), rgb_flags | HdmiVsdbFlags::DC_Y444);
    assert_eq!(deep_of(&with, flag), (12, 12, 12));
    assert_eq!(deep_of(&with, as_rgb), (12, 12, 12));

    // A sink that does not declare 4:4:4 gets none.
    let mut undeclared = without.clone();
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.hdmi_vsdb = Some(HdmiVsdb::new(0, rgb_flags, None, None, None, None, None));
    with_cea(&mut undeclared, cea);
    assert_eq!(deep_of(&undeclared, as_rgb).1, 0);

    // Without an HDMI VSDB there are no flags: 4:4:4 stays at 8 bits, whatever RGB takes
    // from the base block.
    let mut no_vsdb = without;
    with_cea(
        &mut no_vsdb,
        Cea861Capabilities::new(Cea861Flags::YCBCR_444),
    );
    assert_eq!(
        deep_of(&no_vsdb, as_rgb),
        (10, Depth8.bits_per_primary(), 0)
    );
}

/// The depth of YCbCr 4:2:2 on EDID 1.4 is the base block's under every choice.
#[test]
fn the_deep_colour_choices_leave_422_alone() {
    let mut caps = deep_sink(
        Some(4),
        Some(ColorBitDepth::Depth10),
        HdmiVsdbFlags::empty(),
    );
    let mut cea = Cea861Capabilities::new(Cea861Flags::YCBCR_422);
    cea.hdmi_vsdb = Some(vsdb());
    with_cea(&mut caps, cea);
    // Stated by EDID 1.4 base blocks alone, by which the 4:2:2 depths are derived.
    caps.digital_color_encoding = Some(display_types::DigitalColorEncoding::Rgb444);
    for bound in [DeepColorBound::FlagsAlone, DeepColorBound::BaseDepth] {
        for deep in [Ycbcr444DeepColor::Y444Flag, Ycbcr444DeepColor::AsRgb] {
            let mut choices = SinkConversion::new();
            choices.deep_color_bound = bound;
            choices.ycbcr444_deep_color = deep;
            let (sink, _) = SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, choices);
            assert_eq!(deepest(sink.color_capabilities.ycbcr422), 10);
        }
    }
}

#[test]
fn the_edid_version_and_base_depth_are_copied() {
    let version = display_types::EdidVersion {
        version: 1,
        revision: 4,
    };
    let mut caps = DisplayCapabilities::default();
    caps.edid_version = Some(version);
    // A DisplayID block's depth beside the base block's.
    caps.color_bit_depth = Some(ColorBitDepth::Depth12);
    caps.base_color_bit_depth = Some(ColorBitDepth::Depth10);

    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());

    assert_eq!(sink.edid_version, Some(version));
    assert_eq!(sink.base_depth, Some(ColorBitDepth::Depth10));
    // The RGB depths stop at the base block's too.
    let rgb = sink.color_capabilities.rgb444;
    assert!(rgb.supports(ColorBitDepth::Depth10));
    assert!(!rgb.supports(ColorBitDepth::Depth12));
}

/// The interface is the caller's, whatever the EDID holds.
#[test]
fn the_interface_is_the_callers() {
    for interface in [SinkInterface::Dvi, SinkInterface::Hdmi] {
        for vsdb_too in [false, true] {
            let mut caps = DisplayCapabilities::default();
            let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
            cea.hdmi_vsdb = vsdb_too.then(vsdb);
            with_cea(&mut caps, cea);
            let (sink, _) = SinkCapabilities::from_display(&caps, interface, SinkConversion::new());
            assert_eq!(sink.interface, interface);
        }
    }
}

/// Every setter sets its own field, and [`SinkCapabilities::new`] nothing but its two.
#[test]
fn a_sink_is_built_by_hand() {
    let owned = full_owned_sink();
    let full = owned.as_sink();
    let bare = SinkCapabilities::new(SinkInterface::Dvi, full.modes);
    assert_eq!(bare.interface, SinkInterface::Dvi);
    assert_eq!(bare.modes, full.modes);
    assert_eq!(bare.color_capabilities, ColorCapabilities::default());
    assert_eq!(bare.preference, SinkPreference::new());
    assert!(bare.ycbcr420_only.is_empty() && bare.ycbcr420_capable.is_empty());
    assert_eq!(bare.hdr_static, None);
    assert_eq!(bare.audio, None);
    assert!(!bare.basic_audio);
    assert_eq!((bare.multi_streams, bare.audio_3d_descriptors), (0, 0));

    let built = SinkCapabilities::new(full.interface, full.modes)
        .with_max_pixel_clock_mhz(full.max_pixel_clock_mhz)
        .with_min_v_rate(full.min_v_rate)
        .with_max_v_rate(full.max_v_rate)
        .with_ycbcr420_only(full.ycbcr420_only)
        .with_ycbcr420_capable(full.ycbcr420_capable)
        .with_color_capabilities(full.color_capabilities)
        .with_edid_version(full.edid_version)
        .with_base_depth(full.base_depth)
        .with_base_encoding(full.base_encoding)
        .with_hdmi_vsdb(full.hdmi_vsdb)
        .with_vsdb_max_tmds_mhz(full.vsdb_max_tmds_mhz)
        .with_forum(full.forum)
        .with_hdr_static(full.hdr_static)
        .with_colorimetry(full.colorimetry)
        .with_audio(full.audio)
        .with_basic_audio(full.basic_audio)
        .with_multi_streams(full.multi_streams)
        .with_audio_3d_descriptors(full.audio_3d_descriptors)
        .with_preference(full.preference);
    assert_eq!(built, full);
}

/// A sink is a value: built at compile time, and copied.
#[test]
fn a_sink_is_a_constant_and_a_copy() {
    const SINK: SinkCapabilities<'static> =
        SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&[]));
    let (first, second) = (SINK, SINK);
    assert_eq!(first, second);
    assert_eq!(first.color_capabilities, ColorCapabilities::default());
    let forum = ForumFacts::default();
    let copies: [ForumFacts; 2] = [forum; 2];
    assert_eq!(copies[0], forum);
}

#[cfg(feature = "serde")]
#[test]
fn the_conversions_choices_serialize_and_an_absent_one_is_its_default() {
    let choices = SinkConversion {
        ycbcr_flags: YcbcrFlagsRevision::AnyRevision,
        color_depth: ColorDepthSource::DisplayId,
        forum_blocks: ForumBlocks::PreferVsdb,
        deep_color_bound: DeepColorBound::BaseDepth,
        ycbcr444_deep_color: Ycbcr444DeepColor::AsRgb,
    };
    let written = serde_json::json!({
        "ycbcr_flags": "AnyRevision",
        "color_depth": "DisplayId",
        "forum_blocks": "PreferVsdb",
        "deep_color_bound": "BaseDepth",
        "ycbcr444_deep_color": "AsRgb",
    });
    assert_eq!(serde_json::to_value(choices).unwrap(), written);
    assert_eq!(
        serde_json::from_value::<SinkConversion>(written).unwrap(),
        choices
    );

    let read = |json| serde_json::from_str::<SinkConversion>(json).unwrap();
    assert_eq!(read("{}"), SinkConversion::new());
    assert_eq!(
        read(r#"{"ycbcr_flags":"AnyRevision"}"#),
        SinkConversion {
            color_depth: ColorDepthSource::BaseBlock,
            forum_blocks: ForumBlocks::Merge,
            deep_color_bound: DeepColorBound::FlagsAlone,
            ycbcr444_deep_color: Ycbcr444DeepColor::Y444Flag,
            ..choices
        }
    );
    assert_eq!(
        read(r#"{"color_depth":"DisplayId"}"#),
        SinkConversion {
            ycbcr_flags: YcbcrFlagsRevision::FromRevision2,
            forum_blocks: ForumBlocks::Merge,
            deep_color_bound: DeepColorBound::FlagsAlone,
            ycbcr444_deep_color: Ycbcr444DeepColor::Y444Flag,
            ..choices
        }
    );
}

#[test]
fn sink_modes_are_the_filled_slots_in_order() {
    let first = VideoMode::new(1920, 1080, 60u16, false);
    let second = VideoMode::new(1280, 720, 60u16, false);
    let slots = [None, Some(first.clone()), None, Some(second.clone()), None];
    let listed = [first.clone(), second.clone()];
    let slotted = SinkModes::from(&slots[..]);
    assert!(slotted.iter().eq([&first, &second]));
    assert!(slotted.iter().clone().eq([&first, &second]));
    assert_eq!(slotted.len(), 2);
    assert!(!slotted.is_empty());
    assert_eq!(slotted, SinkModes::from(&listed[..]));
    assert_ne!(slotted, SinkModes::listed(&listed[..1]));
    assert_ne!(SinkModes::listed(&listed[..1]), slotted);

    let empty = [None, None];
    assert_eq!(SinkModes::slots(&empty).len(), 0);
    assert!(SinkModes::slots(&empty).is_empty());
    assert_eq!(SinkModes::default(), SinkModes::slots(&empty));
    assert_eq!(alloc::format!("{:?}", SinkModes::default()), "[]");
    assert!(alloc::format!("{slotted:?}").starts_with("[VideoMode"));
}

/// An owned sink with no field left at its default.
// Non-exhaustive types are filled field by field, as outside the crate.
#[allow(clippy::field_reassign_with_default)]
fn full_owned_sink() -> OwnedSinkCapabilities {
    use display_types::cea861::{ColorimetryBlock, ColorimetryFlags, HdrEotf, HdrStaticMetadata};
    use display_types::{DisplayIdContainer, DisplayIdTiming, EdidVersion, ModeSource};

    let mut preference = OwnedSinkPreference::default();
    preference.preferred = Some(VideoMode::new(1920, 1080, 60u16, false));
    preference.displayid_preferred.push(ModeSource::DisplayId {
        block: 1,
        container: DisplayIdContainer::Section,
        timing: DisplayIdTiming::TypeI,
        index: 0,
        code: None,
    });
    preference.native = Some((3840, 2160));
    let mut color = ColorCapabilities::default();
    color.rgb444 = display_types::ColorBitDepths::BPC_8;

    let mut sink = OwnedSinkCapabilities::from(hdmi_sink());
    sink.modes = vec![VideoMode::new(3840, 2160, 60u16, false)];
    sink.max_pixel_clock_mhz = Some(600);
    sink.min_v_rate = Some(24);
    sink.max_v_rate = Some(120);
    sink.ycbcr420_only = [96].into_iter().collect();
    sink.ycbcr420_capable = [97].into_iter().collect();
    sink.color_capabilities = color;
    sink.edid_version = Some(EdidVersion {
        version: 1,
        revision: 4,
    });
    sink.base_depth = Some(ColorBitDepth::Depth10);
    sink.base_encoding = Some(display_types::DigitalColorEncoding::Rgb444YCbCr422);
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = Some(300);
    sink.forum = crate::types::forum::hf_vsdb_facts(hf_sink(600));
    sink.hdr_static = Some(HdrStaticMetadata::new(
        HdrEotf::empty(),
        1,
        None,
        None,
        None,
    ));
    sink.colorimetry = Some(ColorimetryBlock::new(ColorimetryFlags::empty(), 1));
    sink.audio = Some(vec![display_types::cea861::ShortAudioDescriptor::new(
        display_types::cea861::AudioFormat::Lpcm,
        2,
        display_types::cea861::AudioSampleRates::HZ_48000,
        display_types::cea861::AudioFormatInfo::Raw(0),
    )]);
    sink.basic_audio = true;
    sink.multi_streams = 2;
    sink.audio_3d_descriptors = 1;
    sink.preference = preference;
    sink
}

#[test]
fn an_owned_sink_lends_every_field_and_takes_it_back() {
    let owned = full_owned_sink();
    let sink = owned.as_sink();
    assert!(sink.modes.iter().eq(&owned.modes));
    assert_eq!(
        sink.preference.preferred,
        owned.preference.preferred.as_ref()
    );
    assert_eq!(sink.hdr_static, owned.hdr_static.as_ref());
    assert_eq!(OwnedSinkCapabilities::from(sink), owned);
}

#[cfg(feature = "serde")]
#[test]
fn an_owned_sink_round_trips_through_serde() {
    let owned = full_owned_sink();
    let json = serde_json::to_string(&owned).unwrap();
    assert_eq!(
        serde_json::from_str::<OwnedSinkCapabilities>(&json).unwrap(),
        owned
    );
}

/// The interface has no default.
#[cfg(feature = "serde")]
#[test]
fn an_owned_sink_without_an_interface_is_refused() {
    let owned = OwnedSinkCapabilities::from(hdmi_sink());
    let mut json = serde_json::to_value(&owned).unwrap();
    let fields = json.as_object_mut().unwrap();
    assert_eq!(fields.remove("interface"), Some("Hdmi".into()));
    let error = serde_json::from_value::<OwnedSinkCapabilities>(json).unwrap_err();
    let error = alloc::format!("{error}");
    assert!(error.contains("interface"), "{error}");
    // Every other field can be left out.
    let bare: OwnedSinkCapabilities = serde_json::from_str(r#"{"interface":"Hdmi"}"#).unwrap();
    assert_eq!(bare, owned);
}

/// The base block's encodings are kept apart from the ones the CTA extension adds.
#[test]
fn the_base_blocks_encodings_are_kept() {
    let mut caps = DisplayCapabilities::default();
    let read = |caps: &DisplayCapabilities| {
        let (sink, _) =
            SinkCapabilities::from_display(caps, SinkInterface::Hdmi, SinkConversion::new());
        (
            sink.base_encoding,
            sink.color_capabilities.ycbcr422.is_empty(),
        )
    };
    caps.digital_color_encoding = Some(display_types::DigitalColorEncoding::Rgb444);
    with_cea(&mut caps, Cea861Capabilities::new(Cea861Flags::YCBCR_422));
    assert_eq!(
        read(&caps),
        (Some(display_types::DigitalColorEncoding::Rgb444), false)
    );
    caps.digital_color_encoding = None;
    assert_eq!(read(&caps), (None, false));
}

/// The two selectable flags of the Video Capability Data Block, each by itself.
#[test]
fn the_selectable_ranges_come_from_the_video_capability_block() {
    use display_types::cea861::{VideoCapability, VideoCapabilityFlags};
    let both = VideoCapabilityFlags::QS.union(VideoCapabilityFlags::QY);
    for (flags, rgb, ycc) in [
        (None, false, false),
        (Some(VideoCapabilityFlags::empty()), false, false),
        (Some(VideoCapabilityFlags::QS), true, false),
        (Some(VideoCapabilityFlags::QY), false, true),
        (Some(both), true, true),
    ] {
        let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
        cea.video_capability = flags.map(|flags| VideoCapability::new(flags, 0, 0, 0));
        let mut caps = DisplayCapabilities::default();
        with_cea(&mut caps, cea);
        let (sink, _) =
            SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
        assert_eq!(sink.rgb_range_selectable, rgb, "{flags:?}");
        assert_eq!(sink.ycc_range_selectable, ycc, "{flags:?}");
        let owned = OwnedSinkCapabilities::from(sink);
        assert_eq!(owned.rgb_range_selectable, rgb);
        assert_eq!(owned.ycc_range_selectable, ycc);
        assert_eq!(owned.as_sink(), sink);
    }
}

#[test]
fn each_selectable_range_has_its_setter() {
    let new = hdmi_sink();
    assert!(!new.rgb_range_selectable && !new.ycc_range_selectable);
    let rgb = new.with_rgb_range_selectable(true);
    assert!(rgb.rgb_range_selectable && !rgb.ycc_range_selectable);
    let ycc = new.with_ycc_range_selectable(true);
    assert!(!ycc.rgb_range_selectable && ycc.ycc_range_selectable);
}

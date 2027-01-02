use super::*;
use crate::types::forum::hf_vsdb_facts;
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, SinkCapabilities, SourceCapabilities};
use crate::types::{Limit, Support};
use display_types::cea861::{HdmiDscMaxSlices, HdmiForumDsc, HdmiForumSinkCap};
use display_types::{ColorBitDepths, VideoMode};

fn mode(refresh_rate: u16) -> VideoMode {
    VideoMode::new(1920, 1080, refresh_rate, false)
}

/// Minimal `HdmiForumSinkCap` with just an FRL ceiling set.
fn hf_sink(max_frl_rate: HdmiForumFrl) -> HdmiForumSinkCap {
    HdmiForumSinkCap::new(
        1,
        0,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        max_frl_rate,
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

/// `HdmiForumSinkCap` with an FRL ceiling and DSC 1.2 support.
fn hf_sink_dsc(max_frl_rate: HdmiForumFrl) -> HdmiForumSinkCap {
    let dsc = HdmiForumDsc::new(
        true,
        false,
        false,
        false,
        false,
        false, // bpc16
        false,
        false,
        HdmiForumFrl::NotSupported,
        HdmiDscMaxSlices::Slices4,
        0,
    );
    HdmiForumSinkCap::new(
        1,
        0,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        max_frl_rate,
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
        Some(dsc),
    )
}

fn rgb8_sink() -> SinkCapabilities<'static> {
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    }
}

fn frl6_sink() -> SinkCapabilities<'static> {
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    SinkCapabilities {
        color_capabilities: caps,
        forum: hf_vsdb_facts(hf_sink(HdmiForumFrl::Rate6Gbps4Lanes)),
        ..hdmi_sink()
    }
}

fn frl6_source() -> SourceCapabilities {
    SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate6Gbps4Lanes),
        ..tmds_only_source()
    }
}

fn dsc_sink() -> SinkCapabilities<'static> {
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    SinkCapabilities {
        color_capabilities: caps,
        forum: hf_vsdb_facts(hf_sink_dsc(HdmiForumFrl::Rate6Gbps4Lanes)),
        ..hdmi_sink()
    }
}

fn dsc_source() -> SourceCapabilities {
    use crate::types::source::DscCapabilities;
    SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate6Gbps4Lanes),
        dsc: Support::Yes(DscCapabilities {
            dsc_1p2: true,
            max_slices: 4,
            max_bpp_x16: 128,
        }),
        ..tmds_only_source()
    }
}

/// The FRL rate of `candidate`, [`HdmiForumFrl::NotSupported`] on TMDS.
fn frl_rate(candidate: &CandidateConfig<'_>) -> HdmiForumFrl {
    candidate.link.into()
}

fn compressed(candidate: &CandidateConfig<'_>) -> bool {
    matches!(candidate.link, LinkMode::Frl { dsc: Some(_), .. })
}

/// The candidates of a `DefaultEnumerator`, from the slots it groups into.
fn grouped<'a, M: ModeMatch + Sync, O: ModeOrder + Sync>(
    enumerator: &'a DefaultEnumerator<M, O>,
    inputs: Inputs<'a>,
    slots: &'a mut [ModeSlot],
) -> alloc::vec::Vec<CandidateConfig<'a>> {
    enumerator
        .group(inputs.sink.modes, slots)
        .expect("a slot for each mode");
    enumerator.enumerate(inputs, slots).collect()
}

fn collect_from<'a>(
    modes: &'a [VideoMode],
    sink: &'a SinkCapabilities,
    source: &'a SourceCapabilities,
    cable: &'a CableCapabilities,
) -> alloc::vec::Vec<CandidateConfig<'a>> {
    build_iter(Modes::Slice(modes), Inputs::new(sink, source, cable)).collect()
}

#[test]
fn empty_mode_list_yields_nothing() {
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    assert!(collect_from(&[], &sink, &source, &cable).is_empty());
}

#[test]
fn no_usable_encoding_yields_nothing() {
    let modes = [mode(60)];
    let sink = hdmi_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    assert!(collect_from(&modes, &sink, &source, &cable).is_empty());
}

#[test]
fn tmds_only_single_mode_rgb8() {
    let modes = [mode(60)];
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    // 1 mode × 1 encoding × 1 depth × 1 FRL (NotSupported) × 1 DSC (false)
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].color_encoding, ColorFormat::Rgb444);
    assert_eq!(candidates[0].bit_depth, ColorBitDepth::Depth8);
    assert_eq!(frl_rate(&candidates[0]), HdmiForumFrl::NotSupported);
    assert!(!compressed(&candidates[0]));
}

#[test]
fn frl_rates_highest_first() {
    // RGB 8bpc, FRL ceiling = Rate6Gbps4Lanes → 4 tiers (6g4l, 6g3l, 3g3l, NotSupported).
    let modes = [mode(60)];
    let sink = frl6_sink();
    let source = frl6_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let frl_rates: alloc::vec::Vec<_> = candidates.iter().map(frl_rate).collect();
    for i in 1..frl_rates.len() {
        assert!(
            frl_rates[i - 1] >= frl_rates[i],
            "expected descending FRL order at position {i}: {:?} < {:?}",
            frl_rates[i - 1],
            frl_rates[i],
        );
    }
}

#[test]
fn dsc_false_before_true() {
    let modes = [mode(60)];
    let sink = dsc_sink();
    let source = dsc_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    assert!(
        !compressed(&candidates[0]),
        "first candidate should have dsc=false"
    );
    assert!(
        compressed(&candidates[1]),
        "second candidate should have dsc=true"
    );
}

#[test]
fn dsc_absent_when_source_lacks_it() {
    let modes = [mode(60)];
    let sink = dsc_sink();
    let source = frl6_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    assert!(candidates.iter().all(|c| !compressed(c)));
}

#[test]
fn dsc_absent_when_sink_lacks_it() {
    let modes = [mode(60)];
    let sink = frl6_sink();
    let source = dsc_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    assert!(candidates.iter().all(|c| !compressed(c)));
}

#[test]
fn candidate_count_matches_product() {
    // RGB only, 8+10 bpc, FRL ceiling = Rate6Gbps4Lanes (4 tiers), no DSC.
    // Expected: 2 modes × 1 encoding × 2 depths × 4 FRL rates × 1 DSC = 16.
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    let sink = SinkCapabilities {
        color_capabilities: caps,
        forum: hf_vsdb_facts(hf_sink(HdmiForumFrl::Rate6Gbps4Lanes)),
        ..hdmi_sink()
    };
    let modes = [mode(60), mode(30)];
    let source = frl6_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    assert_eq!(candidates.len(), 16);
}

// --- Encoding order ---

#[test]
fn encoding_order_is_rgb_ycbcr444_ycbcr422_ycbcr420() {
    // When all four encodings are supported the candidates must appear in the
    // canonical order: Rgb444, YCbCr444, YCbCr422, YCbCr420 (encoding is the
    // second-slowest dimension, changing once per full depth×frl×dsc block).
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    caps.ycbcr444 = ColorBitDepths::BPC_8;
    caps.ycbcr422 = ColorBitDepths::BPC_8;
    caps.ycbcr420 = ColorBitDepths::BPC_8;
    let sink = SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    };
    let modes = [mode(60)];
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let candidates = collect_from(&modes, &sink, &source, &cable);

    // Extract the encoding at each transition (first occurrence of each value).
    let mut seen_order = alloc::vec::Vec::new();
    for c in &candidates {
        if seen_order.last() != Some(&c.color_encoding) {
            seen_order.push(c.color_encoding);
        }
    }

    assert_eq!(
        seen_order,
        alloc::vec![
            ColorFormat::Rgb444,
            ColorFormat::YCbCr444,
            ColorFormat::YCbCr422,
            ColorFormat::YCbCr420,
        ]
    );
}

// --- build_iter pre-filtering ---

#[test]
fn no_hf_scdb_yields_only_tmds() {
    // A sink with no Forum block has no FRL support; only NotSupported should appear.
    let modes = [mode(60)];
    let sink = rgb8_sink(); // no Forum block
    let source = frl6_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    assert!(
        candidates.iter().all(|c| c.link == LinkMode::Tmds),
        "expected only TMDS candidates when sink has no HF-SCDB"
    );
}

#[test]
fn source_is_binding_frl_ceiling() {
    let modes = [mode(60)];
    let sink = SinkCapabilities {
        forum: hf_vsdb_facts(hf_sink_dsc(HdmiForumFrl::Rate12Gbps4Lanes)),
        ..rgb8_sink()
    };
    let source = dsc_source();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let max_frl = candidates.iter().map(frl_rate).max().unwrap();
    assert_eq!(max_frl, HdmiForumFrl::Rate6Gbps4Lanes);
}

#[test]
fn cable_is_binding_frl_ceiling() {
    // Source and sink both support Rate6Gbps4Lanes, but cable only Rate3Gbps3Lanes.
    let modes = [mode(60)];
    let sink = frl6_sink();
    let source = frl6_source();
    let cable = CableCapabilities {
        max_frl_rate: HdmiForumFrl::Rate3Gbps3Lanes,
        ..CableCapabilities::unconstrained()
    };
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let max_frl = candidates.iter().map(frl_rate).max().unwrap();
    assert_eq!(max_frl, HdmiForumFrl::Rate3Gbps3Lanes);
}

#[test]
fn all_seven_frl_tiers_when_ceiling_is_max() {
    // When effective ceiling is Rate12Gbps4Lanes, all 7 tiers should be emitted.
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    let sink = SinkCapabilities {
        color_capabilities: caps,
        forum: hf_vsdb_facts(hf_sink(HdmiForumFrl::Rate12Gbps4Lanes)),
        ..hdmi_sink()
    };
    let source = SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate12Gbps4Lanes),
        ..tmds_only_source()
    };
    let modes = [mode(60)];
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let mut frl_rates: alloc::vec::Vec<_> = candidates.iter().map(frl_rate).collect();
    frl_rates.dedup();
    assert_eq!(frl_rates.len(), 7);
}

/// The links in order: each rate from high to low, uncompressed and then compressed, and
/// TMDS once, last.
#[test]
fn each_rate_is_followed_by_itself_compressed_and_tmds_comes_last() {
    use crate::types::source::DscCapabilities;
    use display_types::{DscConfig, FrlRate};

    let sink = SinkCapabilities {
        forum: hf_vsdb_facts(hf_sink_dsc(HdmiForumFrl::Rate12Gbps4Lanes)),
        ..rgb8_sink()
    };
    let source = SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate12Gbps4Lanes),
        dsc: Support::Yes(DscCapabilities {
            dsc_1p2: true,
            max_slices: 4,
            max_bpp_x16: 128,
        }),
        ..tmds_only_source()
    };
    let modes = [mode(60)];
    let cable = CableCapabilities::unconstrained();
    let links: alloc::vec::Vec<LinkMode> = collect_from(&modes, &sink, &source, &cable)
        .iter()
        .map(|c| c.link)
        .collect();

    let mut expected = alloc::vec::Vec::new();
    for rate in [
        FrlRate::Rate12Gbps4Lanes,
        FrlRate::Rate10Gbps4Lanes,
        FrlRate::Rate8Gbps4Lanes,
        FrlRate::Rate6Gbps4Lanes,
        FrlRate::Rate6Gbps3Lanes,
        FrlRate::Rate3Gbps3Lanes,
    ] {
        expected.push(LinkMode::Frl { rate, dsc: None });
        expected.push(LinkMode::Frl {
            rate,
            dsc: Some(DscConfig::new()),
        });
    }
    expected.push(LinkMode::Tmds);
    assert_eq!(links, expected);
}

#[test]
fn multiple_encodings_all_emitted() {
    // Sink with RGB and YCbCr420 should produce candidates for both.
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    caps.ycbcr420 = ColorBitDepths::BPC_8;
    let sink = SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    };
    let modes = [mode(60)];
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let has_rgb = candidates
        .iter()
        .any(|c| c.color_encoding == ColorFormat::Rgb444);
    let has_y420 = candidates
        .iter()
        .any(|c| c.color_encoding == ColorFormat::YCbCr420);
    assert!(has_rgb, "expected RGB candidates");
    assert!(has_y420, "expected YCbCr420 candidates");
}

#[test]
fn per_encoding_depths_are_independent() {
    // RGB supports 8+10 bpc; YCbCr420 supports only 8 bpc.
    // RGB candidates should include Depth10; YCbCr420 candidates should not.
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    caps.ycbcr420 = ColorBitDepths::BPC_8;
    let sink = SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    };
    let modes = [mode(60)];
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let candidates = collect_from(&modes, &sink, &source, &cable);

    let rgb_depths: alloc::vec::Vec<_> = candidates
        .iter()
        .filter(|c| c.color_encoding == ColorFormat::Rgb444)
        .map(|c| c.bit_depth)
        .collect();
    let y420_depths: alloc::vec::Vec<_> = candidates
        .iter()
        .filter(|c| c.color_encoding == ColorFormat::YCbCr420)
        .map(|c| c.bit_depth)
        .collect();

    assert!(
        rgb_depths.contains(&ColorBitDepth::Depth10),
        "RGB should include Depth10"
    );
    assert!(
        !y420_depths.contains(&ColorBitDepth::Depth10),
        "YCbCr420 should not include Depth10"
    );
}

// --- Odometer ordering ---

#[test]
fn odometer_sequence_within_mode() {
    // Minimal case: 1 mode × 1 encoding (RGB) × 2 depths × 3 links (one FRL rate
    // uncompressed and compressed, and TMDS) = 6 candidates, in exact odometer order.
    use crate::types::source::DscCapabilities;
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    let sink = SinkCapabilities {
        color_capabilities: caps,
        forum: hf_vsdb_facts(hf_sink_dsc(HdmiForumFrl::Rate3Gbps3Lanes)),
        ..hdmi_sink()
    };
    let source = SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate3Gbps3Lanes),
        dsc: Support::Yes(DscCapabilities {
            dsc_1p2: true,
            max_slices: 4,
            max_bpp_x16: 128,
        }),
        ..tmds_only_source()
    };
    let modes = [mode(60)];
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);

    // Expected: depth changes slower than the link.
    type T = (ColorBitDepth, HdmiForumFrl, bool);
    let expected: &[T] = &[
        (ColorBitDepth::Depth8, HdmiForumFrl::Rate3Gbps3Lanes, false),
        (ColorBitDepth::Depth8, HdmiForumFrl::Rate3Gbps3Lanes, true),
        (ColorBitDepth::Depth8, HdmiForumFrl::NotSupported, false),
        (ColorBitDepth::Depth10, HdmiForumFrl::Rate3Gbps3Lanes, false),
        (ColorBitDepth::Depth10, HdmiForumFrl::Rate3Gbps3Lanes, true),
        (ColorBitDepth::Depth10, HdmiForumFrl::NotSupported, false),
    ];

    assert_eq!(candidates.len(), expected.len());
    for (i, (c, &(depth, frl, dsc))) in candidates.iter().zip(expected).enumerate() {
        assert_eq!(c.bit_depth, depth, "depth mismatch at {i}");
        assert_eq!(frl_rate(c), frl, "frl mismatch at {i}");
        assert_eq!(compressed(c), dsc, "dsc mismatch at {i}");
    }
}

#[test]
fn mode_is_slowest_dimension() {
    // All candidates for mode[0] must precede all candidates for mode[1].
    let modes = [mode(60), mode(30)];
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let switch = candidates
        .windows(2)
        .position(|w| !core::ptr::eq(w[0].mode, w[1].mode));
    if let Some(i) = switch {
        // After the first mode switch there must be no further reference to modes[0].
        assert!(
            candidates[i + 1..]
                .iter()
                .all(|c| !core::ptr::eq(c.mode, &modes[0])),
            "mode[0] appeared again after the switch at position {i}"
        );
    }
}

#[test]
fn all_candidates_borrow_from_mode_slice() {
    let modes = [mode(60), mode(30)];
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    let mid = candidates.len() / 2;
    assert!(
        candidates[..mid]
            .iter()
            .all(|c| core::ptr::eq(c.mode, &modes[0]))
    );
    assert!(
        candidates[mid..]
            .iter()
            .all(|c| core::ptr::eq(c.mode, &modes[1]))
    );
}

// --- SliceEnumerator ---

#[test]
fn slice_enumerator_uses_provided_slice_not_sink_modes() {
    // SliceEnumerator should enumerate the caller-supplied slice regardless of
    // what sink.modes contains.
    let sink_mode = VideoMode::new(3840, 2160, 60u16, false);
    let slice_mode = VideoMode::new(1920, 1080, 60u16, false);

    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    let listed = [sink_mode];
    let sink = SinkCapabilities {
        color_capabilities: caps,
        modes: SinkModes::listed(&listed),
        ..hdmi_sink()
    };
    let source = tmds_only_source();
    let cable = CableCapabilities::default();

    let enumerator = SliceEnumerator::new(core::slice::from_ref(&slice_mode));
    let inputs = Inputs::new(&sink, &source, &cable);
    let candidates: alloc::vec::Vec<_> = enumerator.enumerate(inputs, &[]).collect();

    assert!(!candidates.is_empty());
    assert!(
        candidates.iter().all(|c| c.mode.width == 1920),
        "expected only the slice mode (1920-wide), not the sink mode (3840-wide)"
    );
}

#[test]
fn slice_enumerator_enumerate_is_repeatable() {
    // enumerate() takes &self, so calling it twice must produce the same sequence.
    let modes = [mode(60), mode(30)];
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let enumerator = SliceEnumerator::new(&modes);

    let inputs = Inputs::new(&sink, &source, &cable);
    let first: alloc::vec::Vec<_> = enumerator.enumerate(inputs, &[]).collect();
    let second: alloc::vec::Vec<_> = enumerator.enumerate(inputs, &[]).collect();

    assert_eq!(first, second);
}

// --- DefaultEnumerator ---

#[test]
fn default_enumerator_empty_mode_list_yields_nothing() {
    let sink = rgb8_sink(); // modes is default (empty)
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let enumerator = DefaultEnumerator::default();
    let inputs = Inputs::new(&sink, &source, &cable);
    assert!(grouped(&enumerator, inputs, &mut []).is_empty());
}

#[test]
fn default_enumerator_matches_slice_enumerator() {
    // DefaultEnumerator must produce the same sequence as
    // SliceEnumerator::new over the sink's list for identical inputs, whether the sink holds
    // it as a slice or as slots.
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    let listed = [mode(60), mode(30), mode(24)];
    let sink = SinkCapabilities {
        color_capabilities: caps,
        modes: SinkModes::listed(&listed),
        forum: hf_vsdb_facts(hf_sink(HdmiForumFrl::Rate6Gbps4Lanes)),
        ..hdmi_sink()
    };
    let source = frl6_source();
    let cable = CableCapabilities::unconstrained();

    let enumerator = DefaultEnumerator::default();
    let mut slots = [ModeSlot::EMPTY; 3];
    let from_default = grouped(&enumerator, Inputs::new(&sink, &source, &cable), &mut slots);
    let slice_enumerator = SliceEnumerator::new(&listed);
    let from_slice: alloc::vec::Vec<_> = slice_enumerator
        .enumerate(Inputs::new(&sink, &source, &cable), &[])
        .collect();

    assert_eq!(from_default, from_slice);

    let slots = [None, Some(mode(60)), Some(mode(30)), None, Some(mode(24))];
    let slotted = SinkCapabilities {
        modes: SinkModes::slots(&slots),
        ..sink
    };
    let mut slots = [ModeSlot::EMPTY; 3];
    let from_slots = grouped(
        &enumerator,
        Inputs::new(&slotted, &source, &cable),
        &mut slots,
    );
    assert_eq!(from_default, from_slots);
}

// --- size_hint / ExactSizeIterator ---

#[test]
fn size_hint_equals_collect_len() {
    // Initial size_hint must match the total number of candidates produced.
    let modes = [mode(60), mode(30)];
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let mut iter = build_iter(Modes::Slice(&modes), Inputs::new(&sink, &source, &cable));
    let (lo, hi) = iter.size_hint();
    let collected: alloc::vec::Vec<_> = iter.by_ref().collect();
    assert_eq!(lo, collected.len());
    assert_eq!(hi, Some(collected.len()));
}

#[test]
fn size_hint_decrements_on_each_next() {
    // Every dimension has more than one value, and the encodings differ in how many depths
    // they have: RGB 3, 4:4:4 2, 4:2:2 always 3, 4:2:0 1.
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    caps.ycbcr444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    caps.ycbcr422 = ColorBitDepths::BPC_8;
    caps.ycbcr420 = ColorBitDepths::BPC_8;
    let sink = SinkCapabilities {
        color_capabilities: caps,
        ..dsc_sink()
    };
    let source = dsc_source();
    let modes = [mode(60), mode(50), mode(30)];
    let cable = CableCapabilities::unconstrained();
    let mut iter = build_iter(Modes::Slice(&modes), Inputs::new(&sink, &source, &cable));
    // 3 modes × 9 depths over the encodings × 7 links: three FRL rates, each uncompressed
    // and compressed, and TMDS.
    let total = 3 * 9 * 7;
    assert_eq!(iter.len(), total);
    for consumed in 1..=total {
        assert!(iter.next().is_some(), "ended before {consumed}");
        assert_eq!(
            iter.len(),
            total - consumed,
            "wrong len after {consumed} calls"
        );
    }
    assert!(iter.next().is_none());
    assert_eq!(iter.len(), 0);
}

#[test]
fn default_enumerator_groups_by_its_rule() {
    use display_types::{DtdArea, ModeSource};
    // One timing twice: without a source, then declared by the base block's first DTD.
    let plain = mode(60);
    let mut dtd = mode(60);
    dtd.source = Some(ModeSource::Dtd {
        block: 0,
        area: DtdArea::Descriptors,
        index: 0,
    });
    let listed = [plain.clone(), dtd.clone(), mode(30)];
    let sink = SinkCapabilities {
        modes: SinkModes::listed(&listed),
        ..rgb8_sink()
    };
    let source = tmds_only_source();
    let cable = CableCapabilities::default();

    let grouping = DefaultEnumerator::default();
    let mut slots = [ModeSlot::EMPTY; 3];
    let candidates = grouped(&grouping, Inputs::new(&sink, &source, &cable), &mut slots);
    assert_eq!(candidates.len(), 2);
    // The detailed timing drives its group.
    assert_eq!((candidates[0].mode, candidates[1].mode), (&dtd, &mode(30)));

    // A rule that never matches: one candidate mode per declaration.
    let never = DefaultEnumerator::new(|_: &VideoMode, _: &VideoMode| Some(()), DetailOrder);
    let mut slots = [ModeSlot::EMPTY; 3];
    let each = grouped(&never, Inputs::new(&sink, &source, &cable), &mut slots);
    let driven: alloc::vec::Vec<_> = each.iter().map(|c| c.mode).collect();
    assert_eq!(driven, [&plain, &dtd, &mode(30)]);
}

/// An unknown source is offered every rate the sink and cable allow, compressed where the
/// sink takes it.
#[test]
fn an_unknown_source_is_offered_what_the_sink_and_cable_allow() {
    let modes = [mode(60)];
    let sink = dsc_sink();
    let source = SourceCapabilities::unknown();
    let cable = CableCapabilities::unconstrained();
    let candidates = collect_from(&modes, &sink, &source, &cable);
    // 3 FRL rates up to the sink's, each uncompressed and compressed, and TMDS.
    assert_eq!(candidates.len(), 7);
    assert_eq!(frl_rate(&candidates[0]), HdmiForumFrl::Rate6Gbps4Lanes);
    assert!(compressed(&candidates[1]));

    let cable = CableCapabilities {
        max_frl_rate: HdmiForumFrl::Rate3Gbps3Lanes,
        ..CableCapabilities::unconstrained()
    };
    assert_eq!(collect_from(&modes, &sink, &source, &cable).len(), 3);

    let without_dsc = source.with_dsc(Support::No);
    let candidates = collect_from(&modes, &sink, &without_dsc, &cable);
    assert_eq!(candidates.len(), 2);
    assert!(candidates.iter().all(|c| !compressed(c)));
}

/// The iterator's `Debug` names the order it drives by, which has no `Debug` of its own.
#[test]
fn the_iterator_over_groups_shows_its_order() {
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let enumerator = DefaultEnumerator::default();
    let iter = enumerator.enumerate(Inputs::new(&sink, &source, &cable), &[]);
    let shown = alloc::format!("{iter:?}");
    assert!(shown.contains("order: Detail"), "{shown}");
}

/// The count is right at every step over groups too: two groups and two entries past the
/// slots, with encodings that differ in their depths and several links.
#[test]
fn the_count_over_groups_decrements_on_each_next() {
    let mut caps = display_types::ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    caps.ycbcr444 = ColorBitDepths::BPC_8;
    let listed = [mode(60), mode(60), mode(50), mode(30), mode(24)];
    let sink = SinkCapabilities {
        color_capabilities: caps,
        modes: SinkModes::listed(&listed),
        ..dsc_sink()
    };
    let source = dsc_source();
    let cable = CableCapabilities::unconstrained();
    let enumerator = DefaultEnumerator::default();
    // Slots for three entries, two of them one mode.
    let mut slots = [ModeSlot::EMPTY; 3];
    enumerator
        .group(SinkModes::listed(&listed[..3]), &mut slots)
        .expect("a slot each");
    let mut iter = enumerator.enumerate(Inputs::new(&sink, &source, &cable), &slots);
    // 4 modes × 4 depths over the encodings × 7 links.
    let total = 4 * 4 * 7;
    assert_eq!(iter.len(), total);
    for consumed in 1..=total {
        assert!(iter.next().is_some(), "ended before {consumed}");
        assert_eq!(
            iter.len(),
            total - consumed,
            "wrong len after {consumed} calls"
        );
    }
    assert!(iter.next().is_none());
    assert_eq!(iter.len(), 0);
}

#[test]
fn a_marked_mode_is_offered_ycbcr420_at_8_bits_without_stated_depths() {
    let plain = [mode(60)];
    let mut own = mode(60);
    own.y420 = true;
    let own = [own];
    // The encodings and depths offered, of a sink listing `listed`.
    let offered = |sink: SinkCapabilities<'_>, listed: &[VideoMode]| {
        let enumerator = SliceEnumerator::new(listed);
        let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
        enumerator
            .enumerate(Inputs::new(&sink, &source, &cable), &[])
            .map(|c| (c.color_encoding, c.bit_depth))
            .collect::<alloc::vec::Vec<_>>()
    };
    let at_8 = [
        (ColorFormat::Rgb444, ColorBitDepth::Depth8),
        (ColorFormat::YCbCr420, ColorBitDepth::Depth8),
    ];
    let rgb = [(ColorFormat::Rgb444, ColorBitDepth::Depth8)];
    let mut capable = rgb8_sink();
    capable.ycbcr420_capable = [16].into_iter().collect();
    let mut only = rgb8_sink();
    only.ycbcr420_only = [16].into_iter().collect();
    let mut listing = rgb8_sink();
    listing.modes = crate::SinkModes::listed(&own);
    assert_eq!(offered(capable, &plain), at_8);
    assert_eq!(offered(only, &plain), at_8);
    assert_eq!(offered(listing, &plain), at_8);
    // The enumerator's own list, which the sink does not list.
    assert_eq!(offered(rgb8_sink(), &own), at_8);
    assert_eq!(offered(rgb8_sink(), &plain), rgb);
    let mut dvi = capable;
    dvi.interface = display_types::SinkInterface::Dvi;
    assert_eq!(offered(dvi, &plain), rgb);
    // 8 bits once, beside the depths stated.
    let mut deep = capable;
    deep.color_capabilities.ycbcr420 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    assert_eq!(
        offered(deep, &plain),
        [
            at_8[0],
            at_8[1],
            (ColorFormat::YCbCr420, ColorBitDepth::Depth10)
        ]
    );
}

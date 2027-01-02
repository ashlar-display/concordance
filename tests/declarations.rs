//! Negotiation over a sink that declares one timing more than once.
//!
//! piaf keeps every declaration of a mode, so one timing can be listed by a detailed timing
//! descriptor (DTD), a Short Video Descriptor (SVD) and the YCbCr 4:2:0 Video Data Block
//! (Y420 VDB) at once, each with its own source. The sinks here are built with those
//! declarations.
#![cfg(any(feature = "alloc", feature = "std"))]

use concordance::engine::checks::RangeLimitScope;
use concordance::enumerator::{
    CandidateEnumerator, DefaultEnumerator, SameTiming, SliceEnumerator,
};
use concordance::output::trace::DecisionStep;
use concordance::types::source::QuirkFlags;
use concordance::{
    CableCapabilities, CandidateConfig, Inputs, Limit, ModeSlot, NegotiatedConfig, Negotiation,
    NegotiatorBuilder, RuleOptions, SinkCapabilities, SinkConversion, SourceCapabilities, Support,
    TaggedViolation, Violation, is_config_viable,
};
use display_types::SinkInterface;
use display_types::cea861::{Cea861Capabilities, Cea861Flags, HdmiForumFrl, vic_to_mode};
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, DetailOrder,
    DigitalColorEncoding, DisplayCapabilities, DtdArea, DtdBorderReading, DtdInterlaceReading,
    ExactTiming, InterlaceDecoding, InterlaceReading, LinkMode, ListOrder, MatchKind, ModeSource,
    OrderKind, RefreshRate, SyncDefinition, Vic, VideoMode,
};

/// A source that states everything and restricts nothing over TMDS: no TMDS limit, no FRL,
/// no DSC, every format at every depth.
fn tmds_only_source() -> SourceCapabilities {
    let every_depth = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth6)
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12)
        .with(ColorBitDepth::Depth14)
        .with(ColorBitDepth::Depth16);
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = every_depth;
    formats.ycbcr444 = every_depth;
    formats.ycbcr422 = every_depth;
    formats.ycbcr420 = every_depth;
    SourceCapabilities::new(u32::MAX, HdmiForumFrl::NotSupported)
        .with_formats(Limit::Known(formats))
        .with_dsc(Support::No)
}

// ── declarations ──────────────────────────────────────────────────────────────

/// The CTA extension's block number.
const CTA_BLOCK: u8 = 1;

/// The timing of `vic`, declared by the base block's first DTD.
fn dtd(vic: u8) -> VideoMode {
    let mut mode = vic_to_mode(vic).expect("a VIC with a timing");
    mode.source = Some(ModeSource::Dtd {
        block: 0,
        area: DtdArea::Descriptors,
        index: 0,
    });
    mode
}

/// `vic`, declared by the SVD at `index`.
fn svd(index: u8, vic: u8) -> VideoMode {
    let mut mode = vic_to_mode(vic).expect("a VIC with a timing");
    mode.source = Some(ModeSource::Svd {
        block: CTA_BLOCK,
        index,
        vic: Vic::new(u16::from(vic)),
    });
    mode
}

/// `vic`, declared by the Y420 VDB's entry at `index`.
fn y420_vdb(index: u8, vic: u8) -> VideoMode {
    let mut mode = vic_to_mode(vic).expect("a VIC with a timing");
    mode.source = Some(ModeSource::Y420Vdb {
        block: CTA_BLOCK,
        index,
        vic: Vic::new(u16::from(vic)),
    });
    mode
}

/// An HDMI sink taking RGB and YCbCr 4:4:4 at 8 bpc, with the declarations `modes` and the
/// CTA data `cea`.
fn sink(modes: Vec<VideoMode>, mut cea: Cea861Capabilities) -> SinkCapabilities<'static> {
    cea.flags = Cea861Flags::YCBCR_444;
    let mut caps = DisplayCapabilities::default();
    caps.digital_color_encoding = Some(DigitalColorEncoding::Rgb444YCbCr444);
    caps.base_color_bit_depth = Some(ColorBitDepth::Depth8);
    caps.set_modes(modes);
    caps.set_extension_data(0x02, cea);
    // Kept for the whole test run, as the sink borrows it.
    let caps = Box::leak(Box::new(caps));
    // A television, though no HDMI VSDB is built here.
    let (sink, warnings) =
        SinkCapabilities::from_display(caps, SinkInterface::Hdmi, SinkConversion::new());
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    sink
}

/// Asserts that negotiation accepts the sink's one timing in exactly the color encodings
/// `expected`.
fn assert_encodings(sink: &SinkCapabilities<'_>, expected: &[ColorFormat]) {
    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    let mut accepted: Vec<ColorFormat> = Vec::new();
    for config in &configs {
        if !accepted.contains(&config.resolved.color_encoding) {
            accepted.push(config.resolved.color_encoding);
        }
    }
    assert!(
        accepted.len() == expected.len() && expected.iter().all(|e| accepted.contains(e)),
        "accepted {accepted:?}, expected {expected:?}"
    );
}

const ALL_ENCODINGS: [ColorFormat; 3] = [
    ColorFormat::Rgb444,
    ColorFormat::YCbCr444,
    ColorFormat::YCbCr420,
];

// ── tests ─────────────────────────────────────────────────────────────────────

/// A DTD and an SVD of one timing are one candidate: no configuration is offered twice.
#[test]
fn one_timing_declared_twice_is_ranked_once() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(16, false)];
    let sink = sink(vec![dtd(16), svd(0, 16)], cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    let mut seen = Vec::new();
    for config in &configs {
        let mut resolved = config.resolved.clone();
        let mut mode = resolved.mode().clone();
        mode.source = None;
        resolved = resolved.with_mode(mode);
        assert!(!seen.contains(&resolved), "offered twice: {resolved:?}");
        seen.push(resolved);
    }
    assert!(!seen.is_empty());
}

/// VIC 16 4:2:0-capable by the Capability Map: its timing takes all three encodings.
#[test]
fn capable_vic_and_its_dtd_take_ycbcr420_too() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(16, false)];
    cea.y420_capability_map = Some(vec![0b0000_0001]);
    let sink = sink(vec![dtd(16), svd(0, 16)], cea);

    assert_encodings(&sink, &ALL_ENCODINGS);
}

/// VIC 16 in the Y420 VDB: a DTD of its timing does not lift the restriction.
#[test]
fn dtd_of_a_ycbcr420_only_vic_takes_only_ycbcr420() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![16];
    let sink = sink(vec![dtd(16), y420_vdb(0, 16)], cea);

    assert_encodings(&sink, &[ColorFormat::YCbCr420]);
}

/// VIC 4 and VIC 69 share a timing. VIC 69 in the Y420 VDB restricts VIC 69 alone, so the
/// timing still takes RGB and YCbCr 4:4:4, as VIC 4.
#[test]
fn a_restriction_on_one_member_of_a_vic_pair_leaves_the_other() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(4, false)];
    cea.y420_vics = vec![69];
    let sink = sink(vec![svd(0, 4), y420_vdb(0, 69)], cea);

    assert_encodings(&sink, &ALL_ENCODINGS);
}

/// A DTD with no listed VIC but a 4:2:0-only VIC 69: the DTD takes the facts of the lowest
/// VIC listed for its timing.
#[test]
fn dtd_takes_the_lowest_listed_vics_restriction() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![69];
    let sink = sink(vec![dtd(4), y420_vdb(0, 69)], cea);

    assert_encodings(&sink, &[ColorFormat::YCbCr420]);
}

// ── how a DTD was read does not split it from its VIC ─────────────────────────

/// Asserts that the DTD `mode` and the SVD of `vic` are one candidate mode, driven by the
/// DTD.
fn assert_dtd_joins_its_vic(mode: VideoMode, vic: u8) {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(vic, false)];
    let driven = mode.source;
    let sink = sink(vec![mode, svd(0, vic)], cea);

    assert_eq!(modes_of(&DefaultEnumerator::default(), &sink), [driven]);
}

/// An interlaced DTD records how its vertical fields were read; the VIC's mode does not.
#[test]
fn an_interlaced_dtd_joins_its_vic() {
    let mut mode = dtd(5); // 1920 × 1080i60
    mode.interlace_reading = Some(InterlaceReading::Chosen(InterlaceDecoding::Dtd(
        DtdInterlaceReading::FieldLines,
    )));
    assert_dtd_joins_its_vic(mode, 5);
}

/// A DTD read under a fixed border policy records it; the VIC's mode does not.
#[test]
fn a_dtd_read_under_a_border_policy_joins_its_vic() {
    let mut mode = dtd(16);
    mode.dtd_border_reading = Some(DtdBorderReading::Edid14);
    assert_dtd_joins_its_vic(mode, 16);
}

// ── one mode by the default rule ──────────────────────────────────────────────

/// VIC 2 with its exact rate, as a detailed timing states it beside the table's 60 Hz.
fn exact_dtd_2() -> VideoMode {
    let mut mode = dtd(2);
    mode.refresh_rate = Some(RefreshRate::fractional(27_000_000, 858 * 525));
    mode
}

/// The candidate modes `enumerator` yields for `sink`: the source of the entry each drives.
fn modes_of<E: CandidateEnumerator>(
    enumerator: &E,
    sink: &SinkCapabilities<'_>,
) -> Vec<Option<ModeSource>> {
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let mut slots = vec![ModeSlot::EMPTY; sink.modes.len()];
    enumerator
        .group(sink.modes, &mut slots)
        .expect("a slot each");
    let mut modes: Vec<_> = enumerator
        .enumerate(Inputs::new(sink, &source, &cable), &slots)
        .map(|c| c.mode.source)
        .collect();
    modes.dedup();
    modes
}

/// 480p by VIC and by detailed timing differ in the stated rate alone, and are one mode.
/// Under `ExactTiming`, which a caller can still take, they are two.
#[test]
fn an_sd_mode_by_vic_and_by_detailed_timing_is_one() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(2, false)];
    let sink = sink(vec![svd(0, 2), exact_dtd_2()], cea);

    let detailed = exact_dtd_2().source;
    assert_eq!(modes_of(&DefaultEnumerator::default(), &sink), [detailed]);
    assert_eq!(
        modes_of(&DefaultEnumerator::new(ExactTiming, DetailOrder), &sink),
        [svd(0, 2).source, detailed]
    );
}

/// 480i listed 1440 wide by VIC and 720 wide by detailed timing is one mode.
#[test]
fn an_sd_mode_in_both_its_forms_is_one() {
    let mut narrow = dtd(6);
    narrow.width = 720;
    narrow.h_front_porch /= 2;
    narrow.h_sync_width /= 2;
    narrow.h_blank = narrow.h_blank.map(|blank| blank / 2);
    narrow.pixel_clock_khz = narrow.pixel_clock_khz.map(|clock| clock / 2);
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(6, false)];
    let sink = sink(vec![svd(0, 6), narrow], cea);

    // The detailed timing drives.
    assert_eq!(
        modes_of(&DefaultEnumerator::default(), &sink),
        [dtd(6).source]
    );
}

// ── a restriction reaches DTDs that are not one mode with their VIC ───────────

/// VIC 16 in the Y420 VDB, and a DTD of it at the 1000/1001 rate: 59.94 Hz is the same
/// VIC, so the DTD takes only YCbCr 4:2:0 although it is a candidate of its own.
#[test]
fn a_59_94_hz_dtd_of_a_ycbcr420_only_vic_takes_only_ycbcr420() {
    let mut mode = dtd(16);
    // 148.35 MHz over 2200 × 1125, in the DTD's 10 kHz steps.
    mode.pixel_clock_khz = Some(148_350);
    mode.refresh_rate = Some(RefreshRate::fractional(148_350_000, 2200 * 1125));
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![16];
    let sink = sink(vec![mode, y420_vdb(0, 16)], cea);

    assert_encodings(&sink, &[ColorFormat::YCbCr420]);
}

/// VIC 16 in the Y420 VDB, and a DTD of it with the sync polarities inverted.
#[test]
fn a_dtd_with_other_polarities_of_a_ycbcr420_only_vic_takes_only_ycbcr420() {
    let mut mode = dtd(16);
    mode.sync = Some(SyncDefinition::DigitalSeparate {
        h_sync_positive: false,
        v_sync_positive: false,
    });
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![16];
    let sink = sink(vec![mode, y420_vdb(0, 16)], cea);

    assert_encodings(&sink, &[ColorFormat::YCbCr420]);
}

// ── a declaration's own 4:2:0 support ─────────────────────────────────────────

/// A mode whose declaration says it takes YCbCr 4:2:0 (a DisplayID timing, say) is offered
/// in it without any CTA 4:2:0 block.
#[test]
fn a_mode_flagged_y420_takes_ycbcr420_too() {
    let mut mode = vic_to_mode(16).expect("a VIC with a timing");
    mode.source = None;
    mode.y420 = true;
    let sink = sink(vec![mode], Cea861Capabilities::new(Cea861Flags::empty()));

    assert_encodings(&sink, &ALL_ENCODINGS);
}

// ── a caller's own mode ──────────────────────────────────────────────────────

/// A mode the sink does not list takes YCbCr 4:2:0 as a listed one does: where its timing is
/// that of a marked VIC, or by its own mark. The depths alone give it to neither.
#[test]
fn an_unlisted_mode_takes_ycbcr420_only_where_marked() {
    let mut unmarked = sink(vec![dtd(16)], Cea861Capabilities::new(Cea861Flags::empty()));
    unmarked.color_capabilities.ycbcr420 = ColorBitDepths::BPC_8;
    let mut marked = unmarked;
    marked.ycbcr420_capable = [97].into_iter().collect();

    let mut source = tmds_only_source();
    source.quirks = QuirkFlags::ACCEPT_UNLISTED_MODES;
    let cable = CableCapabilities::unconstrained();
    let takes = |sink: &SinkCapabilities<'_>, mode: &VideoMode| {
        let candidate = CandidateConfig::new(
            mode,
            ColorFormat::YCbCr420,
            ColorBitDepth::Depth8,
            LinkMode::Tmds,
        );
        is_config_viable(Inputs::new(sink, &source, &cable), &candidate).is_ok()
    };
    // 3840x2160 at 60 Hz, which the sink does not list.
    let unlisted = vic_to_mode(97).expect("a VIC with a timing");
    assert!(!takes(&unmarked, &unlisted));
    assert!(takes(&marked, &unlisted));
    let mut own = unlisted;
    own.y420 = true;
    assert!(takes(&unmarked, &own));
    // The mark on VIC 97 says nothing of the listed 1080p.
    assert!(!takes(&marked, &dtd(16)));
}

// ── what a configuration names ────────────────────────────────────────────────

/// A configuration names the declarations that permit its format, and no other: here VIC 4
/// and its DTD for RGB and YCbCr 4:4:4, and VIC 69 for YCbCr 4:2:0.
#[test]
fn a_configuration_names_the_declarations_that_permit_it() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(4, false)];
    cea.y420_vics = vec![69];
    let declared = vec![dtd(4), svd(0, 4), y420_vdb(0, 69)];
    let sources: Vec<ModeSource> = declared.iter().filter_map(|mode| mode.source).collect();
    let sink = sink(declared, cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    assert!(!configs.is_empty());
    for config in &configs {
        let expected = match config.resolved.color_encoding {
            // VIC 4 has no Capability Map bit: of the three, only VIC 69 takes 4:2:0.
            ColorFormat::YCbCr420 => &sources[2..],
            _ => &sources[..2], // VIC 69 takes 4:2:0 only
        };
        assert_eq!(
            sources_of(config),
            expected,
            "{:?}",
            config.resolved.color_encoding
        );
    }
}

/// The sources that permit `config`.
fn sources_of(config: &NegotiatedConfig) -> Vec<ModeSource> {
    config.sources.iter().copied().collect()
}

/// The trace says how the declarations were grouped, and why one is not named.
#[test]
fn the_trace_records_the_group_and_what_was_left_out() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(4, false)];
    cea.y420_vics = vec![69];
    let sink = sink(vec![svd(0, 4), y420_vdb(0, 69)], cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    let rgb = configs
        .iter()
        .find(|c| c.resolved.color_encoding == ColorFormat::Rgb444)
        .expect("an RGB configuration");

    assert!(rgb.trace.iter().any(|step| matches!(
        step,
        DecisionStep::Grouped {
            rule: MatchKind::Custom(Some(name)),
            order: OrderKind::Detail,
            declarations: 2,
            ..
        } if name.as_str() == "same-timing"
    )));
    let left_out = rgb.trace.iter().find_map(|step| match step {
        DecisionStep::DeclarationLeftOut {
            source, violations, ..
        } => Some((source, violations)),
        _ => None,
    });
    let (source, violations) = left_out.expect("VIC 69 is left out of RGB");
    assert_eq!(*source, y420_vdb(0, 69).source);
    let violations: Vec<_> = violations.iter().flat_map(|all| all.iter()).collect();
    assert!(matches!(
        violations.as_slice(),
        [TaggedViolation {
            violation: Violation::EncodingRestrictedToYCbCr420 { vic },
            ..
        }] if *vic == Vic::new(69)
    ));
}

// ── declarations without a timing ─────────────────────────────────────────────

/// A standard timing for 1920x1080 at 120 Hz has no timing of its own. Beside a reduced
/// blanking DTD, which is driven, it does not bring in the 4:2:0 of VIC 63, a 297 MHz
/// timing of the same size and rate.
#[test]
fn a_declaration_without_a_timing_does_not_decide_a_driven_timings_colour() {
    let mut standard = VideoMode::new(1920, 1080, 120u32, false);
    standard.source = Some(ModeSource::Standard {
        place: None,
        index: 0,
        dmt_id: None,
    });
    let mut reduced = dtd(63);
    reduced.pixel_clock_khz = Some(285_500);
    reduced.h_front_porch = 48;
    reduced.h_sync_width = 32;
    reduced.h_blank = Some(160);
    reduced.v_front_porch = 3;
    reduced.v_sync_width = 5;
    reduced.v_blank = Some(64);
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![63];
    let shared = vec![standard.source.unwrap(), reduced.source.unwrap()];
    // A standard timing says nothing about a signal, so it is named wherever it matches.
    let vic_63 = vec![standard.source.unwrap(), y420_vdb(0, 63).source.unwrap()];
    let sink = sink(vec![standard, reduced, y420_vdb(0, 63)], cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    assert!(!configs.is_empty());
    for config in &configs {
        let (clock, sources) = match config.resolved.color_encoding {
            ColorFormat::YCbCr420 => (297_000, vic_63.clone()),
            _ => (285_500, shared.clone()),
        };
        assert_eq!(
            (config.resolved.mode().pixel_clock_khz, &sources_of(config)),
            (Some(clock), &sources),
            "{:?}",
            config.resolved.color_encoding
        );
    }
}

// ── which timings a restriction reaches, and which declaration is driven ───────

/// `other`, a timing that is not VIC 4's, beside VIC 4 declared 4:2:0-only: the
/// restriction does not reach it, and it takes no 4:2:0.
fn assert_not_vic_4(other: VideoMode) {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![4];
    let own = vec![other.source.expect("a source")];
    let sink = sink(vec![y420_vdb(0, 4), other], cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    assert!(configs.iter().any(|c| sources_of(c) == own), "{configs:?}");
    for config in &configs {
        let expected = match config.resolved.color_encoding {
            ColorFormat::YCbCr420 => vec![y420_vdb(0, 4).source.unwrap()],
            _ => own.clone(),
        };
        assert_eq!(
            sources_of(config),
            expected,
            "{:?}",
            config.resolved.color_encoding
        );
    }
}

#[test]
fn a_reduced_blanking_timing_is_not_its_vic() {
    let mut mode = dtd(4);
    mode.pixel_clock_khz = Some(64_800);
    mode.h_front_porch = 48;
    mode.h_sync_width = 32;
    mode.h_blank = Some(160);
    assert_not_vic_4(mode);
}

#[test]
fn a_timing_at_half_the_rate_is_not_its_vic() {
    let mut mode = dtd(4);
    mode.refresh_rate = Some(RefreshRate::integral(30));
    mode.pixel_clock_khz = Some(37_125);
    assert_not_vic_4(mode);
}

#[test]
fn an_interlaced_timing_is_not_its_progressive_vic() {
    let mut mode = dtd(4);
    mode.scan = vic_to_mode(5).expect("an interlaced VIC").scan;
    assert_not_vic_4(mode);
}

/// The entry with the most timing detail is driven, wherever the list has it.
#[test]
fn the_detailed_timing_is_driven_though_listed_after_its_svd() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(4, false)];
    let driven = dtd(4).source;
    let sink = sink(vec![svd(0, 4), dtd(4)], cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    assert!(!configs.is_empty());
    for config in &configs {
        assert_eq!(config.resolved.mode().source, driven);
    }
}

/// With no 4:2:0 block at all, a flagged mode is the only one offered in 4:2:0.
#[test]
fn a_y420_flag_on_one_mode_offers_no_other() {
    let mut flagged = svd(0, 4);
    flagged.y420 = true;
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(4, false), (16, false)];
    let sink = sink(vec![flagged, svd(1, 16)], cea);

    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    let mut heights: Vec<u16> = configs
        .iter()
        .filter(|c| c.resolved.color_encoding == ColorFormat::YCbCr420)
        .map(|c| c.resolved.mode().height)
        .collect();
    heights.dedup();
    assert_eq!(heights, [720]);
}

/// A rejection names the lowest VIC that restricts the mode, whichever comes first.
#[test]
fn a_rejection_names_the_lowest_restricting_vic() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![3, 2];
    let sink = sink(vec![y420_vdb(0, 3), y420_vdb(1, 2)], cea);

    let (_, rejected) = NegotiatorBuilder::default().negotiate_with_log(Inputs::new(
        &sink,
        &tmds_only_source(),
        &CableCapabilities::unconstrained(),
    ));
    let named: Vec<Vic> = rejected
        .iter()
        .flat_map(|r| &r.violations)
        .filter_map(|v| match v.violation {
            Violation::EncodingRestrictedToYCbCr420 { vic } => Some(vic),
            _ => None,
        })
        .collect();
    assert!(!named.is_empty());
    assert!(named.iter().all(|&vic| vic == Vic::new(2)), "{named:?}");
}

/// A Capability Map with no bitmap says every Short Video Descriptor also takes 4:2:0; no
/// map says none does.
#[test]
fn a_capability_map_without_a_bitmap_covers_every_svd() {
    let listed = |map: Option<Vec<u8>>| {
        let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
        cea.vics = vec![(4, false), (16, false)];
        cea.y420_capability_map = map;
        sink(vec![svd(0, 4), svd(1, 16)], cea)
    };
    let every = listed(Some(Vec::new()));
    assert!(every.ycbcr420_capable.iter().eq([4, 16]));
    assert_encodings(&every, &ALL_ENCODINGS);

    let none = listed(None);
    assert!(none.ycbcr420_capable.is_empty());
    assert_encodings(&none, &[ColorFormat::Rgb444, ColorFormat::YCbCr444]);
}

/// A rejection names every declaration of the mode it rejects, not only the driven one.
#[test]
fn a_rejection_names_every_declaration_of_its_mode() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![4];
    let declared = vec![dtd(4), y420_vdb(0, 4)];
    let sources: Vec<ModeSource> = declared.iter().filter_map(|mode| mode.source).collect();
    let sink = sink(declared, cea);

    let (_, rejected) = NegotiatorBuilder::default().negotiate_with_log(Inputs::new(
        &sink,
        &tmds_only_source(),
        &CableCapabilities::unconstrained(),
    ));
    assert!(!rejected.is_empty());
    for rejection in &rejected {
        assert_eq!(rejection.sources, sources);
    }
}

/// A listed VIC without a known timing matches no declaration, so a declaration that names
/// no VIC takes the lowest listed one that does have its timing.
#[test]
fn a_listed_vic_without_a_timing_is_passed_over() {
    const NO_TIMING: u8 = 250;
    assert!(vic_to_mode(NO_TIMING).is_none());
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![NO_TIMING, 4];
    let mut unnamed = dtd(4);
    unnamed.source = None;

    assert_encodings(&sink(vec![unnamed], cea), &[ColorFormat::YCbCr420]);
}

// ── the mode that is checked ──────────────────────────────────────────────────

/// 480i at 60 Hz as a detailed timing lists it, 720 wide at 13.5 MHz.
fn narrow_480i() -> VideoMode {
    let mut mode = dtd(6);
    mode.width = 720;
    mode.h_front_porch /= 2;
    mode.h_sync_width /= 2;
    mode.h_blank = mode.h_blank.map(|blank| blank / 2);
    mode.pixel_clock_khz = Some(13_500);
    mode
}

/// A mode listed with its pixels unrepeated is checked and driven repeated.
#[test]
fn an_unrepeated_sd_mode_is_driven_repeated() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![];
    let sink = sink(vec![narrow_480i()], cea);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let (Negotiation { configs, .. }, rejected) =
        NegotiatorBuilder::default().negotiate_with_log(Inputs::new(&sink, &source, &cable));
    assert!(!configs.is_empty());
    let driven = configs
        .iter()
        .map(|c| c.resolved.mode())
        .chain(rejected.iter().map(|r| &r.mode));
    for mode in driven {
        assert_eq!((mode.width, mode.pixel_clock_khz), (1440, Some(27_000)));
    }
    assert!(
        configs
            .iter()
            .all(|c| sources_of(c) == [narrow_480i().source.unwrap()])
    );
}

/// The probe checks the mode a negotiation would drive: the unrepeated form's copies, and a
/// declaration's timing where the mode states none.
#[test]
fn the_probe_checks_the_mode_that_would_be_driven() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(6, false), (16, false)];
    let mut sink = sink(vec![svd(0, 6), svd(1, 16)], cea);
    sink.max_pixel_clock_mhz = Some(20);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let rules = RuleOptions::new().with_pixel_clock_scope(RangeLimitScope::All);
    let inputs = Inputs::new(&sink, &source, &cable).with_rules(&rules);
    let required = |mode: &VideoMode| {
        let config = CandidateConfig::new(
            mode,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            LinkMode::Tmds,
        );
        let violations = is_config_viable(inputs, &config).expect_err("over 20 MHz");
        violations.iter().find_map(|tagged| match tagged.violation {
            Violation::PixelClockExceeded { required_khz, .. } => Some(required_khz),
            _ => None,
        })
    };
    assert_eq!(required(&narrow_480i()), Some(27_000));
    let untimed = VideoMode::new(1920, 1080, 60u16, false);
    assert_eq!(required(&untimed), Some(148_500));
}

// ── unlisted modes ────────────────────────────────────────────────────────────

/// A caller's own mode is refused, and accepted on request with no sources to name.
#[test]
fn a_custom_mode_names_no_sources() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(4, false)];
    let sink = sink(vec![svd(0, 4)], cea);
    let cable = CableCapabilities::unconstrained();
    let custom = [dtd(16)];
    let mut source = tmds_only_source();
    let builder = || NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&custom));

    let (Negotiation { configs, .. }, rejected) =
        builder().negotiate_with_log(Inputs::new(&sink, &source, &cable));
    assert!(configs.is_empty() && !rejected.is_empty());
    for rejection in rejected {
        assert!(rejection.sources.is_empty());
        assert!(
            rejection
                .violations
                .iter()
                .any(|tagged| matches!(tagged.violation, Violation::ModeNotListed))
        );
    }

    source.quirks = QuirkFlags::ACCEPT_UNLISTED_MODES;
    let configs = builder()
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;
    assert!(!configs.is_empty());
    assert!(configs.iter().all(|config| config.sources.is_empty()));
}

/// What the negotiation reports of a mode is the mode it checked: the repeated form of a
/// rejected one, and the timing an untimed one took.
#[test]
fn the_checked_mode_is_the_one_reported() {
    let cea = Cea861Capabilities::new(Cea861Flags::empty());
    let narrow = sink(vec![narrow_480i()], cea);
    let cable = CableCapabilities::unconstrained();
    let mut source = tmds_only_source();
    source.max_tmds_clock_khz = Limit::Known(1_000);
    let (_, rejected) =
        NegotiatorBuilder::default().negotiate_with_log(Inputs::new(&narrow, &source, &cable));
    assert!(!rejected.is_empty());
    assert!(rejected.iter().all(|r| r.mode.width == 1440));

    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(16, false)];
    let listed = sink(vec![svd(0, 16)], cea);
    let untimed = [VideoMode::new(1920, 1080, 60u16, false)];
    let source = tmds_only_source();
    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&untimed))
        .negotiate(Inputs::new(&listed, &source, &cable))
        .configs;
    assert!(!configs.is_empty());
    for config in configs {
        assert_eq!(config.resolved.mode().pixel_clock_khz, Some(148_500));
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
    }
}

/// 480i listed without a timing, then by a detailed timing in the unrepeated form and by
/// VIC 6's Short Video Descriptor, which alone says the VIC takes YCbCr 4:2:0. The untimed
/// entry is one mode with the detailed timing and not with the wide entry.
fn untimed_and_both_forms_of_480i() -> [VideoMode; 3] {
    let narrow = narrow_480i();
    let rate = narrow.refresh_rate.expect("a rate");
    let mut untimed = VideoMode::new(720, 480, rate, true);
    untimed.source = Some(ModeSource::Standard {
        place: None,
        index: 0,
        dmt_id: None,
    });
    [untimed, narrow, svd(0, 6)]
}

fn sink_of_480i() -> SinkCapabilities<'static> {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(6, false)];
    cea.y420_capability_map = Some(vec![0b0000_0001]);
    sink(untimed_and_both_forms_of_480i().to_vec(), cea)
}

/// The untimed entry, driven first here, takes the detailed timing and is 1440 wide, and
/// only then does the wide entry speak for it.
#[test]
fn a_negotiation_matches_the_driven_mode() {
    let [untimed, narrow, wide] = untimed_and_both_forms_of_480i();
    let sink = sink_of_480i();
    let configs = NegotiatorBuilder::default()
        .with_enumerator(DefaultEnumerator::new(SameTiming, ListOrder))
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    let taken: Vec<_> = configs
        .iter()
        .filter(|config| config.resolved.mode().source == untimed.source)
        .collect();
    assert!(!taken.is_empty());
    for config in taken {
        assert_eq!(config.resolved.mode().width, 1440);
        let named: Vec<ModeSource> = match config.resolved.color_encoding {
            ColorFormat::YCbCr420 => [wide.source].into_iter().flatten().collect(),
            _ => [narrow.source, wide.source].into_iter().flatten().collect(),
        };
        assert_eq!(
            sources_of(config),
            named,
            "{:?}",
            config.resolved.color_encoding
        );
    }
}

#[test]
fn the_probe_matches_the_driven_mode() {
    let [untimed, ..] = untimed_and_both_forms_of_480i();
    let sink = sink_of_480i();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let config = CandidateConfig::new(
        &untimed,
        ColorFormat::YCbCr420,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    let verdict = is_config_viable(Inputs::new(&sink, &source, &cable), &config);
    assert!(verdict.is_ok(), "{:?}", verdict.err());
}

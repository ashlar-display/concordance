//! Negotiation over a sink that declares one timing more than once.
//!
//! piaf keeps every declaration of a mode, so one timing can be listed by a detailed timing
//! descriptor (DTD), a Short Video Descriptor (SVD) and the YCbCr 4:2:0 Video Data Block
//! (Y420 VDB) at once, each with its own source. The sinks here are built with those
//! declarations.
#![cfg(any(feature = "alloc", feature = "std"))]

use concordance::{
    CableCapabilities, NegotiatorBuilder, SinkCapabilities, SourceCapabilities,
    sink_capabilities_from_display,
};
use display_types::cea861::{Cea861Capabilities, Cea861Flags, vic_to_mode};
use display_types::{
    ColorBitDepth, ColorFormat, DigitalColorEncoding, DisplayCapabilities, DtdArea, ModeSource,
    Vic, VideoMode,
};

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
fn sink(modes: Vec<VideoMode>, mut cea: Cea861Capabilities) -> SinkCapabilities {
    cea.flags = Cea861Flags::YCBCR_444;
    let mut caps = DisplayCapabilities::default();
    caps.digital_color_encoding = Some(DigitalColorEncoding::Rgb444YCbCr444);
    caps.color_bit_depth = Some(ColorBitDepth::Depth8);
    caps.supported_modes = modes;
    caps.set_extension_data(0x02, cea);
    let (sink, warnings) = sink_capabilities_from_display(&caps);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    sink
}

/// Asserts that negotiation accepts the sink's one timing in exactly the color encodings
/// `expected`.
fn assert_encodings(sink: &SinkCapabilities, expected: &[ColorFormat]) {
    let configs = NegotiatorBuilder::default().negotiate(
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::unconstrained(),
    );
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
#[ignore = "every declaration is still its own candidate"]
fn one_timing_declared_twice_is_ranked_once() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(16, false)];
    let sink = sink(vec![dtd(16), svd(0, 16)], cea);

    let configs = NegotiatorBuilder::default().negotiate(
        &sink,
        &SourceCapabilities::default(),
        &CableCapabilities::unconstrained(),
    );
    let mut seen = Vec::new();
    for config in &configs {
        let mut resolved = config.resolved.clone();
        resolved.mode.source = None;
        assert!(!seen.contains(&resolved), "offered twice: {resolved:?}");
        seen.push(resolved);
    }
    assert!(!seen.is_empty());
}

/// VIC 16 4:2:0-capable by the Capability Map: its timing takes all three encodings.
#[test]
#[ignore = "4:2:0 is still matched by whole-mode equality, source included"]
fn capable_vic_and_its_dtd_take_ycbcr420_too() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(16, false)];
    cea.y420_capability_map = vec![0b0000_0001];
    let sink = sink(vec![dtd(16), svd(0, 16)], cea);

    assert_encodings(&sink, &ALL_ENCODINGS);
}

/// VIC 16 in the Y420 VDB: a DTD of its timing does not lift the restriction.
#[test]
#[ignore = "4:2:0 is still matched by whole-mode equality, source included"]
fn dtd_of_a_ycbcr420_only_vic_takes_only_ycbcr420() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![16];
    let sink = sink(vec![dtd(16), y420_vdb(0, 16)], cea);

    assert_encodings(&sink, &[ColorFormat::YCbCr420]);
}

/// VIC 4 and VIC 69 share a timing. VIC 69 in the Y420 VDB restricts VIC 69 alone, so the
/// timing still takes RGB and YCbCr 4:4:4, as VIC 4.
#[test]
#[ignore = "4:2:0 is still matched by whole-mode equality, source included"]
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
#[ignore = "4:2:0 is still matched by whole-mode equality, source included"]
fn dtd_takes_the_lowest_listed_vics_restriction() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![69];
    let sink = sink(vec![dtd(4), y420_vdb(0, 69)], cea);

    assert_encodings(&sink, &[ColorFormat::YCbCr420]);
}

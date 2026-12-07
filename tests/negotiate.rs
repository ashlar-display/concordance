//! Integration tests for the concordance HDMI negotiation pipeline.
//!
//! Each test exercises the full `NegotiatorBuilder::default().negotiate()` pipeline
//! end-to-end, from capability construction through constraint checking and ranking.
//!
//! Gated on `alloc`/`std` because the negotiation pipeline is not available on
//! bare-metal no-alloc targets.
#![cfg(any(feature = "alloc", feature = "std"))]

use concordance::ranker::policy::NegotiationPolicy;
use concordance::{
    CableCapabilities, NegotiatorBuilder, SinkCapabilities, SourceCapabilities, SupportedModes,
    sink_capabilities_from_display,
};
use display_types::cea861::{Cea861Capabilities, Cea861Flags, HdmiForumFrl, HdmiForumSinkCap};
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, DigitalColorEncoding,
    DisplayCapabilities, ModeSource, RefreshRate, SyncDefinition, VideoMode,
};

// ── helpers ───────────────────────────────────────────────────────────────────

/// Builds a minimal `HdmiForumSinkCap` with only the FRL ceiling and TMDS rate set.
fn hf_sink(max_frl_rate: HdmiForumFrl, max_tmds_rate_mhz: u16) -> HdmiForumSinkCap {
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

/// Builds a `SinkCapabilities` with a specific mode list and color map.
fn sink_with_modes(modes: Vec<VideoMode>, color: ColorCapabilities) -> SinkCapabilities {
    let (supported_modes, _) = SupportedModes::from_vec(modes);
    let mut sink = SinkCapabilities::default();
    sink.supported_modes = supported_modes;
    sink.color_capabilities = color;
    sink
}

/// Color capabilities for RGB 8 bpc only.
fn rgb8() -> ColorCapabilities {
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    caps
}

/// Color capabilities for RGB 8/10/12 bpc and YCbCr 4:4:4 8/10/12 bpc.
fn rgb_deep_and_ycbcr444() -> ColorCapabilities {
    let deep = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = deep;
    caps.ycbcr444 = deep;
    caps
}

// ── tests ─────────────────────────────────────────────────────────────────────

/// A sink with no declared video modes produces no negotiated configurations.
#[test]
fn empty_sink_yields_no_configs() {
    let sink = SinkCapabilities::default();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default().negotiate(&sink, &source, &cable);

    assert!(
        configs.is_empty(),
        "expected no configs, got {}",
        configs.len()
    );
}

/// A simple TMDS-only setup with one mode and one supported color combination
/// produces exactly one accepted configuration.
#[test]
fn single_tmds_mode_accepted() {
    // Sink: 1080p@60, RGB 8 bpc only, no HF-SCDB (TMDS transport only).
    // Source: default — TMDS only, max_tmds_clock=0 (no source clock limit).
    // No limits anywhere → pixel clock ≈ 136 MHz passes through unchecked.
    let sink = sink_with_modes(vec![VideoMode::new(1920, 1080, 60u16, false)], rgb8());
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default().negotiate(&sink, &source, &cable);

    assert_eq!(configs.len(), 1, "exactly one config expected");
    let cfg = &configs[0];
    assert_eq!(cfg.resolved.mode.width, 1920);
    assert_eq!(cfg.resolved.mode.height, 1080);
    assert_eq!(
        cfg.resolved.mode.refresh_rate,
        Some(RefreshRate::from(60u16))
    );
    assert_eq!(cfg.resolved.color_encoding, ColorFormat::Rgb444);
    assert_eq!(
        cfg.resolved.frl_rate,
        HdmiForumFrl::NotSupported,
        "expected TMDS transport"
    );
    assert!(!cfg.resolved.dsc_required);
}

/// When the source TMDS clock ceiling is below the pixel clock of every mode,
/// all candidates are rejected and the result is empty.
#[test]
fn source_tmds_ceiling_rejects_all_modes() {
    // 1080p@60 RGB 8 bpc TMDS clock ≈ 136 MHz; source ceiling = 50 MHz → all rejected.
    let sink = sink_with_modes(vec![VideoMode::new(1920, 1080, 60u16, false)], rgb8());
    let mut source = SourceCapabilities::default();
    source.max_tmds_clock = 50_000; // 50 MHz — below 1080p@60 8 bpc TMDS clock
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default().negotiate(&sink, &source, &cable);

    assert!(
        configs.is_empty(),
        "expected no configs, got {}",
        configs.len()
    );
}

/// With a full HDMI 2.1 stack (FRL capable sink, source, and cable), the default
/// BEST_QUALITY policy places the native (highest-resolution) mode first.
#[test]
fn full_hdmi21_native_resolution_ranks_first() {
    // Modes: 1080p@60 (non-native) and 4K@60 (native — larger pixel area).
    let mut sink = sink_with_modes(
        vec![
            VideoMode::new(1920, 1080, 60u16, false),
            VideoMode::new(3840, 2160, 60u16, false),
        ],
        rgb8(),
    );
    // HDMI 2.1 HF-SCDB: FRL up to 12G4L; TMDS ceiling 600 MHz.
    sink.hdmi_forum = Some(hf_sink(HdmiForumFrl::Rate12Gbps4Lanes, 600));
    let mut source = SourceCapabilities::default();
    source.max_tmds_clock = 600_000;
    source.max_frl_rate = HdmiForumFrl::Rate12Gbps4Lanes;
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default().negotiate(&sink, &source, &cable);

    assert!(!configs.is_empty(), "expected at least one accepted config");
    assert_eq!(
        configs[0].resolved.mode.width, 3840,
        "BEST_QUALITY policy must place native (4K) resolution first"
    );
    assert_eq!(configs[0].resolved.mode.height, 2160);
    // Only RGB was declared in color_capabilities.
    for cfg in &configs {
        assert_eq!(
            cfg.resolved.color_encoding,
            ColorFormat::Rgb444,
            "unexpected encoding {:?}",
            cfg.resolved.color_encoding,
        );
    }
}

/// When the cable's FRL ceiling is lower than the source and sink, no accepted
/// configuration may use an FRL rate above that ceiling.
#[test]
fn cable_frl_ceiling_is_binding_constraint() {
    let mut sink = sink_with_modes(vec![VideoMode::new(1920, 1080, 60u16, false)], rgb8());
    sink.hdmi_forum = Some(hf_sink(HdmiForumFrl::Rate12Gbps4Lanes, 600));
    let mut source = SourceCapabilities::default();
    source.max_tmds_clock = 600_000;
    source.max_frl_rate = HdmiForumFrl::Rate12Gbps4Lanes;
    // Cable caps FRL at tier 3 (6G 4-lane); source and sink support up to tier 6.
    let mut cable = CableCapabilities::unconstrained();
    cable.max_frl_rate = HdmiForumFrl::Rate6Gbps4Lanes;

    let configs = NegotiatorBuilder::default().negotiate(&sink, &source, &cable);

    assert!(!configs.is_empty());
    for cfg in &configs {
        assert!(
            cfg.resolved.frl_rate <= HdmiForumFrl::Rate6Gbps4Lanes,
            "FRL rate {:?} exceeds the cable ceiling Rate6Gbps4Lanes",
            cfg.resolved.frl_rate,
        );
    }
}

/// BEST_PERFORMANCE policy places the higher-refresh-rate mode first when
/// all other criteria are equal.
#[test]
fn performance_policy_ranks_high_refresh_first() {
    // Two 1080p modes with different refresh rates; TMDS only (no FRL complication).
    // Both are "native" since there is no larger mode. High refresh wins as tiebreaker.
    let sink = sink_with_modes(
        vec![
            VideoMode::new(1920, 1080, 60u16, false),
            VideoMode::new(1920, 1080, 144u16, false),
        ],
        rgb8(),
    );
    let source = SourceCapabilities::default(); // TMDS only, no clock limit
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_policy(NegotiationPolicy::BEST_PERFORMANCE)
        .negotiate(&sink, &source, &cable);

    assert!(!configs.is_empty());
    assert_eq!(
        configs[0].resolved.mode.refresh_rate,
        Some(RefreshRate::from(144u16)),
        "BEST_PERFORMANCE should rank 144 Hz before 60 Hz",
    );
}

/// With deep-color support, the BEST_QUALITY policy prefers higher bit depth
/// over lower bit depth for the same color format.
#[test]
fn best_quality_prefers_higher_bit_depth() {
    // Sink: single 1080p mode, RGB 8/10/12 bpc.
    // BEST_QUALITY → prefer_color_fidelity → 12 bpc outranks 10 bpc outranks 8 bpc.
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    let sink = sink_with_modes(vec![VideoMode::new(1920, 1080, 60u16, false)], caps);
    // 1080p@60 12 bpc TMDS clock ≈ 204 MHz (pixel_clock × 6/4); supply 250 MHz headroom.
    let mut source = SourceCapabilities::default();
    source.max_tmds_clock = 250_000;
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_policy(NegotiationPolicy::BEST_QUALITY)
        .negotiate(&sink, &source, &cable);

    assert!(!configs.is_empty());
    assert_eq!(
        configs[0].resolved.bit_depth,
        ColorBitDepth::Depth12,
        "BEST_QUALITY should rank 12 bpc first, got {:?}",
        configs[0].resolved.bit_depth,
    );
}

/// When both RGB and YCbCr 4:4:4 are available at the same bit depth, BEST_QUALITY
/// ranks RGB first because it requires no colour-space conversion at the sink.
#[test]
fn best_quality_prefers_rgb_over_ycbcr444_at_same_depth() {
    let sink = sink_with_modes(
        vec![VideoMode::new(1920, 1080, 60u16, false)],
        rgb_deep_and_ycbcr444(),
    );
    // Supply enough TMDS headroom for all deep-color combinations at 1080p@60.
    let mut source = SourceCapabilities::default();
    source.max_tmds_clock = 300_000;
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_policy(NegotiationPolicy::BEST_QUALITY)
        .negotiate(&sink, &source, &cable);

    assert!(!configs.is_empty());
    assert_eq!(
        configs[0].resolved.color_encoding,
        ColorFormat::Rgb444,
        "BEST_QUALITY should prefer RGB over YCbCr 4:4:4; got {:?}",
        configs[0].resolved.color_encoding,
    );
}

// ── YCbCr 4:2:0 on a DTD that repeats a VIC ──────────────────────────────────
//
// Two EDIDs, each with a base-block DTD of 1920 × 1080p60 at 148.5 MHz (the timing of
// VIC 16) and a CTA block that declares VIC 16 4:2:0-capable or 4:2:0-only. The
// `DisplayCapabilities` below is what piaf 0.8.1 gives for them: the DTD is the only mode,
// sourced as the descriptor, while the 4:2:0 lists hold VIC 16's mode, sourced as the VIC.

/// The base block's DTD as piaf 0.8.1 decodes it.
fn dtd_1080p60() -> VideoMode {
    let mut m = VideoMode::new(1920, 1080, 60u16, false)
        .with_h_blank(280)
        .with_v_blank(45)
        .with_pixel_clock(148_500)
        .with_source(ModeSource::Dtd { block: 0, index: 0 });
    m.h_front_porch = 88;
    m.h_sync_width = 44;
    m.v_front_porch = 4;
    m.v_sync_width = 5;
    m.sync = Some(SyncDefinition::DigitalSeparate {
        v_sync_positive: true,
        h_sync_positive: true,
    });
    m
}

/// An HDMI sink taking RGB and YCbCr 4:4:4 at 8 bpc, its one mode the 1080p60 DTD, with
/// the CTA data `cea`.
fn sink_with_dtd_and_cta(mut cea: Cea861Capabilities) -> SinkCapabilities {
    cea.flags = Cea861Flags::YCBCR_444;
    let mut caps = DisplayCapabilities::default();
    caps.digital_color_encoding = Some(DigitalColorEncoding::Rgb444YCbCr444);
    caps.color_bit_depth = Some(ColorBitDepth::Depth8);
    caps.supported_modes = vec![dtd_1080p60()];
    caps.set_extension_data(0x02, cea);
    let (sink, warnings) = sink_capabilities_from_display(&caps);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    sink
}

/// Asserts that negotiation accepts the DTD in exactly the color encodings `expected`.
fn assert_dtd_encodings(sink: &SinkCapabilities, expected: &[ColorFormat]) {
    let configs = NegotiatorBuilder::default().negotiate(
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::unconstrained(),
    );
    let mut accepted: Vec<ColorFormat> = Vec::new();
    for c in &configs {
        assert_eq!(c.resolved.mode, dtd_1080p60());
        if !accepted.contains(&c.resolved.color_encoding) {
            accepted.push(c.resolved.color_encoding);
        }
    }
    assert!(
        accepted.len() == expected.len() && expected.iter().all(|e| accepted.contains(e)),
        "accepted {accepted:?}, expected {expected:?}"
    );
}

/// VIC 16 4:2:0-capable (Y420 Capability Map, bit 0): the DTD repeating it takes
/// YCbCr 4:2:0 as well as RGB and YCbCr 4:4:4. concordance 0.4.0 lost 4:2:0.
#[test]
fn dtd_of_ycbcr420_capable_vic_takes_ycbcr420() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.vics = vec![(16, false)];
    cea.y420_capability_map = vec![0b0000_0001];
    let sink = sink_with_dtd_and_cta(cea);

    assert_dtd_encodings(
        &sink,
        &[
            ColorFormat::Rgb444,
            ColorFormat::YCbCr444,
            ColorFormat::YCbCr420,
        ],
    );
}

/// VIC 16 4:2:0-only (Y420 Video Data Block): the DTD repeating it takes YCbCr 4:2:0
/// and nothing else. concordance 0.4.0 offered RGB and YCbCr 4:4:4, which the sink
/// declares it cannot take.
#[test]
fn dtd_of_ycbcr420_only_vic_takes_only_ycbcr420() {
    let mut cea = Cea861Capabilities::new(Cea861Flags::empty());
    cea.y420_vics = vec![16];
    let sink = sink_with_dtd_and_cta(cea);

    assert_dtd_encodings(&sink, &[ColorFormat::YCbCr420]);
}

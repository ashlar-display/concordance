use super::*;
use crate::engine::checks::{
    DviFrl, InvertedRange, RangeLimitScope, RangeRateComparison, ScdcRequirement, TmdsRateChoice,
    Ycbcr422Depth, Ycbcr422SdInterlaced, Ycbcr422SinkRate,
};
use crate::types::Limit;
use crate::types::sink::hdmi_sink as bare_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, Inputs, RuleOptions, SinkCapabilities, SourceCapabilities};
use alloc::string::ToString;
use display_types::cea861::{HdmiForumFrl, HdmiForumSinkCap, HdmiVsdb, HdmiVsdbFlags};
use display_types::{ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, VideoMode};

fn mode(refresh_rate: u16) -> VideoMode {
    VideoMode::new(1920, 1080, refresh_rate, false)
}

fn config(mode: &'_ VideoMode, encoding: ColorFormat, depth: ColorBitDepth) -> CandidateConfig<'_> {
    CandidateConfig {
        mode,
        declarations: crate::Declarations::of(mode),
        color_encoding: encoding,
        bit_depth: depth,
        link: display_types::LinkMode::Tmds,
    }
}

/// Sink with RGB 8 bpc and a 24–144 Hz refresh range.
fn typical_sink() -> SinkCapabilities<'static> {
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    caps.ycbcr420 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    SinkCapabilities {
        color_capabilities: caps,
        min_v_rate: Some(24),
        max_v_rate: Some(144),
        ..bare_sink()
    }
}

fn probe(
    sink: &SinkCapabilities<'_>,
    mode: &VideoMode,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> Result<(), alloc::vec::Vec<TaggedViolation<Violation>>> {
    is_config_viable(
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(mode, encoding, depth),
    )
    .map(|_| ())
    .map_err(crate::engine::Violations::into_vec)
}

#[test]
fn viable_config_accepted() {
    let m = mode(60);
    assert!(
        probe(
            &typical_sink(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8
        )
        .is_ok()
    );
}

#[test]
fn deep_color_accepted_when_supported() {
    let m = mode(60);
    assert!(
        probe(
            &typical_sink(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth10
        )
        .is_ok()
    );
    assert!(
        probe(
            &typical_sink(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth12
        )
        .is_ok()
    );
}

#[test]
fn unsupported_encoding_rejected() {
    let m = mode(60);
    let result = probe(
        &typical_sink(),
        &m,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth8,
    );
    assert!(
        result
            .unwrap_err()
            .iter()
            .any(|v| matches!(v.violation, Violation::ColorEncodingUnsupported))
    );
}

#[test]
fn unsupported_depth_rejected() {
    let m = mode(60);
    let result = probe(
        &typical_sink(),
        &m,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth16,
    );
    assert!(
        result
            .unwrap_err()
            .iter()
            .any(|v| matches!(v.violation, Violation::BitDepthUnsupported))
    );
}

#[test]
fn refresh_rate_out_of_range_rejected() {
    let m = mode(240);
    let result = probe(
        &typical_sink(),
        &m,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
    );
    assert!(
        result
            .unwrap_err()
            .iter()
            .any(|v| matches!(v.violation, Violation::RefreshRateOutOfRange { .. }))
    );
}

#[test]
fn multiple_violations_all_reported() {
    // Both encoding and depth are wrong; alloc mode collects all.
    let m = mode(240); // also out of range
    let violations = probe(
        &typical_sink(),
        &m,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth16,
    )
    .unwrap_err();
    assert!(
        violations
            .iter()
            .any(|v| matches!(v.violation, Violation::RefreshRateOutOfRange { .. }))
    );
    assert!(
        violations
            .iter()
            .any(|v| matches!(v.violation, Violation::ColorEncodingUnsupported))
    );
}

#[test]
fn no_refresh_bounds_skips_refresh_check() {
    // A sink with color capabilities declared but no refresh rate range
    // does not reject a config on timing grounds.
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    // It states 600 MHz on TMDS, so that the rate of 240 Hz is not what refuses it.
    let sink = SinkCapabilities {
        color_capabilities: caps,
        min_v_rate: None,
        max_v_rate: None,
        ..hdmi_sink(Some(600), None)
    };
    let m = mode(240);
    assert!(probe(&sink, &m, ColorFormat::Rgb444, ColorBitDepth::Depth8).is_ok());
}

// ── each setting of `RuleOptions` reaches its check ──────────────────────

/// What the probe says of `config` under the default rules and under `rules`: the
/// violations of each, none for a viable configuration.
fn under_both(
    sink: &SinkCapabilities<'_>,
    config: &CandidateConfig<'_>,
    rules: RuleOptions,
) -> [alloc::vec::Vec<alloc::string::String>; 2] {
    let source = SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate12Gbps4Lanes),
        ..tmds_only_source()
    };
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(sink, &source, &cable);
    [inputs, inputs.with_rules(&rules)].map(|inputs| match is_config_viable(inputs, config) {
        Ok(_) => alloc::vec::Vec::new(),
        Err(violations) => violations
            .into_vec()
            .iter()
            .map(ToString::to_string)
            .collect(),
    })
}

fn rgb8(mode: &VideoMode) -> CandidateConfig<'_> {
    config(mode, ColorFormat::Rgb444, ColorBitDepth::Depth8)
}

#[test]
fn the_probe_reads_the_refresh_rate_comparison() {
    // 144.6 Hz against a maximum of 144: 145 rounded, within 1 %.
    let mut fast = mode(144);
    fast.refresh_rate = Some(display_types::RefreshRate::fractional(723, 5));
    let [default, lenient] = under_both(
        &typical_sink(),
        &rgb8(&fast),
        RuleOptions::new().with_refresh_rate_comparison(RangeRateComparison::OnePercent),
    );
    assert_eq!(
        default,
        ["[refresh_rate_range] refresh rate 144.600 Hz outside sink range [24, 144] Hz"]
    );
    assert!(lenient.is_empty(), "{lenient:?}");
}

#[test]
fn the_probe_reads_the_inverted_range_rule() {
    let sink = SinkCapabilities {
        min_v_rate: Some(75),
        max_v_rate: Some(50),
        ..typical_sink()
    };
    let [default, sixty] = under_both(
        &sink,
        &rgb8(&mode(50)),
        RuleOptions::new().with_inverted_range(InvertedRange::SixtyHz),
    );
    assert!(default.is_empty(), "{default:?}");
    assert_eq!(
        sixty,
        ["[refresh_rate_range] refresh rate 50.000 Hz outside sink range [60, 60] Hz"]
    );
}

#[test]
fn the_probe_reads_the_refresh_rate_scope() {
    // A listed mode above the range.
    let listed = mode(240);
    let mut sink = typical_sink();
    // It states 600 MHz on TMDS, so that only the refresh rate can refuse the mode.
    sink.hdmi_vsdb = hdmi_sink(Some(600), None).hdmi_vsdb;
    sink.modes = crate::SinkModes::listed(core::slice::from_ref(&listed));
    let [default, all] = under_both(
        &sink,
        &rgb8(&listed),
        RuleOptions::new().with_refresh_rate_scope(RangeLimitScope::All),
    );
    assert!(default.is_empty(), "{default:?}");
    assert_eq!(
        all,
        ["[refresh_rate_range] refresh rate 240.000 Hz outside sink range [24, 144] Hz"]
    );
}

#[test]
fn the_probe_reads_the_pixel_clock_scope() {
    // A listed mode above the maximum pixel clock.
    let listed = mode(60).with_pixel_clock(148_500);
    let mut sink = typical_sink();
    sink.max_pixel_clock_mhz = Some(100);
    sink.modes = crate::SinkModes::listed(core::slice::from_ref(&listed));
    let [default, all] = under_both(
        &sink,
        &rgb8(&listed),
        RuleOptions::new().with_pixel_clock_scope(RangeLimitScope::All),
    );
    assert!(default.is_empty(), "{default:?}");
    assert_eq!(
        all,
        ["[pixel_clock_ceiling] pixel clock 148 MHz exceeds sink limit of 100 MHz"]
    );
}

/// A sink whose HDMI VSDB states `vsdb_mhz` and whose HDMI Forum block states `forum_mhz`,
/// without SCDC.
fn hdmi_sink(vsdb_mhz: Option<u16>, forum_mhz: Option<u16>) -> SinkCapabilities<'static> {
    SinkCapabilities {
        hdmi_vsdb: Some(HdmiVsdb::new(
            0,
            HdmiVsdbFlags::empty(),
            vsdb_mhz,
            None,
            None,
            None,
            None,
        )),
        hdmi_forum: forum_mhz.map(|mhz| forum(mhz, HdmiForumFrl::NotSupported)),
        ..typical_sink()
    }
}

/// An HDMI Forum block with these rates and nothing else.
fn forum(max_tmds_rate_mhz: u16, max_frl_rate: HdmiForumFrl) -> HdmiForumSinkCap {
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

/// 3840×2160 at 60 Hz, a 594 MHz pixel clock.
fn uhd60() -> VideoMode {
    mode(60).with_pixel_clock(594_000)
}

#[test]
fn the_probe_reads_the_scdc_requirement() {
    let [default, required] = under_both(
        &hdmi_sink(Some(600), None),
        &rgb8(&uhd60()),
        RuleOptions::new().with_scdc_requirement(ScdcRequirement::Above340Mhz),
    );
    assert!(default.is_empty(), "{default:?}");
    assert_eq!(
        required,
        ["[tmds_clock_ceiling] TMDS rate 594 MHz exceeds assumed sink limit of 340 MHz"]
    );
}

#[test]
fn the_probe_reads_the_ceiling_of_a_sink_that_states_no_rate() {
    let [default, unbounded] = under_both(
        &hdmi_sink(None, None),
        &rgb8(&uhd60()),
        RuleOptions::new().with_unstated_hdmi_tmds_mhz(None),
    );
    assert_eq!(
        default,
        ["[tmds_clock_ceiling] TMDS rate 594 MHz exceeds assumed sink limit of 340 MHz"]
    );
    assert!(unbounded.is_empty(), "{unbounded:?}");
}

#[test]
fn the_probe_reads_the_tmds_rate_choice() {
    let [default, nvidia] = under_both(
        &hdmi_sink(Some(600), Some(350)),
        &rgb8(&uhd60()),
        RuleOptions::new().with_tmds_rate_choice(TmdsRateChoice::Nvidia),
    );
    assert_eq!(
        default,
        ["[tmds_clock_ceiling] TMDS rate 594 MHz exceeds sink limit of 350 MHz"]
    );
    assert!(nvidia.is_empty(), "{nvidia:?}");
}

#[test]
fn the_probe_reads_the_sink_rate_of_ycbcr422() {
    let mut sink = hdmi_sink(Some(165), None);
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    sink.edid_version = Some(display_types::EdidVersion {
        version: 1,
        revision: 4,
    });
    sink.base_depth = Some(ColorBitDepth::Depth12);
    let driven = mode(60).with_pixel_clock(148_500);
    let [default, by_depth] = under_both(
        &sink,
        &config(&driven, ColorFormat::YCbCr422, ColorBitDepth::Depth12),
        RuleOptions::new().with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth),
    );
    assert!(default.is_empty(), "{default:?}");
    assert_eq!(
        by_depth,
        ["[tmds_clock_ceiling] TMDS rate 222.75 MHz exceeds sink limit of 165 MHz"]
    );
}

#[test]
fn the_probe_reads_the_sd_interlaced_rule_for_ycbcr422() {
    let mut sink = typical_sink();
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    let sd = VideoMode::new(720, 480, 60u16, true);
    let [default, refused] = under_both(
        &sink,
        &config(&sd, ColorFormat::YCbCr422, ColorBitDepth::Depth8),
        RuleOptions::new().with_ycbcr422_sd_interlaced(Ycbcr422SdInterlaced::Refused),
    );
    assert!(default.is_empty(), "{default:?}");
    assert_eq!(
        refused,
        ["[color_encoding] color encoding not supported by sink"]
    );
}

#[test]
fn the_probe_reads_the_depth_of_ycbcr422() {
    // A sink of an unknown EDID version that takes RGB at 8 bits only.
    let mut sink = typical_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8;
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    let [default, twelve] = under_both(
        &sink,
        &config(&mode(60), ColorFormat::YCbCr422, ColorBitDepth::Depth12),
        RuleOptions::new().with_ycbcr422_depth(Ycbcr422Depth::Twelve),
    );
    assert_eq!(default, ["[bit_depth] bit depth not supported by sink"]);
    assert!(twelve.is_empty(), "{twelve:?}");
}

#[test]
fn the_probe_reads_the_frl_rule_for_a_dvi_sink() {
    let sink = SinkCapabilities {
        interface: display_types::SinkInterface::Dvi,
        hdmi_forum: Some(forum(0, HdmiForumFrl::Rate12Gbps4Lanes)),
        ..typical_sink()
    };
    // 1080p60 with its blanking, on the slowest FRL rate.
    let timed = display_types::cea861::vic_to_mode(16).unwrap();
    let mut on_frl = rgb8(&timed);
    on_frl.link = display_types::LinkMode::Frl {
        rate: display_types::FrlRate::Rate3Gbps3Lanes,
        dsc: None,
    };
    let [default, as_stated] = under_both(
        &sink,
        &on_frl,
        RuleOptions::new().with_dvi_frl(DviFrl::AsStated),
    );
    assert_eq!(
        default,
        ["[frl_ceiling] FRL rate Rate3Gbps3Lanes exceeds sink limit of NotSupported"]
    );
    assert!(as_stated.is_empty(), "{as_stated:?}");
}

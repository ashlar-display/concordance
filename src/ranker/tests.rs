use alloc::boxed::Box;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use display_types::cea861::{HdmiForumFrl, vic_to_mode};
use display_types::{
    ColorBitDepth, ColorFormat, DisplayIdContainer, DisplayIdTiming, DscConfig, Eotf, FrlRate,
    LinkMode, ModeSource, RefreshRate, ResolvedDisplayConfig, SignalRange, SourceList, VideoMode,
    Vrr, VrrRange,
};

use crate::output::{config::NegotiatedConfig, trace::ReasoningTrace, warning::Warning};
use crate::ranker::policy::{FidelityOrder, NativeSize, NegotiationPolicy};
use crate::types::sink::hdmi_sink;
use crate::types::{SinkCapabilities, SinkModes, SinkPreference};

use crate::diagnostic::RankFacts;
use crate::engine::Warnings;
use crate::output::sources::PermittingSources;
use crate::output::trace::DecisionStep;
use crate::ranker::DefaultRanker;

use super::{
    ConfigRanker, NativeFrom, NativeSizeFound, Preference, Ranked, RankingContext,
    color_format_quality, compressed, order, pixel_area, size,
};

/// `config` as a ranker sees it.
fn seen(config: &NegotiatedConfig<Warning>) -> Ranked<'_> {
    Ranked::new(&config.resolved, config.warnings.facts())
}

/// The context of a list whose native size is `native`, for a sink preferring nothing.
fn context<'a>(policy: &'a NegotiationPolicy, native: &NativeSizeFound) -> RankingContext<'a> {
    RankingContext {
        policy,
        native: Some(*native),
        preferred: None,
    }
}

fn compare_configs(
    a: &NegotiatedConfig<Warning>,
    b: &NegotiatedConfig<Warning>,
    policy: &NegotiationPolicy,
    native: &NativeSizeFound,
) -> Ordering {
    DefaultRanker.compare(&seen(a), &seen(b), &context(policy, native))
}

fn record_preferences(
    config: &mut NegotiatedConfig<Warning>,
    policy: &NegotiationPolicy,
    native: &NativeSizeFound,
) {
    let ranked = Ranked::new(&config.resolved, config.warnings.facts());
    DefaultRanker.explain(&ranked, &context(policy, native), &mut config.trace);
}

fn frl_deprioritized(config: &NegotiatedConfig<Warning>, policy: &NegotiationPolicy) -> bool {
    super::frl_deprioritized(config.warnings.facts(), policy)
}

fn dsc(config: &NegotiatedConfig<Warning>) -> bool {
    compressed(&config.resolved)
}

/// The order of the negotiator, for a sink that states nothing.
fn rank(
    configs: Vec<NegotiatedConfig<Warning>>,
    policy: &NegotiationPolicy,
) -> Vec<NegotiatedConfig<Warning>> {
    rank_for_sink(configs, policy, &hdmi_sink())
}

fn rank_for_sink(
    configs: Vec<NegotiatedConfig<Warning>>,
    policy: &NegotiationPolicy,
    sink: &SinkCapabilities<'_>,
) -> Vec<NegotiatedConfig<Warning>> {
    order(&DefaultRanker, configs, policy, sink)
}

/// The native size of the accepted `configs`.
fn native_size(
    configs: &[NegotiatedConfig<Warning>],
    policy: &NegotiationPolicy,
    sink: Option<&SinkCapabilities<'_>>,
) -> ((u16, u16), NativeFrom) {
    let sink = sink.expect("a sink");
    let native = RankingContext::new(policy, sink, configs.iter().map(|c| &c.resolved))
        .native
        .expect("something accepted");
    (native.size, native.from)
}

fn mode(width: u16, height: u16) -> VideoMode {
    VideoMode::new(width, height, 60u16, false)
}

/// Builds a `NegotiatedConfig` with the given fields for use in ranking tests.
#[expect(
    clippy::too_many_arguments,
    reason = "one argument per field of the config under test"
)]
fn config(
    width: u16,
    height: u16,
    refresh_rate: u16,
    interlaced: bool,
    color_encoding: ColorFormat,
    bit_depth: ColorBitDepth,
    frl_rate: HdmiForumFrl,
    dsc_required: bool,
) -> NegotiatedConfig<Warning> {
    NegotiatedConfig {
        resolved: ResolvedDisplayConfig::new(
            VideoMode::new(width, height, refresh_rate, interlaced),
            color_encoding,
            bit_depth,
            link(frl_rate, dsc_required),
            SignalRange::Full,
        ),
        sources: PermittingSources::new(),
        warnings: Warnings::new(),
        trace: ReasoningTrace::new(),
    }
}

/// The link at `frl_rate`, TMDS for [`HdmiForumFrl::NotSupported`]. Compression needs FRL,
/// so a compressed one with no rate takes the lowest.
fn link(frl_rate: HdmiForumFrl, dsc: bool) -> LinkMode {
    match FrlRate::try_from(frl_rate) {
        Ok(rate) => LinkMode::Frl {
            rate,
            dsc: dsc.then(DscConfig::new),
        },
        Err(_) if dsc => LinkMode::Frl {
            rate: FrlRate::Rate3Gbps3Lanes,
            dsc: Some(DscConfig::new()),
        },
        Err(_) => LinkMode::Tmds,
    }
}

/// Shorthand for a typical 1080p60 progressive config with sensible defaults.
fn base() -> NegotiatedConfig<Warning> {
    config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    )
}

#[test]
fn color_format_quality_ordering() {
    // Full ordering: Rgb444 > YCbCr444 > YCbCr422 > YCbCr420.
    assert!(
        color_format_quality(ColorFormat::Rgb444) > color_format_quality(ColorFormat::YCbCr444)
    );
    assert!(
        color_format_quality(ColorFormat::YCbCr444) > color_format_quality(ColorFormat::YCbCr422)
    );
    assert!(
        color_format_quality(ColorFormat::YCbCr422) > color_format_quality(ColorFormat::YCbCr420)
    );
}

#[test]
fn color_format_quality_exact_values() {
    assert_eq!(color_format_quality(ColorFormat::Rgb444), 3);
    assert_eq!(color_format_quality(ColorFormat::YCbCr444), 2);
    assert_eq!(color_format_quality(ColorFormat::YCbCr422), 1);
    assert_eq!(color_format_quality(ColorFormat::YCbCr420), 0);
}

#[test]
fn pixel_area_multiplies_width_and_height() {
    assert_eq!(pixel_area(&mode(1920, 1080)), 1920 * 1080);
    assert_eq!(pixel_area(&mode(3840, 2160)), 3840 * 2160);
}

#[test]
fn pixel_area_zero_dimension() {
    assert_eq!(pixel_area(&mode(0, 1080)), 0);
    assert_eq!(pixel_area(&mode(1920, 0)), 0);
}

#[test]
fn pixel_area_does_not_overflow_u32() {
    // 65535 × 65535 = 4_294_836_225, which fits in u32 (max 4_294_967_295).
    let area = pixel_area(&mode(u16::MAX, u16::MAX));
    assert_eq!(area, u16::MAX as u32 * u16::MAX as u32);
}

// --- compare_configs ---

const NATIVE: NativeSizeFound = native((1920, 1080));

/// The largest accepted size as the native one.
const fn native(size: (u16, u16)) -> NativeSizeFound {
    NativeSizeFound::new(size, NativeFrom::Largest)
}

#[test]
fn dsc_penalized_ranks_lower() {
    let no_dsc = base();
    let with_dsc = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        true,
    );
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&no_dsc, &with_dsc, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&with_dsc, &no_dsc, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn dsc_not_penalized_under_performance() {
    // Under CompeteWhenVerified, a compressed configuration with no capacity warning competes.
    // Make DSC config have higher refresh to confirm it wins on refresh instead.
    let no_dsc = base(); // 60 Hz
    let with_dsc = config(
        1920,
        1080,
        120,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        true,
    );
    let policy = NegotiationPolicy::BEST_PERFORMANCE;

    // DSC config has higher refresh — it should rank first since DSC is not penalized.
    assert_eq!(
        compare_configs(&with_dsc, &no_dsc, &policy, &NATIVE),
        Ordering::Less
    );
}

#[test]
fn native_resolution_ranked_first() {
    let uhd = config(
        3840,
        2160,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let fhd = base();
    let native_pixels = native(size(uhd.resolved.mode())); // 4K is native
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&uhd, &fhd, &policy, &native_pixels),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&fhd, &uhd, &policy, &native_pixels),
        Ordering::Greater
    );
}

#[test]
fn native_resolution_equal_area_falls_through_to_next_criterion() {
    // Both configs share the same pixel area, so both are "native" and the
    // native-resolution criterion yields Equal. The next criterion (bit depth
    // under BEST_QUALITY) must then decide the order.
    let depth10 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10,
        HdmiForumFrl::NotSupported,
        false,
    );
    let depth8 = base();
    let policy = NegotiationPolicy::BEST_QUALITY; // prefer_native_resolution = true
    let native_pixels = NATIVE; // both configs match

    assert_eq!(
        compare_configs(&depth10, &depth8, &policy, &native_pixels),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&depth8, &depth10, &policy, &native_pixels),
        Ordering::Greater
    );
}

#[test]
fn color_fidelity_prefers_higher_depth() {
    let depth10 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10,
        HdmiForumFrl::NotSupported,
        false,
    );
    let depth8 = base();
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&depth10, &depth8, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&depth8, &depth10, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn color_fidelity_prefers_rgb_over_ycbcr444() {
    let rgb = base(); // Rgb444
    let ycbcr = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&rgb, &ycbcr, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&ycbcr, &rgb, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn color_fidelity_equal_depth_falls_through_to_format() {
    // Same bit depth; color format quality must break the tie under BEST_QUALITY.
    let rgb = base(); // Rgb444
    let ycbcr = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&rgb, &ycbcr, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&ycbcr, &rgb, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn color_fidelity_equal_depth_equal_format_falls_through_to_refresh() {
    // Same bit depth and color format; refresh rate must break the tie under BEST_QUALITY.
    let hz120 = config(
        1920,
        1080,
        120,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let hz60 = base();
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&hz120, &hz60, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&hz60, &hz120, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn color_fidelity_prefers_higher_refresh_as_tiebreak() {
    // Same depth and format; refresh rate breaks the tie under BEST_QUALITY.
    let hz120 = config(
        1920,
        1080,
        120,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let hz60 = base();
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&hz120, &hz60, &policy, &NATIVE),
        Ordering::Less
    );
}

#[test]
fn performance_prefers_high_refresh_over_depth() {
    // 120 Hz at 8-bit should beat 60 Hz at 10-bit under BEST_PERFORMANCE.
    let hz120_8bit = base(); // 60 Hz — swap in 120 Hz below
    let hz120 = config(
        1920,
        1080,
        120,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let hz60_10bit = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::BEST_PERFORMANCE;
    let _ = hz120_8bit;

    assert_eq!(
        compare_configs(&hz120, &hz60_10bit, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&hz60_10bit, &hz120, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn performance_equal_refresh_falls_through_to_depth() {
    // Same refresh rate; bit depth must break the tie under BEST_PERFORMANCE.
    let depth10 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10,
        HdmiForumFrl::NotSupported,
        false,
    );
    let depth8 = base();
    let policy = NegotiationPolicy::BEST_PERFORMANCE;

    assert_eq!(
        compare_configs(&depth10, &depth8, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&depth8, &depth10, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn performance_equal_refresh_equal_depth_falls_through_to_format() {
    // Same refresh rate and bit depth; color format quality must break the tie.
    let rgb = base(); // Rgb444
    let ycbcr = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::BEST_PERFORMANCE;

    assert_eq!(
        compare_configs(&rgb, &ycbcr, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&ycbcr, &rgb, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn power_saving_prefers_low_refresh() {
    let hz60 = base();
    let hz120 = config(
        1920,
        1080,
        120,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::POWER_SAVING;

    assert_eq!(
        compare_configs(&hz60, &hz120, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&hz120, &hz60, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn power_saving_prefers_low_depth() {
    let depth8 = base();
    let depth10 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::POWER_SAVING;

    assert_eq!(
        compare_configs(&depth8, &depth10, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&depth10, &depth8, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn power_saving_equal_refresh_falls_through_to_depth() {
    // Same refresh rate; lower bit depth must break the tie under POWER_SAVING.
    let depth8 = base();
    let depth10 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::POWER_SAVING;

    assert_eq!(
        compare_configs(&depth8, &depth10, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&depth10, &depth8, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn power_saving_equal_refresh_equal_depth_falls_through_to_format() {
    // Same refresh rate and bit depth; simpler color format must break the tie under POWER_SAVING.
    let y420 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::YCbCr420,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let rgb = base();
    let policy = NegotiationPolicy::POWER_SAVING;

    assert_eq!(
        compare_configs(&y420, &rgb, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&rgb, &y420, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn power_saving_prefers_simpler_format() {
    let y420 = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::YCbCr420,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let rgb = base();
    let policy = NegotiationPolicy::POWER_SAVING;

    assert_eq!(
        compare_configs(&y420, &rgb, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&rgb, &y420, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn progressive_before_interlaced() {
    let progressive = base();
    let interlaced = config(
        1920,
        1080,
        60,
        true,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&progressive, &interlaced, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&interlaced, &progressive, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn lower_frl_rate_tiebreak() {
    let low_frl = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::Rate3Gbps3Lanes,
        false,
    );
    let high_frl = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::Rate6Gbps3Lanes,
        false,
    );
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&low_frl, &high_frl, &policy, &NATIVE),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&high_frl, &low_frl, &policy, &NATIVE),
        Ordering::Greater
    );
}

#[test]
fn resolution_area_tiebreak() {
    // 1920×1200 has more pixels than 1920×1080; both are "non-native" (native = 4K here).
    let wider = config(
        1920,
        1200,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let narrower = base();
    let native_pixels = native((3840, 2160)); // 4K is native
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(
        compare_configs(&wider, &narrower, &policy, &native_pixels),
        Ordering::Less
    );
    assert_eq!(
        compare_configs(&narrower, &wider, &policy, &native_pixels),
        Ordering::Greater
    );
}

// --- record_preferences ---

fn has_preference(config: &NegotiatedConfig<Warning>, rule: &str) -> bool {
    config
        .trace.iter()
        .any(|step| matches!(step, DecisionStep::PreferenceApplied { preference } if preference.to_string() == rule))
}

#[test]
fn trace_records_dsc_penalty() {
    let mut c = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        true,
    );
    record_preferences(&mut c, &NegotiationPolicy::POWER_SAVING, &NATIVE);
    assert!(has_preference(&c, "DSC penalized"));
}

#[test]
fn trace_no_dsc_penalty_when_not_penalized() {
    let mut c = config(
        1920,
        1080,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        true,
    );
    record_preferences(&mut c, &NegotiationPolicy::BEST_PERFORMANCE, &NATIVE);
    assert!(!has_preference(&c, "DSC penalized"));
}

#[test]
fn trace_no_dsc_penalty_when_not_required() {
    let mut c = base(); // dsc_required=false
    record_preferences(&mut c, &NegotiationPolicy::BEST_QUALITY, &NATIVE);
    assert!(!has_preference(&c, "DSC penalized"));
}

#[test]
fn trace_records_native_resolution() {
    let mut c = base();
    record_preferences(&mut c, &NegotiationPolicy::BEST_QUALITY, &NATIVE); // pixel_area matches
    assert!(has_preference(&c, "native resolution preferred"));
}

#[test]
fn trace_no_native_resolution_when_not_native() {
    let mut c = base();
    record_preferences(
        &mut c,
        &NegotiationPolicy::BEST_QUALITY,
        &native((3840, 2160)),
    );
    assert!(!has_preference(&c, "native resolution preferred"));
}

#[test]
fn trace_no_native_resolution_when_not_preferred() {
    let mut c = base();
    let policy = NegotiationPolicy {
        prefer_native_resolution: false,
        ..NegotiationPolicy::BEST_QUALITY
    };
    record_preferences(&mut c, &policy, &NATIVE);
    assert!(!has_preference(&c, "native resolution preferred"));
}

#[test]
fn trace_records_color_fidelity_preferred() {
    let mut c = base();
    record_preferences(&mut c, &NegotiationPolicy::BEST_QUALITY, &NATIVE);
    assert!(has_preference(&c, "color fidelity preferred"));
}

#[test]
fn trace_records_high_refresh_preferred() {
    let mut c = base();
    record_preferences(&mut c, &NegotiationPolicy::BEST_PERFORMANCE, &NATIVE);
    assert!(has_preference(&c, "high refresh rate preferred"));
}

#[test]
fn trace_records_power_saving_ordering() {
    let mut c = base();
    record_preferences(&mut c, &NegotiationPolicy::POWER_SAVING, &NATIVE);
    assert!(has_preference(&c, "power saving ordering applied"));
}

#[test]
fn trace_records_progressive_mode() {
    let mut c = base(); // interlaced=false
    record_preferences(&mut c, &NegotiationPolicy::BEST_QUALITY, &NATIVE);
    assert!(has_preference(&c, "progressive mode preferred"));
}

#[test]
fn trace_no_progressive_step_for_interlaced() {
    let mut c = config(
        1920,
        1080,
        60,
        true,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    record_preferences(&mut c, &NegotiationPolicy::BEST_QUALITY, &NATIVE);
    assert!(!has_preference(&c, "progressive mode preferred"));
}

#[test]
fn equal_configs_returns_equal() {
    let a = base();
    let b = base();
    let policy = NegotiationPolicy::BEST_QUALITY;

    assert_eq!(compare_configs(&a, &b, &policy, &NATIVE), Ordering::Equal);
}

// --- the order of a list ---

#[test]
fn rank_empty_returns_empty() {
    let configs: Vec<NegotiatedConfig<Warning>> = Vec::new();
    let result = rank(configs, &NegotiationPolicy::BEST_QUALITY);
    assert!(result.is_empty());
}

#[test]
fn rank_single_config_appends_trace() {
    // A single config should be returned with preference steps recorded on its trace.
    let configs = alloc::vec![base()];
    let result = rank(configs, &NegotiationPolicy::BEST_QUALITY);
    assert_eq!(result.len(), 1);
    assert!(!result[0].trace.is_empty());
}

#[test]
fn rank_orders_multiple_configs() {
    // Three configs at the same resolution; expected order under BEST_QUALITY:
    // 1. 10-bit no DSC, 2. 8-bit no DSC, 3. 8-bit with DSC.
    // Submitted in reverse order to confirm sorting actually reorders them.
    let configs = alloc::vec![
        config(
            1920,
            1080,
            60,
            false,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::Rate3Gbps3Lanes,
            true
        ),
        base(),
        config(
            1920,
            1080,
            60,
            false,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth10,
            HdmiForumFrl::NotSupported,
            false
        ),
    ];
    let result = rank(configs, &NegotiationPolicy::BEST_QUALITY);

    assert_eq!(result[0].resolved.bit_depth, ColorBitDepth::Depth10);
    assert!(!dsc(&result[0]));
    assert_eq!(result[1].resolved.bit_depth, ColorBitDepth::Depth8);
    assert!(!dsc(&result[1]));
    assert!(dsc(&result[2]));
}

#[test]
fn rank_derives_native_pixels_from_accepted_set() {
    // The highest-resolution config in the set should be identified as native and
    // receive a "native resolution preferred" trace step; the lower-resolution config
    // should not — even though prefer_native_resolution is true for both.
    let uhd = config(
        3840,
        2160,
        60,
        false,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let fhd = base(); // 1920×1080

    let result = rank(alloc::vec![fhd, uhd], &NegotiationPolicy::BEST_QUALITY);

    // UHD is native, so it ranks first.
    assert_eq!(result[0].resolved.mode().width, 3840);

    // Only the native config should carry the native-resolution preference step.
    assert!(has_preference(&result[0], "native resolution preferred"));
    assert!(!has_preference(&result[1], "native resolution preferred"));
}

#[test]
fn rank_records_preferences_on_all_configs() {
    // Every returned config should have at least the quality-dimension step recorded,
    // regardless of its position in the ranked list.
    let configs = alloc::vec![
        config(
            1920,
            1080,
            60,
            false,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth10,
            HdmiForumFrl::NotSupported,
            false
        ),
        base(),
        config(
            1920,
            1080,
            60,
            false,
            ColorFormat::YCbCr420,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
            false
        ),
    ];
    let result = rank(configs, &NegotiationPolicy::BEST_QUALITY);

    for c in &result {
        assert!(has_preference(c, "color fidelity preferred"));
    }
}

// --- FRL capacity warnings ---

fn frl(depth: ColorBitDepth, rate: HdmiForumFrl) -> NegotiatedConfig<Warning> {
    config(
        3840,
        2160,
        60,
        false,
        ColorFormat::Rgb444,
        depth,
        rate,
        false,
    )
}

fn marginal() -> Warning {
    Warning::FrlCapacityMarginal {
        rate: FrlRate::Rate6Gbps4Lanes,
        deciding: crate::frl::Assumptions::MARGIN_TOLERANCE,
        shortfall: crate::frl::FrlShortfall::Borrow,
    }
}

fn unverified() -> Warning {
    Warning::FrlCapacityUnverified {
        rate: FrlRate::Rate6Gbps4Lanes,
        reason: crate::frl::FrlUnverified::NoBlanking,
    }
}

#[test]
fn presets_deprioritize_marginal_and_keep_unverified() {
    use crate::ranker::policy::FrlCandidateHandling::{Deprioritize, Keep};
    for p in [
        NegotiationPolicy::BEST_QUALITY,
        NegotiationPolicy::BEST_PERFORMANCE,
        NegotiationPolicy::POWER_SAVING,
    ] {
        assert_eq!((p.frl_marginal, p.frl_unverified), (Deprioritize, Keep));
    }
}

#[test]
fn marginal_frl_ranks_after_a_sure_config() {
    // 12-bit would rank first on colour fidelity; marginal, it goes after 10-bit.
    let mut deep = frl(ColorBitDepth::Depth12, HdmiForumFrl::Rate6Gbps4Lanes);
    deep.warnings.push(marginal());
    let sure = frl(ColorBitDepth::Depth10, HdmiForumFrl::Rate6Gbps4Lanes);
    let policy = NegotiationPolicy::BEST_QUALITY;
    assert_eq!(
        compare_configs(&sure, &deep, &policy, &NATIVE),
        Ordering::Less
    );

    let ranked = rank(Vec::from([deep, sure]), &policy);
    assert_eq!(ranked[0].resolved.bit_depth, ColorBitDepth::Depth10);
    assert!(ranked[1].trace.iter().any(|s| matches!(
        s,
        DecisionStep::PreferenceApplied {
            preference: Preference::FrlDeprioritized
        }
    )));
    assert!(!ranked[0].trace.iter().any(|s| matches!(
        s,
        DecisionStep::PreferenceApplied {
            preference: Preference::FrlDeprioritized
        }
    )));
}

#[test]
fn kept_warnings_rank_as_usual() {
    let mut policy = NegotiationPolicy::BEST_QUALITY;
    policy.frl_marginal = crate::ranker::policy::FrlCandidateHandling::Keep;
    let mut deep = frl(ColorBitDepth::Depth12, HdmiForumFrl::Rate6Gbps4Lanes);
    deep.warnings.push(marginal());
    let sure = frl(ColorBitDepth::Depth10, HdmiForumFrl::Rate6Gbps4Lanes);
    assert_eq!(
        compare_configs(&deep, &sure, &policy, &NATIVE),
        Ordering::Less
    );
}

#[test]
fn unverified_is_kept_by_default_and_can_be_deprioritized() {
    let mut deep = frl(ColorBitDepth::Depth12, HdmiForumFrl::Rate6Gbps4Lanes);
    deep.warnings.push(unverified());
    let sure = frl(ColorBitDepth::Depth10, HdmiForumFrl::Rate6Gbps4Lanes);
    let mut policy = NegotiationPolicy::BEST_QUALITY;
    assert_eq!(
        compare_configs(&deep, &sure, &policy, &NATIVE),
        Ordering::Less
    );
    policy.frl_unverified = crate::ranker::policy::FrlCandidateHandling::Deprioritize;
    assert_eq!(
        compare_configs(&sure, &deep, &policy, &NATIVE),
        Ordering::Less
    );
}

#[test]
fn dsc_penalty_comes_before_the_frl_criterion() {
    // Under UncompressedFirst a marginal non-DSC config still ranks before a sure DSC one, and
    // under CompeteWhenVerified before an unverified one.
    let mut marginal_frl = frl(ColorBitDepth::Depth10, HdmiForumFrl::Rate6Gbps4Lanes);
    marginal_frl.warnings.push(marginal());
    let mut dsc = frl(ColorBitDepth::Depth10, HdmiForumFrl::Rate6Gbps4Lanes);
    dsc.resolved.link = link(HdmiForumFrl::Rate6Gbps4Lanes, true);
    assert_eq!(
        compare_configs(
            &marginal_frl,
            &dsc,
            &NegotiationPolicy::POWER_SAVING,
            &NATIVE
        ),
        Ordering::Less
    );
    let policy = NegotiationPolicy::BEST_QUALITY;
    assert_eq!(
        compare_configs(&marginal_frl, &dsc, &policy, &NATIVE),
        Ordering::Greater,
        "a sure compressed one competes"
    );
    dsc.warnings.push(unverified());
    assert_eq!(
        compare_configs(&marginal_frl, &dsc, &policy, &NATIVE),
        Ordering::Less
    );
}

#[test]
fn performance_equal_quality_falls_through_to_progressive() {
    // Same refresh rate, bit depth and color format: the performance criteria are all
    // equal, so the progressive-before-interlaced tiebreak decides.
    let progressive = base();
    let interlaced = config(
        1920,
        1080,
        60,
        true,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::BEST_PERFORMANCE;
    assert_eq!(
        compare_configs(&progressive, &interlaced, &policy, &NATIVE),
        Ordering::Less
    );
}

#[test]
fn power_saving_equal_quality_falls_through_to_progressive() {
    // As above, under the power saving policy.
    let progressive = base();
    let interlaced = config(
        1920,
        1080,
        60,
        true,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let policy = NegotiationPolicy::POWER_SAVING;
    assert_eq!(
        compare_configs(&progressive, &interlaced, &policy, &NATIVE),
        Ordering::Less
    );
}

/// Audio the link does not carry ranks as a marginal rate does, once where a configuration
/// has both; reduced audio deprioritizes nothing for the rate, and moves a configuration only
/// as a request not met.
#[test]
fn audio_the_link_does_not_carry_ranks_as_marginal() {
    use crate::ranker::policy::FrlCandidateHandling::{Deprioritize, Keep};

    let exceeds = || Warning::AudioExceedsLink {
        rate: FrlRate::Rate6Gbps4Lanes,
        fits: None,
    };
    let cut = |unmet| Warning::AudioReduced {
        load: crate::frl::AudioLoad::BASIC,
        unmet,
    };
    let reduced = || cut(false);
    let with = |warnings: Vec<Warning>| {
        let mut cfg = frl(ColorBitDepth::Depth10, HdmiForumFrl::Rate6Gbps4Lanes);
        warnings
            .into_iter()
            .for_each(|warning| cfg.warnings.push(warning));
        cfg
    };
    let mut policy = NegotiationPolicy::BEST_QUALITY;
    policy.frl_marginal = Deprioritize;
    assert!(frl_deprioritized(&with(Vec::from([exceeds()])), &policy));
    assert!(!frl_deprioritized(&with(Vec::from([reduced()])), &policy));
    assert_eq!(
        compare_configs(
            &with(Vec::from([exceeds()])),
            &with(Vec::from([exceeds(), marginal()])),
            &policy,
            &NATIVE
        ),
        Ordering::Equal
    );
    assert_eq!(
        compare_configs(
            &with(Vec::from([reduced()])),
            &with(Vec::new()),
            &policy,
            &NATIVE
        ),
        Ordering::Equal
    );
    assert!(!frl_deprioritized(&with(Vec::from([cut(true)])), &policy));
    assert_eq!(
        compare_configs(
            &with(Vec::from([cut(true)])),
            &with(Vec::new()),
            &policy,
            &NATIVE
        ),
        Ordering::Greater,
        "the audio asked for is not met"
    );
    policy.frl_marginal = Keep;
    assert!(!frl_deprioritized(&with(Vec::from([exceeds()])), &policy));
}

#[test]
fn a_warning_other_than_frl_capacity_does_not_deprioritize() {
    use crate::ranker::policy::FrlCandidateHandling::Deprioritize;
    let mut cfg = base();
    cfg.warnings.push(Warning::CableBandwidthMarginal);
    let mut policy = NegotiationPolicy::BEST_QUALITY;
    policy.frl_marginal = Deprioritize;
    policy.frl_unverified = Deprioritize;
    assert!(!frl_deprioritized(&cfg, &policy));
}

// ── native size ───────────────────────────────────────────────────────────

const HD: (u16, u16) = (1920, 1080);
const QHD: (u16, u16) = (2560, 1440);
const UHD: (u16, u16) = (3840, 2160);
const DCI: (u16, u16) = (4096, 2160);

/// The 60 Hz mode of a size, with its full timing where the size is a CE format's, as a
/// parser gives it: the VIC lookup needs the blanking.
fn timed(size: (u16, u16)) -> VideoMode {
    let vic = match size {
        HD => 16,
        UHD => 97,
        DCI => 102,
        (width, height) => return mode(width, height),
    };
    vic_to_mode(vic).unwrap()
}

/// Accepted configurations at 60 Hz, one per size.
fn accepted(sizes: &[(u16, u16)]) -> Vec<NegotiatedConfig<Warning>> {
    sizes
        .iter()
        .map(|&(width, height)| {
            let mut c = base();
            c.resolved = c.resolved.with_mode(timed((width, height)));
            c
        })
        .collect()
}

/// `value`, kept for the whole test run: what a sink built by a helper borrows.
fn keep<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

/// `sink` listing `modes`, the DisplayID data marking each preferred: each entry gets a
/// DisplayID source of its own, and the marks name them.
fn marking(
    mut sink: SinkCapabilities<'static>,
    mut modes: Vec<VideoMode>,
) -> SinkCapabilities<'static> {
    let mut marks = SourceList::new();
    for (index, mode) in (0u8..).zip(&mut modes) {
        let source = displayid_source(index);
        mode.source = Some(source);
        assert!(marks.push(source));
    }
    sink.modes = SinkModes::listed(modes.leak());
    sink.preference.displayid_preferred = marks;
    sink
}

fn displayid_source(index: u8) -> ModeSource {
    ModeSource::DisplayId {
        block: 1,
        container: DisplayIdContainer::Section,
        timing: DisplayIdTiming::TypeI,
        index,
        code: None,
    }
}

/// The marked modes are the listed ones whose source is marked, in the list's order.
#[test]
fn the_marked_modes_are_those_with_a_marked_source() {
    let listed = |index: u8, mut mode: VideoMode| {
        mode.source = Some(displayid_source(index));
        mode
    };
    let modes = [
        listed(2, mode(1280, 720)),
        mode(1920, 1080),
        listed(1, mode(2560, 1440)),
        listed(0, mode(3840, 2160)),
    ];
    let mut marks = SourceList::new();
    marks.push(displayid_source(0));
    marks.push(displayid_source(2));
    let sink = SinkCapabilities {
        modes: SinkModes::listed(&modes),
        preference: SinkPreference::new().with_displayid_preferred(marks),
        ..hdmi_sink()
    };
    let marked: Vec<_> = super::native::displayid_preferred(&sink)
        .map(size)
        .collect();
    assert_eq!(marked, [(1280, 720), (3840, 2160)]);
}

/// A sink that states `preferred` and `stated` of its native size.
fn stating(preferred: Option<(u16, u16)>, stated: Option<(u16, u16)>) -> SinkCapabilities<'static> {
    SinkCapabilities {
        preference: SinkPreference::new()
            .with_preferred(preferred.map(|size| keep(timed(size))))
            .with_native(stated),
        ..hdmi_sink()
    }
}

fn native_of(
    sizes: &[(u16, u16)],
    setting: NativeSize,
    sink: &SinkCapabilities<'_>,
) -> ((u16, u16), NativeFrom) {
    let mut policy = NegotiationPolicy::BEST_QUALITY;
    policy.native_size = setting;
    native_size(&accepted(sizes), &policy, Some(sink))
}

#[test]
fn derived_native_size_is_the_stated_one_where_accepted() {
    let sink = stating(Some(UHD), Some(QHD));
    assert_eq!(
        native_of(&[HD, QHD, UHD], NativeSize::Derived, &sink),
        (QHD, NativeFrom::Stated)
    );
    assert_eq!(
        native_of(&[HD, UHD], NativeSize::Derived, &sink),
        (UHD, NativeFrom::Preferred)
    );
}

#[test]
fn derived_native_size_follows_the_preferred_mode() {
    // A 1440p monitor that also takes 2160p; 1440p is no CE format.
    assert_eq!(
        native_of(
            &[HD, QHD, UHD],
            NativeSize::Derived,
            &stating(Some(QHD), None)
        ),
        (QHD, NativeFrom::Preferred)
    );
    // A 3840-wide panel that also takes 4096, which is of another picture aspect.
    assert_eq!(
        native_of(
            &[HD, UHD, DCI],
            NativeSize::Derived,
            &stating(Some(UHD), None)
        ),
        (UHD, NativeFrom::Preferred)
    );
}

#[test]
fn derived_native_size_counts_a_larger_ce_format_of_the_same_aspect() {
    // A 4K television whose preferred mode is 1080p.
    assert_eq!(
        native_of(
            &[HD, UHD, DCI],
            NativeSize::Derived,
            &stating(Some(HD), None)
        ),
        (UHD, NativeFrom::LargerCeFormat)
    );
}

#[test]
fn derived_native_size_is_the_largest_without_an_accepted_statement() {
    for sink in [stating(None, None), stating(Some(UHD), Some(UHD))] {
        assert_eq!(
            native_of(&[HD, QHD], NativeSize::Derived, &sink),
            (QHD, NativeFrom::Largest)
        );
    }
}

#[test]
fn native_size_settings() {
    let sink = stating(Some(HD), Some(QHD));
    assert_eq!(
        native_of(&[HD, QHD, UHD], NativeSize::LargestAccepted, &sink),
        (UHD, NativeFrom::Largest)
    );
    assert_eq!(
        native_of(&[HD, QHD, UHD], NativeSize::Preferred, &sink),
        (HD, NativeFrom::Preferred)
    );
    assert_eq!(
        native_of(&[QHD, UHD], NativeSize::Preferred, &sink),
        (UHD, NativeFrom::Largest)
    );
}

#[test]
fn the_context_reads_the_sink() {
    let sink = stating(Some(QHD), None);
    let policy = NegotiationPolicy::BEST_QUALITY;
    let first = |ranked: Vec<NegotiatedConfig<Warning>>| ranked[0].resolved.mode().width;
    let configs = || accepted(&[HD, QHD, UHD]);
    assert_eq!(
        first(rank(configs(), &policy)),
        UHD.0,
        "a sink that states nothing"
    );
    assert_eq!(first(rank_for_sink(configs(), &policy, &sink)), QHD.0);
}

// ── default order ─────────────────────────────────────────────────────────

/// An accepted configuration of a progressive or interlaced mode, uncompressed, on TMDS.
fn entry(
    (width, height): (u16, u16),
    hz: u16,
    interlaced: bool,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> NegotiatedConfig<Warning> {
    config(
        width,
        height,
        hz,
        interlaced,
        encoding,
        depth,
        HdmiForumFrl::NotSupported,
        false,
    )
}

fn rgb8(size: (u16, u16), hz: u16) -> NegotiatedConfig<Warning> {
    entry(size, hz, false, ColorFormat::Rgb444, ColorBitDepth::Depth8)
}

/// A sink preferring the progressive mode of `size` at `hz`, stating its native size.
fn preferring(size: (u16, u16), hz: u16) -> SinkCapabilities<'static> {
    SinkCapabilities {
        preference: SinkPreference::new()
            .with_preferred(Some(keep(VideoMode::new(size.0, size.1, hz, false))))
            .with_native(Some(size)),
        ..hdmi_sink()
    }
}

/// Size, refresh rate, scan, encoding and depth of an entry.
type Entry = ((u16, u16), u32, bool, ColorFormat, ColorBitDepth);

/// The entries in ranked order.
fn ranked(
    configs: Vec<NegotiatedConfig<Warning>>,
    policy: &NegotiationPolicy,
    sink: &SinkCapabilities<'_>,
) -> Vec<Entry> {
    rank_for_sink(configs, policy, sink)
        .iter()
        .map(|c| {
            let mode = &c.resolved.mode();
            (
                size(mode),
                mode.refresh_rate.unwrap().rounded_hz(),
                mode.is_interlaced(),
                c.resolved.color_encoding,
                c.resolved.bit_depth,
            )
        })
        .collect()
}

/// The sizes and rates only.
fn timings(
    configs: Vec<NegotiatedConfig<Warning>>,
    sink: &SinkCapabilities<'_>,
) -> Vec<((u16, u16), u32)> {
    ranked(configs, &NegotiationPolicy::BEST_QUALITY, sink)
        .into_iter()
        .map(|(size, hz, ..)| (size, hz))
        .collect()
}

/// Today's order, by the three settings that keep it.
fn earlier() -> NegotiationPolicy {
    NegotiationPolicy {
        native_size: NativeSize::LargestAccepted,
        prefer_preferred_refresh: false,
        fidelity_order: FidelityOrder::DepthFirst,
        ..NegotiationPolicy::BEST_QUALITY
    }
}

#[test]
fn taller_sizes_follow_the_others_smallest_first() {
    let configs = [(5120, 2880), HD, (3840, 2160), QHD, (1280, 720)].map(|s| rgb8(s, 60));
    assert_eq!(
        timings(configs.into(), &preferring(QHD, 60)),
        [
            (QHD, 60),
            (HD, 60),
            ((1280, 720), 60),
            (UHD, 60),
            ((5120, 2880), 60)
        ]
    );
}

#[test]
fn the_preferred_refresh_rate_orders_within_a_size_class() {
    // A 4096x2160 listed at 24 Hz only stays behind the native size, and 640x480 at 75 Hz
    // behind 1080p at 60.
    let configs = vec![
        rgb8((640, 480), 75),
        rgb8(HD, 60),
        rgb8(DCI, 24),
        rgb8(UHD, 30),
        rgb8(UHD, 60),
    ];
    assert_eq!(
        timings(configs, &preferring(UHD, 60)),
        [(UHD, 60), (UHD, 30), (HD, 60), ((640, 480), 75), (DCI, 24)]
    );
}

#[test]
fn the_preferred_refresh_rate_is_a_threshold() {
    let configs = vec![rgb8(QHD, 60), rgb8(QHD, 50), rgb8(QHD, 144)];
    assert_eq!(
        timings(configs, &preferring(QHD, 60)),
        [(QHD, 144), (QHD, 60), (QHD, 50)]
    );
}

#[test]
fn an_interlaced_mode_does_not_meet_a_progressive_preference() {
    let configs = vec![
        entry(HD, 60, true, ColorFormat::Rgb444, ColorBitDepth::Depth8),
        rgb8(HD, 50),
    ];
    assert_eq!(
        ranked(
            configs,
            &NegotiationPolicy::BEST_QUALITY,
            &preferring(HD, 60)
        )
        .first()
        .map(|c| (c.1, c.2)),
        Some((50, false))
    );
}

#[test]
fn a_larger_size_no_taller_leads_a_faster_smaller_one() {
    let configs = vec![rgb8((1280, 720), 120), rgb8((1600, 900), 60), rgb8(HD, 60)];
    assert_eq!(
        timings(configs, &preferring(HD, 60)),
        [(HD, 60), ((1600, 900), 60), ((1280, 720), 120)]
    );
}

#[test]
fn desktop_fidelity_puts_format_and_rate_before_depth() {
    use ColorBitDepth::{Depth8, Depth12};
    use ColorFormat::{Rgb444, YCbCr422};
    let configs = || {
        vec![
            entry(UHD, 60, false, YCbCr422, Depth12),
            entry(UHD, 30, false, Rgb444, Depth12),
            entry(UHD, 60, false, Rgb444, Depth8),
        ]
    };
    let order = |policy: &NegotiationPolicy| -> Vec<(u32, ColorFormat)> {
        ranked(configs(), policy, &preferring(UHD, 60))
            .into_iter()
            .map(|c| (c.1, c.3))
            .collect()
    };
    assert_eq!(
        order(&NegotiationPolicy::BEST_QUALITY),
        [(60, Rgb444), (60, YCbCr422), (30, Rgb444)]
    );
    assert_eq!(
        order(&earlier()),
        [(30, Rgb444), (60, YCbCr422), (60, Rgb444)]
    );
}

#[test]
fn high_refresh_takes_progressive_right_after_the_rate() {
    let configs = || {
        vec![
            entry(HD, 60, true, ColorFormat::Rgb444, ColorBitDepth::Depth12),
            rgb8(HD, 60),
        ]
    };
    let interlaced_first =
        |policy: &NegotiationPolicy| ranked(configs(), policy, &hdmi_sink())[0].2;
    let mut policy = NegotiationPolicy::BEST_PERFORMANCE;
    assert!(!interlaced_first(&policy));
    policy.fidelity_order = FidelityOrder::DepthFirst;
    assert!(interlaced_first(&policy));
}

#[test]
fn the_earlier_settings_keep_a_taller_size_among_the_others() {
    // 5120x1440 has the largest area, so it is the largest accepted; 1920x2160 is taller
    // and has fewer pixels.
    let configs = || {
        vec![
            rgb8((1920, 2160), 60),
            rgb8(QHD, 60),
            rgb8((5120, 1440), 60),
        ]
    };
    let sink = preferring((5120, 1440), 60);
    let sizes = |policy: &NegotiationPolicy| -> Vec<(u16, u16)> {
        ranked(configs(), policy, &sink)
            .into_iter()
            .map(|c| c.0)
            .collect()
    };
    assert_eq!(
        sizes(&NegotiationPolicy::BEST_QUALITY),
        [(5120, 1440), QHD, (1920, 2160)]
    );
    // All three tie on everything but size under the earlier settings.
    assert_eq!(sizes(&earlier()), [(5120, 1440), (1920, 2160), QHD]);
}

#[test]
fn every_size_of_the_largest_pixel_count_is_native() {
    // 1920x1440 and 2560x1080 are both 2,764,800 pixels.
    let configs = || vec![rgb8((2560, 1080), 50), rgb8((1920, 1440), 60)];
    for policy in [NegotiationPolicy::BEST_QUALITY, earlier()] {
        assert_eq!(
            ranked(configs(), &policy, &hdmi_sink())
                .iter()
                .map(|c| c.0)
                .collect::<Vec<_>>(),
            [(1920, 1440), (2560, 1080)]
        );
    }
}

#[test]
fn the_trace_says_where_the_native_size_came_from() {
    let sink = preferring(HD, 60);
    let mut stating = sink;
    stating.preference.native = Some(HD);
    let mut preferred_only = sink;
    preferred_only.preference.native = None;
    let larger_ce = self::stating(Some(HD), None);
    let displayid = marking(preferring(QHD, 60), vec![timed(UHD)]);
    let mut displayid_only = displayid;
    displayid_only.preference.native = None;

    for (sink, size, expected) in [
        (
            &stating,
            HD,
            "native size 1920x1080: the sink's stated native size",
        ),
        (
            &preferred_only,
            HD,
            "native size 1920x1080: the sink's preferred mode",
        ),
        (
            &larger_ce,
            UHD,
            "native size 3840x2160: a larger CE format than the sink's preferred mode",
        ),
        (
            &displayid_only,
            UHD,
            "native size 3840x2160: a mode the sink's DisplayID marks preferred",
        ),
        (
            &hdmi_sink(),
            UHD,
            "native size 3840x2160: the largest accepted",
        ),
    ] {
        let configs = vec![rgb8(HD, 60), {
            let mut c = base();
            c.resolved = c.resolved.with_mode(timed(UHD));
            c
        }];
        let ranked = rank_for_sink(configs, &NegotiationPolicy::BEST_QUALITY, sink);
        assert_eq!(size_of(&ranked[0]), size);
        assert!(has_preference(&ranked[0], expected), "{expected}");
    }
}

fn size_of(c: &NegotiatedConfig<Warning>) -> (u16, u16) {
    size(c.resolved.mode())
}

#[test]
fn a_stated_native_size_is_one_size_not_its_pixel_count() {
    // 1920x1440 and 2560x1080 are both 2,764,800 pixels.
    let sink = self::stating(None, Some((2560, 1080)));
    assert_eq!(
        timings(vec![rgb8((1920, 1440), 60), rgb8((2560, 1080), 50)], &sink),
        [((2560, 1080), 50), ((1920, 1440), 60)]
    );
}

#[test]
fn without_native_resolution_preferred_size_does_not_order_other_sizes() {
    let policy = NegotiationPolicy {
        prefer_native_resolution: false,
        ..NegotiationPolicy::BEST_QUALITY
    };
    let configs = vec![rgb8(HD, 60), rgb8((1280, 720), 120), rgb8(UHD, 60)];
    let order: Vec<_> = ranked(configs, &policy, &preferring(UHD, 60))
        .into_iter()
        .map(|c| c.0)
        .collect();
    assert_eq!(order, [(1280, 720), UHD, HD]);
}

#[test]
fn the_preferred_refresh_is_not_traced_when_not_preferred() {
    let policy = NegotiationPolicy::BEST_PERFORMANCE;
    let ranked = rank_for_sink(vec![rgb8(HD, 60)], &policy, &preferring(HD, 60));
    assert!(!has_preference(
        &ranked[0],
        "at least the preferred refresh rate"
    ));
}

#[test]
fn a_larger_displayid_preferred_mode_sets_the_native_size() {
    // A 4K television whose base block states 1440p, which is no CE format.
    let mut sink = marking(stating(Some(QHD), None), vec![timed(UHD)]);
    let derived = |sizes: &[(u16, u16)], sink: &SinkCapabilities<'_>| {
        native_of(sizes, NativeSize::Derived, sink)
    };
    assert_eq!(
        derived(&[HD, QHD, UHD], &sink),
        (UHD, NativeFrom::DisplayIdPreferred)
    );
    // Not accepted: the base block's.
    assert_eq!(derived(&[HD, QHD], &sink), (QHD, NativeFrom::Preferred));
    // A smaller one does not shrink the size, and one alone is enough.
    sink = marking(sink, vec![timed(HD)]);
    assert_eq!(
        derived(&[HD, QHD, UHD], &sink),
        (QHD, NativeFrom::Preferred)
    );
    sink.preference.preferred = None;
    assert_eq!(
        derived(&[HD, QHD, UHD], &sink),
        (HD, NativeFrom::DisplayIdPreferred)
    );
}

#[test]
fn a_taller_size_says_why_it_was_moved_back() {
    let rule = "moved back as taller than the native size 2560x1440: the sink's stated native size";
    let ranked = rank_for_sink(
        vec![rgb8(UHD, 60), rgb8(QHD, 60), rgb8(HD, 60)],
        &NegotiationPolicy::BEST_QUALITY,
        &preferring(QHD, 60),
    );
    let said: Vec<_> = ranked
        .iter()
        .map(|c| (size_of(c), has_preference(c, rule)))
        .collect();
    assert_eq!(said, [(QHD, false), (HD, false), (UHD, true)]);
}

#[test]
fn the_preferred_refresh_rate_is_compared_in_whole_hertz() {
    // A sink preferring 59.94 Hz: a candidate at 59.94 meets it, one at 59 does not. Each
    // has the better format in turn, so that only the threshold puts it first.
    let near_60 = || VideoMode::new(1920, 1080, RefreshRate::fractional(60_000, 1001), false);
    let near = near_60();
    let sink = SinkCapabilities {
        preference: SinkPreference::new().with_preferred(Some(&near)),
        ..hdmi_sink()
    };
    let mut fast = entry(HD, 60, false, ColorFormat::YCbCr422, ColorBitDepth::Depth8);
    fast.resolved = fast.resolved.with_mode(near_60());
    let slow = rgb8(HD, 59);
    let ranked = rank_for_sink(vec![slow, fast], &NegotiationPolicy::BEST_QUALITY, &sink);
    assert_eq!(ranked[0].resolved.color_encoding, ColorFormat::YCbCr422);
}

#[test]
fn derived_native_size_is_the_largest_of_the_larger_ce_formats() {
    let hd720 = vic_to_mode(4).unwrap();
    let sink = SinkCapabilities {
        preference: SinkPreference::new().with_preferred(Some(&hd720)),
        ..hdmi_sink()
    };
    let mut configs = accepted(&[HD, UHD]);
    let mut preferred = base();
    preferred.resolved = preferred.resolved.with_mode(vic_to_mode(4).unwrap());
    configs.push(preferred);
    assert_eq!(
        native_size(&configs, &NegotiationPolicy::BEST_QUALITY, Some(&sink)),
        (UHD, NativeFrom::LargerCeFormat)
    );
}

#[test]
fn of_two_largest_sizes_the_taller_one_says_what_is_taller() {
    // 1920x1440 and 2560x1080 share a pixel count. 1600x1200 is no taller than the former.
    let configs = vec![
        rgb8((800, 600), 60),
        rgb8((1600, 1200), 60),
        rgb8((1920, 1440), 60),
        rgb8((2560, 1080), 60),
    ];
    let order = timings(configs, &hdmi_sink());
    assert_eq!(
        order[2..],
        [((1600, 1200), 60), ((800, 600), 60)],
        "{order:?}"
    );
}

#[test]
fn without_a_preferred_rate_sizes_are_not_ordered_before_quality() {
    let sink = self::stating(None, Some(UHD));
    let configs = vec![rgb8(UHD, 60), rgb8(HD, 60), rgb8((1280, 720), 120)];
    assert_eq!(
        timings(configs, &sink),
        [(UHD, 60), ((1280, 720), 120), (HD, 60)]
    );
}

#[test]
fn the_size_order_does_not_apply_within_the_native_size() {
    // An interlaced preference, which either scan meets.
    let interlaced = VideoMode::new(1920, 1080, 60u16, true);
    let sink = SinkCapabilities {
        preference: SinkPreference::new().with_preferred(Some(&interlaced)),
        ..hdmi_sink()
    };
    let policy = NegotiationPolicy {
        fidelity_order: FidelityOrder::DepthFirst,
        ..NegotiationPolicy::BEST_QUALITY
    };
    let configs = vec![
        rgb8(HD, 60),
        entry(HD, 60, true, ColorFormat::Rgb444, ColorBitDepth::Depth12),
    ];
    assert!(ranked(configs, &policy, &sink)[0].2, "depth before scan");
}

#[test]
fn a_displayid_preferred_mode_no_larger_does_not_replace_the_preferred_one() {
    // 1920x1440 and 2560x1080 share a pixel count.
    let sink = marking(stating(Some((1920, 1440)), None), vec![mode(2560, 1080)]);
    assert_eq!(
        native_of(&[(1920, 1440), (2560, 1080)], NativeSize::Derived, &sink),
        ((1920, 1440), NativeFrom::Preferred)
    );
}

#[test]
fn a_smaller_displayid_preferred_mode_does_not_replace_a_rejected_preferred_one() {
    // The preferred 4K is not accepted, as on a slow source; a marked 720p is smaller.
    let sink = marking(stating(Some(UHD), None), vec![mode(1280, 720)]);
    assert_eq!(
        native_of(&[(1280, 720), HD], NativeSize::Derived, &sink),
        (HD, NativeFrom::Largest)
    );
}

#[test]
fn the_largest_accepted_displayid_preferred_mode_counts() {
    let sink = marking(
        stating(Some(HD), None),
        vec![mode(2560, 1440), mode(3440, 1440), mode(3200, 1800)],
    );
    assert_eq!(
        native_of(
            &[HD, QHD, (3440, 1440), (3200, 1800)],
            NativeSize::Derived,
            &sink
        ),
        ((3200, 1800), NativeFrom::DisplayIdPreferred)
    );
}

#[test]
fn a_stated_native_size_wins_over_a_displayid_preferred_mode() {
    let sink = marking(stating(Some(HD), Some(QHD)), vec![timed(UHD)]);
    assert_eq!(
        native_of(&[HD, QHD, UHD], NativeSize::Derived, &sink),
        (QHD, NativeFrom::Stated)
    );
}

#[test]
fn a_displayid_preferred_mode_must_exceed_the_larger_ce_format() {
    // The preferred 1080p already counts 4K, which a marked 1440p does not exceed.
    let sink = marking(stating(Some(HD), None), vec![mode(2560, 1440)]);
    assert_eq!(
        native_of(&[HD, QHD, UHD], NativeSize::Derived, &sink),
        (UHD, NativeFrom::LargerCeFormat)
    );
}

#[test]
fn no_size_is_traced_as_moved_back_when_native_resolution_is_not_preferred() {
    let policy = NegotiationPolicy {
        prefer_native_resolution: false,
        ..NegotiationPolicy::BEST_QUALITY
    };
    // 2160p is taller than the native 1440p.
    let ranked = rank_for_sink(
        vec![rgb8(UHD, 60), rgb8(QHD, 60)],
        &policy,
        &preferring(QHD, 60),
    );
    assert!(ranked.iter().all(|c| {
        !c.trace.iter().any(|step| {
            matches!(
                step,
                DecisionStep::PreferenceApplied {
                    preference: Preference::TallerThanNative(_)
                }
            )
        })
    }));
}

#[test]
fn a_displayid_preferred_mode_must_have_more_pixels_than_what_it_replaces() {
    // Against a rejected preferred mode of the same pixel count.
    let sink = marking(stating(Some((1920, 1440)), None), vec![mode(2560, 1080)]);
    assert_eq!(
        native_of(&[(2560, 1080), UHD], NativeSize::Derived, &sink),
        (UHD, NativeFrom::Largest)
    );
    // Against the larger CE format, of the same pixel count as 4608x1800.
    let sink = marking(stating(Some(HD), None), vec![mode(4608, 1800)]);
    assert_eq!(
        native_of(&[HD, UHD, (4608, 1800)], NativeSize::Derived, &sink),
        (UHD, NativeFrom::LargerCeFormat)
    );
}

/// A sink's 720-wide preference and panel size are matched against configurations, whose
/// modes are held at the 1440 the link carries.
#[test]
fn a_repeated_mode_the_sink_prefers_is_the_native_size() {
    let sd = |width: u16| {
        let mut mode = VideoMode::new(width, 480, 60u16, true);
        let wider = width / 720;
        mode.pixel_clock_khz = Some(13_500 * u32::from(wider));
        mode.h_front_porch = 19 * wider;
        mode.h_sync_width = 62 * wider;
        mode.h_blank = Some(138 * wider);
        mode.v_front_porch = 4;
        mode.v_sync_width = 3;
        mode.v_blank = Some(22);
        mode
    };
    let with_mode = |mode: VideoMode| {
        let mut config = base();
        config.resolved = config.resolved.with_mode(mode);
        config
    };
    let first = |sink: &SinkCapabilities<'_>| {
        let ranked = rank_for_sink(
            vec![with_mode(vic_to_mode(4).unwrap()), with_mode(sd(720))],
            &NegotiationPolicy::BEST_QUALITY,
            sink,
        );
        size(ranked[0].resolved.mode())
    };

    let preferred = SinkCapabilities {
        preference: SinkPreference::new().with_preferred(Some(keep(sd(720)))),
        ..hdmi_sink()
    };
    assert_eq!(first(&preferred), (1440, 480));

    let marked = marking(hdmi_sink(), vec![sd(720)]);
    assert_eq!(first(&marked), (1440, 480));

    let listed = [sd(720)];
    let mut stated = self::stating(None, Some((720, 480)));
    stated.modes = SinkModes::listed(&listed);
    assert_eq!(first(&stated), (1440, 480));

    // The stated size is widened by a preference alone, listed either way.
    let stated_beside = |preferred_mode: Option<VideoMode>, marked: Vec<VideoMode>| {
        let mut sink = marking(hdmi_sink(), marked);
        sink.preference.preferred = preferred_mode.map(keep);
        sink.preference.native = Some((720, 480));
        super::native::stated_size(&sink)
    };
    assert_eq!(stated_beside(Some(sd(720)), vec![]), Some((1440, 480)));
    assert_eq!(stated_beside(None, vec![sd(720)]), Some((1440, 480)));
    assert_eq!(stated_beside(None, vec![]), Some((720, 480)));
}

/// A stated 720-wide size is widened only if every mode listed at it is, in either order.
#[test]
fn a_stated_size_does_not_depend_on_the_lists_order() {
    let mut interlaced = VideoMode::new(720, 480, 60u16, true);
    interlaced.pixel_clock_khz = Some(13_500);
    (
        interlaced.h_front_porch,
        interlaced.h_sync_width,
        interlaced.h_blank,
    ) = (19, 62, Some(138));
    (
        interlaced.v_front_porch,
        interlaced.v_sync_width,
        interlaced.v_blank,
    ) = (4, 3, Some(22));
    let progressive = VideoMode::new(720, 480, 60u16, false);
    assert_eq!(
        size(&display_types::repeated_form(&interlaced)),
        (1440, 480)
    );

    for listed in [
        vec![interlaced.clone(), progressive.clone()],
        vec![progressive.clone(), interlaced.clone()],
    ] {
        let mut sink = self::stating(None, Some((720, 480)));
        sink.modes = SinkModes::listed(&listed);
        assert_eq!(super::native::stated_size(&sink), Some((720, 480)));
    }
}

// ── the context ───────────────────────────────────────────────────────────

#[test]
fn a_context_of_nothing_accepted_has_no_native_size() {
    let sink = preferring(UHD, 60);
    let policy = NegotiationPolicy::BEST_QUALITY;
    let context = RankingContext::new(&policy, &sink, core::iter::empty());
    assert_eq!(context.native, None);
    assert_eq!(context.preferred, sink.preference.preferred);
    assert_eq!(context.policy, &policy);
}

/// With no native size every size counts as one no taller: none is moved back or called
/// native, and the preferred refresh rate still orders them, the larger first.
#[test]
fn without_a_native_size_no_size_is_moved_back() {
    let sink = preferring(HD, 60);
    let policy = NegotiationPolicy::BEST_QUALITY;
    let mut context = RankingContext::new(&policy, &sink, core::iter::empty());
    context.native = None;
    let (uhd, mut hd) = (rgb8(UHD, 60), rgb8(HD, 60));
    hd.resolved.bit_depth = ColorBitDepth::Depth12;
    assert_eq!(
        DefaultRanker.compare(&seen(&uhd), &seen(&hd), &context),
        Ordering::Less
    );
    let mut explained = rgb8(UHD, 60);
    DefaultRanker.explain(
        &Ranked::new(&explained.resolved.clone(), RankFacts::empty()),
        &context,
        &mut explained.trace,
    );
    assert!(!has_preference(&explained, "native resolution preferred"));
    assert!(!explained.trace.iter().any(|step| matches!(
        step,
        DecisionStep::PreferenceApplied {
            preference: Preference::TallerThanNative(_) | Preference::NativeSize(_)
        }
    )));
}

/// Of two marked modes of one pixel count, the later in the sink's list gives the size.
#[test]
fn of_two_marked_sizes_of_one_pixel_count_the_later_counts() {
    for marked in [
        vec![mode(1920, 1440), mode(2560, 1080)],
        vec![mode(2560, 1080), mode(1920, 1440)],
    ] {
        let last = size(&marked[1]);
        let sink = marking(stating(Some(HD), None), marked);
        for accepted_order in [[(1920, 1440), (2560, 1080)], [(2560, 1080), (1920, 1440)]] {
            let sizes = [HD, accepted_order[0], accepted_order[1]];
            assert_eq!(
                native_of(&sizes, NativeSize::Derived, &sink),
                (last, NativeFrom::DisplayIdPreferred)
            );
        }
    }
}

/// The preferred mode itself is no larger CE format than itself, and one of the same pixel
/// count is not larger.
#[test]
fn a_larger_ce_format_has_more_pixels_than_the_preferred_one() {
    assert_eq!(
        native_of(&[UHD], NativeSize::Derived, &stating(Some(UHD), None)),
        (UHD, NativeFrom::Preferred)
    );
}

// ── compression ───────────────────────────────────────────────────────────

/// A 2160p60 RGB configuration at `depth`, compressed or not, on a 24 Gbps link.
fn uhd(depth: ColorBitDepth, compress: bool) -> NegotiatedConfig<Warning> {
    let mut config = frl(depth, HdmiForumFrl::Rate6Gbps4Lanes);
    config.resolved.link = link(HdmiForumFrl::Rate6Gbps4Lanes, compress);
    config
}

/// A copy, as `NegotiatedConfig` is not `Clone` with its default types.
trait CloneConfig {
    fn clone_config(&self) -> Self;
}

impl CloneConfig for NegotiatedConfig<Warning> {
    fn clone_config(&self) -> Self {
        assert!(self.warnings.is_empty() && self.trace.is_empty());
        let mut copy = base();
        copy.resolved = self.resolved.clone();
        copy
    }
}

fn unchecked(mut config: NegotiatedConfig<Warning>) -> NegotiatedConfig<Warning> {
    config.warnings.push(unverified());
    config
}

fn presets() -> [NegotiationPolicy; 3] {
    [
        NegotiationPolicy::BEST_QUALITY,
        NegotiationPolicy::BEST_PERFORMANCE,
        NegotiationPolicy::POWER_SAVING,
    ]
}

#[test]
fn each_preset_orders_compression_its_way_and_trusts_nothing() {
    use crate::ranker::policy::DscOrder::{CompeteWhenVerified, UncompressedFirst};
    let settings = presets().map(|p| (p.dsc_order, p.trust_unverified_dsc));
    assert_eq!(
        settings,
        [
            (CompeteWhenVerified, false),
            (CompeteWhenVerified, false),
            (UncompressedFirst, false)
        ]
    );
}

#[test]
fn an_unverified_compressed_configuration_comes_last_unless_trusted() {
    // Deeper, compressed and unchecked, against a shallower uncompressed one of a marginal
    // link: last whatever else is wrong with the other.
    let deep = unchecked(uhd(ColorBitDepth::Depth12, true));
    let mut shallow = uhd(ColorBitDepth::Depth8, false);
    shallow.warnings.push(marginal());
    for policy in [
        NegotiationPolicy::BEST_QUALITY,
        NegotiationPolicy::BEST_PERFORMANCE,
    ] {
        assert_eq!(
            compare_configs(&shallow, &deep, &policy, &NATIVE),
            Ordering::Less
        );
        // Trusted, it is ranked as any other: the marginal one goes after it.
        let trusting = NegotiationPolicy {
            trust_unverified_dsc: true,
            ..policy
        };
        assert_eq!(
            compare_configs(&deep, &shallow, &trusting, &NATIVE),
            Ordering::Less
        );
    }
    // An uncompressed configuration that is unverified is not moved by this.
    let uncompressed = unchecked(uhd(ColorBitDepth::Depth12, false));
    assert_eq!(
        compare_configs(
            &uncompressed,
            &uhd(ColorBitDepth::Depth8, false),
            &NegotiationPolicy::BEST_QUALITY,
            &NATIVE
        ),
        Ordering::Less
    );
}

#[test]
fn a_verified_compressed_configuration_competes_or_follows_as_the_order_says() {
    let deep = uhd(ColorBitDepth::Depth12, true);
    let shallow = uhd(ColorBitDepth::Depth8, false);
    let quality = NegotiationPolicy::BEST_QUALITY;
    assert_eq!(
        compare_configs(&deep, &shallow, &quality, &NATIVE),
        Ordering::Less
    );
    let first = NegotiationPolicy {
        dsc_order: crate::ranker::policy::DscOrder::UncompressedFirst,
        ..quality
    };
    assert_eq!(
        compare_configs(&shallow, &deep, &first, &NATIVE),
        Ordering::Less
    );
    // Trusted does not change what UncompressedFirst says.
    let trusting = NegotiationPolicy {
        trust_unverified_dsc: true,
        ..first
    };
    assert_eq!(
        compare_configs(&shallow, &unchecked(deep), &trusting, &NATIVE),
        Ordering::Less
    );
}

/// Otherwise equal, the uncompressed one comes first, whatever its rate, and after scan.
#[test]
fn of_two_equal_configurations_the_uncompressed_comes_first() {
    let mut uncompressed = uhd(ColorBitDepth::Depth10, false);
    uncompressed.resolved.link = link(HdmiForumFrl::Rate12Gbps4Lanes, false);
    let compressed = uhd(ColorBitDepth::Depth10, true);
    let mut interlaced = uhd(ColorBitDepth::Depth10, false);
    interlaced.resolved = interlaced
        .resolved
        .with_mode(VideoMode::new(3840, 2160, 60u16, true));
    for policy in presets() {
        assert_eq!(
            compare_configs(&uncompressed, &compressed, &policy, &NATIVE),
            Ordering::Less
        );
        assert_eq!(
            compare_configs(&compressed, &uncompressed, &policy, &NATIVE),
            Ordering::Greater
        );
    }
    // Scan comes before compression.
    assert_eq!(
        compare_configs(
            &compressed,
            &interlaced,
            &NegotiationPolicy::BEST_PERFORMANCE,
            &native((3840, 2160))
        ),
        Ordering::Less
    );
}

#[test]
fn the_trace_says_why_a_compressed_configuration_went_back() {
    let quality = NegotiationPolicy::BEST_QUALITY;
    let trusting = NegotiationPolicy {
        trust_unverified_dsc: true,
        ..quality
    };
    let said = |policy: &NegotiationPolicy, compress: bool| {
        let mut config = unchecked(uhd(ColorBitDepth::Depth10, compress));
        record_preferences(&mut config, policy, &NATIVE);
        has_preference(&config, "compressed and unverified, ranked last")
    };
    assert!(said(&quality, true));
    assert!(!said(&quality, false));
    assert!(!said(&trusting, true));
}

// ── timing, requests, VRR ─────────────────────────────────────────────────

fn with_warning(
    mut config: NegotiatedConfig<Warning>,
    warning: Warning,
) -> NegotiatedConfig<Warning> {
    config.warnings.push(warning);
    config
}

fn varying(mut config: NegotiatedConfig<Warning>, vrr: Vrr) -> NegotiatedConfig<Warning> {
    config.resolved = config.resolved.with_vrr(vrr);
    config
}

#[test]
fn a_stated_timing_comes_before_an_estimated_one() {
    let estimated = with_warning(uhd(ColorBitDepth::Depth12, false), Warning::TimingEstimated);
    let stated = uhd(ColorBitDepth::Depth8, false);
    for policy in presets() {
        assert_eq!(
            compare_configs(&stated, &estimated, &policy, &NATIVE),
            Ordering::Less
        );
        assert_eq!(
            compare_configs(&estimated, &stated, &policy, &NATIVE),
            Ordering::Greater
        );
    }
}

#[test]
fn fewer_requests_not_met_come_first() {
    let refused = || Warning::ColorimetryRefused;
    let off = || Warning::AllmNotDeclared;
    let deep = uhd(ColorBitDepth::Depth12, false);
    let shallow = uhd(ColorBitDepth::Depth8, false);
    let one = with_warning(deep.clone_config(), refused());
    let two = with_warning(with_warning(deep.clone_config(), refused()), off());
    for policy in presets() {
        assert_eq!(
            compare_configs(&shallow, &one, &policy, &NATIVE),
            Ordering::Less
        );
        assert_eq!(
            compare_configs(&one, &two, &policy, &NATIVE),
            Ordering::Less
        );
    }
    // Two warnings about one request are one.
    let both = with_warning(
        with_warning(deep.clone_config(), refused()),
        Warning::ColorimetryNotOfFormat,
    );
    assert_eq!(
        compare_configs(&one, &both, &NegotiationPolicy::BEST_QUALITY, &NATIVE),
        Ordering::Equal
    );
    // A warning that is no request does not count.
    let noted = with_warning(deep.clone_config(), Warning::ColorimetryUndeclared);
    assert_eq!(
        compare_configs(&deep, &noted, &NegotiationPolicy::BEST_QUALITY, &NATIVE),
        Ordering::Equal
    );
}

#[test]
fn vrr_counts_only_where_the_policy_prefers_it() {
    let range = VrrRange::new(40, 120);
    let without = uhd(ColorBitDepth::Depth12, false);
    for vrr in [Vrr::Permitted(range), Vrr::Enabled(range)] {
        let with = varying(uhd(ColorBitDepth::Depth8, false), vrr);
        for policy in presets() {
            assert!(!policy.prefer_vrr, "off in every preset");
        }
        let policy = NegotiationPolicy::BEST_QUALITY;
        assert_eq!(
            compare_configs(&without, &with, &policy, &NATIVE),
            Ordering::Less
        );
        let prefer = NegotiationPolicy {
            prefer_vrr: true,
            ..policy
        };
        assert_eq!(
            compare_configs(&with, &without, &prefer, &NATIVE),
            Ordering::Less
        );
        assert_eq!(
            compare_configs(&without, &with, &prefer, &NATIVE),
            Ordering::Greater
        );
    }
}

#[test]
fn the_trace_says_why_a_timing_or_a_request_moved_a_configuration() {
    let estimated_and_refused = || {
        with_warning(
            with_warning(uhd(ColorBitDepth::Depth8, false), Warning::TimingEstimated),
            Warning::AllmNotDeclared,
        )
    };
    let policy = NegotiationPolicy::BEST_QUALITY;
    let mut config = estimated_and_refused();
    record_preferences(&mut config, &policy, &NATIVE);
    assert!(has_preference(
        &config,
        "estimated timing ranked after stated ones"
    ));
    assert!(has_preference(&config, "requests not met: 1"));

    let mut config = uhd(ColorBitDepth::Depth8, false);
    record_preferences(&mut config, &policy, &NATIVE);
    assert!(!has_preference(
        &config,
        "estimated timing ranked after stated ones"
    ));
    assert!(!has_preference(&config, "requests not met: 0"));

    let vrr = Vrr::Permitted(VrrRange::new(40, 120));
    let prefer = NegotiationPolicy {
        prefer_vrr: true,
        ..policy
    };
    for (policy, vrr, said) in [
        (&prefer, vrr, true),
        (&prefer, Vrr::No, false),
        (&policy, vrr, false),
    ] {
        let mut config = varying(uhd(ColorBitDepth::Depth8, false), vrr);
        record_preferences(&mut config, policy, &NATIVE);
        assert_eq!(
            has_preference(&config, "variable refresh rate preferred"),
            said
        );
    }
}

// ── the depth floor ───────────────────────────────────────────────────────

fn hdr(mut config: NegotiatedConfig<Warning>) -> NegotiatedConfig<Warning> {
    config.resolved = config.resolved.with_transfer(Eotf::Pq);
    config
}

/// 2160p in `encoding` at `depth` and `hz`, on TMDS.
fn picture(hz: u16, encoding: ColorFormat, depth: ColorBitDepth) -> NegotiatedConfig<Warning> {
    entry(UHD, hz, false, encoding, depth)
}

fn order_of(
    a: &NegotiatedConfig<Warning>,
    b: &NegotiatedConfig<Warning>,
    p: &NegotiationPolicy,
) -> Ordering {
    let order = compare_configs(a, b, p, &native(UHD));
    assert_eq!(compare_configs(b, a, p, &native(UHD)), order.reverse());
    order
}

#[test]
fn the_presets_have_a_floor_of_10_bits() {
    assert_eq!(presets().map(|p| p.hdr_depth_floor), [10, 10, 10]);
}

/// Under each dimension, HDR at 8 bits follows HDR at 10, though the next criterion of the
/// dimension would put it first.
#[test]
fn hdr_below_the_floor_follows_in_every_dimension() {
    use ColorBitDepth::{Depth8, Depth10};
    use ColorFormat::{Rgb444, YCbCr420, YCbCr444};
    let shallow = hdr(picture(60, Rgb444, Depth8));
    // Better depth, worse encoding: fidelity would take the RGB one.
    let deep = hdr(picture(60, YCbCr420, Depth10));
    for policy in presets() {
        assert_eq!(
            order_of(&deep, &shallow, &policy),
            Ordering::Less,
            "{policy:?}"
        );
    }
    // Faster counts before the floor in high refresh, slower in power saving.
    let fast = hdr(picture(120, YCbCr444, Depth8));
    let slow = hdr(picture(60, YCbCr444, Depth10));
    assert_eq!(
        order_of(&fast, &slow, &NegotiationPolicy::BEST_PERFORMANCE),
        Ordering::Less
    );
    assert_eq!(
        order_of(&slow, &fast, &NegotiationPolicy::POWER_SAVING),
        Ordering::Less
    );
    // Not in color fidelity, where the floor comes before the rate.
    assert_eq!(
        order_of(&slow, &fast, &NegotiationPolicy::BEST_QUALITY),
        Ordering::Less
    );
}

#[test]
fn scan_comes_before_the_floor() {
    use ColorBitDepth::{Depth8, Depth10};
    let progressive = hdr(picture(60, ColorFormat::Rgb444, Depth8));
    let interlaced = hdr(entry(UHD, 60, true, ColorFormat::Rgb444, Depth10));
    for policy in [
        NegotiationPolicy::BEST_QUALITY,
        NegotiationPolicy::BEST_PERFORMANCE,
    ] {
        assert_eq!(order_of(&progressive, &interlaced, &policy), Ordering::Less);
    }
    // Power saving has the floor right after the rate.
    assert_eq!(
        order_of(&interlaced, &progressive, &NegotiationPolicy::POWER_SAVING),
        Ordering::Less
    );
}

#[test]
fn the_floor_is_8_for_sdr_and_the_policys_for_hdr() {
    use ColorBitDepth::{Depth6, Depth8, Depth10, Depth12};
    use ColorFormat::{Rgb444, YCbCr420};
    let quality = NegotiationPolicy::BEST_QUALITY;
    // SDR at 8 bits is not below its floor; at 6 it is.
    assert_eq!(
        order_of(
            &picture(60, Rgb444, Depth8),
            &picture(60, YCbCr420, Depth10),
            &quality
        ),
        Ordering::Less
    );
    assert_eq!(
        order_of(
            &picture(60, YCbCr420, Depth8),
            &picture(60, Rgb444, Depth6),
            &quality
        ),
        Ordering::Less
    );
    // One below its floor follows one that is not, whichever transfer function.
    assert_eq!(
        order_of(
            &picture(60, YCbCr420, Depth8),
            &hdr(picture(60, Rgb444, Depth8)),
            &quality
        ),
        Ordering::Less
    );
    // The setting moves the HDR floor alone.
    let twelve = NegotiationPolicy {
        hdr_depth_floor: 12,
        ..quality
    };
    let (ten, deeper) = (
        hdr(picture(60, Rgb444, Depth10)),
        hdr(picture(60, YCbCr420, Depth12)),
    );
    assert_eq!(order_of(&deeper, &ten, &twelve), Ordering::Less);
    assert_eq!(order_of(&ten, &deeper, &quality), Ordering::Less);
    assert_eq!(
        order_of(
            &picture(60, Rgb444, Depth8),
            &picture(60, YCbCr420, Depth12),
            &twelve
        ),
        Ordering::Less
    );
}

#[test]
fn depth_first_does_not_read_the_floor() {
    use ColorBitDepth::{Depth8, Depth10};
    let (deep, shallow) = (
        hdr(picture(60, ColorFormat::YCbCr420, Depth10)),
        hdr(picture(60, ColorFormat::Rgb444, Depth8)),
    );
    // Power saving takes the shallower one, which Desktop refuses.
    let policy = NegotiationPolicy {
        fidelity_order: FidelityOrder::DepthFirst,
        ..NegotiationPolicy::POWER_SAVING
    };
    assert_eq!(order_of(&shallow, &deep, &policy), Ordering::Less);
}

#[test]
fn the_trace_says_below_the_floor_where_the_floor_is_read() {
    let said = |policy: &NegotiationPolicy, depth| {
        let mut config = hdr(picture(60, ColorFormat::Rgb444, depth));
        record_preferences(&mut config, policy, &native(UHD));
        has_preference(&config, "below the depth floor")
    };
    let quality = NegotiationPolicy::BEST_QUALITY;
    assert!(said(&quality, ColorBitDepth::Depth8));
    assert!(!said(&quality, ColorBitDepth::Depth10));
    let depth_first = NegotiationPolicy {
        fidelity_order: FidelityOrder::DepthFirst,
        ..quality
    };
    assert!(!said(&depth_first, ColorBitDepth::Depth8));
}

// ── each criterion after those before it ──────────────────────────────────

/// For each neighboring pair of criteria, `first` meets the earlier and not the later, `then`
/// the other way round, and `first` wins: the earlier decides. Criteria 1 and 2 cannot be
/// opposed, since only a compressed configuration fails criterion 1, so criterion 1 is
/// paired with 3.
#[test]
fn each_criterion_decides_only_after_those_before_it() {
    use ColorBitDepth::{Depth8, Depth10, Depth12};
    let sink = preferring(QHD, 60);
    let policy = NegotiationPolicy {
        dsc_order: crate::ranker::policy::DscOrder::UncompressedFirst,
        prefer_vrr: true,
        ..NegotiationPolicy::BEST_QUALITY
    };
    let at = |size: (u16, u16), hz, depth| entry(size, hz, false, ColorFormat::Rgb444, depth);
    let base = || at(QHD, 60, Depth10);
    let compressed = || {
        let mut config = base();
        config.resolved.link = link(HdmiForumFrl::Rate3Gbps3Lanes, true);
        config
    };
    let vrr = Vrr::Permitted(VrrRange::new(40, 120));
    let estimated = |config| with_warning(config, Warning::TimingEstimated);
    let refused = |config| with_warning(config, Warning::AllmNotDeclared);

    let pairs: [(&str, NegotiatedConfig<Warning>, NegotiatedConfig<Warning>); 10] = [
        (
            "1 over 3",
            with_warning(base(), marginal()),
            unchecked(compressed()),
        ),
        ("2 over 3", with_warning(base(), marginal()), compressed()),
        // A marginal native size against a sure other size.
        (
            "3 over 4",
            at(HD, 60, Depth10),
            with_warning(base(), marginal()),
        ),
        // Native at 30 Hz against another size at 60.
        ("4 over 5", at(QHD, 30, Depth10), at(HD, 60, Depth10)),
        ("5 over 6", estimated(base()), at(QHD, 30, Depth10)),
        ("6 over 7", refused(base()), estimated(base())),
        ("7 over 8", base(), refused(varying(base(), vrr))),
        // A size no taller than the native one, smaller but variable.
        (
            "8 over 9",
            varying(at((1280, 720), 60, Depth10), vrr),
            at(HD, 60, Depth10),
        ),
        (
            "9 over 10",
            at(HD, 60, Depth8),
            at((1280, 720), 60, Depth12),
        ),
        ("10 over 11", compressed_native(Depth12), base()),
    ];
    for (which, first, then) in pairs {
        // Where compression comes into the pair, UncompressedFirst would answer before the
        // criteria after it do.
        let policy = if which == "1 over 3" || which == "10 over 11" {
            NegotiationPolicy {
                dsc_order: crate::ranker::policy::DscOrder::CompeteWhenVerified,
                ..policy
            }
        } else {
            policy
        };
        let context = RankingContext {
            preferred: sink.preference.preferred,
            ..context(&policy, &native(QHD))
        };
        let order = DefaultRanker.compare(&seen(&first), &seen(&then), &context);
        assert_eq!(order, Ordering::Less, "{which}");
        let reverse = DefaultRanker.compare(&seen(&then), &seen(&first), &context);
        assert_eq!(reverse, Ordering::Greater, "{which}");
    }
}

fn compressed_native(depth: ColorBitDepth) -> NegotiatedConfig<Warning> {
    let mut config = entry(QHD, 60, false, ColorFormat::Rgb444, depth);
    config.resolved.link = link(HdmiForumFrl::Rate12Gbps4Lanes, true);
    config
}

// ── colour under the desktop order ────────────────────────────────────────

#[test]
fn high_refresh_takes_fuller_color_before_more_depth() {
    use ColorBitDepth::{Depth10, Depth12};
    let rgb = picture(60, ColorFormat::Rgb444, Depth10);
    let subsampled = picture(60, ColorFormat::YCbCr422, Depth12);
    let desktop = NegotiationPolicy::BEST_PERFORMANCE;
    assert_eq!(order_of(&rgb, &subsampled, &desktop), Ordering::Less);
    let depth_first = NegotiationPolicy {
        fidelity_order: FidelityOrder::DepthFirst,
        ..desktop
    };
    assert_eq!(order_of(&subsampled, &rgb, &depth_first), Ordering::Less);
    // In one encoding the deeper one still leads.
    let deeper = picture(60, ColorFormat::Rgb444, Depth12);
    assert_eq!(order_of(&deeper, &rgb, &desktop), Ordering::Less);
}

/// Each entry takes no more bits on the link than the next: 4:2:0 at 8 bits 12 and at 10
/// bits 15, RGB and 4:4:4 at 8 bits 24, as 4:2:2 at any depth, and RGB at 10 bits 30.
#[test]
fn power_saving_takes_the_fewest_bits_and_then_the_fuller_color() {
    use ColorBitDepth::{Depth8, Depth10, Depth12};
    use ColorFormat::{Rgb444, YCbCr420, YCbCr422, YCbCr444};
    let in_order = [
        picture(60, YCbCr420, Depth8),
        picture(60, YCbCr420, Depth10),
        picture(60, Rgb444, Depth8),
        picture(60, YCbCr444, Depth8),
        picture(60, YCbCr422, Depth8),
        picture(60, YCbCr422, Depth10),
        picture(60, YCbCr422, Depth12),
        picture(60, Rgb444, Depth10),
    ];
    let policy = NegotiationPolicy::POWER_SAVING;
    for pair in in_order.windows(2) {
        assert_eq!(
            order_of(&pair[0], &pair[1], &policy),
            Ordering::Less,
            "{:?} and {:?}",
            pair[0].resolved,
            pair[1].resolved
        );
    }
    // Earlier releases' order takes the shallower one, then the simpler format.
    let depth_first = NegotiationPolicy {
        fidelity_order: FidelityOrder::DepthFirst,
        ..policy
    };
    assert_eq!(
        order_of(&in_order[4], &in_order[2], &depth_first),
        Ordering::Less
    );
}

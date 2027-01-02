// Without alloc only the calls for one mode are tested here, so much of the scaffolding
// around a negotiation is unused.
#![cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    allow(dead_code, unused_imports)
)]

use super::*;
use crate::diagnostic::{ConfigWarning, RankFacts};
use crate::engine::checks::RangeLimitScope;
use crate::engine::{CheckResult, ConstraintEngine};
use crate::enumerator::{DefaultEnumerator, SliceEnumerator};
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::output::negotiation::Negotiation;
use crate::output::trace::MAX_TRACE_STEPS;
use crate::output::warning::{HdrMissing, Violation, Warning};
use crate::ranker::policy::NegotiationPolicy;
use crate::ranker::{Preference, Ranked, RankingContext};
use crate::resolver::RangeReason;
use crate::types::ModeSlot;
use crate::types::SinkCapabilities;
use crate::types::forum::hf_vsdb_facts;
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, CandidateConfig, RuleOptions, SourceCapabilities};
use crate::types::{Limit, Support};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use display_types::cea861::{ColorimetryBlock, ColorimetryFlags, HdrEotf, HdrStaticMetadata};
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, LinkMode, ResolvedDisplayConfig,
    SignalRange, VideoMode,
};
use display_types::{DetailOrder, MatchKind, ModeMatch};
use display_types::{Eotf, SignalColorimetry};

// ── stubs ─────────────────────────────────────────────────────────────────

/// Engine that accepts every candidate with no warnings.
struct AcceptAllEngine;

impl ConstraintEngine for AcceptAllEngine {
    type Warning = Warning;
    type Violation = Violation;

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> CheckResult<Warning, Violation> {
        Ok(crate::engine::Warnings::new())
    }
}

/// Engine that rejects every candidate with a fixed violation.
struct RejectAllEngine;

impl ConstraintEngine for RejectAllEngine {
    type Warning = Warning;
    type Violation = Violation;

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> CheckResult<Warning, Violation> {
        Err(crate::engine::Violations::new(
            Violation::ColorEncodingUnsupported,
        ))
    }
}

/// Ranker that reverses the accepted list, inverting whatever order the
/// default ranker would have produced.
struct ReverseRanker;

impl ConfigRanker for ReverseRanker {
    fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering {
        DefaultRanker.compare(b, a, context)
    }

    fn explain<V>(&self, _: &Ranked<'_>, _: &RankingContext<'_>, _: &mut ReasoningTrace<V>) {}
}

/// Constraint rule that always produces a violation, regardless of input.
struct AlwaysRejectRule;

impl crate::engine::rule::ConstraintRule<Violation> for AlwaysRejectRule {
    fn display_name(&self) -> &'static str {
        "always_reject"
    }

    fn warnings(
        &self,
        _: Inputs<'_>,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<Violation> {
        Some(Violation::ColorEncodingUnsupported)
    }
}

// ── helpers ───────────────────────────────────────────────────────────────

/// Sink with RGB 8 bpc and no declared modes (modes come from the enumerator).
fn rgb8_sink() -> SinkCapabilities<'static> {
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    }
}

// ── tests ─────────────────────────────────────────────────────────────────

/// `with_enumerator` replaces the default enumerator; the custom enumerator's
/// mode list is used even when the sink has no declared modes.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn with_enumerator_overrides_sink_modes() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink(); // no modes
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].resolved.mode().width, 1920);
}

/// `with_engine` replaces the constraint check; an accept-all engine admits a
/// candidate that the default engine would reject (source TMDS ceiling too low).
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn with_engine_accept_all_overrides_default_rejection() {
    // 1080p@60 RGB 8 bpc TMDS clock ≈ 136 MHz; source ceiling = 50 MHz → default
    // engine rejects it. AcceptAllEngine bypasses that check entirely.
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink();
    let source = SourceCapabilities {
        max_tmds_clock_khz: Limit::Known(50_000), // 50 MHz — below 1080p@60 8 bpc
        ..tmds_only_source()
    };
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .with_engine(AcceptAllEngine)
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    assert_eq!(
        configs.len(),
        1,
        "AcceptAllEngine must admit candidates the default engine would reject"
    );
}

/// `with_engine` replaces the constraint check; a reject-all engine empties
/// the result even for a configuration that the default engine would accept.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn with_engine_replaces_constraint_check() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .with_engine(RejectAllEngine)
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    assert!(
        configs.is_empty(),
        "RejectAllEngine must eliminate all candidates"
    );
}

/// `with_ranker` replaces the ordering step; the output reflects the custom
/// ranker's order rather than the default policy.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn with_ranker_replaces_ordering() {
    // Enumerated in slice order: 4K first, then 1080p.
    // The default BEST_QUALITY ranker also puts 4K first (native resolution).
    // ReverseRanker inverts the accepted list, so 1080p appears first.
    let modes = [
        VideoMode::new(3840, 2160, 60u16, false),
        VideoMode::new(1920, 1080, 60u16, false),
    ];
    // 4K60 needs 594 MHz on TMDS: the sink states 600.
    let mut sink = rgb8_sink();
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = Some(600);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&modes))
        .with_ranker(ReverseRanker)
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    assert_eq!(configs.len(), 2);
    assert_eq!(
        configs[0].resolved.mode().width,
        1920,
        "ReverseRanker must put 1080p first"
    );
    assert_eq!(configs[1].resolved.mode().width, 3840);
}

/// The builder gives the ranker the sink: a sink preferring a mode that is no CE format
/// counts its size as the native one, ahead of a larger accepted size.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn the_ranker_reads_the_sink_it_negotiates_for() {
    let modes = [
        VideoMode::new(3840, 2160, 60u16, false),
        VideoMode::new(2560, 1440, 60u16, false),
    ];
    let mut sink = rgb8_sink();
    sink.preference.preferred = Some(&modes[1]);

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&modes))
        .with_engine(AcceptAllEngine)
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;

    assert_eq!(configs[0].resolved.mode().width, 2560);
}

/// `with_extra_rule` appends a constraint on top of the default engine;
/// a rule that always rejects eliminates all candidates.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn with_extra_rule_applies_additional_constraint() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .with_extra_rule(AlwaysRejectRule)
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    assert!(
        configs.is_empty(),
        "AlwaysRejectRule must eliminate all candidates"
    );
}

/// Rejections from `DefaultConstraintEngine` carry rule names via `TaggedViolation`.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn default_engine_rejections_carry_rule_name() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    // rgb8_sink has color caps so the enumerator generates candidates.
    // A cable with max_tmds_clock=1_000 (1 MHz) is below 1080p@60's ~150 MHz
    // TMDS requirement — TmdsClockCheck fires and candidates are rejected.
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities {
        max_tmds_clock: 1_000, // 1 MHz — intentionally far too low
        ..CableCapabilities::unconstrained()
    };

    let (_, rejected) = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .negotiate_with_log(Inputs::new(&sink, &source, &cable));

    assert!(!rejected.is_empty());
    // Every rejected entry must have at least one tagged violation with a non-empty rule name.
    for entry in &rejected {
        assert!(
            entry.violations.iter().any(|tv| !tv.rule.is_empty()),
            "rule name must be non-empty for DefaultConstraintEngine violations"
        );
    }
}

/// `negotiate_with_log` returns rejections alongside accepted configs.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn negotiate_with_log_captures_rejections() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink(); // only RGB 8 bpc
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    // SliceEnumerator × rgb8_sink will enumerate RGB 8 bpc (accepted) and other
    // encodings (rejected). Use RejectAllEngine to force every candidate into the log.
    let (
        Negotiation {
            configs: accepted, ..
        },
        rejected,
    ) = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .with_engine(RejectAllEngine)
        .negotiate_with_log(Inputs::new(&sink, &source, &cable));

    assert!(accepted.is_empty(), "RejectAllEngine must accept nothing");
    assert!(!rejected.is_empty(), "rejected log must be non-empty");
    // Every entry must carry at least one violation.
    for entry in &rejected {
        assert!(
            !entry.violations.is_empty(),
            "each rejection must carry at least one violation"
        );
        assert!(
            entry
                .violations
                .iter()
                .any(|v| matches!(v, Violation::ColorEncodingUnsupported)),
            "each rejection must carry the engine violation"
        );
    }
}

/// The FRL capacity check takes part in negotiation: 3840×2160 @ 60 Hz RGB 12-bit no
/// longer passes at FRL rates too slow to carry it; the slowest it is offered at is
/// 6 Gbps × 4 lanes.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn negotiation_rejects_frl_rates_too_slow_for_the_timing() {
    use crate::frl::FrlShortfall;
    use display_types::cea861::{HdmiForumFrl, HdmiForumSinkCap, vic_to_mode};
    use display_types::{ColorBitDepth, ColorFormat};

    let mode = vic_to_mode(97).unwrap();
    let mut sink = rgb8_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth12);
    sink.forum = hf_vsdb_facts(HdmiForumSinkCap::new(
        1,
        600,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        HdmiForumFrl::Rate12Gbps4Lanes,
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
    ));
    let source = SourceCapabilities {
        max_tmds_clock_khz: Limit::Known(600_000),
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate12Gbps4Lanes),
        ..tmds_only_source()
    };
    let cable = CableCapabilities::unconstrained();
    let (
        Negotiation {
            configs: accepted, ..
        },
        rejected,
    ) = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
        .negotiate_with_log(Inputs::new(&sink, &source, &cable));

    let rgb12_rates: Vec<HdmiForumFrl> = accepted
        .iter()
        .filter(|c| {
            c.resolved.color_encoding == ColorFormat::Rgb444
                && c.resolved.bit_depth == ColorBitDepth::Depth12
        })
        .map(|c| HdmiForumFrl::from(c.resolved.link))
        .collect();
    assert!(!rgb12_rates.is_empty());
    assert!(!rgb12_rates.contains(&HdmiForumFrl::Rate3Gbps3Lanes));
    assert!(!rgb12_rates.contains(&HdmiForumFrl::Rate6Gbps3Lanes));
    assert!(rgb12_rates.contains(&HdmiForumFrl::Rate6Gbps4Lanes));

    // The rejected candidates say why.
    let capacity_rejections = rejected
        .iter()
        .flat_map(|r| r.violations.iter())
        .filter(|v| {
            v.rule == "frl_capacity"
                && matches!(
                    v.violation,
                    Violation::FrlCapacityExceeded {
                        shortfall: FrlShortfall::Borrow | FrlShortfall::BorrowLimit { .. },
                        ..
                    }
                )
        })
        .count();
    assert!(capacity_rejections >= 2);
}

/// `negotiate` (without log) produces the same accepted set as `negotiate_with_log`.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn negotiate_and_negotiate_with_log_agree_on_accepted() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    let accepted_plain = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    let (
        Negotiation {
            configs: accepted_log,
            ..
        },
        _,
    ) = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .negotiate_with_log(Inputs::new(&sink, &source, &cable));

    assert_eq!(
        accepted_plain.len(),
        accepted_log.len(),
        "both methods must agree on the accepted count"
    );
}

/// `negotiate` does not allocate a rejection log (smoke: just checks it compiles
/// and runs without panicking).
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn negotiate_without_log_does_not_panic() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let _ = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode]))
        .with_engine(RejectAllEngine)
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;
}

/// The pipeline deduplicates candidates that are identical across all five
/// key fields; supplying the same mode twice yields only one accepted config.
/// `with_extra_rule` serves an engine with its own warning type: the extra rule is
/// written for that type, and the result is still an engine.
#[test]
fn with_extra_rule_accepts_a_rule_for_a_custom_warning_type() {
    use crate::engine::rule::ConstraintRule;
    use crate::engine::{Violations, Warnings};

    #[derive(Debug)]
    struct MyWarning;
    impl core::fmt::Display for MyWarning {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.write_str("mine")
        }
    }
    impl ConfigWarning for MyWarning {
        fn facts(&self) -> RankFacts {
            RankFacts::empty()
        }
    }
    struct MyEngine;
    impl ConstraintEngine for MyEngine {
        type Warning = MyWarning;
        type Violation = TaggedViolation<Violation>;
        fn check(
            &self,
            _: Inputs<'_>,
            _: &CandidateConfig<'_>,
        ) -> CheckResult<MyWarning, TaggedViolation<Violation>> {
            Ok(Warnings::new())
        }
    }
    struct MyRule;
    impl ConstraintRule<Violation, MyWarning> for MyRule {
        fn display_name(&self) -> &'static str {
            "my_rule"
        }
        fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<Violation> {
            None
        }
        fn warnings(
            &self,
            _: Inputs<'_>,
            _: &CandidateConfig<'_>,
            warn: &mut dyn FnMut(MyWarning),
        ) {
            warn(MyWarning);
        }
    }
    let _ = Violations::new(0u8); // the result types are public API
    let builder = NegotiatorBuilder::default()
        .with_engine(MyEngine)
        .with_extra_rule(MyRule);
    let mode = VideoMode::new(1920, 1080, 60u32, false);
    let config = CandidateConfig::new(
        &mode,
        display_types::ColorFormat::Rgb444,
        display_types::ColorBitDepth::Depth8,
        display_types::LinkMode::Tmds,
    );
    let warnings = builder
        .engine
        .check(
            Inputs::new(
                &rgb8_sink(),
                &tmds_only_source(),
                &CableCapabilities::unconstrained(),
            ),
            &config,
        )
        .unwrap();
    assert_eq!(warnings.len(), 1);
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn negotiate_dedup_removes_identical_candidates() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let sink = rgb8_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&[mode.clone(), mode]))
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    assert_eq!(
        configs.len(),
        1,
        "identical candidates must be deduplicated"
    );
}

/// Source and sink both declare DSC, so the enumerator pairs it with every rate, TMDS
/// included; the default pipeline offers it on FRL rates only.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn compressed_configurations_are_on_frl_only() {
    use crate::types::source::DscCapabilities;
    use display_types::cea861::{
        HdmiDscMaxSlices, HdmiForumDsc, HdmiForumFrl, HdmiForumSinkCap, vic_to_mode,
    };

    let mode = vic_to_mode(16).unwrap(); // 1920x1080 at 60 Hz
    let dsc = HdmiForumDsc::new(
        true,
        false,
        false,
        false,
        false,
        false, // bpc16
        false,
        false,
        HdmiForumFrl::Rate6Gbps4Lanes,
        HdmiDscMaxSlices::Slices4,
        0,
    );
    let mut sink = rgb8_sink();
    sink.forum = hf_vsdb_facts(HdmiForumSinkCap::new(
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
        HdmiForumFrl::Rate6Gbps4Lanes,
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
    ));
    let source = SourceCapabilities {
        max_frl_rate: Limit::Known(HdmiForumFrl::Rate6Gbps4Lanes),
        dsc: Support::Yes(DscCapabilities::new(true, 4, 128)),
        ..tmds_only_source()
    };

    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
        .negotiate(Inputs::new(
            &sink,
            &source,
            &CableCapabilities::unconstrained(),
        ))
        .configs;

    let compressed: Vec<HdmiForumFrl> = configs
        .iter()
        .filter(|c| matches!(c.resolved.link, LinkMode::Frl { dsc: Some(_), .. }))
        .map(|c| HdmiForumFrl::from(c.resolved.link))
        .collect();
    assert!(!compressed.is_empty());
    assert!(!compressed.contains(&HdmiForumFrl::NotSupported));
}

/// The range is the default of the mode and encoding: limited for a CE mode on an HDMI sink,
/// full on a DVI one, whatever blocks the sink has.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn the_range_follows_the_sinks_interface() {
    use display_types::SignalRange;
    use display_types::cea861::vic_to_mode;

    let mode = vic_to_mode(16).unwrap(); // 1920x1080 at 60 Hz
    let range = |sink: &SinkCapabilities<'_>| {
        NegotiatorBuilder::default()
            .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
            .negotiate(Inputs::new(
                sink,
                &tmds_only_source(),
                &CableCapabilities::unconstrained(),
            ))
            .configs[0]
            .resolved
            .range
    };
    let mut sink = rgb8_sink();
    assert_eq!(range(&sink), SignalRange::Limited);
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = None;
    assert_eq!(range(&sink), SignalRange::Limited);
    sink.interface = display_types::SinkInterface::Dvi;
    assert_eq!(range(&sink), SignalRange::Full);
    sink.hdmi_vsdb = false;
    sink.vsdb_max_tmds_mhz = None;
    assert_eq!(range(&sink), SignalRange::Full);
}

/// YCbCr is limited range whether the mode sends RGB limited or full.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn the_range_follows_the_encoding() {
    use display_types::cea861::vic_to_mode;
    use display_types::{ColorFormat, SignalRange};

    let mut sink = rgb8_sink();
    sink.color_capabilities.ycbcr444 = ColorBitDepths::BPC_8;
    let ranges = |mode: VideoMode| {
        let configs = NegotiatorBuilder::default()
            .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
            .negotiate(Inputs::new(
                &sink,
                &tmds_only_source(),
                &CableCapabilities::unconstrained(),
            ))
            .configs;
        [ColorFormat::Rgb444, ColorFormat::YCbCr444].map(|encoding| {
            configs
                .iter()
                .find(|c| c.resolved.color_encoding == encoding)
                .map(|c| c.resolved.range)
        })
    };
    let limited = Some(SignalRange::Limited);
    let full = Some(SignalRange::Full);
    // A CE mode, and one that is in no CE table.
    assert_eq!(ranges(vic_to_mode(16).unwrap()), [limited, limited]);
    let it = VideoMode::new(1280, 1024, 60u16, false).with_pixel_clock(108_000);
    assert_eq!(ranges(it), [full, limited]);
}

/// 4:2:2 is listed as deep as the sink takes it, though its own depth list only says that it
/// does.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn deep_ycbcr422_is_listed() {
    use display_types::{ColorBitDepth, ColorFormat};

    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let mut sink = rgb8_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth12);
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    let mut depths: Vec<ColorBitDepth> = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs
        .iter()
        .filter(|c| c.resolved.color_encoding == ColorFormat::YCbCr422)
        .map(|c| c.resolved.bit_depth)
        .collect();
    depths.sort_by_key(|depth| depth.bits_per_primary());
    assert_eq!(
        depths,
        [
            ColorBitDepth::Depth8,
            ColorBitDepth::Depth10,
            ColorBitDepth::Depth12
        ]
    );
}

/// A sink stated to be DVI is offered RGB at 8 bits on TMDS and nothing else, at full range
/// even with an HDMI block.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_dvi_sink_is_offered_rgb_8_bit_on_tmds() {
    use display_types::cea861::vic_to_mode;
    use display_types::{ColorBitDepth, ColorFormat, SignalRange, SinkInterface};

    let mode = vic_to_mode(16).unwrap();
    let mut sink = rgb8_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth12);
    sink.color_capabilities.ycbcr444 = ColorBitDepths::BPC_8;
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = None;
    sink.interface = SinkInterface::Dvi;
    let configs = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(core::slice::from_ref(&mode)))
        .negotiate(Inputs::new(
            &sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ))
        .configs;
    assert_eq!(configs.len(), 1);
    let resolved = &configs[0].resolved;
    assert_eq!(resolved.color_encoding, ColorFormat::Rgb444);
    assert_eq!(resolved.bit_depth, ColorBitDepth::Depth8);
    assert_eq!(resolved.link, LinkMode::Tmds);
    assert_eq!(resolved.range, SignalRange::Full);
}

/// Under rules that hold the pixel clock maximum to every mode, warns, and refuses a
/// candidate declared by `refused` alone.
struct ReadsTheRules {
    refused: display_types::ModeSource,
}

impl crate::engine::rule::ConstraintRule<Violation> for ReadsTheRules {
    fn display_name(&self) -> &'static str {
        "reads_the_rules"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<Violation> {
        let sources = config.declarations.iter().map(|mode| mode.source);
        (inputs.rules.pixel_clock_scope == RangeLimitScope::All && sources.eq([Some(self.refused)]))
            .then_some(Violation::ColorEncodingUnsupported)
    }

    fn warnings(&self, inputs: Inputs<'_>, _: &CandidateConfig<'_>, warn: &mut dyn FnMut(Warning)) {
        if inputs.rules.pixel_clock_scope == RangeLimitScope::All {
            warn(Warning::CableBandwidthMarginal);
        }
    }
}

/// The caller's rules reach an added rule: on the candidate, in its warnings, and on each
/// declaration checked alone.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn an_added_rule_reads_the_callers_rules() {
    use display_types::{EstablishedTiming, ModeSource};
    let declared = |timing| {
        let mut mode = VideoMode::new(640, 480, 60u16, false);
        mode.source = Some(ModeSource::Established { timing });
        mode
    };
    let first = ModeSource::Established {
        timing: EstablishedTiming::M640x480At60,
    };
    let second = ModeSource::Established {
        timing: EstablishedTiming::M640x480At67,
    };
    let mut sink = rgb8_sink();
    let listed = [
        declared(EstablishedTiming::M640x480At60),
        declared(EstablishedTiming::M640x480At67),
    ];
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let builder = NegotiatorBuilder::default().with_extra_rule(ReadsTheRules { refused: second });
    let inputs = Inputs::new(&sink, &source, &cable);

    let (Negotiation { configs, .. }, rejected) = builder.negotiate_with_log(inputs);
    assert!(rejected.is_empty());
    assert_eq!(configs.len(), 1);
    assert!(configs[0].sources.iter().eq(&[first, second]));
    // Established timings without a clock, so the rates are estimates.
    assert!(matches!(
        configs[0].warnings.iter().collect::<Vec<_>>()[..],
        [Warning::TimingEstimated]
    ));

    let rules = RuleOptions::new().with_pixel_clock_scope(RangeLimitScope::All);
    let (Negotiation { configs, .. }, rejected) =
        builder.negotiate_with_log(inputs.with_rules(&rules));
    assert!(rejected.is_empty());
    assert_eq!(configs.len(), 1);
    assert!(configs[0].sources.iter().eq(&[first]));
    assert!(matches!(
        configs[0].warnings.iter().collect::<Vec<_>>()[..],
        [Warning::TimingEstimated, Warning::CableBandwidthMarginal]
    ));
    assert!(configs[0].trace.iter().any(|step| matches!(
        step,
        DecisionStep::DeclarationLeftOut { source, violations, .. }
            if *source == Some(second)
                && violations.as_ref().is_some_and(|v| v.first().rule == "reads_the_rules")
    )));

    // Alone, the declaration's candidate is refused outright.
    let mut alone = sink;
    let second_alone = [declared(EstablishedTiming::M640x480At67)];
    alone.modes = crate::SinkModes::listed(&second_alone);
    let (Negotiation { configs, .. }, rejected) =
        builder.negotiate_with_log(Inputs::new(&alone, &source, &cable).with_rules(&rules));
    assert!(configs.is_empty());
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].violations[0].rule, "reads_the_rules");
}

/// A mode declared more than 128 times has its first 128 declarations for sources; the others
/// are left out in the trace, without a violation unless they have one.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn declarations_past_the_128th_are_left_out() {
    use display_types::{DtdArea, ModeSource};
    let listed: Vec<VideoMode> = (0..130u8)
        .map(|index| {
            let mut mode = display_types::cea861::vic_to_mode(16).unwrap();
            mode.source = Some(ModeSource::Dtd {
                block: 0,
                area: DtdArea::Descriptors,
                index,
            });
            mode
        })
        .collect();
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let configs = NegotiatorBuilder::default()
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].sources.len(), 128);
    assert_eq!(
        configs[0].sources.iter().last(),
        listed[127].source.as_ref()
    );
    let left_out: Vec<_> = configs[0]
        .trace
        .iter()
        .filter_map(|step| match step {
            DecisionStep::DeclarationLeftOut {
                source, violations, ..
            } => Some((*source, violations.is_some())),
            _ => None,
        })
        .collect();
    assert_eq!(
        left_out,
        [(listed[128].source, false), (listed[129].source, false)]
    );
}

/// A warning type of the caller's own.
#[derive(Debug)]
enum OwnWarning {
    Built(Warning),
    Resolved(u16),
}

impl From<Warning> for OwnWarning {
    fn from(warning: Warning) -> Self {
        Self::Built(warning)
    }
}

impl core::fmt::Display for OwnWarning {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self, f)
    }
}

impl ConfigWarning for OwnWarning {
    fn facts(&self) -> RankFacts {
        match self {
            Self::Built(warning) => warning.facts(),
            Self::Resolved(_) => RankFacts::empty(),
        }
    }
}

/// An engine that warns with a type of its own and accepts everything.
struct OwnEngine;

impl ConstraintEngine for OwnEngine {
    type Warning = OwnWarning;
    type Violation = Violation;

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> CheckResult<OwnWarning, Violation> {
        let mut warnings = crate::engine::Warnings::new();
        warnings.push(OwnWarning::Built(Warning::CableBandwidthMarginal));
        Ok(warnings)
    }
}

struct OwnRanker;

impl ConfigRanker for OwnRanker {
    fn compare(&self, _: &Ranked<'_>, _: &Ranked<'_>, _: &RankingContext<'_>) -> Ordering {
        Ordering::Equal
    }

    fn explain<V>(&self, _: &Ranked<'_>, _: &RankingContext<'_>, _: &mut ReasoningTrace<V>) {}
}

/// A resolver of the caller's own: it takes the number of the permitting declarations for the
/// warning, asks for full range, and says so.
struct OwnResolver;

impl ConfigResolver for OwnResolver {
    type Warning = OwnWarning;

    fn resolve(
        &self,
        _: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
        permitting: Declarations<'_>,
        record: &mut dyn Recorder<OwnWarning>,
    ) -> ResolvedDisplayConfig {
        record.warn(OwnWarning::Resolved(permitting.iter().count() as u16));
        record.derived(Derived::Range {
            value: SignalRange::Full,
            reason: RangeReason::FormatDefault,
        });
        ResolvedDisplayConfig::new(
            candidate.mode.clone(),
            candidate.color_encoding,
            candidate.bit_depth,
            candidate.link,
            SignalRange::Full,
        )
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_resolver_and_a_warning_type_of_the_callers_own_are_used() {
    let listed = [
        display_types::cea861::vic_to_mode(16).unwrap(),
        display_types::cea861::vic_to_mode(16).unwrap(),
    ];
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);

    let builder = NegotiatorBuilder::default()
        .with_engine(OwnEngine)
        .with_ranker(OwnRanker);
    let configs = builder.with_resolver(OwnResolver).negotiate(inputs).configs;
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].resolved.range, SignalRange::Full);
    assert!(matches!(
        configs[0].warnings.iter().collect::<Vec<_>>()[..],
        [
            OwnWarning::Built(Warning::CableBandwidthMarginal),
            OwnWarning::Resolved(2)
        ]
    ));
    assert!(matches!(
        configs[0].trace.iter().last(),
        Some(DecisionStep::Derived(Derived::Range {
            value: SignalRange::Full,
            ..
        }))
    ));

    assert_eq!(
        format!("{}", configs[0].warnings.iter().nth(1).unwrap()),
        "Resolved(2)"
    );

    // The built-in resolver, for the caller's warning type.
    let configs = NegotiatorBuilder::default()
        .with_engine(OwnEngine)
        .with_ranker(OwnRanker)
        .with_resolver(DefaultResolver::new())
        .negotiate(inputs)
        .configs;
    assert_eq!(configs[0].resolved.range, SignalRange::Limited);
}

/// One request stands for every mode: it applies to those whose VIC allows it, and is warned
/// about on the others, which take the rule's.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_requested_repetition_applies_to_the_modes_that_allow_it() {
    use display_types::PixelRepetition;
    let vic = |vic| display_types::cea861::vic_to_mode(vic).unwrap();
    // 1440x480i, which is always sent twice; 1440x480p, once or twice; 1920x1080p, once.
    let listed = [vic(6), vic(14), vic(16)];
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);

    let seen = |copies: Option<u8>| {
        let request = crate::SignalRequest::new()
            .with_pixel_repetition(copies.and_then(PixelRepetition::new));
        let mut seen: Vec<(u16, u8, Option<u8>)> = NegotiatorBuilder::default()
            .negotiate(inputs.with_request(&request))
            .configs
            .iter()
            .map(|config| {
                let refused = config.warnings.iter().find_map(|warning| match warning {
                    Warning::RepetitionNotAllowed { repetition } => Some(repetition.get()),
                    _ => None,
                });
                let mode = config.resolved.mode();
                let stated = config.resolved.pixel_repetition.unwrap().get();
                (
                    mode.width + u16::from(mode.is_interlaced()),
                    stated,
                    refused,
                )
            })
            .collect();
        seen.sort_unstable();
        seen
    };
    assert_eq!(
        seen(None),
        [(1440, 0, None), (1441, 1, None), (1920, 0, None)]
    );
    assert_eq!(
        seen(Some(0)),
        [(1440, 0, None), (1441, 1, Some(0)), (1920, 0, None)]
    );
    assert_eq!(
        seen(Some(1)),
        [(1440, 1, None), (1441, 1, None), (1920, 0, Some(1))]
    );
}

// ── one configuration ─────────────────────────────────────────────────────

/// A mode of each kind that the pipeline prepares: an SD pair declared in both aspects, 480i
/// held 720 wide, 1080p declared by two VICs and a descriptor, a mode with no pixel clock
/// beside its timed entry, and a mode of no VIC that states an aspect.
fn mixed_modes() -> Vec<VideoMode> {
    use display_types::{ModeSource, PictureAspect, Vic};
    let svd = |index: u8, code: u8| {
        let mut mode = display_types::cea861::vic_to_mode(code).unwrap();
        mode.source = Some(ModeSource::Svd {
            block: 1,
            index,
            vic: Vic::new(u16::from(code)),
        });
        mode
    };
    let mut narrow = svd(3, 6);
    narrow.width = 720;
    narrow.h_front_porch = 19;
    narrow.h_sync_width = 62;
    narrow.h_blank = Some(138);
    narrow.pixel_clock_khz = Some(13_500);
    let mut untimed = VideoMode::new(1920, 1080, 60u32, false);
    untimed.picture_aspect = Some(PictureAspect::R16_9);
    let mut own = VideoMode::new(1234, 567, 60u32, false);
    own.picture_aspect = Some(PictureAspect::R4_3);
    vec![
        svd(0, 2),
        svd(1, 3),
        svd(2, 76),
        narrow,
        svd(4, 16),
        untimed,
        own,
    ]
}

/// The candidates `builder` enumerates for `inputs`.
fn enumerated<'a, E, R, Re>(
    builder: &'a NegotiatorBuilder<E, DefaultEnumerator, R, Re>,
    inputs: Inputs<'a>,
    slots: &'a mut Vec<ModeSlot>,
) -> Vec<CandidateConfig<'a>> {
    slots.resize(inputs.sink.modes.len(), ModeSlot::EMPTY);
    builder.enumerator.group(inputs.sink.modes, slots).unwrap();
    builder.enumerator.enumerate(inputs, slots).collect()
}

#[cfg(any(feature = "alloc", feature = "std"))]
/// Every configuration a negotiation accepts is what `resolve` gives for the same candidate,
/// in all it says, and `resolve` and `check` accept the same candidates.
/// Returns how many it accepts, and how many candidates are refused.
fn assert_resolve_agrees(inputs: Inputs<'_>) -> (usize, usize) {
    let builder = NegotiatorBuilder::default();
    let (
        Negotiation {
            configs: negotiated,
            ..
        },
        rejected,
    ) = builder.negotiate_with_log(inputs);
    let mut slots = Vec::new();
    let mut alone: Vec<NegotiatedConfig> = Vec::new();
    let mut refused = 0;
    for candidate in enumerated(&builder, inputs, &mut slots) {
        // The aspect a caller's mode states is asked for, which a negotiation does not do.
        let mut mode = candidate.mode.clone();
        mode.picture_aspect = None;
        let mut candidate = candidate.clone();
        candidate.mode = &mode;
        let checked = builder.check(inputs, &candidate);
        match builder.resolve(inputs, &candidate) {
            Ok(config) => {
                assert!(checked.is_ok());
                if alone.iter().all(|seen| seen.resolved != config.resolved) {
                    alone.push(config);
                }
            }
            Err(violations) => {
                let checked = checked.expect_err("refused by both");
                assert_eq!(format!("{checked:?}"), format!("{violations:?}"));
                refused += 1;
            }
        }
    }
    assert_eq!(refused, rejected.len());
    // The ranker's steps are the one thing a single configuration does not have.
    let described = |configs: &[NegotiatedConfig]| {
        let mut all: Vec<String> = configs
            .iter()
            .map(|config| {
                let steps: Vec<_> = config
                    .trace
                    .iter()
                    .filter(|step| !matches!(step, DecisionStep::PreferenceApplied { .. }))
                    .collect();
                format!(
                    "{:?} {:?} {:?} {steps:?}",
                    config.resolved, config.sources, config.warnings
                )
            })
            .collect();
        all.sort_unstable();
        all
    };
    assert_eq!(described(&alone), described(&negotiated));
    (negotiated.len(), refused)
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn resolve_gives_what_a_negotiation_gives() {
    use crate::SignalRequest;
    use display_types::{PictureAspect, SignalRange};
    let listed = mixed_modes();
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    // Too little for 1080p, so some candidates are refused.
    let mut source = source;
    source.max_tmds_clock_khz = Limit::Known(100_000);
    let inputs = Inputs::new(&sink, &source, &cable);
    let counts = assert_resolve_agrees(inputs);
    assert_eq!(counts, (3, 1));

    let request = SignalRequest::new()
        .with_range(Some(SignalRange::Limited))
        .with_picture_aspect(Some(PictureAspect::R4_3));
    assert_eq!(assert_resolve_agrees(inputs.with_request(&request)), counts);

    // HDR, its colorimetry and ALLM, to a sink that has them for RGB only.
    let metadata = HdrStaticMetadata::new(HdrEotf::ST2084, 1, None, None, None);
    let mut forum = crate::types::ForumFacts::new();
    forum.allm = true;
    let sink = sink
        .with_hdr_static(Some(&metadata))
        .with_colorimetry(Some(ColorimetryBlock::new(ColorimetryFlags::BT2020RGB, 0)))
        .with_forum(Some(forum));
    let request = SignalRequest::new()
        .with_transfer(Eotf::Pq)
        .with_colorimetry(SignalColorimetry::Bt2020)
        .with_allm(true);
    let inputs = Inputs::new(&sink, &source, &cable).with_request(&request);
    assert_eq!(assert_resolve_agrees(inputs), counts);
}

/// The capacity rule's audio warnings, too, under each thing done with audio that does not
/// fit.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn resolve_and_negotiate_agree_on_audio_that_does_not_fit() {
    use crate::engine::checks::FrlAudioOverflow;
    use display_types::FrlRate;
    use display_types::cea861::{
        AudioFormat, AudioFormatInfo, AudioSampleRates, HdmiForumFrl, ShortAudioDescriptor,
    };

    let listed = [VideoMode::new(3840, 2160, 120u32, false)
        .with_pixel_clock(533_250)
        .with_h_blank(95)];
    let audio = [ShortAudioDescriptor::new(
        AudioFormat::Lpcm,
        8,
        AudioSampleRates::HZ_192000,
        AudioFormatInfo::Raw(0),
    )];
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    sink.audio = Some(&audio);
    let mut forum = crate::types::ForumFacts::new();
    forum.max_frl_rate = HdmiForumFrl::Rate12Gbps4Lanes;
    let sink = sink.with_forum(Some(forum));
    let mut source = tmds_only_source();
    source.max_frl_rate = Limit::Known(HdmiForumFrl::Rate12Gbps4Lanes);
    let cable = CableCapabilities::unconstrained();
    for (overflow, kind) in [
        (FrlAudioOverflow::Warn, "AudioExceedsLink"),
        (FrlAudioOverflow::ReduceThenReject, "AudioReduced"),
        (FrlAudioOverflow::Reject, ""),
    ] {
        let rules = RuleOptions::new().with_frl_audio_overflow(overflow);
        let inputs = Inputs::new(&sink, &source, &cable).with_rules(&rules);
        assert_resolve_agrees(inputs);
        let at_the_top: Vec<_> = NegotiatorBuilder::default()
            .negotiate(inputs)
            .configs
            .into_iter()
            .filter(|config| {
                config.resolved.link
                    == LinkMode::Frl {
                        rate: FrlRate::Rate12Gbps4Lanes,
                        dsc: None,
                    }
            })
            .collect();
        assert_eq!(at_the_top.is_empty(), kind.is_empty(), "{overflow:?}");
        for config in at_the_top {
            let warnings = format!("{:?}", config.warnings);
            assert!(warnings.contains(kind), "{overflow:?}: {warnings}");
        }
    }
}

/// With VRR asked for, of the three accepted the two the sink's range covers have it and the
/// other says why not; a source whose VRR is unknown is relied on for the two.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn resolve_and_negotiate_agree_on_vrr() {
    use crate::{SignalRequest, UnknownLimits};
    use display_types::Vrr;
    // 720p60; 480p60; 1080p60, over the source's rate; 1080p30, below the range.
    let listed = [4, 2, 16, 34].map(|vic| display_types::cea861::vic_to_mode(vic).unwrap());
    let mut forum = crate::types::ForumFacts::new();
    forum.vrr_min_hz = Some(40);
    forum.vrr_max_hz = Some(120);
    let mut sink = rgb8_sink().with_forum(Some(forum));
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let mut source = source;
    source.max_tmds_clock_khz = Limit::Known(100_000);
    let request = SignalRequest::new().with_vrr(true);
    let inputs = Inputs::new(&sink, &source, &cable).with_request(&request);
    assert_eq!(assert_resolve_agrees(inputs), (3, 1));
    let configs = NegotiatorBuilder::default().negotiate(inputs).configs;
    for config in &configs {
        let warned = config
            .warnings
            .iter()
            .any(|warning| matches!(warning, Warning::VrrNotPossible { .. }));
        let relies = config.warnings.iter().any(|warning| {
            matches!(warning, Warning::SourceUnknown { limits }
                if limits.contains(UnknownLimits::VRR))
        });
        let enabled = matches!(config.resolved.vrr, Vrr::Enabled(_));
        assert_eq!(warned, !enabled);
        assert_eq!(relies, enabled);
    }
    let enabled = configs
        .iter()
        .filter(|config| matches!(config.resolved.vrr, Vrr::Enabled(_)));
    assert_eq!(enabled.count(), 2);
}

/// One mode gives a configuration that keeps HDR and one that does not: by the depth under a
/// setting, and by the encoding under the gate on BT.2020.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_negotiation_keeps_and_refuses_hdr_in_one_mode() {
    use crate::SignalRequest;
    use crate::resolver::HdrAt8Bits;
    let modes = [display_types::cea861::vic_to_mode(16).unwrap()];
    let metadata = HdrStaticMetadata::new(HdrEotf::ST2084, 1, None, None, None);
    let mut sink = rgb8_sink()
        .with_hdr_static(Some(&metadata))
        .with_colorimetry(Some(ColorimetryBlock::new(ColorimetryFlags::BT2020RGB, 0)));
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    sink.color_capabilities.ycbcr444 = sink.color_capabilities.rgb444;
    sink.modes = crate::SinkModes::listed(&modes);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let request = SignalRequest::new().with_transfer(Eotf::Pq);
    let rules = RuleOptions::new().with_hdr_at_8_bits(HdrAt8Bits::Refused);
    let inputs = Inputs::new(&sink, &source, &cable)
        .with_request(&request)
        .with_rules(&rules);
    let configs = NegotiatorBuilder::default().negotiate(inputs).configs;
    assert!(!configs.is_empty());
    let mut missing_seen = Vec::new();
    for config in &configs {
        let rgb = config.resolved.color_encoding == ColorFormat::Rgb444;
        let deep = config.resolved.bit_depth == ColorBitDepth::Depth10;
        let mut expected = HdrMissing::empty();
        if !rgb {
            expected |= HdrMissing::BT2020;
        }
        if !deep {
            expected |= HdrMissing::DEPTH;
        }
        let missing: Vec<_> = config
            .warnings
            .iter()
            .filter_map(|warning| match warning {
                Warning::HdrNotPermitted { missing } => Some(*missing),
                _ => None,
            })
            .collect();
        if expected.is_empty() {
            assert!(missing.is_empty());
            assert_eq!(config.resolved.transfer, Eotf::Pq);
        } else {
            assert_eq!(missing, [expected]);
            assert_eq!(config.resolved.transfer, Eotf::TraditionalGammaSdr);
        }
        missing_seen.push(expected);
    }
    for expected in [HdrMissing::empty(), HdrMissing::BT2020, HdrMissing::DEPTH] {
        assert!(missing_seen.contains(&expected), "{expected:?}");
    }
    assert_resolve_agrees(inputs);
}

/// The aspect the caller's mode states is asked for, unless the request has one.
#[test]
fn resolve_asks_for_the_aspect_of_the_callers_mode() {
    use crate::SignalRequest;
    use display_types::PictureAspect::{R4_3, R16_9};
    let listed = mixed_modes();
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let mut mode = display_types::cea861::vic_to_mode(2).unwrap();
    let builder = NegotiatorBuilder::default();
    let aspect = |mode: &VideoMode, request: &SignalRequest| {
        let candidate = CandidateConfig::new(
            mode,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            LinkMode::Tmds,
        );
        let inputs = inputs.with_request(request);
        let config = builder.resolve(inputs, &candidate).expect("viable");
        config.resolved.mode().picture_aspect
    };
    let none = SignalRequest::new();
    assert_eq!(aspect(&mode, &none), Some(R4_3));
    assert_eq!(
        aspect(&mode, &none.with_picture_aspect(Some(R16_9))),
        Some(R16_9)
    );
    // Both are declared, and the mode states neither.
    mode.picture_aspect = None;
    assert_eq!(aspect(&mode, &none), Some(R16_9));
}

/// An engine that refuses 4:3 where the request asks for it.
struct No4To3;

impl ConstraintEngine for No4To3 {
    type Warning = Warning;
    type Violation = Violation;

    fn check(
        &self,
        inputs: Inputs<'_>,
        _: &CandidateConfig<'_>,
    ) -> CheckResult<Warning, Violation> {
        if inputs.request.picture_aspect == Some(display_types::PictureAspect::R4_3) {
            let mut violations = Violations::new(Violation::ModeNotListed);
            violations.push(Violation::ModeNotListed);
            return Err(violations);
        }
        Ok(crate::engine::Warnings::new())
    }
}

/// `check` and `resolve` judge by the negotiator's engine, with the same request.
#[test]
fn check_and_resolve_use_the_negotiators_rules() {
    let listed = mixed_modes();
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_engine(No4To3);
    for (code, refused) in [(2, true), (3, false)] {
        let mode = display_types::cea861::vic_to_mode(code).unwrap();
        let candidate = CandidateConfig::new(
            &mode,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            LinkMode::Tmds,
        );
        assert_eq!(builder.check(inputs, &candidate).is_err(), refused);
        assert_eq!(builder.resolve(inputs, &candidate).is_err(), refused);
    }
    // A negotiation asks for none.
    #[cfg(any(feature = "alloc", feature = "std"))]
    assert!(!builder.negotiate(inputs).configs.is_empty());
}

/// Every mode is one.
struct AllOne;

impl ModeMatch for AllOne {
    type Difference = ();

    fn differences(&self, _: &VideoMode, _: &VideoMode) -> Option<()> {
        None
    }

    fn kind(&self) -> MatchKind {
        MatchKind::Custom(None)
    }
}

/// The declarations of `resolve` are those the negotiator's grouping rule makes one mode, and
/// its resolver is the negotiator's.
#[test]
fn resolve_uses_the_negotiators_grouping_rule_and_resolver() {
    let listed = mixed_modes();
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let mode = display_types::cea861::vic_to_mode(2).unwrap();
    let candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );

    let config = NegotiatorBuilder::default()
        .resolve(inputs, &candidate)
        .expect("viable");
    assert_eq!(config.sources.len(), 2);

    let builder = NegotiatorBuilder::default()
        .with_enumerator(DefaultEnumerator::new(AllOne, DetailOrder))
        .with_engine(OwnEngine)
        .with_resolver(OwnResolver);
    let config = builder.resolve(inputs, &candidate).expect("viable");
    // Every entry but the mode without a timing speaks for it, and it too.
    assert_eq!(config.sources.len(), 5);
    assert!(matches!(
        config.warnings.iter().collect::<Vec<_>>()[..],
        [
            OwnWarning::Built(Warning::CableBandwidthMarginal),
            OwnWarning::Resolved(_)
        ]
    ));
    assert!(matches!(
        config.trace.iter().next(),
        Some(DecisionStep::Grouped {
            rule: MatchKind::Custom(None),
            declarations: 7,
            ..
        })
    ));
}

/// The free functions are the default negotiator's.
#[test]
fn the_free_functions_are_the_default_negotiators() {
    let listed = mixed_modes();
    let mut sink = rgb8_sink();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default();
    for mode in &listed {
        let candidate = CandidateConfig::new(
            mode,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            LinkMode::Tmds,
        );
        assert_eq!(
            format!("{:?}", crate::resolve(inputs, &candidate)),
            format!("{:?}", builder.resolve(inputs, &candidate))
        );
        assert_eq!(
            format!("{:?}", crate::is_config_viable(inputs, &candidate)),
            format!("{:?}", builder.check(inputs, &candidate))
        );
    }
}

/// 2160p60 declared twice: at 16:9 by VIC 97, which takes YCbCr 4:2:0 and nothing else, and at
/// 64:27 by VIC 107, which takes it beside the others. With it a 720-wide 480p naming VIC 14,
/// which is sent 1440 wide with each pixel twice, though VIC 14 allows once.
fn split_declarations() -> (Vec<VideoMode>, SinkCapabilities<'static>) {
    use display_types::{ModeSource, Vic};
    let svd = |index: u8, code: u8| {
        let mut mode = display_types::cea861::vic_to_mode(code).unwrap();
        mode.source = Some(ModeSource::Svd {
            block: 1,
            index,
            vic: Vic::new(u16::from(code)),
        });
        mode
    };
    let mut narrow = svd(2, 14);
    narrow.width = 720;
    narrow.h_front_porch = 16;
    narrow.h_sync_width = 62;
    narrow.h_blank = Some(138);
    narrow.pixel_clock_khz = Some(27_000);

    let mut sink = rgb8_sink();
    sink.color_capabilities.ycbcr444 = ColorBitDepths::BPC_8;
    sink.color_capabilities.ycbcr420 = ColorBitDepths::BPC_8;
    sink.ycbcr420_only.insert(97);
    sink.ycbcr420_capable.insert(107);
    let mut forum = crate::ForumFacts::new();
    forum.max_tmds_mhz = Some(600);
    forum.scdc_present = true;
    sink.forum = Some(forum);
    (vec![svd(0, 97), svd(1, 107), narrow], sink)
}

/// The resolver is given the declarations that permit a configuration, not all of them.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn the_aspect_is_read_from_the_permitting_declarations() {
    use display_types::PictureAspect::{R16_9, R64_27};
    let (listed, mut sink) = split_declarations();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default();
    let negotiated = builder.negotiate(inputs).configs;

    let mut mode = display_types::cea861::vic_to_mode(97).unwrap();
    mode.picture_aspect = None;
    for (encoding, aspect, sources, derived) in [
        (ColorFormat::Rgb444, R64_27, 1, false),
        (ColorFormat::YCbCr420, R16_9, 2, true),
    ] {
        let found = negotiated
            .iter()
            .find(|config| {
                config.resolved.mode().width == 3840 && config.resolved.color_encoding == encoding
            })
            .expect("offered");
        let candidate =
            CandidateConfig::new(&mode, encoding, ColorBitDepth::Depth8, LinkMode::Tmds);
        let alone = builder.resolve(inputs, &candidate).expect("viable");
        for config in [found, &alone] {
            assert_eq!(config.resolved.mode().picture_aspect, Some(aspect));
            assert_eq!(config.sources.len(), sources);
            let stepped = config
                .trace
                .iter()
                .any(|step| matches!(step, DecisionStep::Derived(Derived::PictureAspect { .. })));
            assert_eq!(stepped, derived, "{encoding:?}");
        }
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn resolve_agrees_over_split_declarations_and_a_widened_mode() {
    let (listed, mut sink) = split_declarations();
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    assert_eq!(assert_resolve_agrees(inputs), (5, 1));

    // The count of the widening is above the fewest of VIC 14, in both.
    let builder = NegotiatorBuilder::default();
    let widened = builder
        .negotiate(inputs)
        .configs
        .into_iter()
        .find(|config| config.resolved.mode().width == 1440)
        .expect("offered");
    assert_eq!(
        widened.resolved.pixel_repetition,
        display_types::PixelRepetition::new(1)
    );
}

// ── a ranker and a warning type of the caller's own ───────────────────────

/// A fact of the caller's own, in the bits no built-in part sets or reads.
const SHALLOW: RankFacts = RankFacts::from_bits_retain(1 << 24);

#[derive(Debug)]
enum DepthWarning {
    Built(Warning),
    Shallow,
}

impl From<Warning> for DepthWarning {
    fn from(warning: Warning) -> Self {
        Self::Built(warning)
    }
}

impl core::fmt::Display for DepthWarning {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self, f)
    }
}

impl ConfigWarning for DepthWarning {
    fn facts(&self) -> RankFacts {
        match self {
            Self::Built(warning) => warning.facts(),
            Self::Shallow => SHALLOW,
        }
    }
}

/// Accepts everything, and warns of 8 bits.
struct DepthEngine;

impl ConstraintEngine for DepthEngine {
    type Warning = DepthWarning;
    type Violation = Violation;

    fn check(
        &self,
        _: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
    ) -> CheckResult<DepthWarning, Violation> {
        let mut warnings = crate::engine::Warnings::new();
        if candidate.bit_depth == ColorBitDepth::Depth8 {
            warnings.push(DepthWarning::Shallow);
        }
        Ok(warnings)
    }
}

/// The default order with the caller's fact first.
struct ShallowFirst;

impl ConfigRanker for ShallowFirst {
    fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering {
        let shallow = |r: &Ranked<'_>| r.facts.contains(SHALLOW);
        shallow(b)
            .cmp(&shallow(a))
            .then_with(|| DefaultRanker.compare(a, b, context))
    }

    fn explain<V>(
        &self,
        config: &Ranked<'_>,
        _: &RankingContext<'_>,
        trace: &mut ReasoningTrace<V>,
    ) {
        if config.facts.contains(SHALLOW) {
            trace.push(DecisionStep::PreferenceApplied {
                preference: Preference::Custom {
                    name: "shallow first",
                },
            });
        }
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_custom_ranker_reads_a_custom_fact_through_the_negotiator() {
    let listed = [display_types::cea861::vic_to_mode(16).unwrap()];
    let mut sink = rgb8_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    sink.hdmi_vsdb = true;
    sink.modes = crate::SinkModes::listed(&listed);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let builder = NegotiatorBuilder::default()
        .with_engine(DepthEngine)
        .with_resolver(DefaultResolver::new())
        .with_ranker(ShallowFirst);
    let configs = builder
        .negotiate(Inputs::new(&sink, &source, &cable))
        .configs;

    let eight: Vec<bool> = configs
        .iter()
        .map(|config| config.resolved.bit_depth == ColorBitDepth::Depth8)
        .collect();
    let count = eight.iter().filter(|&&is| is).count();
    assert!(count > 0 && count < eight.len(), "{eight:?}");
    assert!(eight[..count].iter().all(|&is| is), "{eight:?}");
    for (config, is_eight) in configs.iter().zip(eight) {
        let said = config.trace.iter().any(|step| {
            matches!(
                step,
                DecisionStep::PreferenceApplied {
                    preference: Preference::Custom {
                        name: "shallow first"
                    }
                }
            )
        });
        assert_eq!(said, is_eight);
    }
    // The warning says itself beside what ranking reads of it.
    assert_eq!(format!("{}", DepthWarning::Shallow), "Shallow");
}

/// The most one configuration says of itself: a grouping step, a reason for each of the seven
/// derived values, and every preference the default ranker can apply to one configuration.
/// All of it fits without alloc.
#[test]
fn the_fullest_trace_fits() {
    use crate::SignalRequest;
    use crate::ranker::policy::{DscOrder, FrlCandidateHandling};
    use display_types::cea861::AudioFormat;
    use display_types::{AudioStream, PictureAspect};

    let mut mode = display_types::cea861::vic_to_mode(16).unwrap();
    // Without a clock the rates are estimates.
    mode.pixel_clock_khz = None;
    let listed = [mode.clone()];
    let metadata = HdrStaticMetadata::new(HdrEotf::ST2084, 1, None, None, None);
    let mut forum = crate::ForumFacts::new();
    forum.max_frl_rate = display_types::cea861::HdmiForumFrl::Rate12Gbps4Lanes;
    forum.scdc_present = true;
    forum.dsc = Some(display_types::cea861::HdmiForumDsc::new(
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        display_types::cea861::HdmiForumFrl::Rate12Gbps4Lanes,
        display_types::cea861::HdmiDscMaxSlices::Slices1,
        0,
    ));
    forum.vrr_min_hz = Some(48);
    let mut sink = rgb8_sink()
        .with_hdr_static(Some(&metadata))
        .with_colorimetry(Some(ColorimetryBlock::new(ColorimetryFlags::BT2020RGB, 0)))
        .with_forum(Some(forum));
    sink.modes = crate::SinkModes::listed(&listed);
    sink.preference.preferred = Some(&listed[0]);
    let source = SourceCapabilities::unknown();
    let cable = CableCapabilities::unconstrained();
    let request = SignalRequest::new()
        .with_range(Some(SignalRange::Limited))
        .with_pixel_repetition(Some(display_types::PixelRepetition::new(0).unwrap()))
        .with_picture_aspect(Some(PictureAspect::R16_9))
        .with_transfer(Eotf::Pq)
        .with_colorimetry(SignalColorimetry::Bt2020)
        .with_vrr(true)
        .with_allm(true)
        .with_audio(Some(AudioStream::new(AudioFormat::Lpcm, 8, 192_000)));
    let inputs = Inputs::new(&sink, &source, &cable).with_request(&request);
    let candidate = CandidateConfig::new(
        &listed[0],
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Frl {
            rate: display_types::FrlRate::Rate12Gbps4Lanes,
            dsc: Some(display_types::DscConfig::new()),
        },
    );
    let mut config = NegotiatorBuilder::default()
        .resolve(inputs, &candidate)
        .expect("viable");

    let mut policy = NegotiationPolicy::BEST_QUALITY;
    policy.dsc_order = DscOrder::UncompressedFirst;
    policy.frl_unverified = FrlCandidateHandling::Deprioritize;
    policy.prefer_vrr = true;
    let context = RankingContext::new(&policy, &sink, core::iter::once(&config.resolved));
    let facts = config.warnings.facts();
    DefaultRanker.explain(
        &Ranked::new(&config.resolved, facts),
        &context,
        &mut config.trace,
    );

    let derived = config
        .trace
        .iter()
        .filter(|step| matches!(step, DecisionStep::Derived(_)))
        .count();
    assert_eq!(derived, 7, "{:?}", config.trace);
    assert_eq!(
        (config.trace.len(), config.trace.dropped()),
        (MAX_TRACE_STEPS, 0),
        "{:?}",
        config.trace
    );
}

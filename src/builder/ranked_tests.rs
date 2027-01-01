//! The ranked calls, in every build: expected lists are written out here, and
//! `examples/negotiate/tests/order.rs` compares them with `negotiate` over whole EDIDs.

use core::cmp::Ordering;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use display_types::cea861::vic_to_mode;
use display_types::{ColorBitDepth, ColorBitDepths, LinkMode, PictureAspect, VideoMode};

use super::{insert, same};
#[cfg(feature = "serde")]
use crate::Cursor;
use crate::builder::NegotiatorBuilder;
use crate::engine::{CheckResult, ConstraintEngine, MAX_WARNINGS, Warnings};
use crate::enumerator::SliceEnumerator;
use crate::output::config::NegotiatedConfig;
use crate::output::summary::PreferredMode;
use crate::output::trace::DecisionStep;
use crate::output::warning::Warning;
use crate::ranker::{ConfigRanker, Preference, Ranked, RankingContext};
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{
    CableCapabilities, CandidateConfig, Inputs, ModeSlot, SinkModes, SlotsTooSmall,
};
use crate::{ReasoningTrace, SinkCapabilities};

/// A ranker that calls every configuration equal.
pub(super) struct AllEqual;

impl ConfigRanker for AllEqual {
    fn compare(&self, _: &Ranked<'_>, _: &Ranked<'_>, _: &RankingContext<'_>) -> Ordering {
        Ordering::Equal
    }

    fn explain<V>(&self, _: &Ranked<'_>, _: &RankingContext<'_>, _: &mut ReasoningTrace<V>) {}
}

/// 720p and then 1080p, so that the order differs from the enumeration.
pub(super) fn modes() -> [VideoMode; 2] {
    [vic_to_mode(4).unwrap(), vic_to_mode(16).unwrap()]
}

/// A sink of `listed` that takes RGB at 8 and 10 bits.
pub(super) fn sink(listed: &[VideoMode]) -> SinkCapabilities<'_> {
    let mut sink = hdmi_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    sink.hdmi_vsdb = true;
    sink.modes = SinkModes::listed(listed);
    sink
}

/// The width and depth of a configuration.
pub(super) fn pick<W, V>(config: &NegotiatedConfig<W, V>) -> (u16, ColorBitDepth) {
    (config.resolved.mode().width, config.resolved.bit_depth)
}

const W720_8: (u16, ColorBitDepth) = (1280, ColorBitDepth::Depth8);
const W720_10: (u16, ColorBitDepth) = (1280, ColorBitDepth::Depth10);
const W1080_8: (u16, ColorBitDepth) = (1920, ColorBitDepth::Depth8);
const W1080_10: (u16, ColorBitDepth) = (1920, ColorBitDepth::Depth10);

/// The native size first, and of one size the deeper.
const ORDER: [(u16, ColorBitDepth); 4] = [W1080_10, W1080_8, W720_10, W720_8];
/// As `SliceEnumerator` yields them.
pub(super) const ENUMERATED: [(u16, ColorBitDepth); 4] = [W720_8, W720_10, W1080_8, W1080_10];

#[test]
fn rank_into_fills_out_with_the_first_of_the_order() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&listed));
    let mut slots = [ModeSlot::EMPTY; 2];

    let mut out = [const { None }; 6];
    // What is in `out` before does not stay.
    for len in [6, 1, 3] {
        let out = &mut out[..len];
        let summary = builder.rank_into(inputs, &mut slots, out).unwrap();
        assert_eq!((summary.accepted, summary.rejected), (4, 0));
        let filled = out.iter().flatten().map(pick);
        assert!(filled.eq(ORDER.into_iter().take(len)), "{len}");
        assert!(out.iter().skip(ORDER.len()).all(Option::is_none));
    }
}

#[test]
fn rank_into_with_no_room_gives_the_summary() {
    let listed = modes();
    let mut sink = sink(&listed);
    sink.preference.preferred = listed.first();
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&listed));
    let mut slots = [ModeSlot::EMPTY; 2];
    let summary = builder.rank_into(inputs, &mut slots, &mut []).unwrap();
    assert_eq!((summary.accepted, summary.rejected), (4, 0));
    assert!(matches!(summary.preferred, PreferredMode::Accepted));
}

#[test]
fn rank_into_says_how_many_slots_it_needs() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default();
    let mut out = [None];
    let mut slots = [ModeSlot::EMPTY; 2];
    builder.rank_into(inputs, &mut slots, &mut out).unwrap();
    assert!(out[0].is_some());
    let refused = builder.rank_into(inputs, &mut slots[..1], &mut out);
    assert_eq!(
        refused.map(|summary| summary.accepted),
        Err(SlotsTooSmall::new(2))
    );
    assert!(out[0].is_none());
}

#[test]
fn configurations_called_equal_stay_in_the_order_of_enumeration() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&listed))
        .with_ranker(AllEqual);
    let mut slots = [ModeSlot::EMPTY; 2];
    for len in 1..=4 {
        let mut out = [const { None }; 4];
        builder
            .rank_into(inputs, &mut slots, &mut out[..len])
            .unwrap();
        assert!(
            out.iter()
                .flatten()
                .map(pick)
                .eq(ENUMERATED.into_iter().take(len))
        );
    }
}

/// A mode listed twice gives each configuration once, and its candidates are each counted.
#[test]
fn a_repeated_candidate_is_one_configuration() {
    let twice = [modes()[1].clone(), modes()[1].clone()];
    let sink = sink(&twice[..1]);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&twice));
    let mut slots = [ModeSlot::EMPTY; 1];
    let mut out = [const { None }; 4];
    let summary = builder.rank_into(inputs, &mut slots, &mut out).unwrap();
    assert_eq!(summary.accepted, 4);
    assert!(out.iter().flatten().map(pick).eq([W1080_10, W1080_8]));
}

/// Equal `resolved` is not enough: a configuration whose warnings tell ranking something else
/// is another one.
#[test]
fn a_repeat_has_equal_facts_too() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&listed));
    // The same configuration each time: a warning cannot be cloned.
    let first = || {
        let mut slots = [ModeSlot::EMPTY; 2];
        let mut out = [None];
        builder.rank_into(inputs, &mut slots, &mut out).unwrap();
        let [Some(config)] = out else {
            panic!("a configuration");
        };
        config
    };
    let plain = first();
    let mut estimated = first();
    estimated.warnings.push(Warning::TimingEstimated);
    // A warning that says nothing to ranking.
    let mut marginal = first();
    marginal.warnings.push(Warning::CableBandwidthMarginal);
    assert!(same(&plain, &marginal));
    assert!(!same(&plain, &estimated));

    let equal = |_: &NegotiatedConfig, _: &NegotiatedConfig| Ordering::Equal;
    let mut out = [const { None }; 3];
    let mut len = 0;
    for new in [plain, marginal, estimated] {
        insert(&mut out, &mut len, new, equal);
    }
    assert_eq!(len, 2);
    // The first of the two stands, without the warning of the second.
    let [Some(stood), Some(other), None] = &out else {
        panic!("two configurations");
    };
    assert_eq!(
        stood.warnings.iter().count(),
        first().warnings.iter().count()
    );
    assert!(!same(stood, other));
}

/// Whether the trace says the ranker put the configuration at the native size.
fn says_native<W, V>(config: &NegotiatedConfig<W, V>) -> bool {
    config.trace.iter().any(|step| {
        matches!(
            step,
            DecisionStep::PreferenceApplied {
                preference: Preference::NativeResolution
            }
        )
    })
}

#[test]
fn the_ranked_calls_record_what_the_ranker_applied() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&listed));
    let mut slots = [ModeSlot::EMPTY; 2];
    let mut out = [const { None }; 4];
    builder.rank_into(inputs, &mut slots, &mut out).unwrap();
    // The two of 1920x1080, which is the native size.
    let native = out.iter().flatten().map(says_native);
    assert!(native.eq([true, true, false, false]));
    let first = builder.best_after(inputs, &mut slots, None).unwrap();
    assert!(says_native(&first.next.unwrap().0));
}

/// Steps down `builder`'s order with `best_after` until it ends.
fn steps<E, R, const N: usize>(
    builder: &NegotiatorBuilder<E, SliceEnumerator<'_>, R>,
    inputs: Inputs<'_>,
) -> [Option<(u16, ColorBitDepth)>; N]
where
    E: ConstraintEngine<Warning = Warning>,
    R: ConfigRanker,
{
    let mut slots = [ModeSlot::EMPTY; 4];
    let mut cursor = None;
    let mut steps = [None; N];
    for step in &mut steps {
        let after = builder
            .best_after(inputs, &mut slots, cursor.as_ref())
            .unwrap();
        let Some((config, next)) = after.next else {
            break;
        };
        *step = Some(pick(&config));
        cursor = Some(next);
    }
    steps
}

#[test]
fn best_after_steps_down_the_order() {
    let listed = modes();
    let mut sink = sink(&listed);
    sink.preference.preferred = listed.first();
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&listed));
    let [a, b, c, d] = ORDER.map(Some);
    assert_eq!(steps(&builder, inputs), [a, b, c, d, None]);

    // The summary is of all the candidates at every step, the one past the end too.
    let mut slots = [ModeSlot::EMPTY; 2];
    let mut cursor = None;
    for step in 0..=4 {
        let after = builder
            .best_after(inputs, &mut slots, cursor.as_ref())
            .unwrap();
        assert_eq!((after.summary.accepted, after.summary.rejected), (4, 0));
        assert!(matches!(after.summary.preferred, PreferredMode::Accepted));
        match after.next {
            Some((_, next)) => cursor = Some(next),
            None => assert_eq!(step, 4),
        }
    }
}

#[test]
fn best_after_takes_equal_ones_in_the_order_of_enumeration() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&listed))
        .with_ranker(AllEqual);
    let [a, b, c, d] = ENUMERATED.map(Some);
    assert_eq!(steps(&builder, inputs), [a, b, c, d, None]);
}

/// A repeat of a configuration that has been given is not given again, whether it is the
/// cursor's own or an earlier one's.
#[test]
fn best_after_gives_a_repeated_configuration_once() {
    let [narrow, wide] = modes();
    let twice = [wide.clone(), narrow.clone(), wide, narrow];
    let sink = sink(&twice[..2]);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&twice));
    let [a, b, c, d] = ORDER.map(Some);
    assert_eq!(steps(&builder, inputs), [a, b, c, d, None]);
    let builder = builder.with_ranker(AllEqual);
    let [c, d, a, b] = ENUMERATED.map(Some);
    assert_eq!(steps(&builder, inputs), [a, b, c, d, None]);
}

/// Accepts everything and counts what it is asked.
struct Counted(AtomicUsize);

impl ConstraintEngine for &Counted {
    type Warning = Warning;
    type Violation = crate::Violation;

    fn check(
        &self,
        _: Inputs<'_>,
        _: &CandidateConfig<'_>,
    ) -> CheckResult<Warning, crate::Violation> {
        self.0.fetch_add(1, Relaxed);
        Ok(Warnings::new())
    }
}

#[test]
fn a_call_with_a_cursor_walks_the_candidates_once() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let asked = Counted(AtomicUsize::new(0));
    let builder = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&listed))
        .with_engine(&asked);
    let mut slots = [ModeSlot::EMPTY; 2];
    let first = builder.best_after(inputs, &mut slots, None).unwrap();
    assert_eq!(asked.0.swap(0, Relaxed), 8);
    let (_, cursor) = first.next.unwrap();
    builder
        .best_after(inputs, &mut slots, Some(&cursor))
        .unwrap();
    assert_eq!(asked.0.load(Relaxed), 4);
}

#[test]
fn best_after_says_how_many_slots_it_needs() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let refused = NegotiatorBuilder::default().best_after(inputs, &mut [], None);
    assert_eq!(
        refused.map(|after| after.summary.accepted),
        Err(SlotsTooSmall::new(2))
    );
}

#[cfg(feature = "serde")]
#[test]
fn a_cursor_that_was_written_out_continues() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&listed));
    let mut slots = [ModeSlot::EMPTY; 2];
    let first = builder.best_after(inputs, &mut slots, None).unwrap();
    let (_, cursor) = first.next.unwrap();
    let written = serde_json::to_string(&cursor).unwrap();
    let read: Cursor = serde_json::from_str(&written).unwrap();
    assert_eq!(read, cursor);
    let second = builder.best_after(inputs, &mut slots, Some(&read)).unwrap();
    let (config, _) = second.next.unwrap();
    assert_eq!(pick(&config), ORDER[1]);
}

/// The warnings an engine stores no more of still count in the order.
struct ManyWarnings;

impl ConstraintEngine for ManyWarnings {
    type Warning = Warning;
    type Violation = crate::Violation;

    fn check(
        &self,
        _: Inputs<'_>,
        config: &CandidateConfig<'_>,
    ) -> CheckResult<Warning, crate::Violation> {
        let mut warnings = Warnings::new();
        if config.bit_depth == ColorBitDepth::Depth10 {
            for _ in 0..MAX_WARNINGS {
                warnings.push(Warning::CableBandwidthMarginal);
            }
            warnings.push(Warning::TimingEstimated);
        }
        Ok(warnings)
    }
}

#[test]
fn a_warning_that_is_not_stored_still_orders() {
    let listed = modes();
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default()
        .with_enumerator(SliceEnumerator::new(&listed))
        .with_engine(ManyWarnings);
    let mut slots = [ModeSlot::EMPTY; 2];
    let mut out = [const { None }; 4];
    builder.rank_into(inputs, &mut slots, &mut out).unwrap();
    // A stated timing before an estimated one, before the depth.
    assert!(
        out.iter()
            .flatten()
            .map(pick)
            .eq([W1080_8, W1080_10, W720_8, W720_10])
    );
    let Some(estimated) = &out[1] else {
        panic!("a configuration");
    };
    let stored = estimated.warnings.iter().count();
    // Without alloc the list is full before the one that counts.
    if cfg!(any(feature = "alloc", feature = "std")) {
        assert_eq!(stored, MAX_WARNINGS + 1);
    } else {
        assert_eq!((stored, estimated.warnings.dropped()), (MAX_WARNINGS, 1));
    }
    assert_eq!(estimated.resolved.link, LinkMode::Tmds);
    assert_eq!(
        estimated.resolved.mode().picture_aspect,
        Some(PictureAspect::R16_9)
    );
}

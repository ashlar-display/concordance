use super::*;
#[cfg(feature = "serde")]
use crate::engine::Violations;
#[cfg(feature = "serde")]
use crate::output::warning::{TaggedViolation, Violation};

#[test]
fn default_returns_empty_trace() {
    let trace: ReasoningTrace = ReasoningTrace::default();
    assert!(trace.is_empty());
}

/// A step that says `declarations`, to tell steps apart.
fn grouped(declarations: usize) -> DecisionStep {
    DecisionStep::Grouped {
        rule: MatchKind::Custom(None),
        order: OrderKind::Detail,
        declarations,
    }
}

fn counts(trace: &ReasoningTrace) -> impl Iterator<Item = usize> {
    trace.iter().map(|step| match step {
        DecisionStep::Grouped { declarations, .. } => *declarations,
        _ => 0,
    })
}

#[test]
fn a_trace_keeps_its_steps_in_order() {
    let mut trace: ReasoningTrace = ReasoningTrace::new();
    assert!(trace.is_empty());
    trace.push(grouped(2));
    trace.push(grouped(1));
    assert!(!trace.is_empty());
    assert!(counts(&trace).eq([2, 1]));
    assert_eq!((trace.len(), trace.dropped()), (2, 0));
}

#[test]
fn a_configuration_has_at_most_twenty_steps() {
    assert_eq!(MAX_TRACE_STEPS, 20);
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
#[test]
fn steps_beyond_capacity_are_counted() {
    let mut trace: ReasoningTrace = ReasoningTrace::new();
    for step in 1..=22 {
        trace.push(grouped(step));
    }
    assert!(counts(&trace).eq(1..=20));
    assert_eq!((trace.len(), trace.dropped()), (20, 2));
}

#[cfg(feature = "serde")]
#[test]
fn a_trace_reads_back_with_what_was_left_out() {
    let mut trace: ReasoningTrace = ReasoningTrace::new();
    trace.push(grouped(3));
    let mut violations = Violations::new(TaggedViolation {
        rule: "color_encoding",
        violation: Violation::ColorEncodingUnsupported,
    });
    violations.push(TaggedViolation {
        rule: "bit_depth",
        violation: Violation::BitDepthUnsupported,
    });
    trace.push(DecisionStep::DeclarationLeftOut {
        source: None,
        violations: Some(violations),
    });
    trace.push(DecisionStep::DeclarationLeftOut {
        source: None,
        violations: None,
    });

    let json = serde_json::to_value(&trace).unwrap();
    assert_eq!(json["dropped"], 0);
    assert_eq!(json["steps"].as_array().map(|steps| steps.len()), Some(3));
    let read: ReasoningTrace = serde_json::from_value(json).unwrap();
    assert_eq!((read.len(), read.dropped()), (3, 0));
    let mut left_out = read.iter().filter_map(|step| match step {
        DecisionStep::DeclarationLeftOut { violations, .. } => Some(violations),
        _ => None,
    });
    let stated = left_out.next().unwrap().as_ref().unwrap();
    assert!(matches!(
        stated.first().violation,
        Violation::ColorEncodingUnsupported
    ));
    // The second is stored with alloc and counted without.
    assert_eq!(stated.len() + usize::from(stated.dropped()), 2);
    assert!(matches!(left_out.next(), Some(None)));
}

#[cfg(feature = "serde")]
#[test]
fn more_steps_than_fit_are_counted_as_dropped() {
    let step = serde_json::to_value(grouped(1)).unwrap();
    let steps: serde_json::Value = core::iter::repeat_n(step, 23).collect();
    let json = serde_json::json!({ "steps": steps, "dropped": 1 });
    let read: ReasoningTrace = serde_json::from_value(json).unwrap();
    let (kept, dropped) = if cfg!(any(feature = "alloc", feature = "std")) {
        (23, 1)
    } else {
        (20, 4)
    };
    assert_eq!((read.len(), read.dropped()), (kept, dropped));
}

/// Each variant of a step, and each of a derived value, reads back as written, with alloc
/// and without.
#[cfg(feature = "serde")]
#[test]
fn each_step_reads_back() {
    use crate::ranker::Preference;
    use crate::resolver::{
        AllmReason, AspectReason, ColorimetryReason, Derived, RangeReason, RepetitionReason,
        TransferReason, VrrReason,
    };
    use display_types::{
        DtdArea, Eotf, ModeSource, PictureAspect, PixelRepetition, SignalColorimetry, SignalRange,
        Vrr,
    };

    let derived = [
        Derived::Range {
            value: SignalRange::Limited,
            reason: RangeReason::RgbRange,
        },
        Derived::PixelRepetition {
            value: PixelRepetition::new(1).unwrap(),
            reason: RepetitionReason::Lowest,
        },
        Derived::PictureAspect {
            value: Some(PictureAspect::R16_9),
            reason: AspectReason::Widescreen,
        },
        Derived::Transfer {
            value: Eotf::TraditionalGammaSdr,
            reason: TransferReason::Refused,
        },
        Derived::Colorimetry {
            value: SignalColorimetry::Standard,
            reason: ColorimetryReason::Refused,
        },
        Derived::Allm {
            value: true,
            reason: AllmReason::FollowsVrr,
        },
        Derived::Vrr {
            value: Vrr::No,
            reason: VrrReason::Refused(crate::VrrObstacle::Narrow),
        },
    ];
    let source = ModeSource::Dtd {
        block: 1,
        area: DtdArea::Descriptors,
        index: 2,
    };
    let mut steps = alloc::vec![
        grouped(3),
        DecisionStep::DeclarationLeftOut {
            source: Some(source),
            violations: Some(Violations::new(TaggedViolation {
                rule: "bit_depth",
                violation: Violation::BitDepthUnsupported,
            })),
        },
        DecisionStep::PreferenceApplied {
            preference: Preference::Progressive,
        },
    ];
    steps.extend(derived.map(DecisionStep::Derived));

    let mut trace: ReasoningTrace = ReasoningTrace::new();
    for step in steps {
        trace.push(step);
    }
    assert_eq!(trace.dropped(), 0);
    let json = serde_json::to_string(&trace).unwrap();
    let read: ReasoningTrace = serde_json::from_str(&json).unwrap();
    assert_eq!(alloc::format!("{read:?}"), alloc::format!("{trace:?}"));
}

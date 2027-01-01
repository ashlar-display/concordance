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

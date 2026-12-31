use super::*;
use crate::output::warning::Violation;
use alloc::format;

/// `Clone::clone` must compile and produce an engine that behaves identically
/// to the original. Calling it exercises the hand-written `Clone` impl that
/// delegates to the derived `Copy`.
#[test]
#[expect(
    clippy::clone_on_copy,
    reason = "the test exercises the hand-written `Clone` impl"
)]
fn clone_produces_equivalent_engine() {
    let original = DefaultConstraintEngine::default();
    let cloned = original.clone();
    // Both should format identically — same check list, same display names.
    assert_eq!(alloc::format!("{original:?}"), alloc::format!("{cloned:?}"));
}

/// The `Debug` impl formats the engine as an ordered list of rule display names.
/// The output must be non-empty and contain at least one known built-in rule name.
#[test]
fn debug_lists_rule_names() {
    let engine = DefaultConstraintEngine::<Violation>::default();
    let output = alloc::format!("{engine:?}");
    assert!(!output.is_empty());
    // Spot-check one well-known built-in rule name.
    assert!(
        output.contains("frl_ceiling"),
        "expected 'frl_ceiling' in debug output, got: {output}"
    );
}

#[test]
fn the_default_rules_run_in_this_order() {
    assert_eq!(
        format!("{:?}", DefaultConstraintEngine::default()),
        "[\"mode_listed\", \"interlace\", \"stereo\", \"frl_ceiling\", \"refresh_rate_range\", \
         \"pixel_clock_ceiling\", \"tmds_clock_ceiling\", \"scrambling\", \"color_encoding\", \
         \"bit_depth\", \"source_format\", \"dsc\", \"frl_capacity\", \"audio_declared\", \"source_unknown\"]"
    );
}

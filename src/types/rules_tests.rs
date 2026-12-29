use super::*;
use crate::engine::checks::{
    DviFrl, InvertedRange, RangeLimitScope, RangeRateComparison, ScdcRequirement, TmdsRateChoice,
    Ycbcr422Depth, Ycbcr422SdInterlaced, Ycbcr422SinkRate,
};
use crate::types::{CableCapabilities, Inputs, SinkCapabilities, SourceCapabilities};

#[test]
fn inputs_carry_the_default_rules_until_given_others() {
    let sink = SinkCapabilities::default();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::default();
    let inputs = Inputs::new(&sink, &source, &cable);
    assert_eq!(*inputs.rules, RuleOptions::default());

    let rules = RuleOptions::new();
    let with = inputs.with_rules(&rules);
    assert!(core::ptr::eq(with.rules, &rules));
    assert!(core::ptr::eq(with.sink, &sink));
    assert!(core::ptr::eq(with.source, &source));
    assert!(core::ptr::eq(with.cable, &cable));
}

/// Each default is written once in `new` and once on its type: the two cannot drift apart.
#[test]
fn the_defaults_are_those_of_the_types() {
    let of_the_types = RuleOptions {
        refresh_rate_comparison: RangeRateComparison::default(),
        inverted_range: InvertedRange::default(),
        refresh_rate_scope: RangeLimitScope::default(),
        pixel_clock_scope: RangeLimitScope::default(),
        scdc_requirement: ScdcRequirement::default(),
        // Not a type of its own: above 340 MHz a link is scrambled.
        unstated_hdmi_tmds_mhz: Some(340),
        tmds_rate_choice: TmdsRateChoice::default(),
        ycbcr422_sink_rate: Ycbcr422SinkRate::default(),
        ycbcr422_sd_interlaced: Ycbcr422SdInterlaced::default(),
        ycbcr422_depth: Ycbcr422Depth::default(),
        dvi_frl: DviFrl::default(),
    };
    assert_eq!(RuleOptions::new(), of_the_types);
    assert_eq!(RuleOptions::default(), of_the_types);
}

#[cfg(feature = "serde")]
#[test]
fn a_field_absent_from_the_data_is_its_default() {
    let rules: RuleOptions = serde_json::from_str(r#"{"inverted_range":"SixtyHz"}"#).unwrap();
    assert_eq!(
        rules,
        RuleOptions::new().with_inverted_range(InvertedRange::SixtyHz)
    );
}

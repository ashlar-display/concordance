use super::*;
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

use super::*;

/// A policy serialized before `frl_marginal`/`frl_unverified` existed still
/// deserializes, with the default policy's values for them.
#[test]
fn policy_without_frl_fields_deserializes_with_defaults() {
    let json = r#"{"prefer_native_resolution":true,"prefer_color_fidelity":false,"prefer_high_refresh":true,"penalize_dsc":false}"#;
    let p: NegotiationPolicy = serde_json::from_str(json).unwrap();
    assert!(p.prefer_high_refresh);
    assert_eq!(p.frl_marginal, FrlCandidateHandling::Deprioritize);
    assert_eq!(p.frl_unverified, FrlCandidateHandling::Keep);
}

/// A policy serialized before the ordering settings existed keeps the order it was saved
/// with.
#[test]
fn policy_without_ordering_settings_deserializes_with_defaults() {
    let json = r#"{"prefer_native_resolution":true,"prefer_color_fidelity":false,"prefer_high_refresh":true,"penalize_dsc":false}"#;
    let p: NegotiationPolicy = serde_json::from_str(json).unwrap();
    assert_eq!(p.native_size, NativeSize::LargestAccepted);
    assert_eq!(p.fidelity_order, FidelityOrder::DepthFirst);
    assert!(!p.prefer_preferred_refresh);
    assert_eq!(p.dsc_order, DscOrder::UncompressedFirst);
    assert!(!p.trust_unverified_dsc);
    assert!(!p.prefer_vrr);
    assert_eq!(p.hdr_depth_floor, 10);
}

#[test]
fn a_policy_reads_back() {
    for policy in [
        NegotiationPolicy::BEST_QUALITY,
        NegotiationPolicy {
            trust_unverified_dsc: true,
            ..NegotiationPolicy::POWER_SAVING
        },
    ] {
        let json = serde_json::to_string(&policy).unwrap();
        assert_eq!(
            serde_json::from_str::<NegotiationPolicy>(&json).unwrap(),
            policy
        );
    }
}

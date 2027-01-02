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

/// The six fields 0.6.0 wrote are all taken; a name it did not write and this release does
/// not have is refused.
#[test]
fn a_policy_takes_the_names_of_0_6_0_and_no_unknown_one() {
    let saved = r#"{"prefer_native_resolution":true,"prefer_color_fidelity":true,"prefer_high_refresh":false,"penalize_dsc":true,"frl_marginal":"Keep","frl_unverified":"Deprioritize"}"#;
    let read: NegotiationPolicy = serde_json::from_str(saved).unwrap();
    assert_eq!(read.frl_marginal, FrlCandidateHandling::Keep);
    assert_eq!(read.frl_unverified, FrlCandidateHandling::Deprioritize);

    let mistyped = saved.replace("frl_marginal", "frl_margnal");
    assert!(serde_json::from_str::<NegotiationPolicy>(&mistyped).is_err());
    let not_a_bool = saved.replace(r#""penalize_dsc":true"#, r#""penalize_dsc":1"#);
    assert!(serde_json::from_str::<NegotiationPolicy>(&not_a_bool).is_err());
    let written = serde_json::to_string(&read).unwrap();
    assert!(!written.contains("penalize_dsc"), "{written}");
}

/// A format without field names writes nothing for the setting that is gone, and so reads
/// nothing for it.
#[test]
fn a_dropped_setting_takes_nothing_from_a_format_that_is_not_human_readable() {
    struct Nothing;
    impl<'de> serde::Deserializer<'de> for Nothing {
        type Error = serde::de::value::Error;

        fn deserialize_any<V: serde::de::Visitor<'de>>(
            self,
            _: V,
        ) -> Result<V::Value, Self::Error> {
            Err(serde::de::Error::custom("nothing to read"))
        }

        fn is_human_readable(&self) -> bool {
            false
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf option
            unit unit_struct newtype_struct seq tuple tuple_struct map struct enum identifier
            ignored_any
        }
    }
    assert!(<Dropped as serde::Deserialize>::deserialize(Nothing).is_ok());
}

/// A policy shows its settings, and not the one it only reads.
#[test]
fn a_policy_shows_its_settings_alone() {
    let shown = alloc::format!("{:?}", NegotiationPolicy::POWER_SAVING);
    assert!(shown.contains("dsc_order: UncompressedFirst"), "{shown}");
    assert!(shown.contains("hdr_depth_floor: 10"), "{shown}");
    assert!(!shown.contains("penalize_dsc"), "{shown}");
}

//! What a caller saves and gives back refuses a name it does not have, so that a setting
//! written for another release, or mistyped, is not taken for its default.

use alloc::string::{String, ToString};

use display_types::ColorBitDepths;
use display_types::SinkInterface;
use display_types::cea861::vic_to_mode;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ranker::policy::NegotiationPolicy;
use crate::types::source::{DscCapabilities, SourceVrr};
use crate::types::{
    CableCapabilities, ForumFacts, Inputs, ModeSlot, RuleOptions, SignalRequest, SinkCapabilities,
    SinkModes, SourceCapabilities,
};
use crate::{Cursor, NegotiatorBuilder};

/// What reading `value` back says against it with one more name, which it does not have.
/// Panics where `value` as written is not read back.
fn with_an_unknown_name<T: Serialize + DeserializeOwned + core::fmt::Debug>(value: &T) -> String {
    let written = serde_json::to_value(value).unwrap();
    assert!(serde_json::from_value::<T>(written.clone()).is_ok());
    let mut more = written;
    more.as_object_mut()
        .expect("a struct")
        .insert("unheard_of".to_string(), 1.into());
    let read = serde_json::from_value::<T>(more);
    read.expect_err("an unknown name").to_string()
}

/// What reading `json` as a `T` says against it.
fn refusal<T: DeserializeOwned + core::fmt::Debug>(json: &str) -> String {
    serde_json::from_str::<T>(json).expect_err(json).to_string()
}

fn cursor() -> Cursor {
    let listed = [vic_to_mode(16).unwrap()];
    let mut sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&listed));
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8;
    let source = SourceCapabilities::unknown();
    let cable = CableCapabilities::unconstrained();
    let mut slots = [ModeSlot::EMPTY; 1];
    let step = NegotiatorBuilder::default()
        .best_after(Inputs::new(&sink, &source, &cable), &mut slots, None)
        .unwrap();
    step.next.expect("a configuration").1
}

#[test]
fn every_saved_input_refuses_an_unknown_name() {
    let refused = [
        with_an_unknown_name(&SourceCapabilities::unknown()),
        with_an_unknown_name(&DscCapabilities::new(true, 8, 192)),
        with_an_unknown_name(&SourceVrr::new(Some(4095))),
        with_an_unknown_name(&ForumFacts::new()),
        with_an_unknown_name(&CableCapabilities::unconstrained()),
        with_an_unknown_name(&RuleOptions::new()),
        with_an_unknown_name(&SignalRequest::default()),
        with_an_unknown_name(&NegotiationPolicy::BEST_QUALITY),
        with_an_unknown_name(&cursor()),
    ];
    for error in refused {
        assert!(error.contains("unheard_of"), "{error}");
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn every_saved_sink_refuses_an_unknown_name() {
    use crate::types::{OwnedSinkCapabilities, OwnedSinkPreference, SinkConversion};

    let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
    let refused = [
        with_an_unknown_name(&OwnedSinkCapabilities::from(sink)),
        with_an_unknown_name(&OwnedSinkPreference::default()),
        with_an_unknown_name(&SinkConversion::new()),
    ];
    for error in refused {
        assert!(error.contains("unheard_of"), "{error}");
    }
}

/// The names 0.6.0 wrote for fields that are renamed now, and a mistyped rule name.
#[test]
fn an_old_or_mistyped_name_is_refused() {
    let tmds = refusal::<SourceCapabilities>(r#"{"max_tmds_clock":165000}"#);
    assert!(tmds.contains("max_tmds_clock"), "{tmds}");
    let rule = refusal::<RuleOptions>(r#"{"inverted_rnage":"SixtyHz"}"#);
    assert!(rule.contains("inverted_rnage"), "{rule}");
    #[cfg(any(feature = "alloc", feature = "std"))]
    {
        use crate::types::OwnedSinkCapabilities;
        let modes = refusal::<OwnedSinkCapabilities>(r#"{"supported_modes":[]}"#);
        assert!(modes.contains("supported_modes"), "{modes}");
    }
}

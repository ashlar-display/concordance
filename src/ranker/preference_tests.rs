use alloc::string::ToString;

use super::*;
use crate::ranker::NativeFrom;

const NATIVE: NativeSizeFound = NativeSizeFound::new((2560, 1440), NativeFrom::Stated);

const CASES: [(Preference, &str); 16] = [
    (Preference::BelowDepthFloor, "below the depth floor"),
    (
        Preference::EstimatedTiming,
        "estimated timing ranked after stated ones",
    ),
    (Preference::RequestsNotMet(2), "requests not met: 2"),
    (
        Preference::VariableRefresh,
        "variable refresh rate preferred",
    ),
    (
        Preference::DscUnverified,
        "compressed and unverified, ranked last",
    ),
    (Preference::DscPenalized, "DSC penalized"),
    (
        Preference::FrlDeprioritized,
        "FRL capacity warning deprioritized",
    ),
    (Preference::NativeResolution, "native resolution preferred"),
    (
        Preference::NativeSize(NATIVE),
        "native size 2560x1440: the sink's stated native size",
    ),
    (
        Preference::PreferredRefresh,
        "at least the preferred refresh rate",
    ),
    (
        Preference::TallerThanNative(NATIVE),
        "moved back as taller than the native size 2560x1440: the sink's stated native size",
    ),
    (Preference::ColorFidelity, "color fidelity preferred"),
    (Preference::HighRefresh, "high refresh rate preferred"),
    (Preference::PowerSaving, "power saving ordering applied"),
    (Preference::Progressive, "progressive mode preferred"),
    (Preference::Custom { name: "mine" }, "mine"),
];

#[test]
fn each_preference_has_its_text() {
    for (preference, text) in CASES {
        assert_eq!(preference.to_string(), text);
    }
}

#[cfg(all(feature = "serde", any(feature = "alloc", feature = "std")))]
#[test]
fn a_trace_of_preferences_reads_back() {
    use crate::output::trace::{DecisionStep, ReasoningTrace};

    let mut trace: ReasoningTrace = ReasoningTrace::new();
    for (preference, _) in CASES {
        trace
            .steps
            .push(DecisionStep::PreferenceApplied { preference });
    }
    let json = serde_json::to_string(&trace).unwrap();
    let read: ReasoningTrace = serde_json::from_str(&json).unwrap();
    assert_eq!(read.steps.len(), CASES.len());
    for (step, (preference, _)) in read.steps.iter().zip(CASES) {
        let DecisionStep::PreferenceApplied { preference: read } = step else {
            panic!("{step:?}");
        };
        // A custom name cannot be made from data.
        let expected = match preference {
            Preference::Custom { .. } => Preference::Custom { name: "unknown" },
            other => other,
        };
        assert_eq!(*read, expected);
    }
}

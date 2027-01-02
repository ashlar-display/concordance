//! Caller-supplied capability input types.

pub mod cable;
pub mod candidate;
pub mod forum;
pub mod inputs;
pub mod request;
pub mod rules;
pub mod sink;
pub mod slot;
pub mod source;

pub use cable::CableCapabilities;
pub use candidate::{CandidateConfig, Declarations};
pub use forum::ForumFacts;
pub use inputs::Inputs;
pub use request::SignalRequest;
pub use rules::RuleOptions;
#[cfg(any(feature = "alloc", feature = "std"))]
pub use sink::{
    ColorDepthSource, DeepColorBound, OwnedSinkCapabilities, OwnedSinkPreference, SinkBuildWarning,
    SinkConversion, Ycbcr444DeepColor, YcbcrFlagsRevision,
};
pub use sink::{SinkCapabilities, SinkModes, SinkPreference};
pub use slot::{ModeSlot, SlotsTooSmall};
pub use source::{Limit, SourceCapabilities, Support};

#[cfg(all(test, feature = "serde"))]
mod saved_tests;

//! Caller-supplied capability input types.

pub mod cable;
pub mod candidate;
pub mod inputs;
pub mod rules;
pub mod sink;
pub mod source;

pub use cable::CableCapabilities;
pub use candidate::{CandidateConfig, Declarations};
pub use inputs::Inputs;
pub use rules::RuleOptions;
pub use sink::SinkCapabilities;
#[cfg(any(feature = "alloc", feature = "std"))]
pub use sink::{
    ColorDepthSource, SinkBuildWarning, SinkConversion, SupportedModes, YcbcrFlagsRevision,
    sink_capabilities_from_display, sink_capabilities_from_display_with,
};
pub use source::{Limit, SourceCapabilities, Support};

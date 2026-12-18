//! Caller-supplied capability input types.

pub mod cable;
pub mod candidate;
pub mod sink;
pub mod source;

pub use cable::CableCapabilities;
pub use candidate::{CandidateConfig, Declarations};
pub use sink::SinkCapabilities;
#[cfg(any(feature = "alloc", feature = "std"))]
pub use sink::{SinkBuildWarning, SupportedModes, sink_capabilities_from_display};
pub use source::SourceCapabilities;

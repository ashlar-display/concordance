//! What a negotiation is given.

use crate::types::{CableCapabilities, SinkCapabilities, SourceCapabilities};

/// The capabilities a configuration is checked against or enumerated from.
///
/// One value for [`is_config_viable`][crate::is_config_viable], the constraint engine and
/// its rules, the candidate enumerator and the negotiation pipeline.
///
/// ```
/// use concordance::{CableCapabilities, Inputs, SinkCapabilities, SourceCapabilities};
///
/// let sink = SinkCapabilities::default();
/// let source = SourceCapabilities::default();
/// let cable = CableCapabilities::default();
/// let inputs = Inputs::new(&sink, &source, &cable);
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// What the display declares.
    pub sink: &'a SinkCapabilities,
    /// What the source can send.
    pub source: &'a SourceCapabilities,
    /// What the cable carries.
    pub cable: &'a CableCapabilities,
}

impl<'a> Inputs<'a> {
    /// The inputs of a source driving `sink` over `cable`.
    pub const fn new(
        sink: &'a SinkCapabilities,
        source: &'a SourceCapabilities,
        cable: &'a CableCapabilities,
    ) -> Self {
        Self {
            sink,
            source,
            cable,
        }
    }
}

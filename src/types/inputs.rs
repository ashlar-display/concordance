//! What a negotiation is given.

use crate::types::{CableCapabilities, RuleOptions, SinkCapabilities, SourceCapabilities};

/// The rules of inputs that state none.
static DEFAULT_RULES: RuleOptions = RuleOptions::new();

/// The capabilities a configuration is checked against or enumerated from, and the settings
/// of the rules that check it.
///
/// One value for [`is_config_viable`][crate::is_config_viable], the constraint engine and
/// its rules, the candidate enumerator and the negotiation pipeline.
///
/// ```
/// use concordance::engine::checks::DviFrl;
/// use concordance::{
///     CableCapabilities, Inputs, RuleOptions, SinkCapabilities, SinkModes, SourceCapabilities,
/// };
/// use display_types::SinkInterface;
///
/// let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
/// let source = SourceCapabilities::default();
/// let cable = CableCapabilities::default();
/// let inputs = Inputs::new(&sink, &source, &cable);
///
/// // With settings of the built-in rules other than the defaults.
/// let rules = RuleOptions::new().with_dvi_frl(DviFrl::AsStated);
/// let inputs = inputs.with_rules(&rules);
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// What the display declares.
    pub sink: &'a SinkCapabilities<'a>,
    /// What the source can send.
    pub source: &'a SourceCapabilities,
    /// What the cable carries.
    pub cable: &'a CableCapabilities,
    /// The settings of the built-in rules.
    pub rules: &'a RuleOptions,
}

impl<'a> Inputs<'a> {
    /// The inputs of a source driving `sink` over `cable`, with the default rules.
    pub const fn new(
        sink: &'a SinkCapabilities<'a>,
        source: &'a SourceCapabilities,
        cable: &'a CableCapabilities,
    ) -> Self {
        Self {
            sink,
            source,
            cable,
            rules: &DEFAULT_RULES,
        }
    }

    /// These inputs with `rules` in place of the ones they have.
    pub const fn with_rules(mut self, rules: &'a RuleOptions) -> Self {
        self.rules = rules;
        self
    }
}

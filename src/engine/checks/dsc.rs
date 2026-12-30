use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::{CandidateConfig, Inputs};
use display_types::LinkMode;

/// Checks that a compressed candidate is one the sink declares DSC for, and that the source
/// does not say it lacks. A [`LinkMode`] has compression on FRL only.
pub struct DscCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for DscCheck {
    fn display_name(&self) -> &'static str {
        "dsc"
    }

    fn warnings(
        &self,
        _: Inputs<'_>,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let Inputs { sink, source, .. } = inputs;
        if !matches!(config.link, LinkMode::Frl { dsc: Some(_), .. }) {
            return None;
        }

        let source_ok = source.may_compress();
        let sink_ok = sink
            .hdmi_forum
            .as_ref()
            .and_then(|f| f.dsc.as_ref())
            .is_some_and(|d| d.dsc_1p2);

        if source_ok && sink_ok {
            None
        } else {
            Some(Violation::DscUnsupported.into())
        }
    }
}

#[cfg(test)]
#[path = "dsc_tests.rs"]
mod tests;

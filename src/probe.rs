//! The calls that judge one candidate: [`is_config_viable`] and [`resolve`].

use display_types::{ModeMatchExt, VideoMode};

use crate::builder::NegotiatorBuilder;
use crate::checked_mode::for_one_mode;
use crate::engine::ConstraintEngine;
use crate::engine::DefaultConstraintEngine;
use crate::enumerator::SameTiming;
use crate::output::config::NegotiatedConfig;
use crate::output::warning::{TaggedViolation, Violation, Warning};
use crate::types::{CandidateConfig, Inputs};

/// Determines whether a specific configuration is viable for the given inputs.
///
/// Returns structured violations rather than a boolean, giving the caller enough
/// information to surface specific rejection reasons.
///
/// The candidate is prepared as a negotiation prepares one. Its
/// [`declarations`][CandidateConfig::declarations] are set from `inputs.sink`, whatever
/// `config` holds there: the entries that are its mode, by [`SameTiming`]
/// ([`Declarations::matching`][crate::Declarations::matching]). The mode that is checked is
/// the one a negotiation would drive: where `config.mode` states no pixel clock, with the
/// timing of a matching declaration, and as the link carries it, with its pixels repeated.
/// Where `inputs.request` asks for no picture aspect, the rules read the one `config.mode`
/// states as the request's.
///
/// This is the `no_std`-compatible binary probe: the default engine on one configuration, as
/// the negotiator runs its engine on each candidate. For the order of all candidates without
/// an allocator, see [`NegotiatorBuilder::rank_into`][crate::NegotiatorBuilder::rank_into]
/// and [`best_after`][crate::NegotiatorBuilder::best_after].
///
/// Returns the [`Warnings`][crate::engine::Warnings] of an accepted configuration or the
/// [`Violations`][crate::engine::Violations] of a rejected one. With alloc they hold every
/// warning and violation; without it, up to [`crate::engine::MAX_WARNINGS`] warnings (the
/// rest counted in `dropped()`) and the first violation, the pass stopping there
/// (`is_complete()` is `false`).
///
/// Callers without cable information may build the inputs with
/// [`CableCapabilities::unconstrained()`][crate::CableCapabilities::unconstrained] to
/// recover the previous optimistic behavior.
pub fn is_config_viable(
    inputs: Inputs<'_>,
    config: &CandidateConfig<'_>,
) -> crate::engine::CheckResult<Warning, TaggedViolation<Violation>> {
    let one_mode = |a: &VideoMode, b: &VideoMode| SameTiming.same(a, b);
    for_one_mode(inputs, config, &one_mode, |inputs, candidate| {
        DefaultConstraintEngine::default().check(inputs, candidate)
    })
}

/// Judges one configuration and, where it is viable, completes it: the values that are not
/// enumerated, its warnings, the declarations that permit it and the trace.
///
/// This is [`NegotiatorBuilder::resolve`][crate::NegotiatorBuilder::resolve] with every
/// component and policy at its default; a caller with rules, a grouping rule or a resolver of
/// its own calls that one, and its documentation says which mode a candidate takes. A caller
/// that wants the verdict alone calls [`is_config_viable`].
///
/// ```
/// use concordance::{CandidateConfig, Inputs, SinkCapabilities, SinkModes, SourceCapabilities};
/// use concordance::CableCapabilities;
/// use display_types::cea861::vic_to_mode;
/// use display_types::{ColorBitDepth, ColorBitDepths, ColorFormat, LinkMode, SinkInterface};
///
/// let listed = [vic_to_mode(1).unwrap()];
/// let mut sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&listed));
/// sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8;
/// let source = SourceCapabilities::default();
/// let cable = CableCapabilities::unconstrained();
/// let candidate = CandidateConfig::new(
///     &listed[0],
///     ColorFormat::Rgb444,
///     ColorBitDepth::Depth8,
///     LinkMode::Tmds,
/// );
/// let config = concordance::resolve(Inputs::new(&sink, &source, &cable), &candidate);
/// assert!(config.is_ok());
/// ```
///
/// # Errors
///
/// The [`Violations`][crate::engine::Violations] of a rejected candidate, as
/// [`is_config_viable`] gives them.
pub fn resolve(
    inputs: Inputs<'_>,
    candidate: &CandidateConfig<'_>,
) -> Result<NegotiatedConfig, crate::engine::Violations<TaggedViolation<Violation>>> {
    NegotiatorBuilder::default().resolve(inputs, candidate)
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
#[path = "probe_tests.rs"]
mod tests;

//! The `is_config_viable` binary probe function.

use display_types::{ModeMatchExt, VideoMode};

use crate::checked_mode::checked_mode;
use crate::engine::ConstraintEngine;
use crate::engine::DefaultConstraintEngine;
use crate::enumerator::SameTiming;
use crate::output::warning::{TaggedViolation, Violation, Warning};
use crate::types::{CandidateConfig, Declarations, Inputs};

/// Determines whether a specific configuration is viable for the given inputs.
///
/// Returns structured violations rather than a boolean, giving the caller enough
/// information to surface specific rejection reasons.
///
/// The candidate's [`declarations`][CandidateConfig::declarations] are set from
/// `inputs.sink`, whatever `config` holds there: the entries that are its mode, by
/// [`SameTiming`] ([`Declarations::matching`]). The mode that is checked is the one a
/// negotiation would drive: where `config.mode` states no pixel clock, with the timing of a
/// matching declaration, and as the link carries it, with its pixels repeated.
///
/// This is the `no_std`-compatible binary probe. Firmware and embedded consumers
/// that cannot afford allocation or iteration use this function directly. The ranked
/// iterator is built on top of this primitive.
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
    let checked = checked_mode(inputs.sink.modes, None, config.mode, &one_mode);
    let mode = checked.as_ref().unwrap_or(config.mode);
    let candidate = CandidateConfig {
        mode,
        declarations: Declarations::matching(inputs.sink.modes, None, mode, &one_mode),
        ..*config
    };
    DefaultConstraintEngine::default().check(inputs, &candidate)
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
#[path = "probe_tests.rs"]
mod tests;

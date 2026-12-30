//! Pixel repetition: what is asked for, else the fewest the mode's VIC allows, or what
//! widening the mode added where that is more.

use display_types::{
    PixelRepetition, Vic35Repetitions, VideoMode, vic_pixel_repetition, vic_pixel_repetitions,
};

use crate::output::warning::Warning;
use crate::resolver::{Derived, Recorder};
use crate::types::Inputs;
use crate::types::slot::VicPair;

/// Why a configuration's pixel repetition is what it is.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepetitionReason {
    /// It was asked for.
    Requested,
    /// The rule's default: the fewest the mode's VIC allows.
    Lowest,
    /// Widening the mode to the form the link carries added more copies than that.
    Widened,
}

/// The repetitions that `mode`'s VIC allows, lowest first: none but 0 without a VIC.
fn allowed(mode: &VideoMode, vic35: Vic35Repetitions) -> &'static [PixelRepetition] {
    vic_pixel_repetitions(VicPair::of(mode).vic(), vic35)
}

/// Whether `mode`, as the link carries it, can be sent with `repetition`.
pub(crate) fn allows(
    mode: &VideoMode,
    repetition: PixelRepetition,
    vic35: Vic35Repetitions,
) -> bool {
    allowed(mode, vic35).contains(&repetition)
}

/// The pixel repetition of `mode`, as the link carries it, to which widening added `widened`
/// copies, with what there is to say about it recorded.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    mode: &VideoMode,
    widened: Option<PixelRepetition>,
    record: &mut dyn Recorder<W>,
) -> PixelRepetition {
    let vic35 = inputs.rules.repetition_vic35;
    let choice = allowed(mode, vic35).len() > 1;
    let (value, reason) = match inputs.request.pixel_repetition {
        Some(value) => {
            if !allows(mode, value, vic35) {
                let warning = Warning::RepetitionNotAllowed { repetition: value };
                record.warn(warning.into());
            }
            (value, RepetitionReason::Requested)
        }
        None => {
            let lowest = vic_pixel_repetition(VicPair::of(mode).vic());
            match widened.filter(|&added| added > lowest) {
                Some(added) => (added, RepetitionReason::Widened),
                None => (lowest, RepetitionReason::Lowest),
            }
        }
    };
    if choice || reason != RepetitionReason::Lowest {
        record.derived(Derived::PixelRepetition { value, reason });
    }
    value
}

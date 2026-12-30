//! Pixel repetition: what is asked for, else the fewest the mode's VIC allows, or what
//! widening the mode added where that is more.

use display_types::{
    PixelRepetition, Vic35Repetitions, vic_pixel_repetition, vic_pixel_repetitions,
};

use crate::output::warning::Warning;
use crate::resolver::{Derived, Recorder};
use crate::types::Inputs;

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

/// Whether a mode of the VIC `vic` (0 without one) can be sent with `repetition`.
pub(crate) fn allows(vic: u8, repetition: PixelRepetition, vic35: Vic35Repetitions) -> bool {
    vic_pixel_repetitions(vic, vic35).contains(&repetition)
}

/// The pixel repetition of the mode of the VIC `vic` (0 without one), to which widening added
/// `widened` copies, with what there is to say about it recorded.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    vic: u8,
    widened: Option<PixelRepetition>,
    record: &mut dyn Recorder<W>,
) -> PixelRepetition {
    let vic35 = inputs.rules.repetition_vic35;
    let choice = vic_pixel_repetitions(vic, vic35).len() > 1;
    let (value, reason) = match inputs.request.pixel_repetition {
        Some(value) => {
            if !allows(vic, value, vic35) {
                let warning = Warning::RepetitionNotAllowed { repetition: value };
                record.warn(warning.into());
            }
            (value, RepetitionReason::Requested)
        }
        None => {
            let lowest = vic_pixel_repetition(vic);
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

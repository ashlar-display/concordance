//! The default enumerator's grouping rule.

use display_types::{
    ExactTiming, MatchKind, ModeMatch, PolicyName, StereoMode, TimingFields, VideoMode,
    repeated_form,
};

use crate::checked_mode::{stated_clock_khz, without_zero_clock};
use crate::repetition::may_repeat;

/// The name [`SameTiming`] gives in a trace.
const NAME: PolicyName = PolicyName::new("same-timing");

/// One mode where the timings are the same: the rule [`DefaultEnumerator`] groups a sink's
/// declarations by.
///
/// It is [`ExactTiming`] with four differences:
///
/// - A pixel clock of 0 states none: such a mode is compared as one without a clock.
/// - Both modes are compared in the form the link carries ([`repeated_form`]), so 480i listed
///   720 wide and 1440 wide is one mode.
/// - The stated refresh rate is not compared between two timings whose pixel clock and
///   blanking are stated and agree, as does every other field: those values fix the rate. The
///   VIC table states 60 Hz beside the SD clock of 59.94 Hz, where a detailed timing states
///   the exact rate.
/// - A stereo timing and one that is not ([`VideoMode::is_stereo`]) are two modes, also where
///   one has no timing or leaves [`type_ix_stereo`][VideoMode::type_ix_stereo] unstated,
///   which `ExactTiming` does not compare. A mode that is mono or stereo by the user's
///   choice is not stereo.
///
/// 59.94 Hz and 60 Hz at different clocks stay two modes.
///
/// ```
/// use concordance::enumerator::SameTiming;
/// use display_types::ModeMatchExt;
/// use display_types::cea861::vic_to_mode;
///
/// let listed = vic_to_mode(2).unwrap(); // 720x480p, 27 MHz, listed as 60 Hz
/// let mut detailed = listed.clone();
/// detailed.refresh_rate = Some(display_types::RefreshRate::fractional(27_000_000, 858 * 525));
/// assert!(SameTiming.same(&listed, &detailed));
/// ```
///
/// [`DefaultEnumerator`]: super::DefaultEnumerator
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SameTiming;

/// Whether `mode` states the values that fix its refresh rate.
fn fixes_rate(mode: &VideoMode) -> bool {
    stated_clock_khz(mode).is_some() && mode.h_blank.is_some() && mode.v_blank.is_some()
}

impl ModeMatch for SameTiming {
    type Difference = TimingFields;

    fn differences(&self, a: &VideoMode, b: &VideoMode) -> Option<TimingFields> {
        let bare = (without_zero_clock(a), without_zero_clock(b));
        let (a, b) = (bare.0.as_ref().unwrap_or(a), bare.1.as_ref().unwrap_or(b));
        // Widening looks a VIC up, and grouping compares every pair.
        let widened = may_repeat(a.width, b.width).then(|| (repeated_form(a), repeated_form(b)));
        let (a, b) = widened.as_ref().map_or((a, b), |(a, b)| (a, b));
        let mut apart = ExactTiming
            .differences(a, b)
            .unwrap_or(TimingFields::empty());
        // Where only the rate differs, the clock and the blanking the two state agree.
        if apart == TimingFields::REFRESH_RATE && fixes_rate(a) && fixes_rate(b) {
            apart = TimingFields::empty();
        }
        if a.is_stereo() != b.is_stereo() {
            let stereo = if a.is_stereo() { a } else { b };
            apart |= if stereo.stereo == StereoMode::None {
                TimingFields::TYPE_IX_STEREO
            } else {
                TimingFields::STEREO
            };
        }
        apart.non_empty()
    }

    fn kind(&self) -> MatchKind {
        MatchKind::Custom(Some(NAME))
    }
}

#[cfg(test)]
#[path = "same_timing_tests.rs"]
mod tests;

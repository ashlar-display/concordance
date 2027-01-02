mod audio;
mod color;
mod dsc;
mod frl;
mod listed;
mod source;
mod timing;

pub use audio::AudioDeclaredCheck;
pub(crate) use color::HDMI_DEPTHS;
pub use color::{BitDepthCheck, ColorEncodingCheck, Ycbcr422Depth, Ycbcr422SdInterlaced};
pub use dsc::{DscCheck, DscSinkFlags};
pub use frl::{DviFrl, FrlAudioLoad, FrlAudioOverflow, FrlCapacityCheck, FrlCeilingCheck};
pub use listed::ModeListedCheck;
pub use source::{
    InterlaceCheck, ScramblingCheck, SourceFormatCheck, SourceUnknownCheck, StereoCheck,
};
pub(crate) use timing::SCRAMBLING_THRESHOLD_MHZ;
pub use timing::{
    InvertedRange, PixelClockCheck, RangeLimitScope, RangeRateComparison, RefreshRateCheck,
    ScdcRequirement, TmdsClockCheck, TmdsRateChoice, Ycbcr422SinkRate,
};

use crate::engine::rule::CheckList;
use crate::output::warning::Violation;

/// The ordered list of constraint rules applied by [`DefaultConstraintEngine`][super::DefaultConstraintEngine] by default.
///
/// Rules are evaluated in declaration order. In alloc mode all violations are
/// collected; in no-alloc mode the engine short-circuits on the first failure.
///
/// [`SourceUnknownCheck`] refuses nothing: it reports what the source does not state. A list
/// without it loses [`Warning::SourceUnknown`][crate::Warning::SourceUnknown].
pub static DEFAULT_CHECKS: CheckList<Violation> = &[
    &ModeListedCheck,
    &InterlaceCheck,
    &StereoCheck,
    &FrlCeilingCheck,
    &RefreshRateCheck,
    &PixelClockCheck,
    &TmdsClockCheck,
    &ScramblingCheck,
    &ColorEncodingCheck,
    &BitDepthCheck,
    &SourceFormatCheck,
    &DscCheck,
    // The costliest check comes after the others, so that a candidate an earlier rule
    // rejects for a more basic reason (encoding, depth, DSC) is reported for that reason.
    &FrlCapacityCheck,
    &AudioDeclaredCheck,
    &SourceUnknownCheck,
];

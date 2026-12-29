mod color;
mod dsc;
mod frl;
mod timing;

pub use color::{BitDepthCheck, ColorEncodingCheck, Ycbcr422Depth, Ycbcr422SdInterlaced};
pub use dsc::DscCheck;
pub use frl::{DviFrl, FrlCapacityCheck, FrlCeilingCheck};
pub(crate) use timing::SCRAMBLED_ABOVE_MHZ;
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
pub static DEFAULT_CHECKS: CheckList<Violation> = &[
    &FrlCeilingCheck::new(),
    &RefreshRateCheck,
    &PixelClockCheck,
    &TmdsClockCheck,
    &ColorEncodingCheck::new(),
    &BitDepthCheck::new(),
    &DscCheck,
    // Last: the costliest check, and a candidate an earlier rule rejects for a more basic
    // reason (encoding, depth, DSC) is reported for that reason.
    &FrlCapacityCheck,
];

//! Why a derived value is what it is.

use display_types::{Eotf, PictureAspect, PixelRepetition, SignalColorimetry, SignalRange, Vrr};

use super::{
    AllmReason, AspectReason, ColorimetryReason, RangeReason, RepetitionReason, TransferReason,
    VrrReason,
};

/// A value a [`ConfigResolver`][super::ConfigResolver] derived, and why.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Derived {
    /// The quantization range.
    Range {
        /// The range.
        value: SignalRange,
        /// Why it is that one.
        reason: RangeReason,
    },
    /// The extra copies of each pixel.
    PixelRepetition {
        /// The number.
        value: PixelRepetition,
        /// Why it is that one.
        reason: RepetitionReason,
    },
    /// The picture aspect.
    PictureAspect {
        /// The aspect; `None` where none is taken.
        value: Option<PictureAspect>,
        /// Why it is that one.
        reason: AspectReason,
    },
    /// The transfer function.
    Transfer {
        /// The transfer function.
        value: Eotf,
        /// Why it is that one.
        reason: TransferReason,
    },
    /// The colorimetry.
    Colorimetry {
        /// The colorimetry.
        value: SignalColorimetry,
        /// Why it is that one.
        reason: ColorimetryReason,
    },
    /// Whether the sink is asked for ALLM.
    Allm {
        /// Whether it is.
        value: bool,
        /// Why.
        reason: AllmReason,
    },
    /// Whether the refresh rate varies or could.
    Vrr {
        /// The range, if any.
        value: Vrr,
        /// Why.
        reason: VrrReason,
    },
}

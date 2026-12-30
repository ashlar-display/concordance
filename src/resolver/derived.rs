//! Why a derived value is what it is.

use display_types::{PictureAspect, PixelRepetition, SignalRange};

use super::{AspectReason, RangeReason, RepetitionReason};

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
}

//! Why a derived value is what it is.

use display_types::{PixelRepetition, SignalRange};

use super::{RangeReason, RepetitionReason};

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
}

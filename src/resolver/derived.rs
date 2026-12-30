//! Why a derived value is what it is.

use display_types::SignalRange;

use super::RangeReason;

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
}

//! Why a derived value is what it is.

use display_types::SignalRange;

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

/// Why a configuration's quantization range is what it is.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeReason {
    /// The rule's default, that of
    /// [`format_default_range`][display_types::format_default_range].
    FormatDefault,
}

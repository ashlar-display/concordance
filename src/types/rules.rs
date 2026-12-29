//! The settings of the built-in rules.

use crate::engine::checks::{InvertedRange, RangeLimitScope, RangeRateComparison};

/// The settings of the built-in constraint rules, for behaviour on which implementations
/// differ.
///
/// [`Inputs`][crate::Inputs] borrows one, so every check, probe and negotiation of the same
/// inputs reads the same settings. [`Inputs::new`][crate::Inputs::new] takes the defaults;
/// [`Inputs::with_rules`][crate::Inputs::with_rules] sets others. A rule reads
/// `inputs.rules`.
///
/// Serialized data without a field takes that field's default.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct RuleOptions {
    /// How the rate is compared with the limits.
    ///
    /// [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck] reads it.
    pub refresh_rate_comparison: RangeRateComparison,
    /// What is done with a range whose minimum is above its maximum.
    ///
    /// [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck] reads it. It acts only on the
    /// modes [`refresh_rate_scope`][Self::refresh_rate_scope] says the range bounds.
    pub inverted_range: InvertedRange,
    /// Which modes the range bounds.
    ///
    /// [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck] reads it.
    pub refresh_rate_scope: RangeLimitScope,
    /// Which modes the sink's maximum pixel clock bounds.
    ///
    /// [`PixelClockCheck`][crate::engine::checks::PixelClockCheck] reads it. It is apart from
    /// [`refresh_rate_scope`][Self::refresh_rate_scope]: the two can differ.
    pub pixel_clock_scope: RangeLimitScope,
}

impl RuleOptions {
    /// The defaults of every setting.
    pub const fn new() -> Self {
        Self {
            refresh_rate_comparison: RangeRateComparison::RoundedHz,
            inverted_range: InvertedRange::NotApplied,
            refresh_rate_scope: RangeLimitScope::Unlisted,
            pixel_clock_scope: RangeLimitScope::Unlisted,
        }
    }

    /// Sets [`refresh_rate_comparison`][Self::refresh_rate_comparison].
    pub const fn with_refresh_rate_comparison(
        mut self,
        refresh_rate_comparison: RangeRateComparison,
    ) -> Self {
        self.refresh_rate_comparison = refresh_rate_comparison;
        self
    }

    /// Sets [`inverted_range`][Self::inverted_range].
    pub const fn with_inverted_range(mut self, inverted_range: InvertedRange) -> Self {
        self.inverted_range = inverted_range;
        self
    }

    /// Sets [`refresh_rate_scope`][Self::refresh_rate_scope].
    pub const fn with_refresh_rate_scope(mut self, refresh_rate_scope: RangeLimitScope) -> Self {
        self.refresh_rate_scope = refresh_rate_scope;
        self
    }

    /// Sets [`pixel_clock_scope`][Self::pixel_clock_scope].
    pub const fn with_pixel_clock_scope(mut self, pixel_clock_scope: RangeLimitScope) -> Self {
        self.pixel_clock_scope = pixel_clock_scope;
        self
    }
}

impl Default for RuleOptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;

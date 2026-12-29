//! The settings of the built-in rules.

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
pub struct RuleOptions {}

impl RuleOptions {
    /// The defaults of every setting.
    pub const fn new() -> Self {
        Self {}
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

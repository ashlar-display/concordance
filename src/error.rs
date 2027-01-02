//! The error type for fatal failures.

/// A fatal error of an API entry point. No call returns it: negotiation rejects candidates,
/// and its one failing call-level condition is [`SlotsTooSmall`][crate::SlotsTooSmall].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The capability inputs were internally inconsistent in a way that prevents negotiation.
    #[error("capability inputs were internally inconsistent")]
    InvalidCapabilities,
}

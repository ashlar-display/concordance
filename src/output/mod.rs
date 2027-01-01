//! Output types produced by the negotiation pipeline.

pub mod warning;

pub mod best_after;
pub mod config;
#[cfg(any(feature = "alloc", feature = "std"))]
pub mod negotiation;
#[cfg(any(feature = "alloc", feature = "std"))]
pub mod rejection;
pub mod sources;
pub mod summary;
pub mod trace;

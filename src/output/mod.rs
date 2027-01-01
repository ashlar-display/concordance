//! Output types produced by the negotiation pipeline.

pub mod warning;

pub mod config;
#[cfg(any(feature = "alloc", feature = "std"))]
pub mod rejection;
pub mod sources;
pub mod trace;

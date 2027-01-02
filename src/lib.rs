#![doc = include_str!("../doc/architecture.md")]
//! HDMI 2.1 mode negotiation — policy layer of the display connection stack.
//!
//! Given sink, source, and cable capabilities (all caller-supplied), produce a ranked
//! list of viable configurations. Answers: "what modes can I drive on this display, in
//! what priority order, using what color format and bit depth?"
//!
//! The capabilities are given as one [`Inputs`] value, which also borrows the
//! [`SignalRequest`], what the caller wants sent, and the [`RuleOptions`]: the settings of the
//! built-in rules where implementations differ.
//!
//! # Feature flags
//!
//! - **`std`** *(default)* — enables `std`-dependent types; implies `alloc`.
//! - **`alloc`** — adds what needs an allocator:
//!   `NegotiatorBuilder::negotiate` and `negotiate_with_log`, with `Negotiation`,
//!   `NegotiationLog` and `RejectedConfig`; `SinkCapabilities::from_display`, with
//!   `SinkConversion`, `SinkBuildWarning`, `ColorDepthSource`, `DeepColorBound`,
//!   `Ycbcr444DeepColor` and `YcbcrFlagsRevision`; the owned forms of a sink, `OwnedSinkCapabilities` and `OwnedSinkPreference`; and
//!   `Warnings::into_vec` and `Violations::into_vec`.
//! - **`serde`** — the data that owns its values (capabilities, settings, policy and
//!   results) derives `Serialize` and `Deserialize`. A value that only borrows is not
//!   deserialized, and the components are not serialized. The lists of a configuration,
//!   [`Warnings`], [`ReasoningTrace`] and [`PermittingSources`], and [`Violations`] are
//!   written as their entries with the number dropped, in every build.
//!
//! For one configuration, rather than the ranked order: [`is_config_viable`] says whether it can
//! be driven, and [`resolve`] also completes it.
//!
//! Without `alloc`, [`is_config_viable`], [`NegotiatorBuilder`] with its
//! [`check`][NegotiatorBuilder::check], [`resolve`][NegotiatorBuilder::resolve],
//! [`rank_into`][NegotiatorBuilder::rank_into], which writes the best configurations into the
//! caller's slice, and [`best_after`][NegotiatorBuilder::best_after], which steps down the
//! order, the
//! resolver ([`ConfigResolver`]), the ranker ([`ConfigRanker`][ranker::ConfigRanker]) and the
//! enumerators ([`DefaultEnumerator`][enumerator::DefaultEnumerator], which works on the
//! caller's [`ModeSlot`]s, and [`SliceEnumerator`][enumerator::SliceEnumerator]) are
//! available. The capability types and a configuration hold the same fields and every check
//! gives the same verdict in every build. A configuration's lists hold less without `alloc`
//! ([`NegotiatedConfig`]).
#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

// Unit tests use it in every build, for their lists.
#[cfg(any(feature = "alloc", test))]
extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

pub mod audio;
mod bounded;
pub mod diagnostic;
pub mod engine;
pub mod error;
pub mod frl;
pub mod output;
pub mod probe;
mod repetition;
pub mod resolver;
pub mod types;

pub mod builder;
mod checked_mode;
pub mod enumerator;
pub mod ranker;

pub use audio::{
    AudioLimits, AudioUnsupported, CompressedFormats, PcmCapability, PcmChannels, check_audio,
    pcm_capabilities,
};
pub use diagnostic::{ConfigWarning, Diagnostic, RankFacts};
pub use engine::rule::TaggingAdapter;
pub use engine::{CheckList, CheckResult, MAX_WARNINGS, Violations, Warnings};
pub use error::Error;
pub use output::warning::{
    DscSinkFlag, HdrMissing, LimitSource, TaggedViolation, UnknownLimits, Violation, VrrObstacle,
    Warning,
};
pub use probe::is_config_viable;
pub use probe::resolve;
pub use resolver::{ConfigResolver, DefaultResolver, Derived, Recorder};
pub use types::{
    CableCapabilities, CandidateConfig, Declarations, ForumFacts, Inputs, Limit, ModeSlot,
    RuleOptions, SignalRequest, SinkCapabilities, SinkModes, SinkPreference, SlotsTooSmall,
    SourceCapabilities, Support,
};

#[cfg(any(feature = "alloc", feature = "std"))]
pub use builder::NegotiationLog;
pub use builder::NegotiatorBuilder;
pub use output::best_after::{BestAfter, Cursor};
pub use output::config::NegotiatedConfig;
#[cfg(any(feature = "alloc", feature = "std"))]
pub use output::negotiation::Negotiation;
#[cfg(any(feature = "alloc", feature = "std"))]
pub use output::rejection::RejectedConfig;
pub use output::sources::{MAX_PERMITTING_SOURCES, PermittingSources};
pub use output::summary::{PreferredMode, Summary};
pub use output::trace::{MAX_TRACE_STEPS, ReasoningTrace};
#[cfg(any(feature = "alloc", feature = "std"))]
pub use types::{
    ColorDepthSource, DeepColorBound, OwnedSinkCapabilities, OwnedSinkPreference, SinkBuildWarning,
    SinkConversion, Ycbcr444DeepColor, YcbcrFlagsRevision,
};

// Compiles and runs the README's examples as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

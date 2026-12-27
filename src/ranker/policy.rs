//! Negotiation policy type and named presets.

/// Controls how the ranker orders validated configurations.
///
/// `NegotiationPolicy` is a const-constructible struct. Named presets are provided
/// for common cases; custom implementations can encode platform-specific priorities.
///
/// # Policy matrix
///
/// The two flags [`prefer_color_fidelity`] and [`prefer_high_refresh`] are independent
/// and together select one of four ranking modes for the quality/performance dimension:
///
/// | `prefer_color_fidelity` | `prefer_high_refresh` | Ranking mode |
/// |:-----------------------:|:---------------------:|--------------|
/// | `true`                  | `false`               | **Color fidelity** — bit depth → color format → refresh rate (descending) |
/// | `false`                 | `true`                | **High refresh** — refresh rate → bit depth → color format (descending) |
/// | `true`                  | `true`                | **Color fidelity** — same as color-fidelity mode; fidelity takes precedence |
/// | `false`                 | `false`               | **Power saving** — all three criteria reversed (ascending), minimising bandwidth |
///
/// [`prefer_color_fidelity`]: NegotiationPolicy::prefer_color_fidelity
/// [`prefer_high_refresh`]: NegotiationPolicy::prefer_high_refresh
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegotiationPolicy {
    /// Prefer native resolution over non-native resolutions.
    pub prefer_native_resolution: bool,

    /// Prefer higher color fidelity (bit depth, color encoding) over higher refresh rate.
    pub prefer_color_fidelity: bool,

    /// Prefer higher refresh rate over other factors after color fidelity.
    ///
    /// When both `prefer_color_fidelity` and `prefer_high_refresh` are `true`, color
    /// fidelity takes precedence. When both are `false`, the ranker enters power-saving
    /// mode and reverses all three criteria to minimise bandwidth.
    pub prefer_high_refresh: bool,

    /// Penalize configurations that require DSC.
    pub penalize_dsc: bool,

    /// FRL candidates that fit their rate under some readings of the capacity computation
    /// only ([`Warning::FrlCapacityMarginal`][crate::Warning::FrlCapacityMarginal]).
    /// Deserializing data without it gives the default policy's value.
    #[cfg_attr(feature = "serde", serde(default = "default_frl_marginal"))]
    pub frl_marginal: FrlCandidateHandling,

    /// FRL candidates whose capacity could not be checked, or not fully
    /// ([`Warning::FrlCapacityUnverified`][crate::Warning::FrlCapacityUnverified]).
    /// Deserializing data without it gives the default policy's value.
    #[cfg_attr(feature = "serde", serde(default = "default_frl_unverified"))]
    pub frl_unverified: FrlCandidateHandling,

    /// Which size counts as the sink's native one for
    /// [`prefer_native_resolution`][Self::prefer_native_resolution].
    /// Deserializing data without it gives [`NativeSize::Derived`].
    #[cfg_attr(feature = "serde", serde(default))]
    pub native_size: NativeSize,
}

/// Which size the ranker takes as the sink's native one.
///
/// The ranker learns what the sink states through
/// [`ConfigRanker::rank_for_sink`][crate::ranker::ConfigRanker::rank_for_sink]; through
/// [`rank`][crate::ranker::ConfigRanker::rank] it has only the configurations, and every
/// choice here is the largest accepted size.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeSize {
    /// The first of these that some accepted configuration has:
    ///
    /// 1. the sink's stated [`native_pixels`][crate::types::SinkCapabilities::native_pixels];
    /// 2. the size of its [`preferred_mode`][crate::types::SinkCapabilities::preferred_mode].
    ///    Where that mode is a CE format
    ///    (`mode_to_vic` gives it a VIC, which needs a
    ///    detailed timing or a carried VIC) and a larger CE format of the same
    ///    picture aspect is accepted, the largest of those instead, so a 4K television
    ///    preferring 1920×1080 counts 4K;
    /// 3. the largest accepted size.
    #[default]
    Derived,
    /// The largest accepted size.
    LargestAccepted,
    /// The size of the sink's preferred mode if an accepted configuration has it, else the
    /// largest accepted size.
    Preferred,
}

#[cfg(feature = "serde")]
fn default_frl_marginal() -> FrlCandidateHandling {
    NegotiationPolicy::BEST_QUALITY.frl_marginal
}

#[cfg(feature = "serde")]
fn default_frl_unverified() -> FrlCandidateHandling {
    NegotiationPolicy::BEST_QUALITY.frl_unverified
}

/// How the ranker treats an FRL candidate carrying a capacity warning.
///
/// There is no option to drop such candidates: the ranker has no way to report a
/// candidate it removes, and accepted candidates are never discarded silently. A caller
/// that never wants them filters on the warnings each configuration carries.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrlCandidateHandling {
    /// Rank it as any other configuration; the warning stays on it.
    Keep,
    /// Rank it after every configuration without such a warning (right after the DSC
    /// criterion), and record that in its trace.
    Deprioritize,
}

impl NegotiationPolicy {
    /// Prefer maximum quality: native resolution, max color fidelity, then refresh rate.
    ///
    /// All presets deprioritize marginal FRL candidates (there is evidence of risk) and
    /// keep unverified ones (mostly "could not check": one unmodelled audio format would
    /// otherwise push every FRL candidate below TMDS).
    pub const BEST_QUALITY: Self = Self {
        prefer_native_resolution: true,
        prefer_color_fidelity: true,
        prefer_high_refresh: false,
        penalize_dsc: true,
        frl_marginal: FrlCandidateHandling::Deprioritize,
        frl_unverified: FrlCandidateHandling::Keep,
        native_size: NativeSize::Derived,
    };

    /// Prefer maximum performance: native resolution, max refresh rate, then color fidelity.
    pub const BEST_PERFORMANCE: Self = Self {
        prefer_native_resolution: true,
        prefer_color_fidelity: false,
        prefer_high_refresh: true,
        penalize_dsc: false,
        frl_marginal: FrlCandidateHandling::Deprioritize,
        frl_unverified: FrlCandidateHandling::Keep,
        native_size: NativeSize::Derived,
    };

    /// Prefer power saving: lower refresh rates and simpler configurations are ranked higher.
    ///
    /// Native resolution is still preferred even in power-saving mode. Running at a
    /// non-native resolution forces the display scaler on, which consumes additional
    /// power and introduces scaling artifacts — both outcomes that undermine the goal.
    /// Power savings come from reduced refresh rate and color depth, not reduced resolution.
    pub const POWER_SAVING: Self = Self {
        prefer_native_resolution: true,
        prefer_color_fidelity: false,
        prefer_high_refresh: false,
        penalize_dsc: true,
        frl_marginal: FrlCandidateHandling::Deprioritize,
        frl_unverified: FrlCandidateHandling::Keep,
        native_size: NativeSize::Derived,
    };
}

impl Default for NegotiationPolicy {
    fn default() -> Self {
        Self::BEST_QUALITY
    }
}

#[cfg(all(test, feature = "serde"))]
#[path = "policy_tests.rs"]
mod tests;

//! Negotiation policy type and named presets.

/// The [`hdr_depth_floor`][NegotiationPolicy::hdr_depth_floor] of the presets, in bits per
/// component.
const HDR_DEPTH_FLOOR: u8 = 10;

/// Controls how the ranker orders validated configurations.
///
/// `NegotiationPolicy` is a const-constructible struct. Named presets are provided
/// for common cases; custom implementations can encode platform-specific priorities.
///
/// # Policy matrix
///
/// Size and the preferred refresh rate come first (see [`DefaultRanker`]'s order). The two
/// flags [`prefer_color_fidelity`] and [`prefer_high_refresh`] are independent and together
/// select one of four ranking modes for the quality/performance dimension that follows:
///
/// | `prefer_color_fidelity` | `prefer_high_refresh` | Ranking mode |
/// |:-----------------------:|:---------------------:|--------------|
/// | `true`                  | `false`               | **Color fidelity** — as [`fidelity_order`] says |
/// | `false`                 | `true`                | **High refresh** — refresh rate → progressive → color format → bit depth (descending) |
/// | `true`                  | `true`                | **Color fidelity** — same as color-fidelity mode; fidelity takes precedence |
/// | `false`                 | `false`               | **Power saving** — lower refresh rate, then fewer bits per pixel on the link, then color format, then lower depth |
///
/// The orders above are those of [`FidelityOrder::Desktop`], without the depth floor (see
/// [`hdr_depth_floor`][NegotiationPolicy::hdr_depth_floor]); [`FidelityOrder`] gives those of
/// `DepthFirst`.
///
/// [`prefer_color_fidelity`]: NegotiationPolicy::prefer_color_fidelity
/// [`prefer_high_refresh`]: NegotiationPolicy::prefer_high_refresh
/// [`fidelity_order`]: NegotiationPolicy::fidelity_order
/// [`DefaultRanker`]: crate::ranker::DefaultRanker
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(from = "SavedPolicy")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegotiationPolicy {
    /// Prefer native resolution over non-native resolutions.
    pub prefer_native_resolution: bool,

    /// Order by color fidelity, weighing encoding, bit depth and refresh rate as
    /// [`fidelity_order`][Self::fidelity_order] says.
    pub prefer_color_fidelity: bool,

    /// Prefer higher refresh rate over other factors after color fidelity.
    ///
    /// When both `prefer_color_fidelity` and `prefer_high_refresh` are `true`, color
    /// fidelity takes precedence. When both are `false`, the ranker enters power-saving
    /// mode, which minimises bandwidth.
    pub prefer_high_refresh: bool,

    /// Where a compressed configuration stands beside an uncompressed one.
    /// Deserializing data without it gives [`DscOrder::UncompressedFirst`], or
    /// [`DscOrder::CompeteWhenVerified`] where the data has a `penalize_dsc` of `false`, as a
    /// policy saved by 0.6.0 can.
    pub dsc_order: DscOrder,

    /// Rank a compressed configuration whose capacity nobody checked
    /// ([`Warning::FrlCapacityUnverified`][crate::Warning::FrlCapacityUnverified]) as any
    /// other. Off, it comes after every other configuration.
    ///
    /// Nothing computes a compressed link's capacity yet, so the built-in checks call every
    /// compressed configuration unverified, and by default each comes last. A caller that
    /// computes the capacity of its compressed links itself, and drops or marks those that do
    /// not fit, sets this.
    ///
    /// The mark comes from the engine's `FrlCapacityCheck`. An engine without that check
    /// gives no `FrlCapacityUnverified`, so its compressed configurations are not held back,
    /// whatever this says; [`DscOrder::UncompressedFirst`] puts them last there.
    ///
    /// Deserializing data without it gives `false`.
    pub trust_unverified_dsc: bool,

    /// FRL candidates that fit their rate under some readings of the capacity computation
    /// only ([`Warning::FrlCapacityMarginal`][crate::Warning::FrlCapacityMarginal]), and
    /// those whose rate does not carry the audio counted
    /// ([`Warning::AudioExceedsLink`][crate::Warning::AudioExceedsLink]). One with both
    /// warnings is handled once.
    /// Deserializing data without it gives the default policy's value.
    pub frl_marginal: FrlCandidateHandling,

    /// FRL candidates whose capacity could not be checked, or not fully
    /// ([`Warning::FrlCapacityUnverified`][crate::Warning::FrlCapacityUnverified]).
    /// Deserializing data without it gives the default policy's value.
    pub frl_unverified: FrlCandidateHandling,

    /// Which size counts as the sink's native one for
    /// [`prefer_native_resolution`][Self::prefer_native_resolution].
    /// Deserializing data without it gives [`NativeSize::LargestAccepted`]: a policy saved by
    /// an earlier release keeps that release's choice of size.
    pub native_size: NativeSize,

    /// Put configurations at least as fast as the sink's preferred mode, by refresh rate in
    /// whole hertz, ahead of slower ones of the same size class; an interlaced one does not
    /// meet a progressive preference. Among the sizes no taller than the native one, other
    /// than it, progressive and then larger ones then come before the quality dimension, so
    /// that a small mode with a high refresh rate does not lead them.
    ///
    /// It is a threshold, not "the preferred mode first": a 144 Hz monitor preferring 60 Hz
    /// still gets 144.
    /// Deserializing data without it gives `false`, as an earlier release had no such
    /// preference.
    pub prefer_preferred_refresh: bool,

    /// Put configurations that could run with a variable refresh rate
    /// (`Vrr::Permitted` or `Vrr::Enabled`) ahead of those that could not, among those the
    /// criteria before it leave equal. Off in every preset.
    /// Deserializing data without it gives `false`.
    pub prefer_vrr: bool,

    /// The fewest bits per component an HDR picture should have. Under
    /// [`FidelityOrder::Desktop`] a configuration with an HDR transfer function and fewer bits
    /// comes after one that is not below its floor, the floor for SDR being 8; see
    /// [`DefaultRanker`][crate::ranker::DefaultRanker] for where. [`FidelityOrder::DepthFirst`]
    /// does not read it.
    /// Deserializing data without it gives 10.
    pub hdr_depth_floor: u8,

    /// How color is weighed in each of the three dimensions: color fidelity, high refresh and
    /// power saving (see [`FidelityOrder`]).
    /// Deserializing data without it gives [`FidelityOrder::DepthFirst`], as an earlier release
    /// ordered.
    pub fidelity_order: FidelityOrder,
}

/// A [`NegotiationPolicy`] as it is read back: its fields, in its order, which a positional
/// format depends on, then what an earlier release wrote and this one does not.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "NegotiationPolicy", deny_unknown_fields)]
struct SavedPolicy {
    prefer_native_resolution: bool,
    prefer_color_fidelity: bool,
    prefer_high_refresh: bool,
    #[serde(default, deserialize_with = "stated_dsc_order")]
    dsc_order: Option<DscOrder>,
    #[serde(default)]
    trust_unverified_dsc: bool,
    #[serde(default = "default_frl_marginal")]
    frl_marginal: FrlCandidateHandling,
    #[serde(default = "default_frl_unverified")]
    frl_unverified: FrlCandidateHandling,
    #[serde(default = "earlier_native_size")]
    native_size: NativeSize,
    #[serde(default)]
    prefer_preferred_refresh: bool,
    #[serde(default)]
    prefer_vrr: bool,
    #[serde(default = "default_hdr_depth_floor")]
    hdr_depth_floor: u8,
    #[serde(default = "earlier_fidelity_order")]
    fidelity_order: FidelityOrder,
    /// 0.6.0's setting, which `dsc_order` takes the place of.
    #[serde(default, deserialize_with = "named_penalize_dsc")]
    penalize_dsc: Option<bool>,
}

#[cfg(feature = "serde")]
impl From<SavedPolicy> for NegotiationPolicy {
    fn from(saved: SavedPolicy) -> Self {
        // Neither side has a `..`, so that a field added to the policy has to be carried over.
        let SavedPolicy {
            prefer_native_resolution,
            prefer_color_fidelity,
            prefer_high_refresh,
            dsc_order,
            trust_unverified_dsc,
            frl_marginal,
            frl_unverified,
            native_size,
            prefer_preferred_refresh,
            prefer_vrr,
            hdr_depth_floor,
            fidelity_order,
            penalize_dsc,
        } = saved;
        let dsc_order = dsc_order.unwrap_or(match penalize_dsc {
            Some(false) => DscOrder::CompeteWhenVerified,
            Some(true) | None => DscOrder::UncompressedFirst,
        });
        Self {
            prefer_native_resolution,
            prefer_color_fidelity,
            prefer_high_refresh,
            dsc_order,
            trust_unverified_dsc,
            frl_marginal,
            frl_unverified,
            native_size,
            prefer_preferred_refresh,
            prefer_vrr,
            hdr_depth_floor,
            fidelity_order,
        }
    }
}

/// A `dsc_order` that is there. Read as the order itself, not as an option, so that a
/// positional format reads what the policy wrote.
#[cfg(feature = "serde")]
fn stated_dsc_order<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<DscOrder>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}

/// A `penalize_dsc`, which only a format that names its fields can hold. In any other,
/// nothing is written for it, and nothing is read.
#[cfg(feature = "serde")]
fn named_penalize_dsc<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    if d.is_human_readable() {
        serde::Deserialize::deserialize(d).map(Some)
    } else {
        Ok(None)
    }
}

/// Where a compressed configuration stands beside an uncompressed one, for one whose capacity
/// is verified or trusted
/// ([`trust_unverified_dsc`][NegotiationPolicy::trust_unverified_dsc]).
///
/// Sources compress only when the uncompressed format does not fit, unless told to: amdgpu
/// (Linux `4dce97c6c265`, `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_connector.c:1368`–
/// `:1385`), NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
/// `src/common/modeset/hdmipacket/nvhdmipkt_C671.c:1022`–`:1026`, `:1132`–`:1155`) and
/// Amlogic (CoreELEC common_drivers `44c281f03228`,
/// `drivers/media/vout/hdmitx_common/hdmitx_common.c:1074`–`:1088`, `:1187`–`:1205`, which
/// compresses the mode and format pairs its table marks). amdgpu
/// (`amdgpu_dm_connector.c:2440`–`:2478`, `:1598`–`:1600`) and NVIDIA
/// (`src/nvidia-modeset/src/nvkms-modepool.c:1835`–`:1851`) also compress before they lower
/// the depth or the chroma; Amlogic takes the depth from its caller.
///
/// Of two configurations that are otherwise equal the uncompressed one comes first under
/// either order.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DscOrder {
    /// A compressed configuration competes with the uncompressed ones on depth and encoding.
    CompeteWhenVerified,
    /// Every compressed configuration comes after the uncompressed ones.
    UncompressedFirst,
}

/// How colour fidelity is weighed against refresh rate.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FidelityOrder {
    /// Full color before a deeper subsampled one, once the depth is at its floor or above,
    /// and a faster RGB 8-bit before a slower RGB 12-bit. Color fidelity: progressive, color
    /// format, refresh rate, bit depth. High refresh: refresh rate, progressive, color
    /// format, bit depth. Power saving: lower refresh rate, fewer bits per pixel on the
    /// link, color format, lower bit depth.
    #[default]
    Desktop,
    /// Bit depth, color format, refresh rate, the order of earlier releases. It also keeps
    /// their place for progressive in the high-refresh mode (after bit depth and color
    /// format, not right after the refresh rate), their high refresh order (refresh rate,
    /// bit depth, color format) and their power saving order (lower refresh rate, lower bit
    /// depth, simpler color format).
    DepthFirst,
}

/// Which size the ranker takes as the sink's native one.
///
/// The size is found by [`RankingContext::new`][crate::ranker::RankingContext::new], from the
/// sink and the accepted configurations. Sizes taller than it are moved back, except under
/// [`LargestAccepted`][Self::LargestAccepted].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NativeSize {
    /// The first of these that some accepted configuration has:
    ///
    /// 1. the sink's stated [`native`][crate::types::SinkPreference::native] size;
    /// 2. the size of its [`preferred`][crate::types::SinkPreference::preferred] mode,
    ///    or of a larger one among its
    ///    [`displayid_preferred`][crate::types::SinkPreference::displayid_preferred] modes
    ///    (larger than the preferred mode itself, accepted or not; a sink with no preferred
    ///    mode has its marked modes in that place).
    ///    Where the preferred mode itself is a CE format
    ///    (`mode_to_vic` gives it a VIC, which needs a
    ///    detailed timing or a carried VIC) and a larger CE format of the same
    ///    picture aspect is accepted, the largest of those instead, so a 4K television
    ///    preferring 1920×1080 counts 4K;
    /// 3. the largest accepted size.
    #[default]
    Derived,
    /// The largest accepted pixel count, as earlier releases took it. Sizes taller than it are not
    /// moved behind the others under this choice.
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

#[cfg(feature = "serde")]
fn default_hdr_depth_floor() -> u8 {
    HDR_DEPTH_FLOOR
}

#[cfg(feature = "serde")]
fn earlier_native_size() -> NativeSize {
    NativeSize::LargestAccepted
}

#[cfg(feature = "serde")]
fn earlier_fidelity_order() -> FidelityOrder {
    FidelityOrder::DepthFirst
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
        dsc_order: DscOrder::CompeteWhenVerified,
        trust_unverified_dsc: false,
        prefer_vrr: false,
        hdr_depth_floor: HDR_DEPTH_FLOOR,
        frl_marginal: FrlCandidateHandling::Deprioritize,
        frl_unverified: FrlCandidateHandling::Keep,
        native_size: NativeSize::Derived,
        prefer_preferred_refresh: true,
        fidelity_order: FidelityOrder::Desktop,
    };

    /// Prefer maximum performance: native resolution, max refresh rate, then color fidelity.
    pub const BEST_PERFORMANCE: Self = Self {
        prefer_native_resolution: true,
        prefer_color_fidelity: false,
        prefer_high_refresh: true,
        dsc_order: DscOrder::CompeteWhenVerified,
        trust_unverified_dsc: false,
        prefer_vrr: false,
        hdr_depth_floor: HDR_DEPTH_FLOOR,
        frl_marginal: FrlCandidateHandling::Deprioritize,
        frl_unverified: FrlCandidateHandling::Keep,
        native_size: NativeSize::Derived,
        prefer_preferred_refresh: false,
        fidelity_order: FidelityOrder::Desktop,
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
        dsc_order: DscOrder::UncompressedFirst,
        trust_unverified_dsc: false,
        prefer_vrr: false,
        hdr_depth_floor: HDR_DEPTH_FLOOR,
        frl_marginal: FrlCandidateHandling::Deprioritize,
        frl_unverified: FrlCandidateHandling::Keep,
        native_size: NativeSize::Derived,
        prefer_preferred_refresh: false,
        fidelity_order: FidelityOrder::Desktop,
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

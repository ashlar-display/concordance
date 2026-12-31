//! Configuration ranker trait and default implementation.

pub mod policy;

mod native;
mod preference;

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;

use core::cmp::Ordering;

use display_types::cea861::HdmiForumFrl;
use display_types::{ColorFormat, Eotf, LinkMode, ResolvedDisplayConfig, VideoMode, Vrr};

#[cfg(any(feature = "alloc", feature = "std"))]
use crate::diagnostic::ConfigWarning;
use crate::diagnostic::RankFacts;
use crate::frl::bits_per_pixel;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::output::config::NegotiatedConfig;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::output::trace::{DecisionStep, ReasoningTrace};
use crate::ranker::policy::{
    DscOrder, FidelityOrder, FrlCandidateHandling, NativeSize, NegotiationPolicy,
};
use crate::types::SinkCapabilities;

use native::{NativeFold, pixel_area, size};
pub use native::{NativeFrom, NativeSizeFound};
pub use policy::NegotiationPolicy as Policy;
pub use preference::Preference;

/// A configuration as a [`ConfigRanker`] sees it: what is driven, and what ranking knows of
/// its warnings.
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct Ranked<'a> {
    /// The configuration.
    pub config: &'a ResolvedDisplayConfig,
    /// The facts of its warnings.
    pub facts: RankFacts,
}

impl<'a> Ranked<'a> {
    /// `config`, with the facts of its warnings.
    #[must_use]
    pub const fn new(config: &'a ResolvedDisplayConfig, facts: RankFacts) -> Self {
        Self { config, facts }
    }
}

/// What the order takes from the policy, the sink and the whole of the accepted
/// configurations.
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct RankingContext<'a> {
    /// The policy.
    pub policy: &'a NegotiationPolicy,
    /// The native size, as the policy's [`NativeSize`] says; `None` if nothing was accepted.
    pub native: Option<NativeSizeFound>,
    /// The sink's preferred mode, as the sink lists it.
    pub preferred: Option<&'a VideoMode>,
}

impl<'a> RankingContext<'a> {
    /// The context of the `accepted` configurations of `sink`, which are read once, for the
    /// native size. A caller with a list of its own, from
    /// [`NegotiatorBuilder::resolve`][crate::NegotiatorBuilder], gives it here before it
    /// compares any two.
    #[must_use]
    pub fn new<'c>(
        policy: &'a NegotiationPolicy,
        sink: &SinkCapabilities<'a>,
        accepted: impl Iterator<Item = &'c ResolvedDisplayConfig>,
    ) -> Self {
        let mut native = NativeFold::new(policy.native_size, sink);
        for config in accepted {
            native.add(config.mode());
        }
        Self {
            policy,
            native: native.finish(),
            preferred: sink.preference.preferred,
        }
    }

    /// Where `mode`'s size stands: the native one (0), no taller than it (1), or taller (2).
    /// With no native size known, every size is one of the second.
    fn size_class(&self, mode: &VideoMode) -> u8 {
        let Some(native) = self.native else {
            return 1;
        };
        if self.is_native(mode) {
            0
        } else if mode.height <= native.size.1
            || self.policy.native_size == NativeSize::LargestAccepted
        {
            1
        } else {
            2
        }
    }

    /// Whether `mode` is of the native size. The largest accepted is a pixel count, which
    /// sizes such as 1920×1440 and 2560×1080 share.
    fn is_native(&self, mode: &VideoMode) -> bool {
        self.native.is_some_and(|native| {
            if native.from == NativeFrom::Largest {
                pixel_area(mode) == u32::from(native.size.0) * u32::from(native.size.1)
            } else {
                size(mode) == native.size
            }
        })
    }

    /// The sink's preferred mode's refresh rate in whole hertz, and whether it is interlaced.
    fn preferred_rate(&self) -> Option<(u32, bool)> {
        let mode = self.preferred?;
        Some((mode.refresh_rate?.rounded_hz(), mode.is_interlaced()))
    }

    fn meets_preferred_refresh(&self, mode: &VideoMode) -> bool {
        self.preferred_rate().is_some_and(|(hz, interlaced)| {
            (interlaced || !mode.is_interlaced())
                && mode.refresh_rate.is_some_and(|r| r.rounded_hz() >= hz)
        })
    }
}

/// Orders validated configurations according to a [`NegotiationPolicy`].
///
/// The default policy encodes a sensible preference (see [`DefaultRanker`]), but the
/// caller can supply an override via
#[cfg_attr(
    any(feature = "alloc", feature = "std"),
    doc = "[`NegotiatorBuilder`][crate::NegotiatorBuilder]."
)]
#[cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    doc = "`NegotiatorBuilder`."
)]
///
/// A ranker reads a configuration, the [`RankFacts`] of its warnings and the
/// [`RankingContext`], and no list, so that one comparison serves whatever holds the
/// configurations.
pub trait ConfigRanker {
    /// Which of two configurations comes first: [`Ordering::Less`] for `a`.
    ///
    /// It must be a total preorder for one context: every two configurations compare, the
    /// reverse way round as the reverse, and the order is transitive. Configurations that
    /// compare [`Ordering::Equal`] stay in the order of enumeration.
    fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering;

    /// Records in `trace` what was applied to `config`. These are facts of the one
    /// configuration, not comparisons with others. A ranker of the caller's own records
    /// [`Preference::Custom`].
    #[cfg(any(feature = "alloc", feature = "std"))]
    #[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
    fn explain<V>(
        &self,
        config: &Ranked<'_>,
        context: &RankingContext<'_>,
        trace: &mut ReasoningTrace<V>,
    );
}

/// The fewest bits per component of an SDR picture under [`FidelityOrder::Desktop`].
const SDR_DEPTH_FLOOR: u8 = 8;

/// Default configuration ranker.
///
/// Orders by, first difference deciding:
///
/// 1. a compressed configuration whose capacity is unverified last
///    ([`trust_unverified_dsc`][NegotiationPolicy::trust_unverified_dsc]);
/// 2. uncompressed before compressed under [`DscOrder::UncompressedFirst`]
///    ([`dsc_order`][NegotiationPolicy::dsc_order]);
/// 3. no deprioritized FRL capacity warning;
/// 4. the native size ([`NativeSize`]), then the sizes no taller than it, then the taller
///    ones, the smaller area first
///    ([`prefer_native_resolution`][NegotiationPolicy::prefer_native_resolution]);
/// 5. at least the sink's preferred refresh rate
///    ([`prefer_preferred_refresh`][NegotiationPolicy::prefer_preferred_refresh]);
/// 6. a stated timing before an estimated one;
/// 7. fewer requests not met ([`RankFacts::requests_not_met`]);
/// 8. variable refresh rate possible ([`prefer_vrr`][NegotiationPolicy::prefer_vrr]);
/// 9. for sizes no taller than the native one other than it, progressive and the larger area
///    (`prefer_preferred_refresh`, with `prefer_native_resolution`);
/// 10. the quality or performance dimension (see [`NegotiationPolicy`]). Under
///     [`FidelityOrder::Desktop`] it puts a configuration below its depth floor
///     ([`hdr_depth_floor`][NegotiationPolicy::hdr_depth_floor], 8 bits for SDR) behind one
///     that is not: after scan in color fidelity, after refresh rate and scan in high refresh,
///     after refresh rate in power saving;
/// 11. progressive, uncompressed, the lower FRL rate, the larger area.
#[derive(Debug, Default)]
pub struct DefaultRanker;

/// What ranking knows of `warnings`.
#[cfg(any(feature = "alloc", feature = "std"))]
fn facts<W: ConfigWarning>(warnings: &[W]) -> RankFacts {
    warnings
        .iter()
        .fold(RankFacts::empty(), |all, warning| all | warning.facts())
}

/// `configs` in `ranker`'s order, each with what it says it applied.
#[cfg(any(feature = "alloc", feature = "std"))]
pub(crate) fn order<R: ConfigRanker, W: ConfigWarning, V>(
    ranker: &R,
    configs: Vec<NegotiatedConfig<W, V>>,
    policy: &NegotiationPolicy,
    sink: &SinkCapabilities<'_>,
) -> Vec<NegotiatedConfig<W, V>> {
    let context = RankingContext::new(policy, sink, configs.iter().map(|c| &c.resolved));
    let mut configs: Vec<_> = configs
        .into_iter()
        .map(|config| (facts(&config.warnings), config))
        .collect();
    // Stable, so that equal ones stay in the order of enumeration.
    configs.sort_by(|(a_facts, a), (b_facts, b)| {
        ranker.compare(
            &Ranked::new(&a.resolved, *a_facts),
            &Ranked::new(&b.resolved, *b_facts),
            &context,
        )
    });
    configs
        .into_iter()
        .map(|(facts, mut config)| {
            ranker.explain(
                &Ranked::new(&config.resolved, facts),
                &context,
                &mut config.trace,
            );
            config
        })
        .collect()
}

/// Returns a quality rank for a color encoding format (higher = better fidelity).
///
/// `Rgb444` ranks above `YCbCr444` at the same chroma resolution because it requires no
/// color-space conversion at the sink. In power-saving mode the caller inverts this value
/// to prefer simpler (lower-bandwidth) formats instead.
fn color_format_quality(fmt: ColorFormat) -> u8 {
    match fmt {
        ColorFormat::Rgb444 => 3,
        ColorFormat::YCbCr444 => 2,
        ColorFormat::YCbCr422 => 1,
        ColorFormat::YCbCr420 => 0,
        // ColorFormat is #[non_exhaustive]; treat any future variant as lowest quality.
        _ => 0,
    }
}

/// Whether the link of `config` carries compression.
fn compressed(config: &ResolvedDisplayConfig) -> bool {
    matches!(config.link, LinkMode::Frl { dsc: Some(_), .. })
}

/// Whether the rates of a configuration with `facts` were checked at an estimate.
fn estimated(facts: RankFacts) -> bool {
    facts.contains(RankFacts::TIMING_ESTIMATED)
}

/// Whether `config` could run, or runs, with a variable refresh rate.
fn could_vary(config: &ResolvedDisplayConfig) -> bool {
    matches!(config.vrr, Vrr::Permitted(_) | Vrr::Enabled(_))
}

/// Whether `config` has fewer bits per component than its transfer function should have.
fn below_floor(config: &ResolvedDisplayConfig, policy: &NegotiationPolicy) -> bool {
    let floor = if config.transfer == Eotf::TraditionalGammaSdr {
        SDR_DEPTH_FLOOR
    } else {
        policy.hdr_depth_floor
    };
    config.bit_depth.bits_per_primary() < floor
}

/// Whether `ranked` is compressed with a capacity `policy` does not take on trust.
fn untrusted_compression(ranked: &Ranked<'_>, policy: &NegotiationPolicy) -> bool {
    !policy.trust_unverified_dsc
        && compressed(ranked.config)
        && ranked.facts.contains(RankFacts::FRL_UNVERIFIED)
}

/// Whether `facts` hold an FRL capacity warning that `policy` deprioritizes.
fn frl_deprioritized(facts: RankFacts, policy: &NegotiationPolicy) -> bool {
    (policy.frl_marginal == FrlCandidateHandling::Deprioritize
        && facts.intersects(RankFacts::FRL_MARGINAL.union(RankFacts::AUDIO_EXCEEDS_LINK)))
        || (policy.frl_unverified == FrlCandidateHandling::Deprioritize
            && facts.contains(RankFacts::FRL_UNVERIFIED))
}

impl ConfigRanker for DefaultRanker {
    fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering {
        let policy = context.policy;

        // 1. Compressed and unverified, last.
        let ord = untrusted_compression(a, policy).cmp(&untrusted_compression(b, policy));
        if ord != Ordering::Equal {
            return ord;
        }

        // 2. Uncompressed first: false sorts before true.
        let compression = compressed(a.config).cmp(&compressed(b.config));
        if policy.dsc_order == DscOrder::UncompressedFirst && compression != Ordering::Equal {
            return compression;
        }

        // 3. Deprioritized FRL capacity warnings: configurations without them first.
        let ord = frl_deprioritized(a.facts, policy).cmp(&frl_deprioritized(b.facts, policy));
        if ord != Ordering::Equal {
            return ord;
        }

        // 4. Size: the native one, then the sizes no taller, then the taller ones, the smaller
        //    of those first.
        let (a_mode, b_mode) = (a.config.mode(), b.config.mode());
        let a_class = context.size_class(a_mode);
        let b_class = context.size_class(b_mode);
        if policy.prefer_native_resolution {
            let ord = a_class.cmp(&b_class).then_with(|| {
                if a_class == 2 {
                    pixel_area(a_mode).cmp(&pixel_area(b_mode))
                } else {
                    Ordering::Equal
                }
            });
            if ord != Ordering::Equal {
                return ord;
            }
        }

        // 5. At least the preferred refresh rate.
        let by_refresh = policy.prefer_preferred_refresh && context.preferred_rate().is_some();
        if by_refresh {
            let ord = context
                .meets_preferred_refresh(b_mode)
                .cmp(&context.meets_preferred_refresh(a_mode));
            if ord != Ordering::Equal {
                return ord;
            }
        }

        // 6. A stated timing before an estimated one.
        let ord = estimated(a.facts).cmp(&estimated(b.facts));
        if ord != Ordering::Equal {
            return ord;
        }

        // 7. Fewer requests not met.
        let ord = a.facts.requests_not_met().cmp(&b.facts.requests_not_met());
        if ord != Ordering::Equal {
            return ord;
        }

        // 8. Variable refresh rate possible.
        if policy.prefer_vrr {
            let ord = could_vary(b.config).cmp(&could_vary(a.config));
            if ord != Ordering::Equal {
                return ord;
            }
        }

        // 9. Among the sizes no taller than the native one, other than it.
        if by_refresh && policy.prefer_native_resolution && a_class == 1 && b_class == 1 {
            let ord = a_mode
                .is_interlaced()
                .cmp(&b_mode.is_interlaced())
                .then_with(|| pixel_area(b_mode).cmp(&pixel_area(a_mode)));
            if ord != Ordering::Equal {
                return ord;
            }
        }

        // 10. Quality/performance dimension.
        let (a_depth, b_depth) = (
            a.config.bit_depth.bits_per_primary(),
            b.config.bit_depth.bits_per_primary(),
        );
        let (a_format, b_format) = (
            color_format_quality(a.config.color_encoding),
            color_format_quality(b.config.color_encoding),
        );
        let depth = b_depth.cmp(&a_depth);
        let format = b_format.cmp(&a_format);
        let refresh = b_mode.refresh_rate.cmp(&a_mode.refresh_rate);
        let progressive = a_mode.is_interlaced().cmp(&b_mode.is_interlaced());
        // Not below the floor first: false sorts before true.
        let floor = below_floor(a.config, policy).cmp(&below_floor(b.config, policy));

        // Fewer bits on the link first.
        let bits = |c: &ResolvedDisplayConfig| bits_per_pixel(c.color_encoding, c.bit_depth);
        let bandwidth = bits(a.config).cmp(&bits(b.config));

        let dimension = if policy.prefer_color_fidelity {
            match policy.fidelity_order {
                FidelityOrder::Desktop => progressive
                    .then(floor)
                    .then(format)
                    .then(refresh)
                    .then(depth),
                FidelityOrder::DepthFirst => depth.then(format).then(refresh),
            }
        } else if policy.prefer_high_refresh {
            match policy.fidelity_order {
                FidelityOrder::Desktop => refresh
                    .then(progressive)
                    .then(floor)
                    .then(format)
                    .then(depth),
                FidelityOrder::DepthFirst => refresh.then(depth).then(format),
            }
        } else {
            // Power saving: lower refresh rate first. The desktop order then takes what
            // needs the fewest bits, and of two that need the same, the less converted.
            match policy.fidelity_order {
                FidelityOrder::Desktop => refresh
                    .reverse()
                    .then(floor)
                    .then(bandwidth)
                    .then(format)
                    .then(depth.reverse()),
                FidelityOrder::DepthFirst => refresh
                    .reverse()
                    .then(depth.reverse())
                    .then(format.reverse()),
            }
        };

        dimension
            // 11. Progressive before interlaced: false sorts before true.
            .then(progressive)
            .then(compression)
            // Lower FRL rate first: simpler link wins when all else is equal.
            .then_with(|| HdmiForumFrl::from(a.config.link).cmp(&HdmiForumFrl::from(b.config.link)))
            // Larger resolution area first (final tiebreaker).
            .then_with(|| pixel_area(b_mode).cmp(&pixel_area(a_mode)))
    }

    #[cfg(any(feature = "alloc", feature = "std"))]
    fn explain<V>(
        &self,
        config: &Ranked<'_>,
        context: &RankingContext<'_>,
        trace: &mut ReasoningTrace<V>,
    ) {
        let policy = context.policy;
        let mode = config.config.mode();
        let mut applied = |preference| {
            trace
                .steps
                .push(DecisionStep::PreferenceApplied { preference });
        };
        if untrusted_compression(config, policy) {
            applied(Preference::DscUnverified);
        }

        if policy.dsc_order == DscOrder::UncompressedFirst && compressed(config.config) {
            applied(Preference::DscPenalized);
        }

        if frl_deprioritized(config.facts, policy) {
            applied(Preference::FrlDeprioritized);
        }

        if let Some(native) = context.native {
            if policy.prefer_native_resolution && context.is_native(mode) {
                applied(Preference::NativeResolution);
                applied(Preference::NativeSize(native));
            }
        }

        if policy.prefer_preferred_refresh && context.meets_preferred_refresh(mode) {
            applied(Preference::PreferredRefresh);
        }

        if let Some(native) = context.native {
            if policy.prefer_native_resolution && context.size_class(mode) == 2 {
                applied(Preference::TallerThanNative(native));
            }
        }

        if estimated(config.facts) {
            applied(Preference::EstimatedTiming);
        }

        let not_met = config.facts.requests_not_met();
        if not_met > 0 {
            applied(Preference::RequestsNotMet(not_met));
        }

        if policy.prefer_vrr && could_vary(config.config) {
            applied(Preference::VariableRefresh);
        }

        if policy.fidelity_order == FidelityOrder::Desktop && below_floor(config.config, policy) {
            applied(Preference::BelowDepthFloor);
        }

        applied(if policy.prefer_color_fidelity {
            Preference::ColorFidelity
        } else if policy.prefer_high_refresh {
            Preference::HighRefresh
        } else {
            Preference::PowerSaving
        });

        if !mode.is_interlaced() {
            applied(Preference::Progressive);
        }
    }
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
mod tests;

//! Configuration ranker trait and default implementation.

pub mod policy;

use alloc::format;
use alloc::vec::Vec;

use core::cmp::Ordering;

use display_types::cea861::{HdmiForumFrl, mode_to_vic, vic_to_mode};
use display_types::{ColorFormat, LinkMode, PictureAspect, VideoMode, repeated_form};

use crate::diagnostic::{ConfigWarning, RankFacts};
use crate::output::config::NegotiatedConfig;
use crate::output::trace::DecisionStep;
use crate::ranker::policy::{FidelityOrder, FrlCandidateHandling, NativeSize, NegotiationPolicy};
use crate::types::SinkCapabilities;

pub use policy::NegotiationPolicy as Policy;

/// Orders validated configurations according to a [`NegotiationPolicy`].
///
/// The default policy encodes a sensible preference (see [`DefaultRanker`]), but the
/// caller can supply an override via [`NegotiatorBuilder`][crate::NegotiatorBuilder].
pub trait ConfigRanker {
    /// Ranks and returns the validated configurations in priority order.
    ///
    /// Generic over the warning type, of which it reads [`RankFacts`] alone, and over the
    /// violation type the trace carries: an order does not depend on it, so a ranker works
    /// with any engine's.
    fn rank<W: ConfigWarning, V>(
        &self,
        configs: Vec<NegotiatedConfig<W, V>>,
        policy: &NegotiationPolicy,
    ) -> Vec<NegotiatedConfig<W, V>>;

    /// [`rank`][Self::rank] with the sink the configurations were validated for, which is
    /// what [`NegotiatorBuilder`][crate::NegotiatorBuilder] calls. The default ignores the
    /// sink.
    ///
    /// A ranker that wraps another must forward this method, not only `rank`. Through `rank`
    /// alone [`DefaultRanker`] has no preferred refresh rate, so color format comes before
    /// refresh rate unchecked: a 4K television on a 340 MHz link then gets RGB at 30 Hz
    /// rather than 4:2:0 at 60.
    fn rank_for_sink<W: ConfigWarning, V>(
        &self,
        configs: Vec<NegotiatedConfig<W, V>>,
        policy: &NegotiationPolicy,
        sink: &SinkCapabilities<'_>,
    ) -> Vec<NegotiatedConfig<W, V>> {
        let _ = sink;
        self.rank(configs, policy)
    }
}

/// Default configuration ranker.
///
/// Orders by, first difference deciding:
///
/// 1. uncompressed before DSC ([`penalize_dsc`][NegotiationPolicy::penalize_dsc]);
/// 2. no deprioritized FRL capacity warning;
/// 3. the native size ([`NativeSize`]), then the sizes no taller than it, then the taller
///    ones, the smaller area first
///    ([`prefer_native_resolution`][NegotiationPolicy::prefer_native_resolution]);
/// 4. at least the sink's preferred refresh rate, then, for sizes no taller than the native
///    one other than it, progressive and the larger area
///    ([`prefer_preferred_refresh`][NegotiationPolicy::prefer_preferred_refresh]);
/// 5. the quality or performance dimension (see [`NegotiationPolicy`]);
/// 6. progressive, the lower FRL rate, the larger area.
#[derive(Debug, Default)]
pub struct DefaultRanker;

/// Returns the pixel area of a video mode (`width × height`).
fn pixel_area(mode: &VideoMode) -> u32 {
    mode.width as u32 * mode.height as u32
}

fn size(mode: &VideoMode) -> (u16, u16) {
    (mode.width, mode.height)
}

/// The modes the sink's DisplayID data marks preferred, in the order the sink lists them.
fn displayid_preferred<'s>(sink: &'s SinkCapabilities<'s>) -> impl Iterator<Item = &'s VideoMode> {
    sink.modes.iter().filter(|mode| {
        mode.source
            .is_some_and(|source| sink.preference.displayid_preferred.contains(&source))
    })
}

/// The panel's size the sink states, at the width the link carries: a configuration's mode is
/// in that form, so a size the sink lists a pixel-repeated mode at is widened as the mode is.
fn stated_size(sink: &SinkCapabilities<'_>) -> Option<(u16, u16)> {
    let stated = sink.preference.native?;
    let listed = || {
        sink.preference
            .preferred
            .into_iter()
            .chain(displayid_preferred(sink))
            .chain(sink.modes.iter())
            .filter(|mode| size(mode) == stated)
    };
    // Widened only if every mode listed at the size is: a 720-wide panel that takes a mode
    // sent as listed is matched at its own size, whatever the list's order.
    let carried = || listed().map(|mode| size(&repeated_form(mode)));
    if carried().any(|carried| carried == stated) {
        return Some(stated);
    }
    Some(carried().next().unwrap_or(stated))
}

/// Which rule of [`NativeSize`] gave the native size, for the trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeFrom {
    Stated,
    Preferred,
    LargerCeFormat,
    DisplayIdPreferred,
    Largest,
}

impl NativeFrom {
    fn describe(self) -> &'static str {
        match self {
            Self::Stated => "the sink's stated native size",
            Self::Preferred => "the sink's preferred mode",
            Self::LargerCeFormat => "a larger CE format than the sink's preferred mode",
            Self::DisplayIdPreferred => "a mode the sink's DisplayID marks preferred",
            Self::Largest => "the largest accepted",
        }
    }
}

/// The picture aspect of the CE format `mode` is, or `None` if it has no VIC.
fn ce_aspect(mode: &VideoMode) -> Option<PictureAspect> {
    vic_to_mode(mode_to_vic(mode).ok()?.vic)?.picture_aspect
}

/// What the order takes from the whole list and the sink.
#[derive(Debug, Clone, Copy)]
struct Context {
    native: (u16, u16),
    from: NativeFrom,
    /// The sink's preferred mode's refresh rate in whole hertz, and whether it is
    /// interlaced.
    preferred: Option<(u32, bool)>,
}

impl Context {
    /// Where `mode`'s size stands: the native one (0), no taller than it (1), or taller (2).
    fn size_class(&self, mode: &VideoMode, policy: &NegotiationPolicy) -> u8 {
        if self.is_native(mode) {
            0
        } else if mode.height <= self.native.1 || policy.native_size == NativeSize::LargestAccepted
        {
            1
        } else {
            2
        }
    }

    /// Whether `mode` is of the native size. The largest accepted is a pixel count, which
    /// sizes such as 1920×1440 and 2560×1080 share.
    fn is_native(&self, mode: &VideoMode) -> bool {
        if self.from == NativeFrom::Largest {
            pixel_area(mode) == u32::from(self.native.0) * u32::from(self.native.1)
        } else {
            size(mode) == self.native
        }
    }

    fn meets_preferred_refresh(&self, mode: &VideoMode) -> bool {
        self.preferred.is_some_and(|(hz, interlaced)| {
            (interlaced || !mode.is_interlaced())
                && mode.refresh_rate.is_some_and(|r| r.rounded_hz() >= hz)
        })
    }
}

/// The native size among the accepted `configs`, as `policy.native_size` says.
fn native_size<W, V>(
    configs: &[NegotiatedConfig<W, V>],
    policy: &NegotiationPolicy,
    sink: Option<&SinkCapabilities<'_>>,
) -> ((u16, u16), NativeFrom) {
    let modes = || configs.iter().map(|c| c.resolved.mode());
    let accepted = |wanted: (u16, u16)| modes().any(|mode| size(mode) == wanted);
    let largest = || {
        // Of equal pixel counts, the taller: no size of them is then "taller than native".
        let mode = modes().max_by_key(|mode| (pixel_area(mode), mode.height));
        (mode.map_or((0, 0), size), NativeFrom::Largest)
    };
    let Some(sink) = sink else { return largest() };
    // The sink's modes as the link carries them, which is how the accepted ones are held.
    let preferred = sink.preference.preferred.map(repeated_form);
    let preferred = preferred.as_ref();
    let displayid_preferred: Vec<VideoMode> =
        displayid_preferred(sink).map(repeated_form).collect();
    let preferred_accepted = preferred.filter(|mode| accepted(size(mode)));

    match policy.native_size {
        NativeSize::LargestAccepted => largest(),
        NativeSize::Preferred => {
            preferred_accepted.map_or_else(largest, |mode| (size(mode), NativeFrom::Preferred))
        }
        NativeSize::Derived => {
            if let Some(stated) = stated_size(sink).filter(|&stated| accepted(stated)) {
                return (stated, NativeFrom::Stated);
            }
            let stated_preference = preferred_accepted.map(|preferred| {
                let larger = ce_aspect(preferred).and_then(|aspect| {
                    modes()
                        .filter(|mode| pixel_area(mode) > pixel_area(preferred))
                        .filter(|mode| ce_aspect(mode) == Some(aspect))
                        .max_by_key(|mode| pixel_area(mode))
                });
                match larger {
                    Some(mode) => (mode, NativeFrom::LargerCeFormat),
                    None => (preferred, NativeFrom::Preferred),
                }
            });
            let displayid = displayid_preferred
                .iter()
                .filter(|mode| accepted(size(mode)))
                .max_by_key(|mode| pixel_area(mode));
            // Larger than the preferred mode whether or not that one is accepted: a small
            // marked mode must not take the place of a larger preference the source
            // cannot drive.
            let larger_displayid = displayid.filter(|mode| {
                preferred.is_none_or(|other| pixel_area(mode) > pixel_area(other))
                    && stated_preference
                        .is_none_or(|(other, _)| pixel_area(mode) > pixel_area(other))
            });
            larger_displayid
                .map(|mode| (mode, NativeFrom::DisplayIdPreferred))
                .or(stated_preference)
                .map_or_else(largest, |(mode, from)| (size(mode), from))
        }
    }
}

/// Orders `configs`, with what the sink states where there is one.
fn order<W: ConfigWarning, V>(
    mut configs: Vec<NegotiatedConfig<W, V>>,
    policy: &NegotiationPolicy,
    sink: Option<&SinkCapabilities<'_>>,
) -> Vec<NegotiatedConfig<W, V>> {
    let (native, from) = native_size(&configs, policy, sink);
    let preferred = sink
        .and_then(|sink| sink.preference.preferred)
        .and_then(|mode| Some((mode.refresh_rate?.rounded_hz(), mode.is_interlaced())));
    let context = Context {
        native,
        from,
        preferred,
    };
    configs.sort_by(|a, b| compare_configs(a, b, policy, &context));

    for config in &mut configs {
        record_preferences(config, policy, &context);
    }

    configs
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

/// Compares two validated configurations according to `policy`.
///
/// Returns [`Ordering::Less`] when `a` should appear before `b` in the ranked output
/// (i.e. `a` is the preferred configuration). Criteria are applied in priority order;
/// the first non-equal result determines the outcome.
fn compare_configs<W: ConfigWarning, V>(
    a: &NegotiatedConfig<W, V>,
    b: &NegotiatedConfig<W, V>,
    policy: &NegotiationPolicy,
    context: &Context,
) -> Ordering {
    // 1. DSC penalty: non-DSC (false) sorts before DSC (true).
    if policy.penalize_dsc {
        let ord = compressed(a).cmp(&compressed(b));
        if ord != Ordering::Equal {
            return ord;
        }
    }

    // 1b. Deprioritized FRL capacity warnings: configurations without them first.
    let ord = frl_deprioritized(a, policy).cmp(&frl_deprioritized(b, policy));
    if ord != Ordering::Equal {
        return ord;
    }

    // 2. Size: the native one, then the sizes no taller, then the taller ones, the smaller
    //    of those first.
    let (a_mode, b_mode) = (a.resolved.mode(), b.resolved.mode());
    let a_class = context.size_class(a_mode, policy);
    let b_class = context.size_class(b_mode, policy);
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

    // 2b. The preferred refresh rate, and the order of the sizes no taller than the native.
    if policy.prefer_preferred_refresh && context.preferred.is_some() {
        let ord = context
            .meets_preferred_refresh(b_mode)
            .cmp(&context.meets_preferred_refresh(a_mode));
        if ord != Ordering::Equal {
            return ord;
        }
        if policy.prefer_native_resolution && a_class == 1 && b_class == 1 {
            let ord = a_mode
                .is_interlaced()
                .cmp(&b_mode.is_interlaced())
                .then_with(|| pixel_area(b_mode).cmp(&pixel_area(a_mode)));
            if ord != Ordering::Equal {
                return ord;
            }
        }
    }

    // 3. Quality/performance dimension.
    let depth = b
        .resolved
        .bit_depth
        .bits_per_primary()
        .cmp(&a.resolved.bit_depth.bits_per_primary());
    let format = color_format_quality(b.resolved.color_encoding)
        .cmp(&color_format_quality(a.resolved.color_encoding));
    let refresh = b_mode.refresh_rate.cmp(&a_mode.refresh_rate);
    let progressive = a_mode.is_interlaced().cmp(&b_mode.is_interlaced());

    if policy.prefer_color_fidelity {
        let ord = match policy.fidelity_order {
            FidelityOrder::Desktop => progressive.then(format).then(refresh).then(depth),
            FidelityOrder::DepthFirst => depth.then(format).then(refresh),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    } else if policy.prefer_high_refresh {
        let ord = match policy.fidelity_order {
            FidelityOrder::Desktop => refresh.then(progressive).then(depth).then(format),
            FidelityOrder::DepthFirst => refresh.then(depth).then(format),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    } else {
        // Power saving: lower refresh rate, lower bit depth, and simpler format are preferred.
        let ord = a
            .resolved
            .mode()
            .refresh_rate
            .cmp(&b.resolved.mode().refresh_rate);
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = a
            .resolved
            .bit_depth
            .bits_per_primary()
            .cmp(&b.resolved.bit_depth.bits_per_primary());
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = color_format_quality(a.resolved.color_encoding)
            .cmp(&color_format_quality(b.resolved.color_encoding));
        if ord != Ordering::Equal {
            return ord;
        }
    }

    // 4. Progressive before interlaced: false sorts before true.
    let ord = a
        .resolved
        .mode()
        .is_interlaced()
        .cmp(&b.resolved.mode().is_interlaced());
    if ord != Ordering::Equal {
        return ord;
    }

    // 5. Lower FRL rate first: simpler link wins when all else is equal.
    let ord = HdmiForumFrl::from(a.resolved.link).cmp(&HdmiForumFrl::from(b.resolved.link));
    if ord != Ordering::Equal {
        return ord;
    }

    // 6. Larger resolution area first (final tiebreaker).
    pixel_area(b.resolved.mode()).cmp(&pixel_area(a.resolved.mode()))
}

/// Whether the link of `config` carries compression.
fn compressed<W, V>(config: &NegotiatedConfig<W, V>) -> bool {
    matches!(config.resolved.link, LinkMode::Frl { dsc: Some(_), .. })
}

/// Whether `config` carries an FRL capacity warning that `policy` deprioritizes.
fn frl_deprioritized<W: ConfigWarning, V>(
    config: &NegotiatedConfig<W, V>,
    policy: &NegotiationPolicy,
) -> bool {
    let facts = facts(config);
    (policy.frl_marginal == FrlCandidateHandling::Deprioritize
        && facts.intersects(RankFacts::FRL_MARGINAL | RankFacts::AUDIO_EXCEEDS_LINK))
        || (policy.frl_unverified == FrlCandidateHandling::Deprioritize
            && facts.contains(RankFacts::FRL_UNVERIFIED))
}

/// What ranking knows of `config`'s warnings.
fn facts<W: ConfigWarning, V>(config: &NegotiatedConfig<W, V>) -> RankFacts {
    config
        .warnings
        .iter()
        .fold(RankFacts::empty(), |all, warning| all | warning.facts())
}

/// Appends [`DecisionStep::PreferenceApplied`] steps to `config`'s trace for each
/// ranking criterion that applies to this specific configuration.
///
/// These are per-config facts, not relative comparisons. They give a diagnostic tool
/// enough context to explain a configuration's characteristics without requiring
/// knowledge of the full ranked list.
fn record_preferences<W: ConfigWarning, V>(
    config: &mut NegotiatedConfig<W, V>,
    policy: &NegotiationPolicy,
    context: &Context,
) {
    let (native, from) = (context.native, context.from);
    if policy.penalize_dsc && compressed(config) {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "DSC penalized".into(),
        });
    }

    if frl_deprioritized(config, policy) {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "FRL capacity warning deprioritized".into(),
        });
    }

    if policy.prefer_native_resolution && context.is_native(config.resolved.mode()) {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "native resolution preferred".into(),
        });
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: format!("native size {}x{}: {}", native.0, native.1, from.describe()),
        });
    }

    if policy.prefer_preferred_refresh && context.meets_preferred_refresh(config.resolved.mode()) {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "at least the preferred refresh rate".into(),
        });
    }

    if policy.prefer_native_resolution && context.size_class(config.resolved.mode(), policy) == 2 {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: format!(
                "moved back as taller than the native size {}x{}: {}",
                native.0,
                native.1,
                from.describe()
            ),
        });
    }

    let quality_rule = if policy.prefer_color_fidelity {
        "color fidelity preferred"
    } else if policy.prefer_high_refresh {
        "high refresh rate preferred"
    } else {
        "power saving ordering applied"
    };
    config.trace.steps.push(DecisionStep::PreferenceApplied {
        rule: quality_rule.into(),
    });

    if !config.resolved.mode().is_interlaced() {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "progressive mode preferred".into(),
        });
    }
}

impl ConfigRanker for DefaultRanker {
    fn rank<W: ConfigWarning, V>(
        &self,
        configs: Vec<NegotiatedConfig<W, V>>,
        policy: &NegotiationPolicy,
    ) -> Vec<NegotiatedConfig<W, V>> {
        order(configs, policy, None)
    }

    fn rank_for_sink<W: ConfigWarning, V>(
        &self,
        configs: Vec<NegotiatedConfig<W, V>>,
        policy: &NegotiationPolicy,
        sink: &SinkCapabilities<'_>,
    ) -> Vec<NegotiatedConfig<W, V>> {
        order(configs, policy, Some(sink))
    }
}

#[cfg(test)]
mod tests;

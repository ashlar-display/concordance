//! Configuration ranker trait and default implementation.

pub mod policy;

use alloc::format;
use alloc::vec::Vec;

use core::cmp::Ordering;

use display_types::cea861::{mode_to_vic, vic_to_mode};
use display_types::{ColorFormat, PictureAspect, VideoMode};

use crate::diagnostic::Diagnostic;
use crate::output::config::NegotiatedConfig;
use crate::output::trace::DecisionStep;
use crate::output::warning::Warning;
use crate::ranker::policy::{FrlCandidateHandling, NativeSize, NegotiationPolicy};
use crate::types::SinkCapabilities;

pub use policy::NegotiationPolicy as Policy;

/// Orders validated configurations according to a [`NegotiationPolicy`].
///
/// The default policy encodes a sensible preference (native resolution, max color
/// fidelity, then refresh rate, then fallback formats), but the caller can supply
/// an override via [`NegotiatorBuilder`][crate::NegotiatorBuilder].
pub trait ConfigRanker {
    /// Non-fatal diagnostic type attached to ranked configurations.
    type Warning: Diagnostic;

    /// Ranks and returns the validated configurations in priority order.
    ///
    /// Generic over the violation type the trace carries: an order does not depend on it,
    /// so a ranker works with any engine's.
    fn rank<V>(
        &self,
        configs: Vec<NegotiatedConfig<Self::Warning, V>>,
        policy: &NegotiationPolicy,
    ) -> Vec<NegotiatedConfig<Self::Warning, V>>;

    /// [`rank`][Self::rank] with the sink the configurations were validated for, which is
    /// what [`NegotiatorBuilder`][crate::NegotiatorBuilder] calls. The default ignores the
    /// sink.
    fn rank_for_sink<V>(
        &self,
        configs: Vec<NegotiatedConfig<Self::Warning, V>>,
        policy: &NegotiationPolicy,
        sink: &SinkCapabilities,
    ) -> Vec<NegotiatedConfig<Self::Warning, V>> {
        let _ = sink;
        self.rank(configs, policy)
    }
}

/// Default configuration ranker.
///
/// Implements the built-in preference ordering: native resolution, maximum color
/// fidelity, highest refresh rate, then fallback formats. DSC configurations are
/// ranked lower by default.
#[derive(Debug, Default)]
pub struct DefaultRanker;

/// Returns the pixel area of a video mode (`width × height`).
///
/// Used to identify the native resolution of a display: the mode with the greatest pixel
/// area in the accepted set is treated as native.
fn pixel_area(mode: &VideoMode) -> u32 {
    mode.width as u32 * mode.height as u32
}

fn size(mode: &VideoMode) -> (u16, u16) {
    (mode.width, mode.height)
}

/// Which rule of [`NativeSize`] gave the native size, for the trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeFrom {
    Stated,
    Preferred,
    LargerCeFormat,
    Largest,
}

impl NativeFrom {
    fn describe(self) -> &'static str {
        match self {
            Self::Stated => "the sink's stated native size",
            Self::Preferred => "the sink's preferred mode",
            Self::LargerCeFormat => "a larger CE format than the sink's preferred mode",
            Self::Largest => "the largest accepted",
        }
    }
}

/// The picture aspect of the CE format `mode` is, or `None` if it has no VIC.
fn ce_aspect(mode: &VideoMode) -> Option<PictureAspect> {
    vic_to_mode(mode_to_vic(mode).ok()?.vic)?.picture_aspect
}

/// The native size among the accepted `configs`, as `policy.native_size` says.
fn native_size<V>(
    configs: &[NegotiatedConfig<Warning, V>],
    policy: &NegotiationPolicy,
    sink: Option<&SinkCapabilities>,
) -> ((u16, u16), NativeFrom) {
    let modes = || configs.iter().map(|c| &c.resolved.mode);
    let accepted = |wanted: (u16, u16)| modes().any(|mode| size(mode) == wanted);
    let largest = || {
        let mode = modes().max_by_key(|mode| pixel_area(mode));
        (mode.map_or((0, 0), size), NativeFrom::Largest)
    };
    let Some(sink) = sink else { return largest() };
    let preferred = sink.preferred_mode.as_ref();
    let preferred_accepted = preferred.filter(|mode| accepted(size(mode)));

    match policy.native_size {
        NativeSize::LargestAccepted => largest(),
        NativeSize::Preferred => {
            preferred_accepted.map_or_else(largest, |mode| (size(mode), NativeFrom::Preferred))
        }
        NativeSize::Derived => {
            if let Some(stated) = sink.native_pixels.filter(|&stated| accepted(stated)) {
                return (stated, NativeFrom::Stated);
            }
            let Some(preferred) = preferred_accepted else {
                return largest();
            };
            let larger = ce_aspect(preferred).and_then(|aspect| {
                modes()
                    .filter(|mode| pixel_area(mode) > pixel_area(preferred))
                    .filter(|mode| ce_aspect(mode) == Some(aspect))
                    .max_by_key(|mode| pixel_area(mode))
            });
            match larger {
                Some(mode) => (size(mode), NativeFrom::LargerCeFormat),
                None => (size(preferred), NativeFrom::Preferred),
            }
        }
    }
}

/// Orders `configs`, with what the sink states where there is one.
fn order<V>(
    mut configs: Vec<NegotiatedConfig<Warning, V>>,
    policy: &NegotiationPolicy,
    sink: Option<&SinkCapabilities>,
) -> Vec<NegotiatedConfig<Warning, V>> {
    let (native, from) = native_size(&configs, policy, sink);
    configs.sort_by(|a, b| compare_configs(a, b, policy, native));

    for config in &mut configs {
        record_preferences(config, policy, native, from);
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
fn compare_configs<V>(
    a: &NegotiatedConfig<Warning, V>,
    b: &NegotiatedConfig<Warning, V>,
    policy: &NegotiationPolicy,
    native: (u16, u16),
) -> Ordering {
    // 1. DSC penalty: non-DSC (false) sorts before DSC (true).
    if policy.penalize_dsc {
        let ord = a.resolved.dsc_required.cmp(&b.resolved.dsc_required);
        if ord != Ordering::Equal {
            return ord;
        }
    }

    // 1b. Deprioritized FRL capacity warnings: configurations without them first.
    let ord = frl_deprioritized(a, policy).cmp(&frl_deprioritized(b, policy));
    if ord != Ordering::Equal {
        return ord;
    }

    // 2. Native resolution: native sorts before non-native.
    if policy.prefer_native_resolution {
        let a_native = size(&a.resolved.mode) == native;
        let b_native = size(&b.resolved.mode) == native;
        // true > false, so reverse (b, a) to put native (true) first.
        let ord = b_native.cmp(&a_native);
        if ord != Ordering::Equal {
            return ord;
        }
    }

    // 3. Quality/performance dimension.
    if policy.prefer_color_fidelity {
        // Bit depth descending, then color format quality descending, then refresh rate descending.
        let ord = b
            .resolved
            .bit_depth
            .bits_per_primary()
            .cmp(&a.resolved.bit_depth.bits_per_primary());
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = color_format_quality(b.resolved.color_encoding)
            .cmp(&color_format_quality(a.resolved.color_encoding));
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = b
            .resolved
            .mode
            .refresh_rate
            .cmp(&a.resolved.mode.refresh_rate);
        if ord != Ordering::Equal {
            return ord;
        }
    } else if policy.prefer_high_refresh {
        // Refresh rate descending, then bit depth descending, then color format quality descending.
        let ord = b
            .resolved
            .mode
            .refresh_rate
            .cmp(&a.resolved.mode.refresh_rate);
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = b
            .resolved
            .bit_depth
            .bits_per_primary()
            .cmp(&a.resolved.bit_depth.bits_per_primary());
        if ord != Ordering::Equal {
            return ord;
        }
        let ord = color_format_quality(b.resolved.color_encoding)
            .cmp(&color_format_quality(a.resolved.color_encoding));
        if ord != Ordering::Equal {
            return ord;
        }
    } else {
        // Power saving: lower refresh rate, lower bit depth, and simpler format are preferred.
        let ord = a
            .resolved
            .mode
            .refresh_rate
            .cmp(&b.resolved.mode.refresh_rate);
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
        .mode
        .is_interlaced()
        .cmp(&b.resolved.mode.is_interlaced());
    if ord != Ordering::Equal {
        return ord;
    }

    // 5. Lower FRL rate first: simpler link wins when all else is equal.
    let ord = a.resolved.frl_rate.cmp(&b.resolved.frl_rate);
    if ord != Ordering::Equal {
        return ord;
    }

    // 6. Larger resolution area first (final tiebreaker).
    pixel_area(&b.resolved.mode).cmp(&pixel_area(&a.resolved.mode))
}

/// Whether `config` carries an FRL capacity warning that `policy` deprioritizes.
fn frl_deprioritized<V>(config: &NegotiatedConfig<Warning, V>, policy: &NegotiationPolicy) -> bool {
    config.warnings.iter().any(|w| match w {
        Warning::FrlCapacityMarginal { .. } => {
            policy.frl_marginal == FrlCandidateHandling::Deprioritize
        }
        Warning::FrlCapacityUnverified { .. } => {
            policy.frl_unverified == FrlCandidateHandling::Deprioritize
        }
        _ => false,
    })
}

/// Appends [`DecisionStep::PreferenceApplied`] steps to `config`'s trace for each
/// ranking criterion that applies to this specific configuration.
///
/// These are per-config facts, not relative comparisons. They give a diagnostic tool
/// enough context to explain a configuration's characteristics without requiring
/// knowledge of the full ranked list.
fn record_preferences<V>(
    config: &mut NegotiatedConfig<Warning, V>,
    policy: &NegotiationPolicy,
    native: (u16, u16),
    from: NativeFrom,
) {
    if policy.penalize_dsc && config.resolved.dsc_required {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "DSC penalized".into(),
        });
    }

    if frl_deprioritized(config, policy) {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "FRL capacity warning deprioritized".into(),
        });
    }

    if policy.prefer_native_resolution && size(&config.resolved.mode) == native {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "native resolution preferred".into(),
        });
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: format!("native size {}x{}: {}", native.0, native.1, from.describe()),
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

    if !config.resolved.mode.is_interlaced() {
        config.trace.steps.push(DecisionStep::PreferenceApplied {
            rule: "progressive mode preferred".into(),
        });
    }
}

impl ConfigRanker for DefaultRanker {
    type Warning = crate::output::warning::Warning;

    fn rank<V>(
        &self,
        configs: Vec<NegotiatedConfig<Self::Warning, V>>,
        policy: &NegotiationPolicy,
    ) -> Vec<NegotiatedConfig<Self::Warning, V>> {
        order(configs, policy, None)
    }

    fn rank_for_sink<V>(
        &self,
        configs: Vec<NegotiatedConfig<Self::Warning, V>>,
        policy: &NegotiationPolicy,
        sink: &SinkCapabilities,
    ) -> Vec<NegotiatedConfig<Self::Warning, V>> {
        order(configs, policy, Some(sink))
    }
}

#[cfg(test)]
mod tests;

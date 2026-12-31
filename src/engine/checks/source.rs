use display_types::{
    ColorBitDepth, ColorFormat, LinkMode, TMDS_SCRAMBLING_THRESHOLD_KHZ, VideoMode,
};

use crate::diagnostic::Diagnostic;
use crate::engine::checks::timing::tmds_rate_khz;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{UnknownLimits, Violation, Warning};
use crate::resolver::vrr;
use crate::types::{CandidateConfig, Inputs, Limit, Support};

/// Refuses an interlaced mode for a source whose
/// [`interlace`][crate::SourceCapabilities::interlace] is `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InterlaceCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for InterlaceCheck {
    fn display_name(&self) -> &'static str {
        "interlace"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        (!inputs.source.interlace && config.mode.is_interlaced())
            .then(|| Violation::InterlaceUnsupported.into())
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

/// Refuses a stereo timing for a source whose
/// [`stereo`][crate::SourceCapabilities::stereo] is `false`.
///
/// A stereo timing is one an EDID or DisplayID timing marks as such
/// ([`VideoMode::is_stereo`]). `stereo` means that the
/// source adds the 3D signalling itself: the configuration does not carry it. HDMI 3D sent
/// on an ordinary mode is not seen, so this neither offers nor refuses it.
///
/// A timing is refused if every declaration that says something about it declares it stereo.
/// Under the default grouping rule
/// ([`SameTiming`][crate::enumerator::SameTiming]) a stereo entry and a plain one are two
/// modes, so the plain one is offered and the stereo one refused. A caller's own rule can
/// make them one mode, which is then taken: the mode that is driven is an entry that is not
/// stereo, and `sources` names the declarations without stereo.
///
/// That a source which does not signal 3D refuses the timing is a choice: Linux refuses a
/// stereo detailed timing as it decodes it (`4dce97c6c265`,
/// `drivers/gpu/drm/drm_edid.c:3570`–`:3574`). NVIDIA, Qualcomm and Tegra do not read the
/// stereo bits, so they send such a timing like any other. `stereo` set to `true` gives their
/// behaviour as far as offering the timing goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StereoCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for StereoCheck {
    fn display_name(&self) -> &'static str {
        "stereo"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        (!inputs.source.stereo && config.deciding().all(VideoMode::is_stereo))
            .then(|| Violation::StereoUnsupported.into())
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

/// Refuses a TMDS character rate above 340 MHz, where the link is scrambled, for a source
/// whose [`scrambling`][crate::SourceCapabilities::scrambling] is `false`.
///
/// The rate is the one sent, rounded up to the next kHz. A candidate without a rate is
/// [`TmdsClockCheck`][crate::engine::checks::TmdsClockCheck]'s to refuse. Whether the sink
/// needs SCDC for such a rate is
/// [`RuleOptions::scdc_requirement`][crate::RuleOptions::scdc_requirement]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScramblingCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for ScramblingCheck {
    fn display_name(&self) -> &'static str {
        "scrambling"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        if inputs.source.scrambling || config.link != LinkMode::Tmds {
            return None;
        }
        let required_khz = tmds_rate_khz(config.mode, config.color_encoding, config.bit_depth)?;
        (required_khz > TMDS_SCRAMBLING_THRESHOLD_KHZ)
            .then(|| Violation::ScramblingUnsupported { required_khz }.into())
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

/// Refuses an encoding or depth that the source's known
/// [`formats`][crate::SourceCapabilities::formats] lack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceFormatCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for SourceFormatCheck {
    fn display_name(&self) -> &'static str {
        "source_format"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let formats = inputs.source.formats.known()?;
        let (color_encoding, bit_depth) = (config.color_encoding, config.bit_depth);
        (!formats.for_format(color_encoding).supports(bit_depth)).then(|| {
            Violation::SourceFormatUnsupported {
                color_encoding,
                bit_depth,
            }
            .into()
        })
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

/// Reports the limits of the source that the candidate depends on and the source does not
/// state, in one [`Warning::SourceUnknown`]. It refuses nothing.
///
/// A candidate depends on the maximum TMDS rate if it is on TMDS, on the maximum FRL rate if
/// it is on FRL, on DSC if it is compressed, on the output formats unless it is RGB at
/// 8 bits, and on VRR where that is asked for and the configuration could otherwise run so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceUnknownCheck;

impl SourceUnknownCheck {
    /// The unstated limits `config` depends on.
    fn unknown(inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> UnknownLimits {
        let source = inputs.source;
        let mut limits = UnknownLimits::empty();
        match config.link {
            LinkMode::Tmds => limits.set(
                UnknownLimits::TMDS_RATE,
                source.max_tmds_clock_khz == Limit::Unknown,
            ),
            LinkMode::Frl { dsc, .. } => {
                limits.set(
                    UnknownLimits::FRL_RATE,
                    source.max_frl_rate == Limit::Unknown,
                );
                limits.set(
                    UnknownLimits::DSC,
                    dsc.is_some() && source.dsc == Support::Unknown,
                );
            }
            // A link added later depends on no limit named here.
            _ => {}
        }
        let rgb8 = config.color_encoding == ColorFormat::Rgb444
            && config.bit_depth == ColorBitDepth::Depth8;
        limits.set(
            UnknownLimits::FORMATS,
            !rgb8 && source.formats == Limit::Unknown,
        );
        limits.set(
            UnknownLimits::VRR,
            inputs.request.vrr
                && source.vrr == Support::Unknown
                && vrr::possible(inputs, config.mode, config.link).is_ok(),
        );
        limits
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for SourceUnknownCheck {
    fn display_name(&self) -> &'static str {
        "source_unknown"
    }

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<V> {
        None
    }

    fn warnings(
        &self,
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
        warn: &mut dyn FnMut(Warning),
    ) {
        let limits = Self::unknown(inputs, config);
        if !limits.is_empty() {
            warn(Warning::SourceUnknown { limits });
        }
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;

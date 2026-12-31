use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{DscSinkFlag, Violation};
use crate::types::{CandidateConfig, Inputs, RuleOptions, SinkCapabilities, Support};
use display_types::cea861::HdmiForumFrl;
use display_types::{ColorBitDepth, ColorFormat, LinkMode};

/// What compressed transport needs of the sink beyond its DSC 1.2 declaration, for a depth
/// above 8 bits and for YCbCr 4:2:0: see [`DscCheck`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DscSinkFlags {
    /// 10, 12 and 16 bits per component need the sink's DSC flag for that depth, and
    /// YCbCr 4:2:0 its native 4:2:0 DSC flag.
    ///
    /// NVIDIA's driver requires all of them (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/hdmipacket/nvhdmipkt_C671.c:607`–`:643`). AMD's takes the 10- and
    /// 12-bit and 4:2:0 flags, and compresses no 16 bits at all (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/dc/dsc/dc_dsc.c:906`–`:912` and `:1829`–`:1844`).
    /// Amlogic's tests the 10- and 12-bit and 4:2:0 flags, and none for 16 bits
    /// (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_check_valid.c:159`–`:174`).
    ///
    /// A depth with no flag of its own (6, 8 and 14 bits) needs none.
    #[default]
    Required,
    /// No flag beyond DSC 1.2: i915, compressing on a protocol converter, reads neither the
    /// depth flags nor the 4:2:0 one (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/i915/display/intel_dp.c:4376`–`:4380`).
    Ignored,
}

/// Why a format cannot be compressed between a sink and a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DscBlock {
    /// An end lacks DSC 1.2.
    Unsupported,
    /// The sink does not set a flag the format needs.
    FlagMissing(DscSinkFlag),
}

/// What keeps `encoding` at `depth` from being compressed, the first of: an end without
/// DSC 1.2, the sink's 4:2:0 flag, its flag for the depth.
///
/// `source_compresses` is the caller's reading of the source, which may state nothing.
pub(crate) fn dsc_block(
    sink: &SinkCapabilities<'_>,
    source_compresses: bool,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    rules: &RuleOptions,
) -> Option<DscBlock> {
    let dsc = sink.forum.as_ref().and_then(|f| f.dsc.as_ref());
    let Some(dsc) = dsc.filter(|dsc| dsc.dsc_1p2 && source_compresses) else {
        return Some(DscBlock::Unsupported);
    };
    if rules.dsc_sink_flags == DscSinkFlags::Ignored {
        return None;
    }
    if encoding == ColorFormat::YCbCr420 && !dsc.native_420 {
        return Some(DscBlock::FlagMissing(DscSinkFlag::Native420));
    }
    let (flag, set) = match depth {
        ColorBitDepth::Depth10 => (DscSinkFlag::Bpc10, dsc.bpc10),
        ColorBitDepth::Depth12 => (DscSinkFlag::Bpc12, dsc.bpc12),
        ColorBitDepth::Depth16 => (DscSinkFlag::Bpc16, dsc.bpc16),
        _ => return None,
    };
    (!set).then_some(DscBlock::FlagMissing(flag))
}

/// Whether `encoding` at `depth` can be compressed between these ends: nothing
/// [`dsc_block`] names keeps it from it, and the sink states a rate for compressed
/// transport. A source whose DSC is unknown does not count as compressing.
pub(crate) fn can_compress(
    inputs: Inputs<'_>,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> bool {
    let Inputs {
        sink,
        source,
        rules,
        ..
    } = inputs;
    let source_compresses = matches!(source.dsc, Support::Yes(dsc) if dsc.dsc_1p2);
    let has_rate = sink
        .forum
        .as_ref()
        .and_then(|f| f.dsc.as_ref())
        .is_some_and(|d| d.max_frl_rate != HdmiForumFrl::NotSupported);
    has_rate && dsc_block(sink, source_compresses, encoding, depth, rules).is_none()
}

/// Checks that a compressed candidate is one the sink declares DSC 1.2 for, that the source
/// does not say it lacks it, and that the sink sets the flags the format needs
/// ([`RuleOptions::dsc_sink_flags`]). A [`LinkMode`] has compression on FRL only.
///
/// An end without DSC 1.2 gives [`Violation::DscUnsupported`]; a missing flag
/// [`Violation::DscFlagMissing`], 4:2:0's before a depth's.
pub struct DscCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for DscCheck {
    fn display_name(&self) -> &'static str {
        "dsc"
    }

    fn warnings(
        &self,
        _: Inputs<'_>,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let Inputs {
            sink,
            source,
            rules,
            ..
        } = inputs;
        if !matches!(config.link, LinkMode::Frl { dsc: Some(_), .. }) {
            return None;
        }

        dsc_block(
            sink,
            source.may_compress(),
            config.color_encoding,
            config.bit_depth,
            rules,
        )
        .map(|block| {
            match block {
                DscBlock::Unsupported => Violation::DscUnsupported,
                DscBlock::FlagMissing(flag) => Violation::DscFlagMissing { flag },
            }
            .into()
        })
    }
}

#[cfg(test)]
#[path = "dsc_tests.rs"]
mod tests;

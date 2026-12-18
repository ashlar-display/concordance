#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::cea861::vic_to_mode;
#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::{Vic, VideoMode};

use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::{CableCapabilities, CandidateConfig, SinkCapabilities, SourceCapabilities};

/// The VIC `declaration` is: the one its source names, or for a declaration that names none
/// (a detailed timing descriptor, say) the lowest VIC the sink lists with its timing.
#[cfg(any(feature = "alloc", feature = "std"))]
fn vic_of(sink: &SinkCapabilities, declaration: &VideoMode) -> Option<Vic> {
    let named = |mode: &VideoMode| mode.source.and_then(|source| source.vic());
    named(declaration).or_else(|| {
        sink.supported_modes
            .as_slice()
            .iter()
            .filter_map(named)
            .chain(sink.ycbcr420_only_vics.iter().copied())
            .chain(sink.ycbcr420_capable_vics.iter().copied())
            .filter(|&vic| has_timing_of(declaration, vic))
            .min()
    })
}

/// Whether `mode` has the timing of `vic`: size, scan, porches, sync widths, borders,
/// blanking, and the refresh rate to the nearest hertz, so that 59.94 Hz is the 60 Hz VIC.
/// Sync polarities are not compared, and the pixel clock follows from the totals and rate.
/// A mode without a timing matches by size, scan and rate.
#[cfg(any(feature = "alloc", feature = "std"))]
fn has_timing_of(mode: &VideoMode, vic: Vic) -> bool {
    let Some(of_vic) = u8::try_from(vic.get()).ok().and_then(vic_to_mode) else {
        return false;
    };
    let size_and_rate = |m: &VideoMode| {
        (
            m.width,
            m.height,
            m.is_interlaced(),
            m.refresh_rate.map(|rate| rate.rounded_hz()),
        )
    };
    let blanking = |m: &VideoMode| {
        (
            (m.h_front_porch, m.h_sync_width, m.h_border, m.h_blank),
            (m.v_front_porch, m.v_sync_width, m.v_border, m.v_blank),
        )
    };
    size_and_rate(mode) == size_and_rate(&of_vic)
        && (mode.pixel_clock_khz.is_none() || blanking(mode) == blanking(&of_vic))
}

/// Whether `declaration` takes YCbCr 4:2:0 and nothing else.
#[cfg(any(feature = "alloc", feature = "std"))]
fn only_ycbcr420(sink: &SinkCapabilities, declaration: &VideoMode) -> bool {
    vic_of(sink, declaration).is_some_and(|vic| sink.ycbcr420_only_vics.contains(&vic))
}

/// Whether `declaration` takes YCbCr 4:2:0, alone or beside other encodings.
#[cfg(any(feature = "alloc", feature = "std"))]
fn takes_ycbcr420(sink: &SinkCapabilities, declaration: &VideoMode) -> bool {
    declaration.y420
        || vic_of(sink, declaration).is_some_and(|vic| {
            sink.ycbcr420_only_vics.contains(&vic) || sink.ycbcr420_capable_vics.contains(&vic)
        })
}

/// Whether the sink says per mode what takes YCbCr 4:2:0; if not, the display-level colour
/// capabilities decide.
#[cfg(any(feature = "alloc", feature = "std"))]
fn says_which_modes_take_ycbcr420(sink: &SinkCapabilities) -> bool {
    !sink.ycbcr420_only_vics.is_empty()
        || !sink.ycbcr420_capable_vics.is_empty()
        || sink.supported_modes.as_slice().iter().any(|mode| mode.y420)
}

/// The declarations that decide the candidate's colour formats: those describing the signal
/// it drives, or all of them if none does.
#[cfg(any(feature = "alloc", feature = "std"))]
fn deciding<'c, 'a: 'c>(
    config: &'c CandidateConfig<'a>,
) -> impl Iterator<Item = &'a VideoMode> + Clone + 'c {
    let any = config
        .declarations
        .iter()
        .any(|declaration| config.describes_signal(declaration));
    config
        .declarations
        .iter()
        .filter(move |&declaration| !any || config.describes_signal(declaration))
}

/// Checks that the requested color encoding is supported by the sink at any bit depth.
pub struct ColorEncodingCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for ColorEncodingCheck {
    fn display_name(&self) -> &'static str {
        "color_encoding"
    }

    fn warnings(
        &self,
        _: &crate::types::SinkCapabilities,
        _: &crate::types::SourceCapabilities,
        _: &crate::types::CableCapabilities,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(
        &self,
        sink: &SinkCapabilities,
        _source: &SourceCapabilities,
        _cable: &CableCapabilities,
        config: &CandidateConfig<'_>,
    ) -> Option<V> {
        // A format is offered for a mode if any of the deciding declarations permits it.
        #[cfg(any(feature = "alloc", feature = "std"))]
        {
            use display_types::ColorFormat;
            if config.color_encoding != ColorFormat::YCbCr420 {
                let restricted_vic = deciding(config)
                    .all(|declaration| only_ycbcr420(sink, declaration))
                    .then(|| {
                        deciding(config)
                            .filter_map(|declaration| vic_of(sink, declaration))
                            .min()
                    })
                    .flatten();
                if let Some(vic) = restricted_vic {
                    return Some(Violation::EncodingRestrictedToYCbCr420 { vic }.into());
                }
            } else if says_which_modes_take_ycbcr420(sink) {
                return if deciding(config).any(|declaration| takes_ycbcr420(sink, declaration)) {
                    None
                } else {
                    Some(Violation::ColorEncodingUnsupported.into())
                };
            }
        }

        // Display-level check: covers non-YCbCr420 formats, the no-alloc path,
        // and the fallback for manually-constructed SinkCapabilities that say
        // nothing about 4:2:0 per mode.
        if sink
            .color_capabilities
            .for_format(config.color_encoding)
            .is_empty()
        {
            Some(Violation::ColorEncodingUnsupported.into())
        } else {
            None
        }
    }
}

/// Checks that the requested bit depth is supported by the sink for the requested color encoding.
///
/// Note: `BitDepthCheck` does not gate on encoding support. Run [`ColorEncodingCheck`] first
/// so that an unsupported format is rejected before the depth check runs.
pub struct BitDepthCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for BitDepthCheck {
    fn display_name(&self) -> &'static str {
        "bit_depth"
    }

    fn warnings(
        &self,
        _: &crate::types::SinkCapabilities,
        _: &crate::types::SourceCapabilities,
        _: &crate::types::CableCapabilities,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(
        &self,
        sink: &SinkCapabilities,
        _source: &SourceCapabilities,
        _cable: &CableCapabilities,
        config: &CandidateConfig<'_>,
    ) -> Option<V> {
        if !sink
            .color_capabilities
            .for_format(config.color_encoding)
            .supports(config.bit_depth)
        {
            Some(Violation::BitDepthUnsupported.into())
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "color_tests.rs"]
mod tests;

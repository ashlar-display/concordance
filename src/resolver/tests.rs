use alloc::vec::Vec;

use display_types::cea861::vic_to_mode;
use display_types::{ColorBitDepth, ColorFormat, LinkMode, SignalRange, SinkInterface, VideoMode};

use super::*;
use crate::types::sink::hdmi_sink;
use crate::types::{CableCapabilities, SinkCapabilities, SourceCapabilities};

/// What a resolver recorded.
#[derive(Default)]
pub(super) struct Recorded {
    pub(super) warnings: Vec<Warning>,
    pub(super) derived: Vec<Derived>,
}

impl Recorder<Warning> for Recorded {
    fn warn(&mut self, warning: Warning) {
        self.warnings.push(warning);
    }

    fn derived(&mut self, step: Derived) {
        self.derived.push(step);
    }
}

/// The default resolver's configuration of `mode` in `encoding` on TMDS for `sink`.
pub(super) fn resolved(
    sink: &SinkCapabilities<'_>,
    mode: &VideoMode,
    encoding: ColorFormat,
    record: &mut Recorded,
) -> ResolvedDisplayConfig {
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let candidate = CandidateConfig::new(mode, encoding, ColorBitDepth::Depth8, LinkMode::Tmds);
    DefaultResolver::<Warning>::new().resolve(
        Inputs::new(sink, &source, &cable),
        &candidate,
        candidate.declarations,
        record,
    )
}

#[test]
fn the_range_is_the_formats_default() {
    let ce = vic_to_mode(16).unwrap();
    let it = vic_to_mode(1).unwrap();
    let mut dvi = hdmi_sink();
    dvi.interface = SinkInterface::Dvi;
    for (sink, mode, encoding, range) in [
        (hdmi_sink(), &ce, ColorFormat::Rgb444, SignalRange::Limited),
        (hdmi_sink(), &it, ColorFormat::Rgb444, SignalRange::Full),
        (dvi, &ce, ColorFormat::Rgb444, SignalRange::Full),
        (
            hdmi_sink(),
            &it,
            ColorFormat::YCbCr444,
            SignalRange::Limited,
        ),
    ] {
        let mut record = Recorded::default();
        let config = resolved(&sink, mode, encoding, &mut record);
        assert_eq!(config.range, range);
        assert_eq!(config.color_encoding, encoding);
        assert_eq!(config.bit_depth, ColorBitDepth::Depth8);
        assert_eq!(config.link, LinkMode::Tmds);
        assert_eq!(config.mode().width, mode.width);
        assert!(record.warnings.is_empty() && record.derived.is_empty());
    }
}

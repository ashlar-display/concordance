use super::*;
use crate::output::warning::Violation;
use crate::types::sink::hdmi_sink;
use crate::types::source::{DscCapabilities, SourceVrr, tmds_only_source};
use crate::types::{CableCapabilities, ForumFacts, SignalRequest, SourceCapabilities};
use display_types::{DscConfig, FrlRate, VideoMode};

const TMDS: LinkMode = LinkMode::Tmds;

fn frl(dsc: bool) -> LinkMode {
    LinkMode::Frl {
        rate: FrlRate::Rate6Gbps4Lanes,
        dsc: dsc.then(DscConfig::new),
    }
}

/// The limits the rule warns of, `None` where it warns of nothing.
fn unknown_of(
    source: &SourceCapabilities,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    link: LinkMode,
) -> Option<UnknownLimits> {
    let sink = hdmi_sink();
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, source, &cable);
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let config = CandidateConfig::new(&mode, encoding, depth, link);
    assert!(ConstraintRule::<Violation>::check(&SourceUnknownCheck, inputs, &config).is_none());

    let mut found = None;
    ConstraintRule::<Violation>::warnings(&SourceUnknownCheck, inputs, &config, &mut |warning| {
        let Warning::SourceUnknown { limits } = warning else {
            panic!("another warning: {warning:?}");
        };
        assert!(found.replace(limits).is_none(), "more than one warning");
    });
    found
}

fn rgb8(source: &SourceCapabilities, link: LinkMode) -> Option<UnknownLimits> {
    unknown_of(source, ColorFormat::Rgb444, ColorBitDepth::Depth8, link)
}

#[test]
fn a_source_that_states_everything_is_warned_of_nothing() {
    let source = SourceCapabilities {
        max_frl_rate: Limit::Known(display_types::cea861::HdmiForumFrl::Rate12Gbps4Lanes),
        dsc: Support::Yes(DscCapabilities::new(true, 4, 128)),
        ..tmds_only_source()
    };
    for link in [TMDS, frl(false), frl(true)] {
        assert_eq!(
            unknown_of(&source, ColorFormat::YCbCr420, ColorBitDepth::Depth10, link),
            None
        );
    }
}

#[test]
fn each_limit_alone() {
    let mut source = tmds_only_source();
    source.max_tmds_clock_khz = Limit::Unknown;
    assert_eq!(rgb8(&source, TMDS), Some(UnknownLimits::TMDS_RATE));
    // The TMDS rate says nothing about FRL, and the other way round.
    assert_eq!(rgb8(&source, frl(false)), None);

    let mut source = tmds_only_source();
    source.max_frl_rate = Limit::Unknown;
    assert_eq!(rgb8(&source, frl(false)), Some(UnknownLimits::FRL_RATE));
    assert_eq!(rgb8(&source, TMDS), None);

    let mut source = tmds_only_source();
    source.dsc = Support::Unknown;
    assert_eq!(rgb8(&source, frl(true)), Some(UnknownLimits::DSC));
    assert_eq!(rgb8(&source, frl(false)), None);
    assert_eq!(rgb8(&source, TMDS), None);

    let mut source = tmds_only_source();
    source.formats = Limit::Unknown;
    assert_eq!(rgb8(&source, TMDS), None);
    for (encoding, depth) in [
        (ColorFormat::Rgb444, ColorBitDepth::Depth10),
        (ColorFormat::YCbCr444, ColorBitDepth::Depth8),
        (ColorFormat::YCbCr420, ColorBitDepth::Depth12),
    ] {
        assert_eq!(
            unknown_of(&source, encoding, depth, TMDS),
            Some(UnknownLimits::FORMATS),
            "{encoding:?} {depth:?}"
        );
    }
}

#[test]
fn limits_the_candidate_depends_on_share_one_warning() {
    let source = SourceCapabilities::unknown();
    assert_eq!(
        unknown_of(&source, ColorFormat::YCbCr422, ColorBitDepth::Depth10, TMDS),
        Some(UnknownLimits::TMDS_RATE | UnknownLimits::FORMATS)
    );
    assert_eq!(
        unknown_of(
            &source,
            ColorFormat::YCbCr444,
            ColorBitDepth::Depth8,
            frl(true)
        ),
        Some(UnknownLimits::FRL_RATE | UnknownLimits::DSC | UnknownLimits::FORMATS)
    );
}

#[test]
fn the_rule_is_named() {
    let rule: &dyn ConstraintRule<Violation> = &SourceUnknownCheck;
    assert_eq!(rule.display_name(), "source_unknown");
}

/// The violation of `rule` for `mode` as RGB at 8 bits on TMDS.
fn refusal(
    rule: &dyn ConstraintRule<Violation>,
    source: &SourceCapabilities,
    mode: &VideoMode,
) -> Option<Violation> {
    let sink = hdmi_sink();
    let cable = CableCapabilities::unconstrained();
    let config = CandidateConfig::new(mode, ColorFormat::Rgb444, ColorBitDepth::Depth8, TMDS);
    rule.check(Inputs::new(&sink, source, &cable), &config)
}

#[test]
fn a_source_without_interlace_refuses_interlaced_modes() {
    let interlaced = VideoMode::new(1920, 1080, 60u16, true);
    let progressive = VideoMode::new(1920, 1080, 60u16, false);
    let without = tmds_only_source().with_interlace(false);
    assert!(matches!(
        refusal(&InterlaceCheck, &without, &interlaced),
        Some(Violation::InterlaceUnsupported)
    ));
    assert!(refusal(&InterlaceCheck, &without, &progressive).is_none());
    assert!(refusal(&InterlaceCheck, &tmds_only_source(), &interlaced).is_none());
    // A source that states nothing is taken to output interlaced modes.
    assert!(refusal(&InterlaceCheck, &SourceCapabilities::unknown(), &interlaced).is_none());
    let name: &dyn ConstraintRule<Violation> = &InterlaceCheck;
    assert_eq!(name.display_name(), "interlace");
}

#[test]
fn a_stereo_timing_needs_a_source_that_signals_3d() {
    use display_types::{StereoMode, TypeIxStereoMode};

    let plain = VideoMode::new(1920, 1080, 60u16, false);
    let detailed = {
        let mut mode = plain.clone();
        mode.stereo = StereoMode::SideBySideInterleaved;
        mode
    };
    let of_type_ix = |stereo| plain.clone().with_type_ix_stereo(stereo);

    let source = tmds_only_source();
    for mode in [&detailed, &of_type_ix(TypeIxStereoMode::Stereo)] {
        assert!(matches!(
            refusal(&StereoCheck, &source, mode),
            Some(Violation::StereoUnsupported)
        ));
        let signals = source.with_stereo(true);
        assert!(refusal(&StereoCheck, &signals, mode).is_none());
    }
    // A source that states nothing is taken to signal no 3D.
    assert!(refusal(&StereoCheck, &SourceCapabilities::unknown(), &detailed).is_some());
    for mode in [
        &plain,
        &of_type_ix(TypeIxStereoMode::Mono),
        &of_type_ix(TypeIxStereoMode::MonoOrStereoByUser),
        &of_type_ix(TypeIxStereoMode::Reserved),
    ] {
        assert!(refusal(&StereoCheck, &source, mode).is_none(), "{mode:?}");
    }
    let name: &dyn ConstraintRule<Violation> = &StereoCheck;
    assert_eq!(name.display_name(), "stereo");
}

/// One declaration without stereo permits the timing; one without a timing says nothing
/// about a driven one.
#[test]
fn a_timing_is_stereo_if_every_declaration_that_describes_it_says_so() {
    use crate::types::{Declarations, SinkModes};
    use display_types::TypeIxStereoMode;

    let mut plain = VideoMode::new(1920, 1080, 60u16, false);
    plain.pixel_clock_khz = Some(148_500);
    let stereo = plain.clone().with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let untimed = VideoMode::new(1920, 1080, 60u16, false);

    let every = |_: &VideoMode, _: &VideoMode| true;
    let refused = |listed: &[&VideoMode]| {
        let listed: alloc::vec::Vec<VideoMode> = listed.iter().map(|&mode| mode.clone()).collect();
        let sink = hdmi_sink();
        let source = tmds_only_source();
        let cable = CableCapabilities::unconstrained();
        let mut config =
            CandidateConfig::new(&stereo, ColorFormat::Rgb444, ColorBitDepth::Depth8, TMDS);
        config.declarations =
            Declarations::matching(SinkModes::listed(&listed), None, &stereo, &every);
        ConstraintRule::<Violation>::check(
            &StereoCheck,
            Inputs::new(&sink, &source, &cable),
            &config,
        )
        .is_some()
    };
    assert!(refused(&[&stereo]));
    assert!(!refused(&[&stereo, &plain]));
    assert!(!refused(&[&plain, &stereo]));
    assert!(refused(&[&stereo, &untimed]));
    // Where none describes the timing, all of them decide.
    assert!(!refused(&[&untimed]));
}

#[test]
fn a_source_that_cannot_scramble_is_held_to_340_mhz_on_tmds() {
    use ColorBitDepth::{Depth8, Depth10, Depth12};
    use ColorFormat::{Rgb444, YCbCr420, YCbCr422};

    let at = |khz| {
        let mut mode = VideoMode::new(3840, 2160, 60u16, false);
        mode.pixel_clock_khz = Some(khz);
        mode
    };
    let refusal = |source: &SourceCapabilities, khz, encoding, depth, link| {
        let sink = hdmi_sink();
        let cable = CableCapabilities::unconstrained();
        let mode = at(khz);
        let config = CandidateConfig::new(&mode, encoding, depth, link);
        ConstraintRule::<Violation>::check(
            &ScramblingCheck,
            Inputs::new(&sink, source, &cable),
            &config,
        )
    };
    let without = tmds_only_source().with_scrambling(false);
    let required = |khz, encoding, depth| match refusal(&without, khz, encoding, depth, TMDS) {
        Some(Violation::ScramblingUnsupported { required_khz }) => Some(required_khz),
        None => None,
        Some(other) => panic!("{other:?}"),
    };
    assert_eq!(required(340_000, Rgb444, Depth8), None);
    assert_eq!(required(340_001, Rgb444, Depth8), Some(340_001));
    // The rate sent: half for 4:2:0, the 8-bit one for 4:2:2, by the depth otherwise.
    assert_eq!(required(594_000, YCbCr420, Depth8), None);
    assert_eq!(required(594_000, YCbCr420, Depth10), Some(371_250));
    assert_eq!(required(297_000, YCbCr422, Depth12), None);
    assert_eq!(required(297_000, Rgb444, Depth10), Some(371_250));
    // Without a rate, the TMDS clock check refuses; FRL has no TMDS rate.
    assert_eq!(required(594_000, YCbCr422, ColorBitDepth::Depth16), None);
    assert!(refusal(&without, 594_000, Rgb444, Depth8, frl(false)).is_none());
    // A source scrambles unless it says it cannot.
    for source in [tmds_only_source(), SourceCapabilities::unknown()] {
        assert!(refusal(&source, 594_000, Rgb444, Depth8, TMDS).is_none());
    }
    let name: &dyn ConstraintRule<Violation> = &ScramblingCheck;
    assert_eq!(name.display_name(), "scrambling");
}

#[test]
fn a_known_source_format_list_refuses_what_it_lacks() {
    use display_types::{ColorBitDepths, ColorCapabilities};

    let mut formats = ColorCapabilities::default();
    formats.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    formats.ycbcr444 = ColorBitDepths::BPC_8;
    let refused = |source: &SourceCapabilities, encoding, depth| {
        let sink = hdmi_sink();
        let cable = CableCapabilities::unconstrained();
        let mode = VideoMode::new(1920, 1080, 60u16, false);
        let config = CandidateConfig::new(&mode, encoding, depth, TMDS);
        match ConstraintRule::<Violation>::check(
            &SourceFormatCheck,
            Inputs::new(&sink, source, &cable),
            &config,
        ) {
            None => false,
            Some(Violation::SourceFormatUnsupported {
                color_encoding,
                bit_depth,
            }) => {
                assert_eq!((color_encoding, bit_depth), (encoding, depth));
                true
            }
            Some(other) => panic!("{other:?}"),
        }
    };
    let source = SourceCapabilities::unknown().with_formats(Limit::Known(formats));
    assert!(!refused(
        &source,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8
    ));
    assert!(!refused(
        &source,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth10
    ));
    assert!(refused(
        &source,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth12
    ));
    assert!(!refused(
        &source,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth8
    ));
    assert!(refused(
        &source,
        ColorFormat::YCbCr444,
        ColorBitDepth::Depth10
    ));
    assert!(refused(
        &source,
        ColorFormat::YCbCr420,
        ColorBitDepth::Depth8
    ));
    assert!(!refused(
        &SourceCapabilities::unknown(),
        ColorFormat::YCbCr420,
        ColorBitDepth::Depth16
    ));
    let name: &dyn ConstraintRule<Violation> = &SourceFormatCheck;
    assert_eq!(name.display_name(), "source_format");
}

/// The limits warned of for RGB at 8 bits on TMDS, for a sink with a VRR range of 40 to 120 Hz
/// and a mode at `hertz`, from a source whose other limits are known.
fn unknown_of_vrr(vrr: Support<SourceVrr>, hertz: u16, asked: bool) -> Option<UnknownLimits> {
    let mut forum = ForumFacts::new();
    forum.vrr_min_hz = Some(40);
    forum.vrr_max_hz = Some(120);
    let sink = hdmi_sink().with_forum(Some(forum));
    let source = tmds_only_source().with_vrr(vrr);
    let cable = CableCapabilities::unconstrained();
    let request = SignalRequest::new().with_vrr(asked);
    let mode = VideoMode::new(1920, 1080, hertz, false);
    let config = CandidateConfig::new(&mode, ColorFormat::Rgb444, ColorBitDepth::Depth8, TMDS);
    let mut found = None;
    ConstraintRule::<Violation>::warnings(
        &SourceUnknownCheck,
        Inputs::new(&sink, &source, &cable).with_request(&request),
        &config,
        &mut |warning| {
            let Warning::SourceUnknown { limits } = warning else {
                panic!("another warning: {warning:?}");
            };
            found = Some(limits);
        },
    );
    found
}

#[test]
fn unknown_vrr_is_relied_on_where_it_is_asked_for_and_possible() {
    let unknown = Support::Unknown;
    assert_eq!(unknown_of_vrr(unknown, 60, true), Some(UnknownLimits::VRR));
    assert_eq!(unknown_of_vrr(unknown, 60, false), None);
    // Above the sink's maximum.
    assert_eq!(unknown_of_vrr(unknown, 144, true), None);
    assert_eq!(unknown_of_vrr(Support::No, 60, true), None);
    let stated = Support::Yes(SourceVrr::default());
    assert_eq!(unknown_of_vrr(stated, 60, true), None);
}

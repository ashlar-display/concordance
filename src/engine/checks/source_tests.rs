use super::*;
use crate::output::warning::Violation;
use crate::types::source::{DscCapabilities, tmds_only_source};
use crate::types::{CableCapabilities, SinkCapabilities, SourceCapabilities};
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
    let sink = SinkCapabilities::default();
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
    let sink = SinkCapabilities::default();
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
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_timing_is_stereo_if_every_declaration_that_describes_it_says_so() {
    use crate::types::Declarations;
    use display_types::TypeIxStereoMode;

    let mut plain = VideoMode::new(1920, 1080, 60u16, false);
    plain.pixel_clock_khz = Some(148_500);
    let stereo = plain.clone().with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let untimed = VideoMode::new(1920, 1080, 60u16, false);

    let refused = |declarations: &[&VideoMode]| {
        let sink = SinkCapabilities::default();
        let source = tmds_only_source();
        let cable = CableCapabilities::unconstrained();
        let mut config =
            CandidateConfig::new(&stereo, ColorFormat::Rgb444, ColorBitDepth::Depth8, TMDS);
        config.declarations = Declarations::group(declarations.into()).unwrap();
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

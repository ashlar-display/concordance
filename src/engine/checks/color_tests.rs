use super::*;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, CandidateConfig, Inputs, RuleOptions};
use display_types::Vic;
use display_types::{ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, VideoMode};

fn mode() -> VideoMode {
    VideoMode::new(1920, 1080, 60u16, false)
}

fn config<'a>(
    mode: &'a VideoMode,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> CandidateConfig<'a> {
    CandidateConfig {
        mode,
        declarations: crate::Declarations::of(mode),
        color_encoding: encoding,
        bit_depth: depth,
        link: display_types::LinkMode::Tmds,
        widened_repetition: None,
    }
}

fn check_encoding(sink: &SinkCapabilities<'_>, encoding: ColorFormat) -> Option<Violation> {
    let m = mode();
    ConstraintRule::<Violation>::check(
        &ColorEncodingCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(&m, encoding, ColorBitDepth::Depth8),
    )
}

fn check_depth(
    sink: &SinkCapabilities<'_>,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> Option<Violation> {
    let m = mode();
    ConstraintRule::<Violation>::check(
        &BitDepthCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(&m, encoding, depth),
    )
}

fn rgb_only_sink() -> SinkCapabilities<'static> {
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    }
}

fn deep_color_sink() -> SinkCapabilities<'static> {
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    caps.ycbcr444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    caps.ycbcr422 = ColorBitDepths::BPC_8;
    caps.ycbcr420 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    }
}

// --- ColorEncodingCheck: per-mode YCbCr 4:2:0 (alloc path) ---

/// A sink that takes VIC 16, the timing of [`mode`], only in YCbCr 4:2:0.
fn only_sink() -> SinkCapabilities<'static> {
    SinkCapabilities {
        ycbcr420_only: [16].into_iter().collect(),
        ..hdmi_sink()
    }
}

/// A sink that takes RGB, and VIC 16 in YCbCr 4:2:0 too.
fn capable_sink() -> SinkCapabilities<'static> {
    let mut caps = ColorCapabilities::default();
    caps.rgb444 = ColorBitDepths::BPC_8;
    SinkCapabilities {
        color_capabilities: caps,
        ycbcr420_capable: [16].into_iter().collect(),
        ..hdmi_sink()
    }
}

/// A mode of an only-4:2:0 VIC accepts YCbCr 4:2:0.
#[test]
fn only_vic_allows_ycbcr420() {
    let sink = only_sink();
    let result = check_encoding(&sink, ColorFormat::YCbCr420);
    assert!(
        result.is_none(),
        "YCbCr 4:2:0 must be allowed on an only-4:2:0 VIC"
    );
}

/// A mode of an only-4:2:0 VIC rejects any non-YCbCr 4:2:0 encoding.
#[test]
fn only_vic_rejects_rgb() {
    let sink = only_sink();
    assert!(
        matches!(
            check_encoding(&sink, ColorFormat::Rgb444),
            Some(Violation::EncodingRestrictedToYCbCr420 { vic }) if vic == Vic::new(16)
        ),
        "RGB must be rejected on an only-4:2:0 VIC"
    );
}

/// A mode of a 4:2:0-capable VIC accepts YCbCr 4:2:0.
#[test]
fn capable_vic_allows_ycbcr420() {
    let sink = capable_sink();
    let result = check_encoding(&sink, ColorFormat::YCbCr420);
    assert!(
        result.is_none(),
        "YCbCr 4:2:0 must be allowed on a capable mode"
    );
}

/// A mode of a 4:2:0-capable VIC still accepts other declared encodings.
#[test]
fn capable_vic_also_allows_rgb() {
    let sink = capable_sink();
    assert!(
        check_encoding(&sink, ColorFormat::Rgb444).is_none(),
        "RGB must still be allowed on a capable mode"
    );
}

/// When per-mode lists are populated but the candidate mode is absent,
/// YCbCr 4:2:0 is rejected even if `color_capabilities.ycbcr420` is set.
#[test]
fn ycbcr420_rejected_when_mode_absent_from_populated_lists() {
    let other_mode = VideoMode::new(1920, 1080, 60u16, false);
    let mut caps = ColorCapabilities::default();
    caps.ycbcr420 = ColorBitDepths::BPC_8; // display-level claim
    let sink = SinkCapabilities {
        color_capabilities: caps,
        ycbcr420_only: [97].into_iter().collect(), // 4K, not this mode
        ..hdmi_sink()
    };
    let result = ConstraintRule::<Violation>::check(
        &ColorEncodingCheck,
        Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(&other_mode, ColorFormat::YCbCr420, ColorBitDepth::Depth8),
    );
    assert!(
        matches!(result, Some(Violation::ColorEncodingUnsupported)),
        "YCbCr 4:2:0 must be rejected when mode is not in the per-mode lists"
    );
}

/// The display-level 4:2:0 depths mark no mode; a VIC in a list marks that one.
#[test]
fn depths_alone_give_no_ycbcr420() {
    let mut caps = ColorCapabilities::default();
    caps.ycbcr420 = ColorBitDepths::BPC_8;
    let unmarked = SinkCapabilities {
        color_capabilities: caps,
        ..hdmi_sink()
    };
    let marked = SinkCapabilities {
        ycbcr420_capable: [16].into_iter().collect(),
        ..unmarked
    };
    let refused = |sink: &SinkCapabilities<'_>, mode: &VideoMode| {
        matches!(
            ConstraintRule::<Violation>::check(
                &ColorEncodingCheck,
                Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
                &config(mode, ColorFormat::YCbCr420, ColorBitDepth::Depth8),
            ),
            Some(Violation::ColorEncodingUnsupported)
        )
    };
    let other = VideoMode::new(3840, 2160, 60u16, false);
    assert!(refused(&unmarked, &mode()));
    assert!(refused(&unmarked, &other));
    assert!(!refused(&marked, &mode()));
    assert!(refused(&marked, &other));
    // A mode's own mark needs no list.
    let mut own = other;
    own.y420 = true;
    assert!(!refused(&unmarked, &own));
}

// --- ColorEncodingCheck ---

#[test]
fn supported_encoding_passes() {
    assert!(check_encoding(&rgb_only_sink(), ColorFormat::Rgb444).is_none());
}

#[test]
fn unsupported_encoding_rejected() {
    assert!(matches!(
        check_encoding(&rgb_only_sink(), ColorFormat::YCbCr444),
        Some(Violation::ColorEncodingUnsupported)
    ));
}

#[test]
fn all_formats_pass_on_full_sink() {
    let sink = SinkCapabilities {
        ycbcr420_capable: [16].into_iter().collect(),
        ..deep_color_sink()
    };
    assert!(check_encoding(&sink, ColorFormat::Rgb444).is_none());
    assert!(check_encoding(&sink, ColorFormat::YCbCr444).is_none());
    assert!(check_encoding(&sink, ColorFormat::YCbCr422).is_none());
    assert!(check_encoding(&sink, ColorFormat::YCbCr420).is_none());
}

// --- BitDepthCheck ---

#[test]
fn supported_depth_passes() {
    assert!(
        check_depth(
            &deep_color_sink(),
            ColorFormat::Rgb444,
            ColorBitDepth::Depth10
        )
        .is_none()
    );
}

#[test]
fn unsupported_depth_rejected() {
    assert!(matches!(
        check_depth(
            &deep_color_sink(),
            ColorFormat::Rgb444,
            ColorBitDepth::Depth16
        ),
        Some(Violation::BitDepthUnsupported)
    ));
}

#[test]
fn depth_checked_per_format() {
    let mut sink = deep_color_sink();
    sink.color_capabilities.ycbcr444 = ColorBitDepths::BPC_8;
    assert!(check_depth(&sink, ColorFormat::Rgb444, ColorBitDepth::Depth10).is_none());
    assert!(matches!(
        check_depth(&sink, ColorFormat::YCbCr444, ColorBitDepth::Depth10),
        Some(Violation::BitDepthUnsupported)
    ));
}

/// The depths of 8 to 16 at which `sink` takes YCbCr 4:2:2.
fn ycbcr422_depths(sink: &SinkCapabilities<'_>) -> [bool; 4] {
    [
        ColorBitDepth::Depth8,
        ColorBitDepth::Depth10,
        ColorBitDepth::Depth12,
        ColorBitDepth::Depth16,
    ]
    .map(|depth| check_depth(sink, ColorFormat::YCbCr422, depth).is_none())
}

/// A sink that takes 4:2:2 and RGB at 8, 10, 12 and 16 bits as `rgb` says.
fn ycbcr422_sink(rgb: ColorBitDepths) -> SinkCapabilities<'static> {
    let mut sink = hdmi_sink();
    sink.color_capabilities.rgb444 = rgb;
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    sink
}

#[test]
fn ycbcr422_without_edid_1_4_goes_as_deep_as_rgb_up_to_12() {
    let eight = ColorBitDepths::BPC_8;
    assert_eq!(
        ycbcr422_depths(&ycbcr422_sink(eight)),
        [true, false, false, false]
    );
    assert_eq!(
        ycbcr422_depths(&ycbcr422_sink(eight.with(ColorBitDepth::Depth10))),
        [true, true, false, false]
    );
    // A deeper RGB depth takes the shallower ones with it.
    assert_eq!(
        ycbcr422_depths(&ycbcr422_sink(eight.with(ColorBitDepth::Depth16))),
        [true, true, true, false]
    );
    // An older EDID's stated depth does not count.
    let mut older = ycbcr422_sink(eight);
    older.edid_version = Some(display_types::EdidVersion {
        version: 1,
        revision: 3,
    });
    older.base_depth = Some(ColorBitDepth::Depth12);
    assert_eq!(ycbcr422_depths(&older), [true, false, false, false]);
}

#[test]
fn ycbcr422_on_edid_1_4_is_bounded_by_the_base_depth() {
    let deep = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    let on_1_4 = |base_depth, rgb| {
        let mut sink = ycbcr422_sink(rgb);
        sink.edid_version = Some(display_types::EdidVersion {
            version: 1,
            revision: 4,
        });
        sink.base_depth = base_depth;
        ycbcr422_depths(&sink)
    };
    assert_eq!(on_1_4(None, deep), [true, false, false, false]);
    assert_eq!(
        on_1_4(Some(ColorBitDepth::Depth10), deep),
        [true, true, false, false]
    );
    // Whatever RGB takes, and never above 12.
    assert_eq!(
        on_1_4(Some(ColorBitDepth::Depth16), ColorBitDepths::BPC_8),
        [true, true, true, false]
    );
}

#[test]
fn ycbcr422_the_sink_does_not_take_has_no_depth() {
    let mut sink = ycbcr422_sink(ColorBitDepths::BPC_8);
    sink.color_capabilities.ycbcr422 = ColorBitDepths::NONE;
    assert_eq!(ycbcr422_depths(&sink), [false; 4]);
}

/// The depths of 8 to 16 at which `sink` takes YCbCr 4:2:2 by `rule`.
fn ycbcr422_depths_by(sink: &SinkCapabilities<'_>, rule: Ycbcr422Depth) -> [bool; 4] {
    let m = mode();
    [
        ColorBitDepth::Depth8,
        ColorBitDepth::Depth10,
        ColorBitDepth::Depth12,
        ColorBitDepth::Depth16,
    ]
    .map(|depth| {
        ConstraintRule::<Violation>::check(
            &BitDepthCheck,
            Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default())
                .with_rules(&RuleOptions::new().with_ycbcr422_depth(rule)),
            &config(&m, ColorFormat::YCbCr422, depth),
        )
        .is_none()
    })
}

/// A sink that takes RGB at 8 bits only, on EDID 1.4 with `base_depth` or on 1.3.
fn shallow_ycbcr422_sink(
    revision: u8,
    base_depth: Option<ColorBitDepth>,
) -> SinkCapabilities<'static> {
    let mut sink = ycbcr422_sink(ColorBitDepths::BPC_8);
    sink.edid_version = Some(display_types::EdidVersion {
        version: 1,
        revision,
    });
    sink.base_depth = base_depth;
    sink
}

#[test]
fn ycbcr422_can_be_12_bits_whatever_the_sink_declares() {
    for revision in [3, 4] {
        assert_eq!(
            ycbcr422_depths_by(
                &shallow_ycbcr422_sink(revision, None),
                Ycbcr422Depth::Twelve
            ),
            [true, true, true, false]
        );
    }
}

#[test]
fn ycbcr422_can_be_bounded_by_a_limit_of_the_sources_own() {
    let ten = Ycbcr422Depth::SourceLimit(ColorBitDepth::Depth10);
    let sixteen = Ycbcr422Depth::SourceLimit(ColorBitDepth::Depth16);
    let older = shallow_ycbcr422_sink(3, None);
    assert_eq!(ycbcr422_depths_by(&older, ten), [true, true, false, false]);
    assert_eq!(
        ycbcr422_depths_by(&older, sixteen),
        [true, true, true, false]
    );
    // On EDID 1.4 the base block's depth bounds it too.
    let stated = |base| shallow_ycbcr422_sink(4, Some(base));
    assert_eq!(
        ycbcr422_depths_by(&stated(ColorBitDepth::Depth12), ten),
        [true, true, false, false]
    );
    assert_eq!(
        ycbcr422_depths_by(&stated(ColorBitDepth::Depth10), sixteen),
        [true, true, false, false]
    );
}

#[test]
fn a_dvi_sink_takes_rgb_at_8_bits_only() {
    use display_types::SinkInterface;

    let mut sink = deep_color_sink();
    for (interface, rest) in [(SinkInterface::Hdmi, true), (SinkInterface::Dvi, false)] {
        sink.interface = interface;
        assert!(check_depth(&sink, ColorFormat::Rgb444, ColorBitDepth::Depth8).is_none());
        assert!(check_encoding(&sink, ColorFormat::Rgb444).is_none());
        assert_eq!(
            check_depth(&sink, ColorFormat::Rgb444, ColorBitDepth::Depth10).is_none(),
            rest
        );
        assert_eq!(check_encoding(&sink, ColorFormat::YCbCr444).is_none(), rest);
    }
}

/// 4:2:2 on 480i and 576i is offered unless the setting refuses it, at either width the mode
/// is listed, and no other mode or encoding is touched.
#[test]
fn ycbcr422_on_sd_interlaced_is_a_setting() {
    use crate::engine::checks::Ycbcr422SdInterlaced;

    let mut sink = hdmi_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8;
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    let refuses = |rules: RuleOptions, mode: &VideoMode, encoding| {
        let config = CandidateConfig::new(
            mode,
            encoding,
            ColorBitDepth::Depth8,
            display_types::LinkMode::Tmds,
        );
        ConstraintRule::<Violation>::check(
            &ColorEncodingCheck,
            Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default())
                .with_rules(&rules),
            &config,
        )
        .is_some()
    };
    let strict = RuleOptions::new().with_ycbcr422_sd_interlaced(Ycbcr422SdInterlaced::Refused);
    let is_422 = ColorFormat::YCbCr422;
    for (width, height, rate, interlaced, refused) in [
        (720, 480, 60u16, true, true),
        (1440, 480, 60, true, true),
        (1440, 576, 50, true, true),
        (1440, 576, 100, true, false),
        (1440, 576, 50, false, false),
        (1920, 1080, 50, true, false),
    ] {
        let mode = VideoMode::new(width, height, rate, interlaced);
        assert_eq!(
            refuses(strict, &mode, is_422),
            refused,
            "{width}x{height} {rate}"
        );
        assert!(!refuses(RuleOptions::new(), &mode, is_422));
        assert!(!refuses(strict, &mode, ColorFormat::Rgb444));
    }
}

/// NVIDIA sends 4:2:2 to an EDID 1.4 sink only where the base block itself declares it.
#[test]
fn source_limit_asks_an_edid_1_4_base_block_for_ycbcr422() {
    use display_types::DigitalColorEncoding::{
        Rgb444, Rgb444YCbCr422, Rgb444YCbCr444, Rgb444YCbCr444YCbCr422,
    };

    let limit = Ycbcr422Depth::SourceLimit(ColorBitDepth::Depth10);
    let mut sink = ycbcr422_sink(ColorBitDepths::BPC_8);
    sink.base_depth = Some(ColorBitDepth::Depth10);
    let by = |sink: &SinkCapabilities<'_>, revision, base_encoding, rule| {
        let mut sink = *sink;
        sink.edid_version = Some(display_types::EdidVersion {
            version: 1,
            revision,
        });
        sink.base_encoding = base_encoding;
        ycbcr422_depths_by(&sink, rule)
    };
    let taken = [true, true, false, false];
    let refused = [false; 4];
    for (base_encoding, expected) in [
        (None, taken),
        (Some(Rgb444), refused),
        (Some(Rgb444YCbCr444), refused),
        (Some(Rgb444YCbCr422), taken),
        (Some(Rgb444YCbCr444YCbCr422), taken),
    ] {
        assert_eq!(
            by(&sink, 4, base_encoding, limit),
            expected,
            "{base_encoding:?}"
        );
    }
    // An older version is not asked, nor is any by another rule.
    assert_eq!(by(&sink, 3, Some(Rgb444), limit), taken);
    assert_eq!(
        by(&sink, 4, Some(Rgb444), Ycbcr422Depth::AsDeclared),
        [true, true, false, false]
    );
    assert_eq!(
        by(&sink, 4, Some(Rgb444), Ycbcr422Depth::Twelve),
        [true, true, true, false]
    );
}

/// HDMI has no 6 or 14 bits: refused where the sink declares them, on TMDS and on FRL.
#[test]
fn six_and_fourteen_bits_are_refused_on_every_link() {
    use crate::SourceCapabilities;
    use display_types::LinkMode;

    let mut sink = hdmi_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth6)
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12)
        .with(ColorBitDepth::Depth14)
        .with(ColorBitDepth::Depth16);
    let source = SourceCapabilities::unknown();
    let cable = CableCapabilities::default();
    let mode = VideoMode::new(1920, 1080, 60u32, false);
    let frl = LinkMode::Frl {
        rate: display_types::FrlRate::Rate6Gbps4Lanes,
        dsc: None,
    };
    for (depth, refused) in [
        (ColorBitDepth::Depth6, true),
        (ColorBitDepth::Depth8, false),
        (ColorBitDepth::Depth10, false),
        (ColorBitDepth::Depth12, false),
        (ColorBitDepth::Depth14, true),
        (ColorBitDepth::Depth16, false),
    ] {
        for link in [LinkMode::Tmds, frl] {
            let config = CandidateConfig::new(&mode, ColorFormat::Rgb444, depth, link);
            let violation: Option<Violation> =
                BitDepthCheck.check(Inputs::new(&sink, &source, &cable), &config);
            assert!(
                matches!(
                    (refused, &violation),
                    (true, Some(Violation::BitDepthUnsupported)) | (false, None)
                ),
                "{depth:?} {link:?}: {violation:?}"
            );
        }
    }
}

/// The mode of `vic`, as a Short Video Descriptor declares it.
fn cta_mode(vic: u8) -> VideoMode {
    let mut mode = display_types::cea861::vic_to_mode(vic).expect("a VIC with a timing");
    mode.source = Some(display_types::ModeSource::Svd {
        block: 1,
        index: 0,
        vic: Vic::new(vic.into()),
    });
    mode
}

#[test]
fn a_marked_mode_takes_ycbcr420_at_8_bits_whatever_the_depths_state() {
    let marked = cta_mode(16);
    let mut own = cta_mode(16);
    own.y420 = true;
    let bare = crate::types::SinkCapabilities {
        color_capabilities: ColorCapabilities::default(),
        ..hdmi_sink()
    };
    let listed = crate::types::SinkCapabilities {
        ycbcr420_capable: [16].into_iter().collect(),
        ..bare
    };
    let only = crate::types::SinkCapabilities {
        ycbcr420_only: [16].into_iter().collect(),
        ..bare
    };
    let dvi = crate::types::SinkCapabilities {
        interface: display_types::SinkInterface::Dvi,
        ..listed
    };
    let refused = |sink: &crate::types::SinkCapabilities<'_>, mode, depth| {
        let source = tmds_only_source();
        let cable = CableCapabilities::unconstrained();
        let candidate = config(mode, ColorFormat::YCbCr420, depth);
        let violation: Option<Violation> =
            BitDepthCheck.check(Inputs::new(sink, &source, &cable), &candidate);
        violation.is_some()
    };
    assert!(!refused(&listed, &marked, ColorBitDepth::Depth8));
    assert!(!refused(&only, &marked, ColorBitDepth::Depth8));
    assert!(!refused(&bare, &own, ColorBitDepth::Depth8));
    assert!(refused(&bare, &marked, ColorBitDepth::Depth8));
    assert!(refused(&listed, &marked, ColorBitDepth::Depth10));
    assert!(refused(&dvi, &marked, ColorBitDepth::Depth8));
}

/// The mark is for YCbCr 4:2:0 alone.
#[test]
fn a_mark_for_ycbcr420_gives_no_other_format_a_depth() {
    let marked = cta_mode(16);
    let sink = crate::types::SinkCapabilities {
        color_capabilities: ColorCapabilities::default(),
        ycbcr420_capable: [16].into_iter().collect(),
        ..hdmi_sink()
    };
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let violation: Option<Violation> = BitDepthCheck.check(
        Inputs::new(&sink, &source, &cable),
        &config(&marked, ColorFormat::Rgb444, ColorBitDepth::Depth8),
    );
    assert!(violation.is_some());
}

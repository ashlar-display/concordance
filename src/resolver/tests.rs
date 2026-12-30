use alloc::vec::Vec;

use display_types::cea861::vic_to_mode;
use display_types::{
    ColorBitDepth, ColorFormat, LinkMode, ModeSource, PictureAspect, PixelRepetition, SignalRange,
    SinkInterface, Vic, Vic35Repetitions, VideoMode,
};

use super::*;
use crate::types::sink::hdmi_sink;
use crate::types::{
    CableCapabilities, RuleOptions, SignalRequest, SinkCapabilities, SinkModes, SourceCapabilities,
};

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
    asked(
        sink,
        mode,
        encoding,
        &SignalRequest::new(),
        &RuleOptions::new(),
        record,
    )
}

/// [`resolved`] with a request and settings.
pub(super) fn asked(
    sink: &SinkCapabilities<'_>,
    mode: &VideoMode,
    encoding: ColorFormat,
    request: &SignalRequest,
    rules: &RuleOptions,
    record: &mut Recorded,
) -> ResolvedDisplayConfig {
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let candidate = CandidateConfig::new(mode, encoding, ColorBitDepth::Depth8, LinkMode::Tmds);
    let inputs = Inputs::new(sink, &source, &cable)
        .with_request(request)
        .with_rules(rules);
    DefaultResolver::<Warning>::new().resolve(inputs, &candidate, candidate.declarations, record)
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
        assert_eq!(config.pixel_repetition, PixelRepetition::new(0));
    }
}

/// A CE mode, VIC 1 and a mode no VIC carries.
fn kinds_of_mode() -> [VideoMode; 3] {
    [
        vic_to_mode(16).unwrap(),
        vic_to_mode(1).unwrap(),
        VideoMode::new(1234, 567, 60u32, false),
    ]
}

/// The range and what is recorded of it, one letter pair for each of [`kinds_of_mode`]: `F`
/// or `L`, then `-` where nothing is recorded, or the reason recorded: `d` the format's
/// default, `r`, `c` or `y` the RGB, DVI CE or YCbCr setting.
fn assert_ranges(
    sink: &SinkCapabilities<'_>,
    encoding: ColorFormat,
    rules: &RuleOptions,
    expected: &str,
) {
    let expected: Vec<&str> = expected.split(' ').collect();
    for (mode, expected) in kinds_of_mode().iter().zip(expected) {
        let mut record = Recorded::default();
        let request = SignalRequest::new();
        let config = asked(sink, mode, encoding, &request, rules, &mut record);
        let value = match config.range {
            SignalRange::Full => 'F',
            SignalRange::Limited => 'L',
        };
        let reason = match record.derived[..] {
            [] => '-',
            [Derived::Range { value, reason }] => {
                assert_eq!(value, config.range);
                match reason {
                    RangeReason::Requested => 'q',
                    RangeReason::FormatDefault => 'd',
                    RangeReason::RgbRange => 'r',
                    RangeReason::DviCeRange => 'c',
                    RangeReason::YcbcrRange => 'y',
                }
            }
            _ => panic!("more than the range is derived: {:?}", record.derived),
        };
        let found = alloc::format!("{value}{reason}");
        assert_eq!(
            found,
            expected,
            "{encoding:?} {:?} {rules:?} {}x{} selectable {} {}",
            sink.interface,
            mode.width,
            mode.height,
            sink.rgb_range_selectable,
            sink.ycc_range_selectable
        );
        assert!(record.warnings.is_empty());
    }
}

/// An HDMI or DVI sink with the two selectable flags.
fn sink_with(dvi: bool, rgb: bool, ycc: bool) -> SinkCapabilities<'static> {
    let mut sink = hdmi_sink()
        .with_rgb_range_selectable(rgb)
        .with_ycc_range_selectable(ycc);
    if dvi {
        sink.interface = SinkInterface::Dvi;
    }
    sink
}

#[test]
fn every_value_of_the_rgb_settings() {
    use DviCeRange as Ce;
    use RgbRange as Rgb;
    // Setting, DVI CE setting, then per sink: HDMI without and with a selectable RGB range,
    // DVI without and with.
    #[rustfmt::skip]
    let table = [
        (Rgb::FormatDefault, Ce::Full,
            ["L- F- F-", "L- F- F-", "F- F- F-", "F- F- F-"]),
        (Rgb::FormatDefault, Ce::Limited,
            ["L- F- F-", "L- F- F-", "Lc F- F-", "Lc F- F-"]),
        (Rgb::Full, Ce::Full,
            ["Fr Fr Fr", "Fr Fr Fr", "Fr Fr Fr", "Fr Fr Fr"]),
        (Rgb::Full, Ce::Limited,
            ["Fr Fr Fr", "Fr Fr Fr", "Fr Fr Fr", "Fr Fr Fr"]),
        (Rgb::Limited, Ce::Full,
            ["Lr Lr Lr", "Lr Lr Lr", "Lr Lr Lr", "Lr Lr Lr"]),
        (Rgb::Limited, Ce::Limited,
            ["Lr Lr Lr", "Lr Lr Lr", "Lr Lr Lr", "Lr Lr Lr"]),
        (Rgb::FullWhenSelectable, Ce::Full,
            ["Ld F- F-", "Fr F- F-", "Fd F- F-", "Fr F- F-"]),
        (Rgb::FullWhenSelectable, Ce::Limited,
            ["Ld F- F-", "Fr F- F-", "Lc F- F-", "Fr F- F-"]),
    ];
    for (rgb_range, dvi_ce_range, expected) in table {
        let rules = RuleOptions::new()
            .with_rgb_range(rgb_range)
            .with_dvi_ce_range(dvi_ce_range);
        let sinks = [(false, false), (false, true), (true, false), (true, true)];
        for ((dvi, selectable), expected) in sinks.into_iter().zip(expected) {
            // The YCbCr flag is the other way round, so that it is not read for RGB.
            let sink = sink_with(dvi, selectable, !selectable);
            assert_ranges(&sink, ColorFormat::Rgb444, &rules, expected);
        }
    }
}

#[test]
fn every_value_of_the_ycbcr_setting() {
    // Without and with a selectable YCbCr range.
    let table = [
        (YcbcrRange::Limited, ["L- L- L-", "L- L- L-"]),
        (YcbcrRange::FullNonCe, ["L- Fy Fy", "L- Fy Fy"]),
        (YcbcrRange::FullWhenSelectable, ["Ld Ld Ld", "Fy Fy Fy"]),
    ];
    for (ycbcr_range, expected) in table {
        // The RGB settings are not read for YCbCr.
        let rules = RuleOptions::new()
            .with_ycbcr_range(ycbcr_range)
            .with_rgb_range(RgbRange::Full)
            .with_dvi_ce_range(DviCeRange::Limited);
        for (selectable, expected) in [false, true].into_iter().zip(expected) {
            for dvi in [false, true] {
                let sink = sink_with(dvi, !selectable, selectable);
                for encoding in [
                    ColorFormat::YCbCr444,
                    ColorFormat::YCbCr422,
                    ColorFormat::YCbCr420,
                ] {
                    assert_ranges(&sink, encoding, &rules, expected);
                }
            }
        }
    }
}

/// A requested range is used as it is, whatever the settings; a limited one on a DVI sink is
/// warned about.
#[test]
fn a_requested_range_is_used_as_it_is() {
    let rules = RuleOptions::new()
        .with_rgb_range(RgbRange::Limited)
        .with_ycbcr_range(YcbcrRange::FullNonCe);
    for dvi in [false, true] {
        for range in [SignalRange::Full, SignalRange::Limited] {
            for encoding in [ColorFormat::Rgb444, ColorFormat::YCbCr444] {
                for mode in kinds_of_mode() {
                    let sink = sink_with(dvi, false, false);
                    let request = SignalRequest::new().with_range(Some(range));
                    let mut record = Recorded::default();
                    let config = asked(&sink, &mode, encoding, &request, &rules, &mut record);
                    assert_eq!(config.range, range);
                    assert_eq!(
                        record.derived,
                        [Derived::Range {
                            value: range,
                            reason: RangeReason::Requested
                        }]
                    );
                    let warned = matches!(record.warnings[..], [Warning::RangeNotSignallable]);
                    assert_eq!(warned, dvi && range == SignalRange::Limited);
                    assert_eq!(record.warnings.len(), usize::from(warned));
                }
            }
        }
    }
}

/// The mode of `vic` held `factor` times narrower, naming the VIC.
fn narrowed(vic: u8, factor: u16) -> VideoMode {
    let mut mode = vic_to_mode(vic).unwrap();
    mode.width /= factor;
    mode.h_front_porch /= factor;
    mode.h_sync_width /= factor;
    mode.h_blank = mode.h_blank.map(|blank| blank / factor);
    mode.pixel_clock_khz = mode.pixel_clock_khz.map(|khz| khz / u32::from(factor));
    mode.source = Some(ModeSource::Svd {
        block: 1,
        index: 0,
        vic: Vic::new(u16::from(vic)),
    });
    mode
}

/// The repetition stated for `mode` when `request` is asked for under `vic35`, whether it is
/// warned about, and what is recorded.
fn repetition(
    mode: &VideoMode,
    request: Option<u8>,
    vic35: Vic35Repetitions,
) -> (u8, bool, Option<RepetitionReason>) {
    let asked_for = request.map(|copies| PixelRepetition::new(copies).unwrap());
    let request = SignalRequest::new().with_pixel_repetition(asked_for);
    let rules = RuleOptions::new().with_repetition_vic35(vic35);
    let mut record = Recorded::default();
    let sink = hdmi_sink();
    let config = asked(
        &sink,
        mode,
        ColorFormat::Rgb444,
        &request,
        &rules,
        &mut record,
    );
    let stated = config.pixel_repetition.expect("always stated");
    let warned = match record.warnings[..] {
        [] => false,
        [Warning::RepetitionNotAllowed { repetition }] => {
            assert_eq!(Some(repetition), asked_for);
            true
        }
        _ => panic!("{:?}", record.warnings),
    };
    let reason = match record.derived[..] {
        [] => None,
        [Derived::PixelRepetition { value, reason }] => {
            assert_eq!(value, stated);
            Some(reason)
        }
        _ => panic!("{:?}", record.derived),
    };
    (stated.get(), warned, reason)
}

#[test]
fn a_configuration_states_the_fewest_the_vic_allows() {
    use RepetitionReason::Lowest;
    let default = Vic35Repetitions::OneTwoOrFour;
    // 480i in both forms: always sent twice, so there is no choice.
    for mode in [vic_to_mode(6).unwrap(), narrowed(6, 2)] {
        assert_eq!(repetition(&mode, None, default), (1, false, None));
    }
    // VICs with a choice: 1440x480p, 2880x480i and 2880x480p.
    for vic in [14, 10, 35] {
        let mode = vic_to_mode(vic).unwrap();
        assert_eq!(
            repetition(&mode, None, default),
            (0, false, Some(Lowest)),
            "VIC {vic}"
        );
    }
    // No VIC, and a VIC with nothing but once.
    for mode in kinds_of_mode() {
        assert_eq!(repetition(&mode, None, default), (0, false, None));
    }
}

/// A mode widened by more copies than its VIC has unstated states that number.
#[test]
fn a_widened_mode_states_what_widening_added() {
    use RepetitionReason::Widened;
    let default = Vic35Repetitions::OneTwoOrFour;
    assert_eq!(
        repetition(&narrowed(14, 2), None, default),
        (1, false, Some(Widened))
    );
    assert_eq!(
        repetition(&narrowed(10, 4), None, default),
        (3, false, Some(Widened))
    );
    // A request takes its place.
    assert_eq!(
        repetition(&narrowed(10, 4), Some(1), default),
        (1, false, Some(RepetitionReason::Requested))
    );
}

/// The number a candidate hands on counts where the mode no longer shows it.
#[test]
fn a_candidates_widened_count_is_stated() {
    let mode = vic_to_mode(10).unwrap();
    let sink = hdmi_sink();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let mut candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    candidate.widened_repetition = PixelRepetition::new(3);
    let mut record = Recorded::default();
    let config = DefaultResolver::<Warning>::new().resolve(
        Inputs::new(&sink, &source, &cable),
        &candidate,
        candidate.declarations,
        &mut record,
    );
    assert_eq!(config.pixel_repetition, PixelRepetition::new(3));
}

/// A count that is the fewest the VIC allows is the rule's, not the widening's.
#[test]
fn a_widened_count_that_is_the_fewest_is_not_the_reason() {
    let mode = vic_to_mode(6).unwrap();
    let sink = hdmi_sink();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let mut candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    candidate.widened_repetition = PixelRepetition::new(1);
    let mut record = Recorded::default();
    let config = DefaultResolver::<Warning>::new().resolve(
        Inputs::new(&sink, &source, &cable),
        &candidate,
        candidate.declarations,
        &mut record,
    );
    assert_eq!(config.pixel_repetition, PixelRepetition::new(1));
    assert!(record.derived.is_empty());
}

#[test]
fn the_default_resolver_prints_its_name() {
    let resolver = DefaultResolver::<Warning>::new();
    assert_eq!(alloc::format!("{resolver:?}"), "DefaultResolver");
}

#[test]
fn a_requested_repetition_is_carried_and_warned_about_where_not_allowed() {
    use RepetitionReason::Requested;
    let four = Vic35Repetitions::OneTwoOrFour;
    let three = Vic35Repetitions::OneTwoOrThree;
    let [ce, _, none] = kinds_of_mode();
    for vic35 in [four, three] {
        // VIC 16 allows 0, as a mode without a VIC does.
        for mode in [&ce, &none] {
            assert_eq!(
                repetition(mode, Some(0), vic35),
                (0, false, Some(Requested))
            );
            assert_eq!(repetition(mode, Some(1), vic35), (1, true, Some(Requested)));
        }
        // VIC 6 is never sent once.
        let twice = vic_to_mode(6).unwrap();
        assert_eq!(
            repetition(&twice, Some(0), vic35),
            (0, true, Some(Requested))
        );
        assert_eq!(
            repetition(&twice, Some(1), vic35),
            (1, false, Some(Requested))
        );
    }
    for vic in 35..=38 {
        let mode = vic_to_mode(vic).unwrap();
        for (copies, vic35, allowed) in [
            (1, four, true),
            (1, three, true),
            (2, four, false),
            (2, three, true),
            (3, four, true),
            (3, three, false),
        ] {
            assert_eq!(
                repetition(&mode, Some(copies), vic35),
                (copies, !allowed, Some(Requested)),
                "VIC {vic} {copies} {vic35:?}"
            );
        }
    }
}

/// The mode of `vic` stating `aspect`.
fn stating(vic: u8, aspect: Option<PictureAspect>) -> VideoMode {
    let mut mode = vic_to_mode(vic).unwrap();
    mode.picture_aspect = aspect;
    mode
}

/// The aspect of the configuration of `driven` that `declared` permit, whether it is warned
/// about, and what is recorded.
fn aspect(
    driven: &VideoMode,
    declared: &[VideoMode],
    request: Option<PictureAspect>,
    choice: AspectChoice,
) -> (Option<PictureAspect>, bool, Option<AspectReason>) {
    let sink = hdmi_sink();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let request = SignalRequest::new().with_picture_aspect(request);
    let rules = RuleOptions::new().with_aspect_choice(choice);
    let one = |entry: &VideoMode, mode: &VideoMode| {
        entry.width == mode.width && entry.height == mode.height
    };
    let permitting = Declarations::matching(SinkModes::listed(declared), None, driven, &one);
    let candidate = CandidateConfig::new(
        driven,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    let inputs = Inputs::new(&sink, &source, &cable)
        .with_request(&request)
        .with_rules(&rules);
    let mut record = Recorded::default();
    let config =
        DefaultResolver::<Warning>::new().resolve(inputs, &candidate, permitting, &mut record);
    let found = config.mode().picture_aspect;
    let warned = match record.warnings[..] {
        [] => false,
        [Warning::AspectNotListed { aspect }] => {
            assert_eq!(Some(aspect), request.picture_aspect);
            true
        }
        _ => panic!("{:?}", record.warnings),
    };
    let reasons: Vec<AspectReason> = record
        .derived
        .iter()
        .filter_map(|step| match *step {
            Derived::PictureAspect { value, reason } => {
                assert_eq!(value, found);
                Some(reason)
            }
            _ => None,
        })
        .collect();
    assert!(reasons.len() <= 1);
    (found, warned, reasons.first().copied())
}

#[test]
fn without_a_request_the_permitting_declarations_decide() {
    use AspectChoice::{LowerVic, Widescreen};
    use PictureAspect::{R4_3, R5_4, R16_9, R16_10, R64_27};
    // 720x480p, VIC 2 at 4:3 and VIC 3 at 16:9. The mode's own aspect is not read.
    let sd = stating(2, Some(R4_3));
    for choice in [Widescreen, LowerVic] {
        // None declared, and one, however often.
        assert_eq!(
            aspect(&sd, &[stating(2, None)], None, choice),
            (None, false, None)
        );
        for one in [R4_3, R16_9, R5_4] {
            let declared = [
                stating(2, Some(one)),
                stating(2, None),
                stating(3, Some(one)),
            ];
            assert_eq!(
                aspect(&sd, &declared, None, choice),
                (Some(one), false, None)
            );
        }
    }
    // Both members of the pair, in either order.
    for declared in [
        [stating(2, Some(R4_3)), stating(3, Some(R16_9))],
        [stating(3, Some(R16_9)), stating(2, Some(R4_3))],
    ] {
        assert_eq!(
            aspect(&sd, &declared, None, Widescreen),
            (Some(R16_9), false, Some(AspectReason::Widescreen))
        );
        assert_eq!(
            aspect(&sd, &declared, None, LowerVic),
            (Some(R4_3), false, Some(AspectReason::LowerVic))
        );
    }
    // 1080p: VIC 16 at 16:9 and VIC 76 at 64:27.
    let hd = stating(16, None);
    let both = [stating(76, Some(R64_27)), stating(16, Some(R16_9))];
    for (choice, reason) in [
        (Widescreen, AspectReason::Widescreen),
        (LowerVic, AspectReason::LowerVic),
    ] {
        assert_eq!(
            aspect(&hd, &both, None, choice),
            (Some(R16_9), false, Some(reason))
        );
    }
    // Several without 16:9: the lowest VIC whose aspect is among them.
    let narrow = [stating(2, Some(R16_10)), stating(2, Some(R4_3))];
    assert_eq!(
        aspect(&sd, &narrow, None, Widescreen),
        (Some(R4_3), false, Some(AspectReason::LowerVic))
    );
    // Several that no VIC of the mode has, and a mode without a VIC.
    let neither = [stating(2, Some(R16_10)), stating(2, Some(R5_4))];
    let own = VideoMode::new(1234, 567, 60u32, false);
    let mut two = [own.clone(), own.clone()];
    two[0].picture_aspect = Some(R5_4);
    two[1].picture_aspect = Some(R16_10);
    for choice in [Widescreen, LowerVic] {
        for (driven, declared) in [(&sd, &neither), (&own, &two)] {
            assert_eq!(
                aspect(driven, declared, None, choice),
                (None, false, Some(AspectReason::NoneOfAVic))
            );
        }
    }
}

/// A declaration that does not permit the configuration says nothing of its aspect.
#[test]
fn a_declaration_outside_the_permitting_set_is_not_read() {
    let listed = [
        stating(2, Some(PictureAspect::R4_3)),
        stating(3, Some(PictureAspect::R16_9)),
    ];
    let driven = stating(2, None);
    let same = |_: &VideoMode, _: &VideoMode| true;
    let all = Declarations::matching(SinkModes::listed(&listed), None, &driven, &same);
    let sink = hdmi_sink();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let candidate = CandidateConfig::new(
        &driven,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    for (mask, aspect) in [(1, PictureAspect::R4_3), (2, PictureAspect::R16_9)] {
        let mut record = Recorded::default();
        let config = DefaultResolver::<Warning>::new().resolve(
            Inputs::new(&sink, &source, &cable),
            &candidate,
            all.restricted(mask),
            &mut record,
        );
        assert_eq!(config.mode().picture_aspect, Some(aspect));
    }
}

#[test]
fn a_requested_aspect_is_carried_and_warned_about_where_no_vic_has_it() {
    use PictureAspect::{R4_3, R16_9, R64_27};
    let requested = Some(AspectReason::Requested);
    let both = |vic, request| {
        aspect(
            &stating(vic, None),
            &[stating(vic, Some(R16_9))],
            Some(request),
            AspectChoice::Widescreen,
        )
    };
    // Either member of the pair, from either of its VICs.
    for vic in [2, 3] {
        assert_eq!(both(vic, R4_3), (Some(R4_3), false, requested));
        assert_eq!(both(vic, R16_9), (Some(R16_9), false, requested));
        assert_eq!(both(vic, R64_27), (Some(R64_27), true, requested));
    }
    // VIC 1 is alone, at 4:3.
    assert_eq!(both(1, R4_3), (Some(R4_3), false, requested));
    assert_eq!(both(1, R16_9), (Some(R16_9), true, requested));
    // A mode without a VIC.
    let own = VideoMode::new(1234, 567, 60u32, false);
    assert_eq!(
        aspect(&own, &[], Some(R64_27), AspectChoice::Widescreen),
        (Some(R64_27), false, requested)
    );
}

use super::*;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{DscSinkFlag, Violation};
use crate::types::Support;
use crate::types::forum::hf_vsdb_facts;
use crate::types::sink::hdmi_sink;
use crate::types::source::DscCapabilities;
use crate::types::source::tmds_only_source;
use crate::types::{
    CableCapabilities, CandidateConfig, Inputs, RuleOptions, SinkCapabilities, SourceCapabilities,
};
use display_types::cea861::{HdmiDscMaxSlices, HdmiForumDsc, HdmiForumFrl, HdmiForumSinkCap};
use display_types::{ColorBitDepth, ColorFormat, VideoMode};
use display_types::{DscConfig, FrlRate, LinkMode};

fn mode() -> VideoMode {
    VideoMode::new(3840, 2160, 60u16, false)
}

fn link(rate: FrlRate, dsc_enabled: bool) -> LinkMode {
    LinkMode::Frl {
        rate,
        dsc: dsc_enabled.then(DscConfig::new),
    }
}

fn config_dsc(mode: &VideoMode, dsc_enabled: bool) -> CandidateConfig<'_> {
    CandidateConfig {
        mode,
        declarations: crate::Declarations::of(mode),
        color_encoding: ColorFormat::Rgb444,
        bit_depth: ColorBitDepth::Depth8,
        link: link(FrlRate::Rate12Gbps4Lanes, dsc_enabled),
        widened_repetition: None,
    }
}

fn dsc_source() -> SourceCapabilities {
    SourceCapabilities {
        dsc: Support::Yes(DscCapabilities {
            dsc_1p2: true,
            max_slices: 4,
            max_bpp_x16: 128,
        }),
        ..tmds_only_source()
    }
}

fn dsc_sink() -> SinkCapabilities<'static> {
    let dsc = HdmiForumDsc::new(
        true,  // dsc_1p2
        false, // native_420
        false, // qms_tfr_max
        false, // qms_tfr_min
        false, // all_bpc
        false, // bpc16
        false, // bpc12
        false, // bpc10
        HdmiForumFrl::Rate12Gbps4Lanes,
        HdmiDscMaxSlices::Slices4,
        0, // max_chunk_bytes
    );
    let hdmi_forum = HdmiForumSinkCap::new(
        1,     // version
        0,     // max_tmds_rate_mhz
        false, // scdc_present
        false, // rr_capable
        false, // cable_status
        false, // ccbpci
        false, // lte_340mcsc_scramble
        false, // independent_view_3d
        false, // dual_view_3d
        false, // osd_disparity_3d
        HdmiForumFrl::Rate12Gbps4Lanes,
        false, // uhd_vic
        false, // dc_48bit_420
        false, // dc_36bit_420
        false, // dc_30bit_420
        false, // fapa_end_extended
        false, // qms
        false, // m_delta
        false, // fva
        false, // allm
        false, // fapa_start_location
        false, // neg_mvrr
        None,  // vrr_min_hz
        None,  // vrr_max_hz
        Some(dsc),
    );
    SinkCapabilities {
        forum: hf_vsdb_facts(hdmi_forum),
        ..hdmi_sink()
    }
}

fn check(
    sink: &SinkCapabilities<'_>,
    source: &SourceCapabilities,
    dsc_enabled: bool,
) -> Option<Violation> {
    let m = mode();
    ConstraintRule::<Violation>::check(
        &DscCheck,
        Inputs::new(sink, source, &CableCapabilities::default()),
        &config_dsc(&m, dsc_enabled),
    )
}

#[test]
fn dsc_disabled_always_passes() {
    // DSC disabled: passes even with no DSC support anywhere.
    assert!(check(&hdmi_sink(), &tmds_only_source(), false).is_none());
}

#[test]
fn dsc_enabled_both_supported_passes() {
    assert!(check(&dsc_sink(), &dsc_source(), true).is_none());
}

/// A candidate on TMDS has no compression, and is none of this rule's concern.
#[test]
fn a_tmds_candidate_passes_without_any_dsc_support() {
    let m = mode();
    let config = CandidateConfig {
        link: LinkMode::Tmds,
        ..config_dsc(&m, false)
    };
    let violation: Option<Violation> = DscCheck.check(
        Inputs::new(
            &hdmi_sink(),
            &tmds_only_source(),
            &CableCapabilities::default(),
        ),
        &config,
    );
    assert!(violation.is_none());
}

#[test]
fn dsc_accepted_on_every_frl_rate() {
    let m = mode();
    for frl_rate in [
        FrlRate::Rate3Gbps3Lanes,
        FrlRate::Rate6Gbps3Lanes,
        FrlRate::Rate6Gbps4Lanes,
        FrlRate::Rate8Gbps4Lanes,
        FrlRate::Rate10Gbps4Lanes,
        FrlRate::Rate12Gbps4Lanes,
    ] {
        let config = CandidateConfig {
            link: link(frl_rate, true),
            ..config_dsc(&m, true)
        };
        let violation: Option<Violation> = DscCheck.check(
            Inputs::new(&dsc_sink(), &dsc_source(), &CableCapabilities::default()),
            &config,
        );
        assert!(violation.is_none(), "{frl_rate:?}");
    }
}

#[test]
fn dsc_enabled_source_missing_rejected() {
    assert!(matches!(
        check(&dsc_sink(), &tmds_only_source(), true),
        Some(Violation::DscUnsupported)
    ));
}

#[test]
fn dsc_enabled_sink_missing_rejected() {
    assert!(matches!(
        check(&hdmi_sink(), &dsc_source(), true),
        Some(Violation::DscUnsupported)
    ));
}

#[test]
fn dsc_enabled_both_missing_rejected() {
    assert!(matches!(
        check(&hdmi_sink(), &tmds_only_source(), true),
        Some(Violation::DscUnsupported)
    ));
}

/// Unknown DSC refuses nothing; DSC the source says it lacks, or has without DSC 1.2, does.
#[test]
fn only_a_known_lack_of_dsc_rejects() {
    let source = |dsc| SourceCapabilities::unknown().with_dsc(dsc);
    assert!(check(&dsc_sink(), &source(Support::Unknown), true).is_none());
    for dsc in [
        Support::No,
        Support::Yes(DscCapabilities::new(false, 4, 128)),
    ] {
        assert!(matches!(
            check(&dsc_sink(), &source(dsc), true),
            Some(Violation::DscUnsupported)
        ));
    }
    // The sink's own declaration is still needed.
    assert!(matches!(
        check(&hdmi_sink(), &source(Support::Unknown), true),
        Some(Violation::DscUnsupported)
    ));
}

/// A sink that declares DSC 1.2 with the given flags.
fn flag_sink(native_420: bool, bpc10: bool, bpc12: bool, bpc16: bool) -> SinkCapabilities<'static> {
    let mut sink = dsc_sink();
    let dsc = sink.forum.as_mut().unwrap().dsc.as_mut().unwrap();
    dsc.native_420 = native_420;
    dsc.bpc10 = bpc10;
    dsc.bpc12 = bpc12;
    dsc.bpc16 = bpc16;
    sink
}

fn check_format(
    sink: &SinkCapabilities<'_>,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    flags: DscSinkFlags,
    compressed: bool,
) -> Option<Violation> {
    let m = mode();
    let rules = RuleOptions::new().with_dsc_sink_flags(flags);
    let config = CandidateConfig {
        color_encoding: encoding,
        bit_depth: depth,
        ..config_dsc(&m, compressed)
    };
    let (source, cable) = (dsc_source(), CableCapabilities::default());
    ConstraintRule::<Violation>::check(
        &DscCheck,
        Inputs::new(sink, &source, &cable).with_rules(&rules),
        &config,
    )
}

fn missing(violation: Option<Violation>) -> Option<DscSinkFlag> {
    match violation {
        None => None,
        Some(Violation::DscFlagMissing { flag }) => Some(flag),
        other => panic!("{other:?}"),
    }
}

/// Each depth needs its own flag and no other; 4:2:0 its flag beside it.
#[test]
fn each_flag_missing_alone() {
    use ColorBitDepth::{Depth8, Depth10, Depth12, Depth16};
    use DscSinkFlag::{Bpc10, Bpc12, Bpc16, Native420};

    let all = flag_sink(true, true, true, true);
    let no_420 = flag_sink(false, true, true, true);
    let no_10 = flag_sink(true, false, true, true);
    let no_12 = flag_sink(true, true, false, true);
    let no_16 = flag_sink(true, true, true, false);
    // (sink, depth, what a format not 4:2:0 lacks, what a 4:2:0 one lacks)
    let cases = [
        (&all, Depth8, None, None),
        (&all, Depth10, None, None),
        (&all, Depth12, None, None),
        (&all, Depth16, None, None),
        (&no_420, Depth8, None, Some(Native420)),
        (&no_420, Depth10, None, Some(Native420)),
        (&no_420, Depth12, None, Some(Native420)),
        (&no_420, Depth16, None, Some(Native420)),
        (&no_10, Depth8, None, None),
        (&no_10, Depth10, Some(Bpc10), Some(Bpc10)),
        (&no_10, Depth12, None, None),
        (&no_10, Depth16, None, None),
        (&no_12, Depth8, None, None),
        (&no_12, Depth10, None, None),
        (&no_12, Depth12, Some(Bpc12), Some(Bpc12)),
        (&no_12, Depth16, None, None),
        (&no_16, Depth8, None, None),
        (&no_16, Depth10, None, None),
        (&no_16, Depth12, None, None),
        (&no_16, Depth16, Some(Bpc16), Some(Bpc16)),
    ];
    for (sink, depth, other, ycbcr420) in cases {
        for (encoding, expected) in [
            (ColorFormat::Rgb444, other),
            (ColorFormat::YCbCr444, other),
            (ColorFormat::YCbCr422, other),
            (ColorFormat::YCbCr420, ycbcr420),
        ] {
            let found = check_format(sink, encoding, depth, DscSinkFlags::Required, true);
            assert_eq!(missing(found), expected, "{encoding:?} {depth:?}");
            let ignored = check_format(sink, encoding, depth, DscSinkFlags::Ignored, true);
            assert!(ignored.is_none(), "{encoding:?} {depth:?}");
            let uncompressed = check_format(sink, encoding, depth, DscSinkFlags::Required, false);
            assert!(uncompressed.is_none(), "{encoding:?} {depth:?}");
        }
    }
}

/// 4:2:0 is reported before the depth, and a lack of DSC 1.2 before either, under both
/// settings.
#[test]
fn which_lack_is_reported() {
    let none = flag_sink(false, false, false, false);
    let found = check_format(
        &none,
        ColorFormat::YCbCr420,
        ColorBitDepth::Depth10,
        DscSinkFlags::Required,
        true,
    );
    assert_eq!(missing(found), Some(DscSinkFlag::Native420));

    let mut no_dsc = none;
    no_dsc.forum.as_mut().unwrap().dsc.as_mut().unwrap().dsc_1p2 = false;
    for flags in [DscSinkFlags::Required, DscSinkFlags::Ignored] {
        for sink in [&no_dsc, &hdmi_sink()] {
            let found = check_format(
                sink,
                ColorFormat::YCbCr420,
                ColorBitDepth::Depth10,
                flags,
                true,
            );
            assert!(
                matches!(found, Some(Violation::DscUnsupported)),
                "{found:?}"
            );
        }
    }
}

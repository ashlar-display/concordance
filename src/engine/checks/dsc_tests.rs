use super::*;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::Support;
use crate::types::source::DscCapabilities;
use crate::types::source::tmds_only_source;
use crate::types::{
    CableCapabilities, CandidateConfig, Inputs, SinkCapabilities, SourceCapabilities,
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
        hdmi_forum: Some(hdmi_forum),
        ..Default::default()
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
    assert!(check(&SinkCapabilities::default(), &tmds_only_source(), false).is_none());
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
            &SinkCapabilities::default(),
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
        check(&SinkCapabilities::default(), &dsc_source(), true),
        Some(Violation::DscUnsupported)
    ));
}

#[test]
fn dsc_enabled_both_missing_rejected() {
    assert!(matches!(
        check(&SinkCapabilities::default(), &tmds_only_source(), true),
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
        check(
            &SinkCapabilities::default(),
            &source(Support::Unknown),
            true
        ),
        Some(Violation::DscUnsupported)
    ));
}

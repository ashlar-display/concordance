use super::*;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::Violation;
use crate::types::{CableCapabilities, CandidateConfig, SourceCapabilities};
use display_types::cea861::{HdmiForumFrl, HdmiForumSinkCap, HdmiVsdb, HdmiVsdbFlags};
use display_types::{ColorBitDepth, ColorFormat, VideoMode};

fn mode(refresh_rate: u16) -> VideoMode {
    VideoMode::new(1920, 1080, refresh_rate, false)
}

fn config(mode: &VideoMode) -> CandidateConfig<'_> {
    CandidateConfig {
        mode,
        declarations: crate::Declarations::of(mode),
        color_encoding: ColorFormat::Rgb444,
        bit_depth: ColorBitDepth::Depth8,
        frl_rate: HdmiForumFrl::NotSupported,
        dsc_enabled: false,
    }
}

fn tmds_check(
    sink: &SinkCapabilities,
    source: &SourceCapabilities,
    cable: &CableCapabilities,
    mode: &VideoMode,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    frl_rate: HdmiForumFrl,
) -> Option<Violation> {
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck::new(),
        sink,
        source,
        cable,
        &CandidateConfig {
            mode,
            declarations: crate::Declarations::of(mode),
            color_encoding: encoding,
            bit_depth: depth,
            frl_rate,
            dsc_enabled: false,
        },
    )
}

fn pixel_clock_check(sink: &SinkCapabilities, mode: &VideoMode) -> Option<Violation> {
    ConstraintRule::<Violation>::check(
        &PixelClockCheck,
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        &config(mode),
    )
}

fn sink_with_tmds_limit(max_mhz: u16) -> SinkCapabilities {
    SinkCapabilities {
        hdmi_vsdb: Some(HdmiVsdb::new(
            0,
            HdmiVsdbFlags::empty(),
            Some(max_mhz),
            None,
            None,
            None,
            None,
        )),
        ..Default::default()
    }
}

fn source_with_tmds_limit(max_khz: u32) -> SourceCapabilities {
    SourceCapabilities {
        max_tmds_clock: max_khz,
        ..Default::default()
    }
}

/// Sink with an HF-SCDB carrying `max_tmds_rate_mhz` but no VSDB.
/// Pass `0` for a Forum block that states no rate.
fn sink_with_hf_tmds_limit(max_tmds_rate_mhz: u16) -> SinkCapabilities {
    SinkCapabilities {
        hdmi_forum: Some(HdmiForumSinkCap::new(
            1,
            max_tmds_rate_mhz,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            HdmiForumFrl::Rate12Gbps4Lanes,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            None,
            None,
            None,
        )),
        ..Default::default()
    }
}

fn check(sink: &SinkCapabilities, mode: &VideoMode) -> Option<Violation> {
    ConstraintRule::<Violation>::check(
        &RefreshRateCheck::new(),
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        &config(mode),
    )
}

#[test]
fn within_range_passes() {
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(144),
        ..Default::default()
    };
    assert!(check(&sink, &mode(60)).is_none());
}

#[test]
fn above_max_rejected() {
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(60),
        ..Default::default()
    };
    assert!(matches!(
        check(&sink, &mode(144)),
        Some(Violation::RefreshRateOutOfRange {
            min_hz: 24,
            max_hz: 60,
            ..
        })
    ));
}

#[test]
fn below_min_rejected() {
    let sink = SinkCapabilities {
        min_v_rate: Some(48),
        max_v_rate: Some(144),
        ..Default::default()
    };
    assert!(matches!(
        check(&sink, &mode(24)),
        Some(Violation::RefreshRateOutOfRange {
            min_hz: 48,
            max_hz: 144,
            ..
        })
    ));
}

#[test]
fn no_bounds_skips_check() {
    assert!(check(&SinkCapabilities::default(), &mode(240)).is_none());
}

#[test]
fn ignore_refresh_rate_range_quirk_bypasses_check() {
    use crate::types::source::QuirkFlags;
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(60),
        ..Default::default()
    };
    let source = SourceCapabilities {
        quirks: QuirkFlags::IGNORE_REFRESH_RATE_RANGE,
        ..Default::default()
    };
    // 144 Hz would normally be rejected (above declared max of 60 Hz).
    let result = ConstraintRule::<Violation>::check(
        &RefreshRateCheck::new(),
        &sink,
        &source,
        &CableCapabilities::default(),
        &config(&mode(144)),
    );
    assert!(
        result.is_none(),
        "IGNORE_REFRESH_RATE_RANGE must suppress the range check"
    );
}

#[test]
fn at_boundary_passes() {
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(144),
        ..Default::default()
    };
    assert!(check(&sink, &mode(24)).is_none());
    assert!(check(&sink, &mode(144)).is_none());
}

// --- PixelClockCheck tests ---
// CVT-RB estimate for 1920×1080@60: ≈ 135_782 kHz ≈ 135 MHz.

#[test]
fn no_pixel_clock_limit_skips_check() {
    // SinkCapabilities::default() has max_pixel_clock_mhz = None — check is skipped.
    assert!(pixel_clock_check(&SinkCapabilities::default(), &mode(60)).is_none());
}

#[test]
fn within_pixel_clock_limit_passes() {
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(165),
        ..Default::default()
    };
    assert!(pixel_clock_check(&sink, &mode(60)).is_none());
}

#[test]
fn exceeds_pixel_clock_limit_rejected() {
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(100),
        ..Default::default()
    };
    assert!(matches!(
        pixel_clock_check(&sink, &mode(60)),
        Some(Violation::PixelClockExceeded { limit_mhz: 100, .. })
    ));
}

#[test]
fn pixel_clock_check_applies_to_frl_candidate() {
    // Unlike TmdsClockCheck, the pixel clock ceiling applies regardless of link type.
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(100),
        ..Default::default()
    };
    let m = mode(60);
    let result = ConstraintRule::<Violation>::check(
        &PixelClockCheck,
        &sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        &CandidateConfig {
            mode: &m,
            declarations: crate::Declarations::of(&m),
            color_encoding: ColorFormat::Rgb444,
            bit_depth: ColorBitDepth::Depth8,
            frl_rate: HdmiForumFrl::Rate12Gbps4Lanes,
            dsc_enabled: false,
        },
    );
    assert!(matches!(
        result,
        Some(Violation::PixelClockExceeded { limit_mhz: 100, .. })
    ));
}

// --- TmdsClockCheck tests ---
// CVT-RB estimate for 1920×1080@60: (1920+160)×(1080+8)×60/1000 = 135_782 kHz ≈ 136 MHz.
// At 8bpc RGB, TMDS clock == pixel clock (depth_numer=4, denom=4).
// At 10bpc RGB, TMDS clock = pixel_clock × 5/4 ≈ 169_727 kHz ≈ 170 MHz.
// At YCbCr420 8bpc, TMDS clock = pixel_clock / 2 ≈ 67_891 kHz ≈ 68 MHz.

#[test]
fn frl_candidate_skips_tmds_check() {
    // Any FRL rate bypasses the TMDS check regardless of limits.
    let sink = sink_with_tmds_limit(10); // absurdly low — would fail if checked
    let m = mode(60);
    assert!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::Rate3Gbps3Lanes,
        )
        .is_none()
    );
}

#[test]
fn no_limits_passes() {
    // Default sink (no VSDB), default source (max_tmds_clock=0), unconstrained cable.
    let m = mode(60);
    assert!(
        tmds_check(
            &SinkCapabilities::default(),
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
}

#[test]
fn within_sink_limit_passes() {
    // 165 MHz sink limit; 1080p60 8bpc ≈ 136 MHz — passes.
    let sink = sink_with_tmds_limit(165);
    let m = mode(60);
    assert!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
}

#[test]
fn exceeds_sink_limit_rejected() {
    // 100 MHz sink limit; 1080p60 8bpc ≈ 136 MHz — fails.
    let sink = sink_with_tmds_limit(100);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded { limit_mhz: 100, .. })
    ));
}

#[test]
fn exceeds_source_limit_rejected() {
    // Source limited to 100_000 kHz; 1080p60 8bpc ≈ 135_782 kHz — fails.
    let source = source_with_tmds_limit(100_000);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &SinkCapabilities::default(),
            &source,
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded { limit_mhz: 100, .. })
    ));
}

#[test]
fn deep_color_10bpc_increases_clock() {
    // At 165 MHz, 8bpc passes (≈136 MHz) but 10bpc fails (≈170 MHz).
    let sink = sink_with_tmds_limit(165);
    let m = mode(60);
    assert!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
    assert!(matches!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth10,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded { limit_mhz: 165, .. })
    ));
}

// --- TmdsClockCheck: HF-SCDB limit tests ---

#[test]
fn hf_scdb_zero_rate_applies_340mhz_ceiling() {
    // max_tmds_rate_mhz == 0 means ≤ 340 MHz. 1080p60 8bpc ≈ 136 MHz — passes.
    let sink = sink_with_hf_tmds_limit(0);
    let m = mode(60);
    assert!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
}

#[test]
fn hf_scdb_nonzero_rate_is_ceiling() {
    // Explicit HF-SCDB limit of 100 MHz; 1080p60 8bpc ≈ 136 MHz — rejected.
    let sink = sink_with_hf_tmds_limit(100);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded { limit_mhz: 100, .. })
    ));
}

// --- TmdsClockCheck: VSDB and HDMI Forum block together ---

/// Both blocks, the Forum one declaring SCDC.
fn sink_with_both_tmds_limits(vsdb_mhz: u16, forum_mhz: u16) -> SinkCapabilities {
    let mut sink = sink_without_scdc(vsdb_mhz, forum_mhz);
    if let Some(forum) = sink.hdmi_forum.as_mut() {
        forum.scdc_present = true;
    }
    sink
}

fn sink_without_scdc(vsdb_mhz: u16, forum_mhz: u16) -> SinkCapabilities {
    SinkCapabilities {
        hdmi_vsdb: sink_with_tmds_limit(vsdb_mhz).hdmi_vsdb,
        ..sink_with_hf_tmds_limit(forum_mhz)
    }
}

/// The sink's verdict on an 8-bit RGB TMDS candidate, with no source or cable limit.
fn sink_verdict(sink: &SinkCapabilities, mode: &VideoMode) -> Option<Violation> {
    tmds_check(
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
    )
}

fn uhd60() -> VideoMode {
    VideoMode::new(3840, 2160, 60u32, false).with_pixel_clock(594_000)
}

#[test]
fn forum_rate_above_vsdb_raises_the_limit() {
    // An ordinary HDMI 2.0 television: the VSDB stops at 300, the Forum block says 600.
    assert!(sink_verdict(&sink_with_both_tmds_limits(300, 600), &uhd60()).is_none());
}

#[test]
fn forum_rate_below_vsdb_is_the_limit() {
    assert!(matches!(
        sink_verdict(&sink_with_both_tmds_limits(600, 350), &uhd60()),
        Some(Violation::TmdsClockExceeded { limit_mhz: 350, .. })
    ));
}

#[test]
fn forum_rate_of_340mhz_or_less_below_vsdb_is_the_limit() {
    assert!(matches!(
        sink_verdict(&sink_with_both_tmds_limits(600, 300), &uhd60()),
        Some(Violation::TmdsClockExceeded { limit_mhz: 300, .. })
    ));
}

#[test]
fn forum_rate_of_340mhz_or_less_raises_the_vsdb_limit() {
    let uhd30 = VideoMode::new(3840, 2160, 30u32, false).with_pixel_clock(297_000);
    assert!(sink_verdict(&sink_with_both_tmds_limits(165, 300), &uhd30).is_none());
}

#[test]
fn zero_forum_rate_leaves_the_vsdb_value() {
    assert!(sink_verdict(&sink_with_both_tmds_limits(600, 0), &uhd60()).is_none());
    assert!(matches!(
        sink_verdict(&sink_with_both_tmds_limits(165, 0), &uhd60()),
        Some(Violation::TmdsClockExceeded { limit_mhz: 165, .. })
    ));
}

#[test]
fn forum_rate_counts_without_scdc_by_default() {
    assert!(sink_verdict(&sink_without_scdc(300, 600), &uhd60()).is_none());
    assert!(matches!(
        sink_verdict(&sink_without_scdc(165, 300), &uhd60()),
        Some(Violation::TmdsClockExceeded { limit_mhz: 300, .. })
    ));
}

/// The verdict on 4K60 RGB of a check that requires SCDC above 340 MHz.
fn scdc_verdict(sink: &SinkCapabilities) -> Option<Violation> {
    let mode = uhd60();
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck::new().with_scdc(ScdcRequirement::Above340Mhz),
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        &config(&mode),
    )
}

#[test]
fn required_scdc_holds_a_sink_that_cannot_be_scrambled_to_340mhz() {
    for sink in [
        sink_without_scdc(600, 600),
        sink_without_scdc(300, 600),
        // SCDC, but no rate above 340 MHz in the Forum block.
        sink_with_both_tmds_limits(600, 0),
        sink_with_tmds_limit(600),
        SinkCapabilities::default(),
    ] {
        assert!(matches!(
            scdc_verdict(&sink),
            Some(Violation::TmdsClockExceeded { limit_mhz: 340, .. })
        ));
    }
}

#[test]
fn required_scdc_counts_any_forum_rate_as_scramblable() {
    // As nouveau over Linux's parser: SCDC and a rate of 300 give scrambling support, and
    // the parser keeps the VSDB's 600.
    let check = TmdsClockCheck::new()
        .with_scdc(ScdcRequirement::Above340Mhz)
        .with_rate_choice(TmdsRateChoice::ForumAbove340Mhz);
    assert_eq!(
        sink_limit_mhz(check, &sink_with_both_tmds_limits(600, 300)),
        Some(600)
    );
}

#[test]
fn required_scdc_leaves_other_limits() {
    assert!(scdc_verdict(&sink_with_both_tmds_limits(300, 600)).is_none());
    assert!(matches!(
        scdc_verdict(&sink_without_scdc(165, 0)),
        Some(Violation::TmdsClockExceeded { limit_mhz: 165, .. })
    ));
}

/// The limit a check holds a sink to, in MHz, read from its refusal of a 2 GHz mode.
fn sink_limit_mhz(check: TmdsClockCheck, sink: &SinkCapabilities) -> Option<u32> {
    let mode = VideoMode::new(3840, 2160, 60u32, false).with_pixel_clock(2_000_000);
    ConstraintRule::<Violation>::check(
        &check,
        sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        &config(&mode),
    )
    .map(|violation| match violation {
        Violation::TmdsClockExceeded { limit_mhz, .. } => limit_mhz,
        other => panic!("unexpected violation: {other}"),
    })
}

#[test]
fn a_sink_that_states_no_rate_is_held_as_set() {
    let limit = |mhz, sink: &SinkCapabilities| {
        sink_limit_mhz(TmdsClockCheck::new().with_unstated_hdmi_tmds_mhz(mhz), sink)
    };
    for sink in [sink_with_tmds_limit(0), sink_with_hf_tmds_limit(0)] {
        assert_eq!(limit(Some(300), &sink), Some(300));
        assert_eq!(limit(None, &sink), None);
        assert_eq!(limit(Some(0), &sink), None);
    }
    // A stated rate is not touched, and a sink with neither block is not an HDMI sink.
    assert_eq!(limit(Some(300), &sink_with_tmds_limit(600)), Some(600));
    assert_eq!(limit(Some(300), &SinkCapabilities::default()), None);
}

#[test]
fn each_rate_choice_reads_the_two_blocks_as_its_driver() {
    use TmdsRateChoice::{ForumAbove340Mhz, ForumIncludingZero, ForumWhereStated, Nvidia};
    let choices = [
        ForumWhereStated,
        ForumAbove340Mhz,
        Nvidia,
        ForumIncludingZero,
    ];
    // The limit in MHz under each choice, in that order.
    for (sink, limits) in [
        (sink_with_both_tmds_limits(300, 600), [600, 600, 600, 600]),
        (sink_with_both_tmds_limits(600, 350), [350, 350, 600, 350]),
        (sink_with_both_tmds_limits(600, 340), [340, 600, 600, 340]),
        (sink_with_both_tmds_limits(165, 300), [300, 165, 340, 300]),
        (sink_with_both_tmds_limits(600, 300), [300, 600, 600, 300]),
        (sink_with_both_tmds_limits(600, 0), [600, 600, 600, 340]),
        (sink_with_tmds_limit(600), [600, 600, 340, 600]),
        (sink_with_tmds_limit(165), [165, 165, 340, 165]),
        (sink_with_hf_tmds_limit(300), [300, 340, 340, 300]),
    ] {
        for (choice, limit) in choices.into_iter().zip(limits) {
            let check = TmdsClockCheck::new().with_rate_choice(choice);
            assert_eq!(
                sink_limit_mhz(check, &sink),
                Some(limit),
                "{choice:?}: {sink:?}"
            );
        }
    }
    for choice in choices {
        let check = TmdsClockCheck::new().with_rate_choice(choice);
        assert_eq!(sink_limit_mhz(check, &SinkCapabilities::default()), None);
    }
}

#[test]
fn default_is_new() {
    assert_eq!(TmdsClockCheck::default(), TmdsClockCheck::new());
}

#[test]
fn zero_vsdb_limit_is_not_a_limit_of_zero() {
    assert!(sink_verdict(&sink_with_tmds_limit(0), &mode(60)).is_none());
}

#[test]
fn zero_vsdb_limit_leaves_the_forum_rate() {
    assert!(matches!(
        sink_verdict(&sink_with_both_tmds_limits(0, 100), &mode(60)),
        Some(Violation::TmdsClockExceeded { limit_mhz: 100, .. })
    ));
}

#[test]
fn hdmi_sink_with_no_tmds_value_is_held_to_340mhz() {
    let mut sink = sink_with_tmds_limit(0);
    if let Some(vsdb) = sink.hdmi_vsdb.as_mut() {
        vsdb.max_tmds_clock_mhz = None;
    }
    assert!(matches!(
        sink_verdict(&sink, &uhd60()),
        Some(Violation::TmdsClockExceeded { limit_mhz: 340, .. })
    ));
    let uhd30 = VideoMode::new(3840, 2160, 30u32, false).with_pixel_clock(297_000);
    assert!(sink_verdict(&sink, &uhd30).is_none());
}

#[test]
fn sink_with_neither_hdmi_block_has_no_tmds_limit() {
    assert!(sink_verdict(&SinkCapabilities::default(), &uhd60()).is_none());
}

#[test]
fn zero_rates_alone_are_held_to_340mhz() {
    for sink in [
        sink_with_tmds_limit(0),
        sink_with_hf_tmds_limit(0),
        sink_with_both_tmds_limits(0, 0),
    ] {
        assert!(matches!(
            sink_verdict(&sink, &uhd60()),
            Some(Violation::TmdsClockExceeded { limit_mhz: 340, .. })
        ));
    }
}

#[test]
fn twelve_bits_cost_half_as_much_again() {
    // 297 MHz at 12 bits per component is a TMDS rate of 445.5 MHz.
    let uhd30 = VideoMode::new(3840, 2160, 30u32, false).with_pixel_clock(297_000);
    let verdict = |max_mhz| {
        tmds_check(
            &sink_with_tmds_limit(max_mhz),
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &uhd30,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth12,
            HdmiForumFrl::NotSupported,
        )
    };
    assert!(verdict(445).is_some());
    assert!(verdict(446).is_none());
}

// --- TmdsClockCheck: LimitSource field tests ---

#[test]
fn tmds_limit_source_is_sink_when_sink_is_binding() {
    use crate::output::warning::LimitSource;
    // Sink limited to 100 MHz; source unconstrained; cable unconstrained.
    let sink = sink_with_tmds_limit(100);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_source: LimitSource::Sink,
            ..
        })
    ));
}

#[test]
fn tmds_limit_source_is_source_when_source_is_binding() {
    use crate::output::warning::LimitSource;
    // Source limited to 100_000 kHz; sink unconstrained; cable unconstrained.
    let source = source_with_tmds_limit(100_000);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &SinkCapabilities::default(),
            &source,
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_source: LimitSource::Source,
            ..
        })
    ));
}

#[test]
fn tmds_limit_source_is_cable_when_cable_is_binding() {
    use crate::output::warning::LimitSource;
    // Cable limited to 100_000 kHz; sink and source both unconstrained.
    let cable = CableCapabilities {
        max_tmds_clock: 100_000,
        ..CableCapabilities::unconstrained()
    };
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &SinkCapabilities::default(),
            &SourceCapabilities::default(),
            &cable,
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_source: LimitSource::Cable,
            ..
        })
    ));
}

#[test]
fn ycbcr420_halves_clock_stays_within_limit() {
    // 80 MHz limit; YCbCr420 8bpc ≈ 68 MHz — passes.
    // Same mode with RGB 8bpc ≈ 136 MHz would fail.
    let sink = sink_with_tmds_limit(80);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded { .. })
    ));
    assert!(
        tmds_check(
            &sink,
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::YCbCr420,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
}

#[test]
fn extreme_pixel_clock_deep_color_does_not_overflow() {
    // A sink-supplied clock near u32::MAX at 16 bpc (× 2) overflowed the u32
    // multiply: panic with overflow checks, wrap-around (false accept) without.
    let m = mode(60).with_pixel_clock(u32::MAX);
    let v = tmds_check(
        &SinkCapabilities::default(),
        &source_with_tmds_limit(600_000),
        &CableCapabilities::default(),
        &m,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth16,
        HdmiForumFrl::NotSupported,
    );
    assert!(matches!(
        v,
        Some(Violation::TmdsClockExceeded {
            required_mhz: 8_589_934,
            limit_mhz: 600,
            ..
        })
    ));
}

#[test]
fn extreme_pixel_clock_without_limits_does_not_overflow() {
    let m = mode(60).with_pixel_clock(u32::MAX);
    assert!(
        tmds_check(
            &SinkCapabilities::default(),
            &SourceCapabilities::default(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth16,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
}

#[test]
fn zero_cable_tmds_limit_is_no_limit() {
    use crate::output::warning::LimitSource;
    // A cable with `max_tmds_clock: 0` sets no TMDS ceiling, as 0 does for the source:
    // the source's 100 MHz limit binds, and without it the mode passes.
    let cable = CableCapabilities {
        max_tmds_clock: 0,
        ..CableCapabilities::unconstrained()
    };
    let m = mode(60);
    let check = |source: &SourceCapabilities| {
        tmds_check(
            &SinkCapabilities::default(),
            source,
            &cable,
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
    };
    assert!(matches!(
        check(&source_with_tmds_limit(100_000)),
        Some(Violation::TmdsClockExceeded {
            limit_mhz: 100,
            limit_source: LimitSource::Source,
            ..
        })
    ));
    assert!(check(&SourceCapabilities::default()).is_none());
}

fn passes(comparison: RangeRateComparison, rate: display_types::RefreshRate) -> bool {
    let sink = SinkCapabilities {
        min_v_rate: Some(60),
        max_v_rate: Some(144),
        ..Default::default()
    };
    let mode = VideoMode::new(1920, 1080, rate, false);
    ConstraintRule::<Violation>::check(
        &RefreshRateCheck::new().with_comparison(comparison),
        &sink,
        &SourceCapabilities::default(),
        &CableCapabilities::default(),
        &config(&mode),
    )
    .is_none()
}

#[test]
fn the_default_comparison_rounds_to_the_nearest_hertz() {
    assert_eq!(
        RefreshRateCheck::new().comparison,
        RangeRateComparison::RoundedHz
    );
    assert_eq!(RefreshRateCheck::default(), RefreshRateCheck::new());
}

#[test]
fn an_exact_rate_just_above_the_limit_passes_every_comparison() {
    // The AUO panel's top DTD mode, 144.028 Hz, with limits of 60–144 Hz.
    let rate = display_types::RefreshRate::fractional(36007, 250);
    assert!(passes(RangeRateComparison::RoundedHz, rate));
    assert!(passes(RangeRateComparison::OnePercent, rate));
    assert!(passes(RangeRateComparison::TruncatedHz, rate));
}

#[test]
fn a_rate_that_rounds_above_the_limit_passes_only_the_lenient_comparisons() {
    // 144.6 Hz: 145 rounded, within 1 % of 144 (up to 145.44), 144 truncated.
    let rate = display_types::RefreshRate::fractional(723, 5);
    assert!(!passes(RangeRateComparison::RoundedHz, rate));
    assert!(passes(RangeRateComparison::OnePercent, rate));
    assert!(passes(RangeRateComparison::TruncatedHz, rate));
}

#[test]
fn a_rate_that_rounds_to_the_lower_limit_fails_only_when_truncated() {
    // 59.6 Hz: 60 rounded, within 1 % of 60 (from 59.4), 59 truncated.
    let rate = display_types::RefreshRate::fractional(298, 5);
    assert!(passes(RangeRateComparison::RoundedHz, rate));
    assert!(passes(RangeRateComparison::OnePercent, rate));
    assert!(!passes(RangeRateComparison::TruncatedHz, rate));
}

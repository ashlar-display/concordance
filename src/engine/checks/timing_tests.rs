use super::*;
use crate::engine::rule::ConstraintRule;
use crate::enumerator::SameTiming;
use crate::output::warning::{Violation, Warning};
use crate::types::forum::hf_vsdb_facts;
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, CandidateConfig, Inputs, RuleOptions, SourceCapabilities};
use crate::types::{ForumFacts, Limit};
use display_types::ModeMatchExt;
use display_types::cea861::{HdmiForumFrl, HdmiForumSinkCap};
use display_types::{ColorBitDepth, ColorFormat, VideoMode};

fn mode(refresh_rate: u16) -> VideoMode {
    VideoMode::new(1920, 1080, refresh_rate, false)
}

/// `mode` as a sink that lists nothing has it.
fn unlisted(mode: &VideoMode) -> crate::Declarations<'_> {
    crate::Declarations::matching(
        crate::SinkModes::listed(&[]),
        None,
        mode,
        &|_: &VideoMode, _: &VideoMode| false,
    )
}

/// A candidate of a mode the sink does not list, which the range limits bound.
fn config(mode: &VideoMode) -> CandidateConfig<'_> {
    CandidateConfig {
        mode,
        declarations: unlisted(mode),
        color_encoding: ColorFormat::Rgb444,
        bit_depth: ColorBitDepth::Depth8,
        link: display_types::LinkMode::Tmds,
        widened_repetition: None,
    }
}

/// The uncompressed link at `frl_rate`, TMDS for [`HdmiForumFrl::NotSupported`].
fn link(frl_rate: HdmiForumFrl) -> LinkMode {
    display_types::FrlRate::try_from(frl_rate)
        .map_or(LinkMode::Tmds, |rate| LinkMode::Frl { rate, dsc: None })
}

fn tmds_check(
    sink: &SinkCapabilities<'_>,
    source: &SourceCapabilities,
    cable: &CableCapabilities,
    mode: &VideoMode,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    frl_rate: HdmiForumFrl,
) -> Option<Violation> {
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(sink, source, cable),
        &CandidateConfig {
            mode,
            declarations: crate::Declarations::of(mode),
            color_encoding: encoding,
            bit_depth: depth,
            link: link(frl_rate),
            widened_repetition: None,
        },
    )
}

fn pixel_clock_check(sink: &SinkCapabilities<'_>, mode: &VideoMode) -> Option<Violation> {
    ConstraintRule::<Violation>::check(
        &PixelClockCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(mode),
    )
}

fn sink_with_tmds_limit(max_mhz: u16) -> SinkCapabilities<'static> {
    SinkCapabilities {
        hdmi_vsdb: true,
        vsdb_max_tmds_mhz: Some(max_mhz),
        ..hdmi_sink()
    }
}

fn source_with_tmds_limit(max_khz: u32) -> SourceCapabilities {
    SourceCapabilities {
        max_tmds_clock_khz: Limit::Known(max_khz),
        ..tmds_only_source()
    }
}

/// Sink with an HF-VSDB carrying `max_tmds_rate_mhz` but no VSDB.
/// Pass `0` for a Forum block that states no rate.
fn sink_with_hf_tmds_limit(max_tmds_rate_mhz: u16) -> SinkCapabilities<'static> {
    SinkCapabilities {
        forum: hf_vsdb_facts(hf_block(max_tmds_rate_mhz)),
        ..hdmi_sink()
    }
}

/// A Forum block with this TMDS rate and FRL, and no SCDC.
fn hf_block(max_tmds_rate_mhz: u16) -> HdmiForumSinkCap {
    HdmiForumSinkCap::new(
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
    )
}

fn check(sink: &SinkCapabilities<'_>, mode: &VideoMode) -> Option<Violation> {
    ConstraintRule::<Violation>::check(
        &RefreshRateCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(mode),
    )
}

#[test]
fn within_range_passes() {
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(144),
        ..hdmi_sink()
    };
    assert!(check(&sink, &mode(60)).is_none());
}

#[test]
fn above_max_rejected() {
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(60),
        ..hdmi_sink()
    };
    assert!(matches!(
        check(&sink, &mode(144)),
        Some(Violation::RefreshRateOutOfRange {
            min_hz: Some(24),
            max_hz: Some(60),
            ..
        })
    ));
}

#[test]
fn below_min_rejected() {
    let sink = SinkCapabilities {
        min_v_rate: Some(48),
        max_v_rate: Some(144),
        ..hdmi_sink()
    };
    assert!(matches!(
        check(&sink, &mode(24)),
        Some(Violation::RefreshRateOutOfRange {
            min_hz: Some(48),
            max_hz: Some(144),
            ..
        })
    ));
}

fn range_sink(min_v_rate: Option<u16>, max_v_rate: Option<u16>) -> SinkCapabilities<'static> {
    SinkCapabilities {
        min_v_rate,
        max_v_rate,
        ..hdmi_sink()
    }
}

#[test]
fn a_maximum_alone_is_enforced() {
    let sink = range_sink(None, Some(75));
    assert!(check(&sink, &mode(24)).is_none());
    assert!(check(&sink, &mode(75)).is_none());
    let violation = check(&sink, &mode(144)).expect("above the maximum");
    assert!(matches!(
        violation,
        Violation::RefreshRateOutOfRange {
            min_hz: None,
            max_hz: Some(75),
            ..
        }
    ));
}

#[test]
fn a_minimum_alone_is_enforced() {
    let sink = range_sink(Some(48), None);
    assert!(check(&sink, &mode(48)).is_none());
    assert!(check(&sink, &mode(240)).is_none());
    let violation = check(&sink, &mode(24)).expect("below the minimum");
    assert!(matches!(
        violation,
        Violation::RefreshRateOutOfRange {
            min_hz: Some(48),
            max_hz: None,
            ..
        }
    ));
}

/// A message written into a fixed buffer, so it can be read without `alloc`.
struct Message {
    bytes: [u8; 128],
    len: usize,
}

impl core::fmt::Write for Message {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        let end = self.len + text.len();
        let space = self.bytes.get_mut(self.len..end).ok_or(core::fmt::Error)?;
        space.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

fn assert_message(value: &dyn core::fmt::Display, expected: &str) {
    let mut message = Message {
        bytes: [0; 128],
        len: 0,
    };
    core::fmt::Write::write_fmt(&mut message, format_args!("{value}")).expect("it fits");
    assert_eq!(
        core::str::from_utf8(&message.bytes[..message.len]),
        Ok(expected)
    );
}

#[test]
fn the_message_says_which_end_is_not_declared() {
    let violation =
        |sink: &SinkCapabilities<'_>, hz: u16| check(sink, &mode(hz)).expect("out of range");
    assert_message(
        &violation(&range_sink(None, Some(75)), 144),
        "refresh rate 144.000 Hz outside sink range [none, 75] Hz",
    );
    assert_message(
        &violation(&range_sink(Some(48), None), 24),
        "refresh rate 24.000 Hz outside sink range [48, none] Hz",
    );
    assert_message(
        &violation(&range_sink(Some(48), Some(75)), 24),
        "refresh rate 24.000 Hz outside sink range [48, 75] Hz",
    );
}

/// How many inverted-range warnings the refresh check raises, and the range it reports.
fn inverted_warnings(
    sink: &SinkCapabilities<'_>,
    source: &SourceCapabilities,
) -> (usize, u16, u16) {
    let mut seen = (0, 0, 0);
    ConstraintRule::<Violation>::warnings(
        &RefreshRateCheck,
        Inputs::new(sink, source, &CableCapabilities::default()),
        &config(&mode(60)),
        &mut |warning| {
            if let Warning::RefreshRateRangeInverted { min_hz, max_hz } = warning {
                seen = (seen.0 + 1, min_hz, max_hz);
            }
        },
    );
    seen
}

#[test]
fn an_inverted_range_is_not_applied_and_is_reported() {
    let sink = range_sink(Some(75), Some(50));
    for hz in [24, 60, 144] {
        assert!(check(&sink, &mode(hz)).is_none(), "{hz} Hz");
    }
    assert_eq!(inverted_warnings(&sink, &tmds_only_source()), (1, 75, 50));
}

#[test]
fn a_range_of_one_rate_is_not_inverted() {
    let sink = range_sink(Some(60), Some(60));
    assert!(check(&sink, &mode(60)).is_none());
    assert!(check(&sink, &mode(50)).is_some());
    assert_eq!(inverted_warnings(&sink, &tmds_only_source()).0, 0);
}

#[test]
fn a_source_that_ignores_the_range_is_not_told_it_is_inverted() {
    let source = SourceCapabilities {
        quirks: crate::types::source::QuirkFlags::IGNORE_REFRESH_RATE_RANGE,
        ..tmds_only_source()
    };
    let sink = range_sink(Some(75), Some(50));
    assert_eq!(inverted_warnings(&sink, &source).0, 0);
}

#[test]
fn an_inverted_range_can_be_compared_as_written() {
    let sink = range_sink(Some(75), Some(50));
    let strict = RuleOptions::new().with_inverted_range(InvertedRange::AsWritten);
    let verdict = |source: &SourceCapabilities, hz: u16| {
        ConstraintRule::<Violation>::check(
            &RefreshRateCheck,
            Inputs::new(&sink, source, &CableCapabilities::default()).with_rules(&strict),
            &config(&mode(hz)),
        )
    };
    let source = tmds_only_source();
    for hz in [24, 60, 144] {
        assert!(matches!(
            verdict(&source, hz),
            Some(Violation::RefreshRateOutOfRange {
                min_hz: Some(75),
                max_hz: Some(50),
                ..
            })
        ));
    }
    ConstraintRule::<Violation>::warnings(
        &RefreshRateCheck,
        Inputs::new(&sink, &source, &CableCapabilities::default()).with_rules(&strict),
        &config(&mode(60)),
        &mut |warning| panic!("a range that is compared is not reported: {warning:?}"),
    );

    // Ignoring the range wins over comparing it.
    let ignoring = SourceCapabilities {
        quirks: crate::types::source::QuirkFlags::IGNORE_REFRESH_RATE_RANGE,
        ..tmds_only_source()
    };
    assert!(verdict(&ignoring, 60).is_none());
}

#[test]
fn an_inverted_range_can_be_replaced_with_sixty_hertz() {
    let sink = range_sink(Some(75), Some(50));
    let fbdev = RuleOptions::new().with_inverted_range(InvertedRange::SixtyHz);
    let source = tmds_only_source();
    let verdict = |sink: &SinkCapabilities<'_>, hz: u16| {
        ConstraintRule::<Violation>::check(
            &RefreshRateCheck,
            Inputs::new(sink, &source, &CableCapabilities::default()).with_rules(&fbdev),
            &config(&mode(hz)),
        )
    };
    assert!(verdict(&sink, 60).is_none());
    for hz in [59, 61] {
        assert!(matches!(
            verdict(&sink, hz),
            Some(Violation::RefreshRateOutOfRange {
                min_hz: Some(60),
                max_hz: Some(60),
                ..
            })
        ));
    }
    // A range that is not inverted is the sink's own.
    assert!(verdict(&range_sink(Some(48), Some(75)), 50).is_none());
    let mut reported = 0;
    ConstraintRule::<Violation>::warnings(
        &RefreshRateCheck,
        Inputs::new(&sink, &source, &CableCapabilities::default()).with_rules(&fbdev),
        &config(&mode(60)),
        &mut |_| reported += 1,
    );
    assert_eq!(reported, 1);
}

#[test]
fn the_inverted_range_warning_names_both_limits() {
    let warning = Warning::RefreshRateRangeInverted {
        min_hz: 75,
        max_hz: 50,
    };
    assert_message(
        &warning,
        "sink refresh range [75, 50] Hz is inverted; not applied",
    );
}

/// The 1 % and truncating comparisons are exact at their bounds for rates that are not whole.
#[test]
fn fractional_rates_at_the_bounds() {
    let within = |comparison: RangeRateComparison, millihertz, min, max| {
        let rate = display_types::RefreshRate::fractional(millihertz, 1_000);
        comparison.contains(rate, min, max)
    };
    let one_percent = RangeRateComparison::OnePercent;
    // 99 % and 101 % of 100 Hz.
    assert!(within(one_percent, 99_000, Some(100), None));
    assert!(!within(one_percent, 98_999, Some(100), None));
    assert!(within(one_percent, 101_000, None, Some(100)));
    assert!(!within(one_percent, 101_001, None, Some(100)));

    let truncated = RangeRateComparison::TruncatedHz;
    assert!(within(truncated, 100_000, Some(100), None));
    assert!(!within(truncated, 99_999, Some(100), None));
    assert!(within(truncated, 100_999, None, Some(100)));
    assert!(!within(truncated, 101_000, None, Some(100)));
}

#[test]
fn an_accepted_configuration_carries_the_inverted_range() {
    let mut sink = range_sink(Some(75), Some(50));
    sink.color_capabilities.rgb444 = display_types::ColorBitDepths::BPC_8;
    let warnings = crate::is_config_viable(
        Inputs::new(
            &sink,
            &source_with_tmds_limit(600_000),
            &CableCapabilities::default(),
        ),
        &config(&mode(60)),
    )
    .expect("an inverted range refuses nothing");
    assert!(warnings.iter().any(|w| matches!(
        w,
        Warning::RefreshRateRangeInverted {
            min_hz: 75,
            max_hz: 50
        }
    )));
}

#[test]
fn no_bounds_skips_check() {
    assert!(check(&hdmi_sink(), &mode(240)).is_none());
}

#[test]
fn an_undeclared_end_bounds_nothing_however_high_the_rate() {
    let mut fast = mode(60);
    fast.refresh_rate = Some(display_types::RefreshRate::integral(70_000));
    assert!(check(&hdmi_sink(), &fast).is_none());
    assert!(check(&range_sink(Some(48), None), &fast).is_none());
    assert!(check(&range_sink(None, Some(75)), &fast).is_some());
}

#[test]
fn ignore_refresh_rate_range_quirk_bypasses_check() {
    use crate::types::source::QuirkFlags;
    let sink = SinkCapabilities {
        min_v_rate: Some(24),
        max_v_rate: Some(60),
        ..hdmi_sink()
    };
    let source = SourceCapabilities {
        quirks: QuirkFlags::IGNORE_REFRESH_RATE_RANGE,
        ..tmds_only_source()
    };
    // 144 Hz would normally be rejected (above declared max of 60 Hz).
    let result = ConstraintRule::<Violation>::check(
        &RefreshRateCheck,
        Inputs::new(&sink, &source, &CableCapabilities::default()),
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
        ..hdmi_sink()
    };
    assert!(check(&sink, &mode(24)).is_none());
    assert!(check(&sink, &mode(144)).is_none());
}

// --- PixelClockCheck tests ---
// CVT-RB estimate for 1920×1080@60: ≈ 135_782 kHz ≈ 135 MHz.

#[test]
fn no_pixel_clock_limit_skips_check() {
    // hdmi_sink() has max_pixel_clock_mhz = None — check is skipped.
    assert!(pixel_clock_check(&hdmi_sink(), &mode(60)).is_none());
}

#[test]
fn within_pixel_clock_limit_passes() {
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(165),
        ..hdmi_sink()
    };
    assert!(pixel_clock_check(&sink, &mode(60)).is_none());
}

#[test]
fn exceeds_pixel_clock_limit_rejected() {
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(100),
        ..hdmi_sink()
    };
    assert!(matches!(
        pixel_clock_check(&sink, &mode(60)),
        Some(Violation::PixelClockExceeded {
            limit_khz: 100_000,
            ..
        })
    ));
}

#[test]
fn pixel_clock_check_applies_to_frl_candidate() {
    // Unlike TmdsClockCheck, the pixel clock ceiling applies regardless of link type.
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(100),
        ..hdmi_sink()
    };
    let m = mode(60);
    let result = ConstraintRule::<Violation>::check(
        &PixelClockCheck,
        Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()),
        &CandidateConfig {
            mode: &m,
            declarations: unlisted(&m),
            color_encoding: ColorFormat::Rgb444,
            bit_depth: ColorBitDepth::Depth8,
            link: link(HdmiForumFrl::Rate12Gbps4Lanes),
            widened_repetition: None,
        },
    );
    assert!(matches!(
        result,
        Some(Violation::PixelClockExceeded {
            limit_khz: 100_000,
            ..
        })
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
            &tmds_only_source(),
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
            &hdmi_sink(),
            &tmds_only_source(),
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
            &tmds_only_source(),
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
            &tmds_only_source(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 100_000,
            ..
        })
    ));
}

#[test]
fn exceeds_source_limit_rejected() {
    // Source limited to 100_000 kHz; 1080p60 8bpc ≈ 135_782 kHz — fails.
    let source = source_with_tmds_limit(100_000);
    let m = mode(60);
    assert!(matches!(
        tmds_check(
            &hdmi_sink(),
            &source,
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 100_000,
            ..
        })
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
            &tmds_only_source(),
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
            &tmds_only_source(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth10,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 165_000,
            ..
        })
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
            &tmds_only_source(),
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
            &tmds_only_source(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        ),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 100_000,
            ..
        })
    ));
}

// --- TmdsClockCheck: VSDB and HDMI Forum block together ---

/// Both blocks, the Forum one declaring SCDC.
fn sink_with_both_tmds_limits(vsdb_mhz: u16, forum_mhz: u16) -> SinkCapabilities<'static> {
    let mut sink = sink_without_scdc(vsdb_mhz, forum_mhz);
    if let Some(forum) = sink.forum.as_mut() {
        forum.scdc_present = true;
    }
    sink
}

fn sink_without_scdc(vsdb_mhz: u16, forum_mhz: u16) -> SinkCapabilities<'static> {
    SinkCapabilities {
        hdmi_vsdb: true,
        vsdb_max_tmds_mhz: Some(vsdb_mhz),
        ..sink_with_hf_tmds_limit(forum_mhz)
    }
}

/// The sink's verdict on an 8-bit RGB TMDS candidate, with no source or cable limit.
fn sink_verdict(sink: &SinkCapabilities<'_>, mode: &VideoMode) -> Option<Violation> {
    tmds_check(
        sink,
        &tmds_only_source(),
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
        Some(Violation::TmdsClockExceeded {
            limit_khz: 350_000,
            ..
        })
    ));
}

#[test]
fn forum_rate_of_340mhz_or_less_below_vsdb_is_the_limit() {
    assert!(matches!(
        sink_verdict(&sink_with_both_tmds_limits(600, 300), &uhd60()),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 300_000,
            ..
        })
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
        Some(Violation::TmdsClockExceeded {
            limit_khz: 165_000,
            ..
        })
    ));
}

/// A caller's own facts can hold a 0, which `ForumFacts::from_blocks` leaves out.
#[test]
fn a_forum_rate_of_zero_in_the_callers_facts_states_no_value() {
    let mut sink = sink_with_both_tmds_limits(165, 600);
    sink.forum.as_mut().unwrap().max_tmds_mhz = Some(0);
    assert!(matches!(
        sink_verdict(&sink, &uhd60()),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 165_000,
            ..
        })
    ));
}

#[test]
fn forum_rate_counts_without_scdc_by_default() {
    assert!(sink_verdict(&sink_without_scdc(300, 600), &uhd60()).is_none());
    assert!(matches!(
        sink_verdict(&sink_without_scdc(165, 300), &uhd60()),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 300_000,
            ..
        })
    ));
}

/// The verdict on 4K60 RGB of a check that requires SCDC above 340 MHz.
fn scdc_verdict(sink: &SinkCapabilities<'_>) -> Option<Violation> {
    let mode = uhd60();
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default())
            .with_rules(&RuleOptions::new().with_scdc_requirement(ScdcRequirement::Above340Mhz)),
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
        hdmi_sink(),
    ] {
        assert!(matches!(
            scdc_verdict(&sink),
            Some(Violation::TmdsClockExceeded {
                limit_khz: 340_000,
                ..
            })
        ));
    }
}

#[test]
fn required_scdc_counts_any_forum_rate_as_scramblable() {
    // As nouveau over Linux's parser: SCDC and a rate of 300 give scrambling support, and
    // the parser keeps the VSDB's 600.
    let rules = RuleOptions::new()
        .with_scdc_requirement(ScdcRequirement::Above340Mhz)
        .with_tmds_rate_choice(TmdsRateChoice::ForumAbove340Mhz);
    assert_eq!(
        sink_limit_mhz(rules, &sink_with_both_tmds_limits(600, 300)),
        Some(600)
    );
}

/// A Forum rate of 340 MHz is not above it, so the VSDB's holds.
#[test]
fn a_forum_rate_of_340mhz_is_not_above_it() {
    let rules = RuleOptions::new().with_tmds_rate_choice(TmdsRateChoice::ForumAbove340Mhz);
    let limit = |forum| sink_limit_mhz(rules, &sink_with_both_tmds_limits(300, forum));
    assert_eq!(limit(340), Some(300));
    assert_eq!(limit(345), Some(345));
}

#[test]
fn required_scdc_leaves_other_limits() {
    assert!(scdc_verdict(&sink_with_both_tmds_limits(300, 600)).is_none());
    assert!(matches!(
        scdc_verdict(&sink_without_scdc(165, 0)),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 165_000,
            ..
        })
    ));
}

/// The limit a check holds a sink to, in MHz, read from its refusal of a 2 GHz mode.
fn sink_limit_mhz(rules: RuleOptions, sink: &SinkCapabilities<'_>) -> Option<u32> {
    let mode = VideoMode::new(3840, 2160, 60u32, false).with_pixel_clock(2_000_000);
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()).with_rules(&rules),
        &config(&mode),
    )
    .map(|violation| match violation {
        Violation::TmdsClockExceeded { limit_khz, .. } => limit_khz / 1000,
        other => panic!("unexpected violation: {other}"),
    })
}

#[test]
fn a_sink_that_states_no_rate_is_held_as_set() {
    let limit = |mhz, sink: &SinkCapabilities<'_>| {
        sink_limit_mhz(RuleOptions::new().with_unstated_hdmi_tmds_mhz(mhz), sink)
    };
    for sink in [sink_with_tmds_limit(0), sink_with_hf_tmds_limit(0)] {
        assert_eq!(limit(Some(300), &sink), Some(300));
        assert_eq!(limit(None, &sink), None);
        assert_eq!(limit(Some(0), &sink), None);
    }
    // A stated rate is not touched, and a sink with neither block is HDMI all the same.
    assert_eq!(limit(Some(300), &sink_with_tmds_limit(600)), Some(600));
    assert_eq!(limit(Some(300), &hdmi_sink()), Some(300));
    assert_eq!(limit(None, &hdmi_sink()), None);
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
            let rules = RuleOptions::new().with_tmds_rate_choice(choice);
            assert_eq!(
                sink_limit_mhz(rules, &sink),
                Some(limit),
                "{choice:?}: {sink:?}"
            );
        }
    }
    for choice in choices {
        let rules = RuleOptions::new().with_tmds_rate_choice(choice);
        assert_eq!(sink_limit_mhz(rules, &hdmi_sink()), Some(340));
    }
}

#[test]
fn zero_vsdb_limit_is_not_a_limit_of_zero() {
    assert!(sink_verdict(&sink_with_tmds_limit(0), &mode(60)).is_none());
}

#[test]
fn zero_vsdb_limit_leaves_the_forum_rate() {
    assert!(matches!(
        sink_verdict(&sink_with_both_tmds_limits(0, 100), &mode(60)),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 100_000,
            ..
        })
    ));
}

#[test]
fn hdmi_sink_with_no_tmds_value_is_held_to_340mhz() {
    let mut sink = sink_with_tmds_limit(0);
    sink.vsdb_max_tmds_mhz = None;
    assert!(matches!(
        sink_verdict(&sink, &uhd60()),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 340_000,
            ..
        })
    ));
    let uhd30 = VideoMode::new(3840, 2160, 30u32, false).with_pixel_clock(297_000);
    assert!(sink_verdict(&sink, &uhd30).is_none());
}

#[test]
fn an_hdmi_sink_with_neither_block_is_held_to_340mhz() {
    assert!(matches!(
        sink_verdict(&hdmi_sink(), &uhd60()),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 340_000,
            limit_source: crate::output::warning::LimitSource::SinkAssumed,
            ..
        })
    ));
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
            Some(Violation::TmdsClockExceeded {
                limit_khz: 340_000,
                ..
            })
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
            &tmds_only_source(),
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
            &tmds_only_source(),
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
            &hdmi_sink(),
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
            &hdmi_sink(),
            &tmds_only_source(),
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
            &tmds_only_source(),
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
            &tmds_only_source(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::YCbCr420,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
        .is_none()
    );
}

/// A clock near `u32::MAX` at 16 bits has a rate no `u32` holds: refused, with a limit or
/// without one, not wrapped around.
#[test]
fn a_rate_too_large_to_state_is_refused() {
    let m = mode(60).with_pixel_clock(u32::MAX);
    for source in [source_with_tmds_limit(600_000), tmds_only_source()] {
        let v = tmds_check(
            &hdmi_sink(),
            &source,
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth16,
            HdmiForumFrl::NotSupported,
        );
        assert!(matches!(v, Some(Violation::NoTmdsRate { .. })), "{v:?}");
    }
}

/// The largest clock there is still has a rate at 8 bits, held against the limits.
#[test]
fn the_largest_clock_is_held_to_the_limit() {
    let m = mode(60).with_pixel_clock(u32::MAX);
    // No ceiling is assumed for the sink, so only the source's counts.
    let rules = RuleOptions::new().with_unstated_hdmi_tmds_mhz(None);
    let check = |source: &SourceCapabilities| {
        ConstraintRule::<Violation>::check(
            &TmdsClockCheck,
            Inputs::new(&hdmi_sink(), source, &CableCapabilities::default()).with_rules(&rules),
            &config(&m),
        )
    };
    assert!(matches!(
        check(&source_with_tmds_limit(600_000)),
        Some(Violation::TmdsClockExceeded {
            required_khz: u32::MAX,
            limit_khz: 600_000,
            ..
        })
    ));
    assert!(check(&tmds_only_source()).is_none());
}

/// TMDS carries neither 6 nor 14 bits, so they are refused without any limit; on FRL the
/// check says nothing.
#[test]
fn depths_without_a_tmds_rate_are_refused() {
    let m = mode(60);
    let check = |depth, frl_rate| {
        tmds_check(
            &hdmi_sink(),
            &tmds_only_source(),
            &CableCapabilities::default(),
            &m,
            ColorFormat::Rgb444,
            depth,
            frl_rate,
        )
    };
    for depth in [ColorBitDepth::Depth6, ColorBitDepth::Depth14] {
        let v = check(depth, HdmiForumFrl::NotSupported);
        assert!(
            matches!(
                v,
                Some(Violation::NoTmdsRate {
                    color_encoding: ColorFormat::Rgb444,
                    bit_depth,
                }) if bit_depth == depth
            ),
            "{v:?}"
        );
        assert!(check(depth, HdmiForumFrl::Rate6Gbps4Lanes).is_none());
    }
}

/// Half a kilohertz above the limit is above it: 226 667 kHz at 12 bits is 340 000.5 kHz.
#[test]
fn a_rate_a_fraction_above_the_limit_is_refused() {
    let check = |clock_khz| {
        tmds_check(
            &sink_with_tmds_limit(340),
            &tmds_only_source(),
            &CableCapabilities::default(),
            &mode(60).with_pixel_clock(clock_khz),
            ColorFormat::Rgb444,
            ColorBitDepth::Depth12,
            HdmiForumFrl::NotSupported,
        )
    };
    assert!(check(226_666).is_none());
    assert!(matches!(
        check(226_667),
        Some(Violation::TmdsClockExceeded {
            required_khz: 340_001,
            limit_khz: 340_000,
            ..
        })
    ));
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
            &hdmi_sink(),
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
            limit_khz: 100_000,
            limit_source: LimitSource::Source,
            ..
        })
    ));
    assert!(check(&tmds_only_source()).is_none());
}

fn passes(comparison: RangeRateComparison, rate: display_types::RefreshRate) -> bool {
    let sink = SinkCapabilities {
        min_v_rate: Some(60),
        max_v_rate: Some(144),
        ..hdmi_sink()
    };
    let mode = VideoMode::new(1920, 1080, rate, false);
    ConstraintRule::<Violation>::check(
        &RefreshRateCheck,
        Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default())
            .with_rules(&RuleOptions::new().with_refresh_rate_comparison(comparison)),
        &config(&mode),
    )
    .is_none()
}

#[test]
fn the_default_comparison_rounds_to_the_nearest_hertz() {
    assert_eq!(
        RuleOptions::new().refresh_rate_comparison,
        RangeRateComparison::RoundedHz
    );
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

/// A sink whose range is 56 to 76 Hz, as a television that lists 24 and 50 Hz modes states.
fn narrow_sink() -> SinkCapabilities<'static> {
    range_sink(Some(56), Some(76))
}

/// A list of `modes`, kept for the whole test run.
fn listed_modes(modes: alloc::vec::Vec<VideoMode>) -> crate::SinkModes<'static> {
    crate::SinkModes::listed(modes.leak())
}

/// A candidate of a mode the sink lists.
fn listed_config(mode: &VideoMode) -> CandidateConfig<'_> {
    CandidateConfig::new(
        mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    )
}

/// `sink` listing `mode`, and the mode as the sink lists it: in its list, and naming a
/// source.
fn listing(
    sink: SinkCapabilities<'static>,
    mut mode: VideoMode,
) -> (SinkCapabilities<'static>, VideoMode) {
    mode.source = Some(display_types::ModeSource::Established {
        timing: display_types::EstablishedTiming::M640x480At60,
    });
    let sink = SinkCapabilities {
        modes: listed_modes(alloc::vec![mode.clone()]),
        ..sink
    };
    (sink, mode)
}

/// The range bounds a mode by whether its candidate is listed, not by the mode itself.
#[test]
fn a_listed_mode_is_not_held_to_the_range() {
    let sink = narrow_sink();
    let slow = mode(24);
    let listed = CandidateConfig::new(
        &slow,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let check = |config: &CandidateConfig<'_>| {
        ConstraintRule::<Violation>::check(
            &RefreshRateCheck,
            Inputs::new(&sink, &source, &cable),
            config,
        )
    };
    assert!(check(&listed).is_none());
    assert!(check(&config(&slow)).is_some());
}

#[test]
fn the_range_can_bound_listed_modes_too() {
    let rules = RuleOptions::new().with_refresh_rate_scope(RangeLimitScope::All);
    let (sink, listed) = listing(narrow_sink(), mode(24));
    let violation = ConstraintRule::<Violation>::check(
        &RefreshRateCheck,
        Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()).with_rules(&rules),
        &listed_config(&listed),
    );
    assert!(violation.is_some());
}

#[test]
fn an_inverted_range_is_not_reported_for_a_mode_it_does_not_bound() {
    let (sink, listed) = listing(range_sink(Some(75), Some(50)), mode(60));
    for (scope, expected) in [(RangeLimitScope::Unlisted, 0), (RangeLimitScope::All, 1)] {
        let mut warned = 0;
        ConstraintRule::<Violation>::warnings(
            &RefreshRateCheck,
            Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default())
                .with_rules(&RuleOptions::new().with_refresh_rate_scope(scope)),
            &listed_config(&listed),
            &mut |_| warned += 1,
        );
        assert_eq!(warned, expected, "{scope:?}");
    }
}

#[test]
fn the_pixel_clock_maximum_bounds_a_listed_mode_only_when_asked() {
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(100),
        ..hdmi_sink()
    };
    let mut fast = mode(60);
    fast.pixel_clock_khz = Some(148_500);
    assert!(pixel_clock_check(&sink, &fast).is_some());
    let (sink, listed) = listing(sink, fast);
    assert!(
        ConstraintRule::<Violation>::check(
            &PixelClockCheck,
            Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()),
            &listed_config(&listed),
        )
        .is_none()
    );
    let violation = ConstraintRule::<Violation>::check(
        &PixelClockCheck,
        Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default())
            .with_rules(&RuleOptions::new().with_pixel_clock_scope(RangeLimitScope::All)),
        &listed_config(&listed),
    );
    assert!(violation.is_some());
}

/// A 148.5 MHz mode at 4:2:2 12-bit: sent at 148.5 MHz, and 222.75 MHz multiplied by the depth.
fn ycbcr422_at_12_bits(
    rules: RuleOptions,
    sink_mhz: u16,
    source_khz: u32,
    depth: ColorBitDepth,
) -> Option<(u32, u32, crate::output::warning::LimitSource)> {
    ycbcr422_with_cable(rules, sink_mhz, source_khz, 0, depth)
}

/// [`ycbcr422_at_12_bits`] with a cable limit too, 0 for none.
fn ycbcr422_with_cable(
    rules: RuleOptions,
    sink_mhz: u16,
    source_khz: u32,
    cable_khz: u32,
    depth: ColorBitDepth,
) -> Option<(u32, u32, crate::output::warning::LimitSource)> {
    let mut driven = mode(60);
    driven.pixel_clock_khz = Some(148_500);
    let mut candidate = config(&driven);
    candidate.color_encoding = ColorFormat::YCbCr422;
    candidate.bit_depth = depth;
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(
            &sink_with_tmds_limit(sink_mhz),
            &source_with_tmds_limit(source_khz),
            &CableCapabilities {
                max_tmds_clock: cable_khz,
                ..CableCapabilities::default()
            },
        )
        .with_rules(&rules),
        &candidate,
    )
    .map(|violation| match violation {
        Violation::TmdsClockExceeded {
            required_khz,
            limit_khz,
            limit_source,
        } => (required_khz, limit_khz, limit_source),
        other => panic!("{other:?}"),
    })
}

#[test]
fn ycbcr422_is_held_to_the_limits_at_the_8_bit_rate() {
    use crate::output::warning::LimitSource::{Sink, Source};
    let rules = RuleOptions::new();
    let twelve = ColorBitDepth::Depth12;
    assert_eq!(ycbcr422_at_12_bits(rules, 165, 165_000, twelve), None);
    assert_eq!(
        ycbcr422_at_12_bits(rules, 140, 600_000, twelve),
        Some((148_500, 140_000, Sink))
    );
    assert_eq!(
        ycbcr422_at_12_bits(rules, 165, 140_000, twelve),
        Some((148_500, 140_000, Source))
    );
}

#[test]
fn the_sink_limit_on_ycbcr422_can_count_the_depth() {
    use crate::output::warning::LimitSource::{Sink, Source};
    let rules = RuleOptions::new().with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth);
    let twelve = ColorBitDepth::Depth12;
    assert_eq!(
        ycbcr422_at_12_bits(rules, 165, 600_000, twelve),
        Some((222_750, 165_000, Sink))
    );
    // The source sends the 8-bit rate, so its limit does not count the depth.
    assert_eq!(ycbcr422_at_12_bits(rules, 225, 165_000, twelve), None);
    // Of two limits exceeded the lower is named, with the rate compared with it.
    assert_eq!(
        ycbcr422_at_12_bits(rules, 165, 140_000, twelve),
        Some((148_500, 140_000, Source))
    );
}

/// `ByDepth` against a 300 MHz sink with no other limit.
fn by_depth_at_300_mhz(
    clock_khz: u32,
    encoding: ColorFormat,
    depth: ColorBitDepth,
) -> Option<Violation> {
    let driven = mode(60).with_pixel_clock(clock_khz);
    let mut candidate = config(&driven);
    candidate.color_encoding = encoding;
    candidate.bit_depth = depth;
    let rules = RuleOptions::new().with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth);
    TmdsClockCheck.check(
        Inputs::new(
            &sink_with_tmds_limit(300),
            &tmds_only_source(),
            &CableCapabilities::default(),
        )
        .with_rules(&rules),
        &candidate,
    )
}

/// `ByDepth` is about 4:2:2 alone: 4:2:0 is held to the sink's limit at half the pixel clock,
/// as it is sent.
#[test]
fn by_depth_leaves_ycbcr420_at_the_rate_sent() {
    let violation = by_depth_at_300_mhz(594_000, ColorFormat::YCbCr420, ColorBitDepth::Depth8);
    assert!(violation.is_none(), "{violation:?}");
}

/// A 4:2:2 rate that the depth multiplies past what a `u32` holds is above the sink's limit.
#[test]
fn a_rate_by_depth_too_large_to_state_exceeds_the_limit() {
    let violation = by_depth_at_300_mhz(u32::MAX, ColorFormat::YCbCr422, ColorBitDepth::Depth12);
    assert!(
        matches!(
            violation,
            Some(Violation::TmdsClockExceeded {
                required_khz: u32::MAX,
                limit_khz: 300_000,
                ..
            })
        ),
        "{violation:?}"
    );
}

/// 4:2:2 at 16 bits has no rate, so either setting refuses it without a limit.
#[test]
fn ycbcr422_at_16_bits_is_refused() {
    for rate in [Ycbcr422SinkRate::AsSent, Ycbcr422SinkRate::ByDepth] {
        let m = mode(60);
        let mut candidate = config(&m);
        candidate.color_encoding = ColorFormat::YCbCr422;
        candidate.bit_depth = ColorBitDepth::Depth16;
        let v = ConstraintRule::<Violation>::check(
            &TmdsClockCheck,
            Inputs::new(
                &hdmi_sink(),
                &tmds_only_source(),
                &CableCapabilities::default(),
            )
            .with_rules(&RuleOptions::new().with_ycbcr422_sink_rate(rate)),
            &candidate,
        );
        assert!(
            matches!(
                v,
                Some(Violation::NoTmdsRate {
                    color_encoding: ColorFormat::YCbCr422,
                    bit_depth: ColorBitDepth::Depth16,
                })
            ),
            "{v:?}"
        );
    }
}

#[test]
fn a_tmds_rate_exactly_at_the_limit_passes() {
    let at = ycbcr422_at_12_bits(RuleOptions::new(), 600, 148_500, ColorBitDepth::Depth12);
    assert_eq!(at, None);
}

/// The refusal of 4:2:2 at 12 bits by `ByDepth` with SCDC required, from a sink that states
/// `sink_mhz` without SCDC and so cannot be scrambled.
fn unscrambled_ycbcr422(
    sink_mhz: u16,
    source_khz: u32,
    cable_khz: u32,
    clock_khz: u32,
) -> Option<(u32, u32, crate::output::warning::LimitSource)> {
    let rules = RuleOptions::new()
        .with_scdc_requirement(ScdcRequirement::Above340Mhz)
        .with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth);
    let mut driven = mode(60);
    driven.pixel_clock_khz = Some(clock_khz);
    let mut candidate = config(&driven);
    candidate.color_encoding = ColorFormat::YCbCr422;
    candidate.bit_depth = ColorBitDepth::Depth12;
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(
            &sink_with_hf_tmds_limit(sink_mhz),
            &source_with_tmds_limit(source_khz),
            &CableCapabilities {
                max_tmds_clock: cable_khz,
                ..CableCapabilities::default()
            },
        )
        .with_rules(&rules),
        &candidate,
    )
    .map(|violation| match violation {
        Violation::TmdsClockExceeded {
            required_khz,
            limit_khz,
            limit_source,
        } => (required_khz, limit_khz, limit_source),
        other => panic!("{other:?}"),
    })
}

#[test]
fn the_scrambling_cap_counts_the_rate_sent() {
    use crate::output::warning::LimitSource::SinkAssumed;
    // 297 MHz is sent, though 445.5 MHz multiplied by the depth.
    assert_eq!(unscrambled_ycbcr422(600, 600_000, 0, 297_000), None);
    assert_eq!(unscrambled_ycbcr422(600, 600_000, 0, 340_000), None);
    assert_eq!(
        unscrambled_ycbcr422(600, 600_000, 0, 340_001),
        Some((340_001, 340_000, SinkAssumed))
    );
}

#[test]
fn of_limits_equal_to_the_scrambling_cap_the_cable_then_the_source_is_named() {
    use crate::output::warning::LimitSource::{Cable, Sink, Source};
    assert_eq!(
        unscrambled_ycbcr422(600, 600_000, 340_000, 371_250),
        Some((371_250, 340_000, Cable))
    );
    assert_eq!(
        unscrambled_ycbcr422(600, 340_000, 0, 371_250),
        Some((371_250, 340_000, Source))
    );
    // The sink's own 340 MHz ties too, and the rate sent is named, not the one by depth.
    assert_eq!(
        unscrambled_ycbcr422(340, 600_000, 0, 371_250),
        Some((371_250, 340_000, Sink))
    );
}

#[test]
fn the_cable_limit_counts_the_rate_sent() {
    use crate::output::warning::LimitSource::Cable;
    let rules = RuleOptions::new().with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth);
    let twelve = ColorBitDepth::Depth12;
    assert_eq!(
        ycbcr422_with_cable(rules, 600, 600_000, 165_000, twelve),
        None
    );
    assert_eq!(
        ycbcr422_with_cable(rules, 600, 600_000, 140_000, twelve),
        Some((148_500, 140_000, Cable))
    );
}

#[test]
fn ycbcr422_at_10_bits_is_sent_at_the_8_bit_rate() {
    use crate::output::warning::LimitSource::Sink;
    let ten = ColorBitDepth::Depth10;
    let rules = RuleOptions::new();
    assert_eq!(ycbcr422_at_12_bits(rules, 165, 600_000, ten), None);
    let by_depth = rules.with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth);
    assert_eq!(
        ycbcr422_at_12_bits(by_depth, 165, 600_000, ten),
        Some((185_625, 165_000, Sink))
    );
}

#[test]
fn of_equal_tmds_limits_the_cable_is_named_then_the_source() {
    use crate::output::warning::LimitSource::{Cable, Source};
    let rules = RuleOptions::new();
    let twelve = ColorBitDepth::Depth12;
    assert_eq!(
        ycbcr422_with_cable(rules, 140, 140_000, 140_000, twelve),
        Some((148_500, 140_000, Cable))
    );
    assert_eq!(
        ycbcr422_with_cable(rules, 140, 140_000, 0, twelve),
        Some((148_500, 140_000, Source))
    );
}

/// 480i as Linux lists it, 720 wide at 13.5 MHz, though the link carries it at 27 MHz.
fn unrepeated_480i() -> VideoMode {
    let mut mode = VideoMode::new(720, 480, 60u16, true);
    mode.pixel_clock_khz = Some(13_500);
    mode.h_front_porch = 19;
    mode.h_sync_width = 62;
    mode.h_blank = Some(138);
    mode.v_front_porch = 4;
    mode.v_sync_width = 3;
    mode.v_blank = Some(22);
    mode
}

#[test]
fn the_tmds_rate_of_a_repeated_mode_counts_the_copies() {
    let mode = unrepeated_480i();
    let check = |source_khz| {
        tmds_check(
            &hdmi_sink(),
            &source_with_tmds_limit(source_khz),
            &CableCapabilities::default(),
            &mode,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
    };
    assert!(check(27_000).is_none());
    assert!(matches!(
        check(26_999),
        Some(Violation::TmdsClockExceeded {
            required_khz: 27_000,
            ..
        })
    ));
}

#[test]
fn the_pixel_clock_of_a_repeated_mode_counts_the_copies() {
    let mode = unrepeated_480i();
    let check = |max_mhz| {
        let sink = SinkCapabilities {
            max_pixel_clock_mhz: Some(max_mhz),
            ..hdmi_sink()
        };
        ConstraintRule::<Violation>::check(
            &PixelClockCheck,
            Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()),
            &config(&mode),
        )
    };
    assert!(check(27).is_none());
    assert!(matches!(
        check(26),
        Some(Violation::PixelClockExceeded {
            required_khz: 27_000,
            ..
        })
    ));
}

/// The refusal of RGB 8-bit at `clock_khz`, as (required, limit) in kHz.
fn refused_at(
    sink: &SinkCapabilities<'_>,
    clock_khz: u32,
) -> Option<(u32, u32, crate::output::warning::LimitSource)> {
    let mut driven = mode(60);
    driven.pixel_clock_khz = Some(clock_khz);
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(sink, &tmds_only_source(), &CableCapabilities::default()),
        &config(&driven),
    )
    .map(|violation| match violation {
        Violation::TmdsClockExceeded {
            required_khz,
            limit_khz,
            limit_source,
        } => (required_khz, limit_khz, limit_source),
        other => panic!("{other:?}"),
    })
}

#[test]
fn a_dvi_sink_that_states_no_rate_is_held_to_a_single_link() {
    use crate::output::warning::LimitSource::{Sink, SinkAssumed};
    use display_types::SinkInterface;

    let mut sink = SinkCapabilities {
        interface: SinkInterface::Dvi,
        ..hdmi_sink()
    };
    assert_eq!(refused_at(&sink, 165_000), None);
    assert_eq!(
        refused_at(&sink, 166_000),
        Some((166_000, 165_000, SinkAssumed))
    );
    // A rate it does state is its limit.
    let mut stating = sink_with_tmds_limit(225);
    stating.interface = SinkInterface::Dvi;
    assert_eq!(refused_at(&stating, 225_000), None);
    assert_eq!(
        refused_at(&stating, 226_000),
        Some((226_000, 225_000, Sink))
    );
    // An HDMI VSDB beside a stated DVI changes nothing.
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = None;
    assert_eq!(
        refused_at(&sink, 166_000),
        Some((166_000, 165_000, SinkAssumed))
    );
    sink.hdmi_vsdb = false;
    // An HDMI sink that states no rate is held to the one assumed, with no block at all.
    sink.interface = SinkInterface::Hdmi;
    assert_eq!(refused_at(&sink, 340_000), None);
    assert_eq!(
        refused_at(&sink, 341_000),
        Some((341_000, 340_000, SinkAssumed))
    );
}

#[test]
fn a_repeated_mode_is_listed_at_the_width_the_link_carries() {
    let (sink, listed) = listing(
        SinkCapabilities {
            max_pixel_clock_mhz: Some(20),
            ..hdmi_sink()
        },
        unrepeated_480i(),
    );
    let carried = display_types::repeated_form(&listed);
    assert_eq!(carried.width, 1440);
    let same = |a: &VideoMode, b: &VideoMode| SameTiming.same(a, b);
    for driven in [&listed, &carried] {
        let mut candidate = config(driven);
        candidate.declarations = crate::Declarations::matching(sink.modes, None, driven, &same);
        assert!(
            ConstraintRule::<Violation>::check(
                &PixelClockCheck,
                Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()),
                &candidate
            )
            .is_none()
        );
    }
}

/// A known TMDS limit of 0 refuses every rate; an unknown one refuses none.
#[test]
fn a_known_zero_is_a_limit_and_an_unknown_one_is_none() {
    let m = mode(60);
    let check = |source: &SourceCapabilities| {
        tmds_check(
            &hdmi_sink(),
            source,
            &CableCapabilities::unconstrained(),
            &m,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            HdmiForumFrl::NotSupported,
        )
    };
    assert!(matches!(
        check(&source_with_tmds_limit(0)),
        Some(Violation::TmdsClockExceeded {
            limit_khz: 0,
            limit_source: crate::output::warning::LimitSource::Source,
            ..
        })
    ));
    assert!(check(&SourceCapabilities::unknown()).is_none());
}

/// Who a refusal of RGB 8-bit at `clock_khz` names, and at which limit.
fn named_at(
    sink: &SinkCapabilities<'_>,
    rules: &RuleOptions,
    source_khz: u32,
    cable_khz: u32,
    clock_khz: u32,
) -> Option<(u32, crate::output::warning::LimitSource)> {
    let mut driven = mode(60);
    driven.pixel_clock_khz = Some(clock_khz);
    ConstraintRule::<Violation>::check(
        &TmdsClockCheck,
        Inputs::new(
            sink,
            &source_with_tmds_limit(source_khz),
            &CableCapabilities {
                max_tmds_clock: cable_khz,
                ..CableCapabilities::default()
            },
        )
        .with_rules(rules),
        &config(&driven),
    )
    .map(|violation| match violation {
        Violation::TmdsClockExceeded {
            limit_khz,
            limit_source,
            ..
        } => (limit_khz, limit_source),
        other => panic!("{other:?}"),
    })
}

/// A sink with an HDMI VSDB stating `vsdb_mhz` and, if `forum_mhz` is given, a Forum block
/// stating it.
fn stating(vsdb_mhz: Option<u16>, forum_mhz: Option<u16>) -> SinkCapabilities<'static> {
    let mut sink = SinkCapabilities {
        hdmi_vsdb: true,
        vsdb_max_tmds_mhz: vsdb_mhz,
        ..hdmi_sink()
    };
    sink.forum = forum_mhz.and_then(|mhz| sink_with_hf_tmds_limit(mhz).forum);
    sink
}

#[test]
fn a_ceiling_the_sink_does_not_state_is_assumed() {
    use crate::output::warning::LimitSource::{Sink, SinkAssumed};
    use TmdsRateChoice::{ForumIncludingZero, Nvidia};

    let default = RuleOptions::new();
    let nvidia = default.with_tmds_rate_choice(Nvidia);
    let named = |sink: &SinkCapabilities<'_>, rules: &RuleOptions| {
        named_at(sink, rules, u32::MAX, 0, 700_000)
    };

    // No rate at all: the default for an unstated one.
    assert_eq!(
        named(&stating(None, None), &default),
        Some((340_000, SinkAssumed))
    );
    assert_eq!(
        named(
            &stating(None, None),
            &default.with_unstated_hdmi_tmds_mhz(Some(300))
        ),
        Some((300_000, SinkAssumed))
    );
    assert_eq!(
        named(&stating(Some(225), None), &default),
        Some((225_000, Sink))
    );
    assert_eq!(
        named(&stating(Some(300), Some(600)), &default),
        Some((600_000, Sink))
    );
    // A Forum block's 0 that leaves no rate stated, though the VSDB holds the number.
    let including_zero = default.with_tmds_rate_choice(ForumIncludingZero);
    assert_eq!(
        named(&stating(Some(340), Some(0)), &including_zero),
        Some((340_000, SinkAssumed))
    );
    // NVIDIA's 340 MHz, without a Forum block and with one.
    assert_eq!(
        named(&stating(Some(300), None), &nvidia),
        Some((340_000, SinkAssumed))
    );
    assert_eq!(
        named(&stating(Some(300), Some(165)), &nvidia),
        Some((340_000, SinkAssumed))
    );
    // It is stated where either block holds that number, and so is a higher one.
    assert_eq!(
        named(&stating(Some(340), None), &nvidia),
        Some((340_000, Sink))
    );
    assert_eq!(
        named(&stating(Some(340), Some(165)), &nvidia),
        Some((340_000, Sink))
    );
    assert_eq!(
        named(&stating(Some(300), Some(340)), &nvidia),
        Some((340_000, Sink))
    );
    assert_eq!(
        named(&stating(Some(300), Some(600)), &nvidia),
        Some((600_000, Sink))
    );
    // The cap of a sink that cannot be scrambled, below what it states.
    let required = default.with_scdc_requirement(ScdcRequirement::Above340Mhz);
    assert_eq!(
        named(&stating(Some(600), None), &required),
        Some((340_000, SinkAssumed))
    );
}

#[test]
fn a_stated_limit_is_named_over_an_equal_assumed_one_and_both_after_source_and_cable() {
    use crate::output::warning::LimitSource::{Cable, Sink, SinkAssumed, Source};

    let required = RuleOptions::new().with_scdc_requirement(ScdcRequirement::Above340Mhz);
    let named = |sink: &SinkCapabilities<'_>, source_khz, cable_khz| {
        named_at(sink, &required, source_khz, cable_khz, 700_000)
    };
    // The cap equals what the sink states.
    assert_eq!(
        named(&stating(Some(340), None), u32::MAX, 0),
        Some((340_000, Sink))
    );
    // The cap and the unstated default are both assumed.
    assert_eq!(
        named(&stating(None, None), u32::MAX, 0),
        Some((340_000, SinkAssumed))
    );
    // Source and cable come before an assumed limit equal to theirs.
    assert_eq!(
        named(&stating(None, None), 340_000, 0),
        Some((340_000, Source))
    );
    assert_eq!(
        named(&stating(None, None), u32::MAX, 340_000),
        Some((340_000, Cable))
    );
    // A lower assumed limit is named all the same.
    assert_eq!(
        named(&stating(None, None), 600_000, 600_000),
        Some((340_000, SinkAssumed))
    );
}

/// NVIDIA's limit for every combination of the three blocks. The HDMI VSDB states 600 MHz and
/// the HF-VSDB 350, or 300 and 600 to have the larger on either side; the HF-SCDB states 350.
#[test]
fn nvidias_rate_over_the_three_blocks() {
    use crate::output::warning::LimitSource::{Sink, SinkAssumed};
    use display_types::cea861::ForumBlocks;

    let rules = RuleOptions::new().with_tmds_rate_choice(TmdsRateChoice::Nvidia);
    let named = |vsdb: Option<u16>, scdb: Option<u16>, hf_vsdb: Option<u16>, forum_blocks| {
        let mut sink = hdmi_sink();
        sink.hdmi_vsdb = vsdb.is_some();
        sink.vsdb_max_tmds_mhz = vsdb;
        sink.forum = ForumFacts::from_blocks(
            scdb.map(hf_block).as_ref(),
            hf_vsdb.map(hf_block).as_ref(),
            forum_blocks,
        );
        named_at(&sink, &rules, 2_000_000, 0, 1_000_000)
    };
    let merge = ForumBlocks::Merge;
    // (HDMI VSDB, HF-SCDB, HF-VSDB) and the limit in MHz with who states it.
    for (vsdb, scdb, hf_vsdb, expected) in [
        (None, None, None, (340, SinkAssumed)),
        (Some(600), None, None, (340, SinkAssumed)),
        (None, Some(350), None, (350, Sink)),
        (None, None, Some(600), (340, SinkAssumed)),
        (Some(600), Some(350), None, (350, Sink)),
        (Some(600), None, Some(350), (600, Sink)),
        (Some(300), None, Some(600), (600, Sink)),
        (None, Some(350), Some(600), (350, Sink)),
        (Some(600), Some(350), Some(600), (350, Sink)),
        // Below 340 MHz each is raised to it.
        (None, Some(300), None, (340, SinkAssumed)),
        (Some(165), None, Some(300), (340, SinkAssumed)),
        (Some(600), Some(0), Some(600), (340, SinkAssumed)),
    ] {
        let (mhz, source) = expected;
        assert_eq!(
            named(vsdb, scdb, hf_vsdb, merge),
            Some((mhz * 1000, source)),
            "VSDB {vsdb:?}, HF-SCDB {scdb:?}, HF-VSDB {hf_vsdb:?}"
        );
    }
    // The HF-SCDB's rate counts even where the facts are the HF-VSDB's.
    assert_eq!(
        named(Some(600), Some(350), Some(600), ForumBlocks::PreferVsdb),
        Some((350_000, Sink))
    );
}

/// Either an HDMI VSDB or a Forum block alone gives NVIDIA's 340 MHz, whatever is assumed for
/// a sink that states no rate.
#[test]
fn nvidias_340mhz_is_not_the_assumed_ceiling() {
    let rules = RuleOptions::new()
        .with_tmds_rate_choice(TmdsRateChoice::Nvidia)
        .with_unstated_hdmi_tmds_mhz(None);
    let mut vsdb = hdmi_sink();
    vsdb.hdmi_vsdb = true;
    assert_eq!(sink_limit_mhz(rules, &vsdb), Some(340));
    assert_eq!(
        sink_limit_mhz(rules, &sink_with_hf_tmds_limit(0)),
        Some(340)
    );
    assert_eq!(sink_limit_mhz(rules, &hdmi_sink()), None);
}

/// A VSDB rate is read by NVIDIA's rule only where the sink has the block.
#[test]
fn nvidia_reads_the_vsdbs_rate_only_with_the_vsdb() {
    let rules = RuleOptions::new().with_tmds_rate_choice(TmdsRateChoice::Nvidia);
    let mut sink = sink_with_hf_tmds_limit(300);
    sink.vsdb_max_tmds_mhz = Some(600);
    assert_eq!(sink_limit_mhz(rules, &sink), Some(340));
    sink.hdmi_vsdb = true;
    assert_eq!(sink_limit_mhz(rules, &sink), Some(600));
}

/// The warning says whether the rates were checked at an estimate or not at all.
#[test]
fn a_mode_with_nothing_to_estimate_from_is_not_said_to_be_estimated() {
    let sink = hdmi_sink();
    let source = crate::types::SourceCapabilities::default();
    let cable = crate::CableCapabilities::unconstrained();
    let warned = |rate: u32, clock: Option<u32>| {
        let mut mode = VideoMode::new(1920, 1080, rate, false);
        mode.pixel_clock_khz = clock;
        if rate == 0 {
            mode.refresh_rate = None;
        }
        let candidate = CandidateConfig::new(
            &mode,
            ColorFormat::Rgb444,
            ColorBitDepth::Depth8,
            LinkMode::Tmds,
        );
        let mut estimated = 0;
        let mut unknown = 0;
        ConstraintRule::<Violation>::warnings(
            &PixelClockCheck,
            Inputs::new(&sink, &source, &cable),
            &candidate,
            &mut |warning| match warning {
                Warning::TimingEstimated => estimated += 1,
                Warning::TimingUnknown => unknown += 1,
                _ => panic!("{warning:?}"),
            },
        );
        (estimated, unknown)
    };
    assert_eq!(warned(60, None), (1, 0));
    assert_eq!(warned(60, Some(0)), (1, 0));
    assert_eq!(warned(0, None), (0, 1));
    assert_eq!(warned(0, Some(0)), (0, 1));
    assert_eq!(warned(60, Some(148_500)), (0, 0));
    assert_eq!(warned(0, Some(148_500)), (0, 0));
}

/// The limit is held to the kHz, not in whole megahertz.
#[test]
fn the_pixel_clock_limit_is_held_exactly() {
    let sink = SinkCapabilities {
        max_pixel_clock_mhz: Some(148),
        ..hdmi_sink()
    };
    let refused = |clock_khz| {
        let mut driven = mode(60);
        driven.pixel_clock_khz = Some(clock_khz);
        let candidate = CandidateConfig {
            declarations: unlisted(&driven),
            ..config(&driven)
        };
        let violation: Option<Violation> = PixelClockCheck.check(
            Inputs::new(&sink, &tmds_only_source(), &CableCapabilities::default()),
            &candidate,
        );
        violation.map(|violation| match violation {
            Violation::PixelClockExceeded {
                required_khz,
                limit_khz,
                ..
            } => (required_khz, limit_khz),
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(refused(147_999), None);
    assert_eq!(refused(148_000), None);
    assert_eq!(refused(148_001), Some((148_001, 148_000)));
    assert_eq!(refused(148_999), Some((148_999, 148_000)));
}

/// A mode that states a clock and no refresh rate.
fn rateless() -> VideoMode {
    let mut mode = mode(60);
    mode.refresh_rate = None;
    mode.pixel_clock_khz = Some(148_500);
    mode
}

/// How often [`RefreshRateCheck`] says of `candidate` that its rate is unknown.
fn unknown_rate_warnings(
    sink: &SinkCapabilities<'_>,
    source: &SourceCapabilities,
    rules: &RuleOptions,
    candidate: &CandidateConfig<'_>,
) -> usize {
    let mut seen = 0;
    ConstraintRule::<Violation>::warnings(
        &RefreshRateCheck,
        Inputs::new(sink, source, &CableCapabilities::default()).with_rules(rules),
        candidate,
        &mut |warning| seen += usize::from(warning == Warning::RefreshRateUnknown),
    );
    seen
}

#[test]
fn a_mode_without_a_rate_is_said_not_to_be_held_to_a_range_that_applies() {
    let mode = rateless();
    let unlisted = config(&mode);
    let listed = CandidateConfig {
        declarations: crate::Declarations::of(&mode),
        ..config(&mode)
    };
    let source = tmds_only_source();
    let rules = RuleOptions::new();
    let warned =
        |min, max| unknown_rate_warnings(&range_sink(min, max), &source, &rules, &unlisted);
    assert_eq!(warned(Some(48), Some(62)), 1);
    assert_eq!(warned(Some(48), None), 1);
    assert_eq!(warned(None, Some(62)), 1);
    // No limit stated.
    assert_eq!(warned(None, None), 0);
    // An inverted range that is not applied, and one that is applied all the same.
    assert_eq!(warned(Some(75), Some(50)), 0);
    for applied in [InvertedRange::AsWritten, InvertedRange::SixtyHz] {
        let rules = RuleOptions::new().with_inverted_range(applied);
        let sink = range_sink(Some(75), Some(50));
        assert_eq!(unknown_rate_warnings(&sink, &source, &rules, &unlisted), 1);
    }

    let sink = range_sink(Some(48), Some(62));
    // A listed mode is out of the default scope, and in the scope of all.
    assert_eq!(unknown_rate_warnings(&sink, &source, &rules, &listed), 0);
    let all = RuleOptions::new().with_refresh_rate_scope(RangeLimitScope::All);
    assert_eq!(unknown_rate_warnings(&sink, &source, &all, &listed), 1);
    // The source ignores the range.
    let ignoring = SourceCapabilities {
        quirks: crate::types::source::QuirkFlags::IGNORE_REFRESH_RATE_RANGE,
        ..tmds_only_source()
    };
    assert_eq!(
        unknown_rate_warnings(&sink, &ignoring, &rules, &unlisted),
        0
    );
    // The mode states its rate.
    let rated = self::mode(60);
    let rated = config(&rated);
    assert_eq!(unknown_rate_warnings(&sink, &source, &rules, &rated), 0);
}

/// The warning is on the accepted configuration of a negotiation.
#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn a_negotiated_mode_without_a_rate_carries_the_warning() {
    let listed = [rateless()];
    let mut sink = range_sink(Some(48), Some(62));
    sink.modes = crate::SinkModes::listed(&listed);
    sink.color_capabilities.rgb444 = display_types::ColorBitDepths::BPC_8;
    let source = source_with_tmds_limit(600_000);
    let cable = CableCapabilities::unconstrained();
    let carried = |rules: &RuleOptions| {
        let inputs = Inputs::new(&sink, &source, &cable).with_rules(rules);
        let configs = crate::NegotiatorBuilder::default()
            .negotiate(inputs)
            .configs;
        assert_eq!(configs.len(), 1);
        configs[0]
            .warnings
            .iter()
            .any(|warning| *warning == Warning::RefreshRateUnknown)
    };
    assert!(!carried(&RuleOptions::new()));
    assert!(carried(
        &RuleOptions::new().with_refresh_rate_scope(RangeLimitScope::All)
    ));
}

use display_types::{ColorFormat, FrlRate, RefreshRate, Scan, SinkInterface};

use super::*;
use crate::resolver::tests::{Recorded, resolved};
use crate::types::sink::hdmi_sink;
use crate::types::{
    CableCapabilities, RuleOptions, SignalRequest, SinkCapabilities, SourceCapabilities,
};

const TMDS: LinkMode = LinkMode::Tmds;

/// What `possible` says of a configuration.
type Outcome = Result<(u16, u16), VrrObstacle>;

/// An HDMI sink whose Forum block states this range.
fn sink(minimum: u8, maximum: Option<u16>) -> SinkCapabilities<'static> {
    let mut forum = ForumFacts::new();
    forum.vrr_min_hz = Some(minimum);
    forum.vrr_max_hz = maximum;
    hdmi_sink().with_forum(Some(forum))
}

/// [`sink`] with range limits.
fn limited(
    minimum: u8,
    maximum: Option<u16>,
    limits: (Option<u16>, Option<u16>),
) -> SinkCapabilities<'static> {
    sink(minimum, maximum)
        .with_min_v_rate(limits.0)
        .with_max_v_rate(limits.1)
}

/// A 1080p mode of 1125 lines at `numer / denom` Hz.
fn fraction(numer: u32, denom: u32) -> VideoMode {
    let mut mode = VideoMode::new(1920, 1080, 60u16, false);
    mode.refresh_rate = Some(RefreshRate::fractional(numer, denom));
    mode.v_blank = Some(45);
    mode
}

fn at(hertz: u32) -> VideoMode {
    fraction(hertz, 1)
}

/// The outcome for `mode` on `link` under `rules`, from a source that states `source`.
fn outcome_from(
    source: Support<SourceVrr>,
    sink: &SinkCapabilities<'_>,
    mode: &VideoMode,
    link: LinkMode,
    rules: &RuleOptions,
) -> Outcome {
    let source = SourceCapabilities::default().with_vrr(source);
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(sink, &source, &cable).with_rules(rules);
    possible(inputs, mode, link).map(|range| (range.min_hz, range.max_hz))
}

/// [`outcome_from`] a source of which nothing is known, on TMDS.
fn outcome(sink: &SinkCapabilities<'_>, mode: &VideoMode, rules: &RuleOptions) -> Outcome {
    outcome_from(Support::Unknown, sink, mode, TMDS, rules)
}

/// [`outcome`] with the default settings.
fn by_default(sink: &SinkCapabilities<'_>, mode: &VideoMode) -> Outcome {
    outcome(sink, mode, &RuleOptions::new())
}

/// The outcome from a source whose frames have at most `lines` lines.
fn stretching_to(
    lines: u32,
    sink: &SinkCapabilities<'_>,
    mode: &VideoMode,
    rules: &RuleOptions,
) -> Outcome {
    let source = Support::Yes(SourceVrr::new(Some(lines)));
    outcome_from(source, sink, mode, TMDS, rules)
}

fn rules() -> RuleOptions {
    RuleOptions::new()
}

#[test]
fn a_dvi_sink_a_source_without_vrr_and_a_sink_without_a_minimum_have_none() {
    let mode = at(60);
    let good = sink(40, Some(120));
    let mut dvi = good;
    dvi.interface = SinkInterface::Dvi;
    assert_eq!(by_default(&dvi, &mode), Err(VrrObstacle::Dvi));
    let from = |source| outcome_from(source, &good, &mode, TMDS, &rules());
    assert_eq!(from(Support::No), Err(VrrObstacle::Source));
    assert_eq!(from(Support::Unknown), Ok((40, 60)));
    assert_eq!(from(Support::Yes(SourceVrr::default())), Ok((40, 60)));

    let none = Err(VrrObstacle::NoRange);
    assert_eq!(by_default(&hdmi_sink(), &mode), none);
    assert_eq!(by_default(&sink(0, Some(120)), &mode), none);
    let mut unstated = ForumFacts::new();
    unstated.vrr_max_hz = Some(120);
    assert_eq!(
        by_default(&hdmi_sink().with_forum(Some(unstated)), &mode),
        none
    );
    assert_eq!(by_default(&sink(1, Some(120)), &mode), Ok((1, 60)));
}

#[test]
fn values_out_of_the_usual_range_are_judged_by_the_setting() {
    use VrrRangeValues::{AsStated, UsualAndStated, UsualOnly};
    let mode = at(60);
    let refused = Err(VrrObstacle::RangeValues);
    // Minimum, maximum, then what each value of the setting gives.
    for (minimum, maximum, expected) in [
        (48, Some(120), [Ok((48, 60)); 3]),
        (49, Some(120), [Ok((49, 60)), refused, refused]),
        (40, Some(100), [Ok((40, 60)); 3]),
        (40, Some(99), [Ok((40, 60)), refused, refused]),
        (40, Some(1), [Ok((40, 60)), refused, refused]),
        (40, Some(0), [Ok((40, 60)), Ok((40, 60)), refused]),
        (40, None, [Ok((40, 60)), Ok((40, 60)), refused]),
    ] {
        let found = [AsStated, UsualOnly, UsualAndStated].map(|setting| {
            let rules = rules().with_vrr_range_values(setting);
            outcome(&sink(minimum, maximum), &mode, &rules)
        });
        assert_eq!(found, expected, "{minimum} {maximum:?}");
    }
}

#[test]
fn a_tmds_link_has_vrr_unless_only_frl_gives_it() {
    let frl = LinkMode::Frl {
        rate: FrlRate::Rate6Gbps4Lanes,
        dsc: None,
    };
    let (sink, mode) = (sink(40, Some(120)), at(60));
    let frl_only = rules().with_vrr_on_tmds(VrrOnTmds::FrlOnly);
    let on = |link, rules: RuleOptions| outcome_from(Support::Unknown, &sink, &mode, link, &rules);
    assert_eq!(on(TMDS, rules()), Ok((40, 60)));
    assert_eq!(on(frl, rules()), Ok((40, 60)));
    assert_eq!(on(TMDS, frl_only), Err(VrrObstacle::TmdsLink));
    assert_eq!(on(frl, frl_only), Ok((40, 60)));
}

#[test]
fn an_interlaced_mode_is_refused_by_default_and_one_below_720_lines_by_the_setting() {
    let sink = sink(40, Some(120));
    let mut interlaced = at(60);
    interlaced.scan = VideoMode::new(1920, 1080, 60u16, true).scan;
    assert_eq!(by_default(&sink, &interlaced), Err(VrrObstacle::Interlaced));
    let permitted = rules().with_vrr_interlaced(VrrInterlaced::Permitted);
    assert_eq!(outcome(&sink, &interlaced, &permitted), Ok((40, 60)));

    let lines = |height| {
        let mut mode = at(60);
        mode.height = height;
        mode
    };
    let refused = rules().with_vrr_below_720_lines(VrrBelow720Lines::Refused);
    assert_eq!(outcome(&sink, &lines(720), &refused), Ok((40, 60)));
    assert_eq!(
        outcome(&sink, &lines(719), &refused),
        Err(VrrObstacle::FewLines)
    );
    assert_eq!(by_default(&sink, &lines(720)), Ok((40, 60)));
    assert_eq!(by_default(&sink, &lines(719)), Ok((40, 60)));
}

#[test]
fn a_rate_below_50_hz_is_refused_by_the_setting() {
    let sink = sink(30, Some(120));
    let refused = rules().with_vrr_below_50_hz(VrrBelow50Hz::Refused);
    assert_eq!(outcome(&sink, &at(50), &refused), Ok((30, 50)));
    let just_below = fraction(50_000, 1001);
    assert_eq!(
        outcome(&sink, &just_below, &refused),
        Err(VrrObstacle::LowRate)
    );
    assert_eq!(by_default(&sink, &just_below), Ok((30, 50)));
}

#[test]
fn a_mode_without_a_rate_has_no_range() {
    let mut mode = at(60);
    mode.refresh_rate = None;
    assert_eq!(
        by_default(&sink(40, Some(120)), &mode),
        Err(VrrObstacle::NoRate)
    );
}

#[test]
fn the_rate_has_to_reach_the_minimum_or_by_the_setting_be_above_it() {
    let sink = sink(48, Some(120));
    let above = rules().with_vrr_at_minimum(VrrAtMinimum::Refused);
    let refused = Err(VrrObstacle::AtMinimum);
    assert_eq!(by_default(&sink, &at(47)), refused);
    assert_eq!(by_default(&sink, &at(48)), Ok((48, 48)));
    assert_eq!(by_default(&sink, &at(49)), Ok((48, 49)));
    assert_eq!(outcome(&sink, &at(47), &above), refused);
    assert_eq!(outcome(&sink, &at(48), &above), refused);
    assert_eq!(outcome(&sink, &at(49), &above), Ok((48, 49)));
    // In whole hertz: 48/1.001 Hz is 48.
    let near = fraction(48_000, 1001);
    assert_eq!(by_default(&sink, &near), Ok((48, 48)));
    assert_eq!(outcome(&sink, &near, &above), refused);
}

#[test]
fn a_rate_above_the_maximum_is_refused_by_the_setting() {
    let sink = sink(40, Some(120));
    let refused = rules().with_vrr_above_maximum(VrrAboveMaximum::Refused);
    assert_eq!(outcome(&sink, &at(119), &refused), Ok((40, 119)));
    assert_eq!(outcome(&sink, &at(120), &refused), Ok((40, 120)));
    assert_eq!(
        outcome(&sink, &at(121), &refused),
        Err(VrrObstacle::AboveMaximum)
    );
    assert_eq!(by_default(&sink, &at(120)), Ok((40, 120)));
    assert_eq!(by_default(&sink, &at(121)), Ok((40, 121)));
}

#[test]
fn rates_are_compared_with_the_maximum_in_whole_hertz() {
    let refused = rules().with_vrr_above_maximum(VrrAboveMaximum::Refused);
    let up_to = |maximum| sink(40, Some(maximum));
    assert_eq!(
        outcome(&up_to(120), &fraction(120_000, 1001), &refused),
        Ok((40, 120))
    );
    assert_eq!(
        outcome(&up_to(144), &fraction(144_028, 1000), &refused),
        Ok((40, 144))
    );
    let limits = limited(40, None, (None, Some(60)));
    let from_limits = refused.with_vrr_no_maximum(VrrNoMaximum::RangeLimits);
    let found = outcome(&limits, &fraction(60_000, 1001), &from_limits);
    assert_eq!(found, Ok((40, 60)));
}

#[test]
fn over_10_hz_is_measured_to_the_maximum_or_else_the_rate() {
    let narrow = Err(VrrObstacle::Narrow);
    // Without a maximum, to the rate.
    assert_eq!(by_default(&sink(40, None), &at(50)), narrow);
    assert_eq!(by_default(&sink(40, None), &at(51)), Ok((40, 51)));
    // With one, to it, whatever the rate.
    let from_limits = rules().with_vrr_no_maximum(VrrNoMaximum::RangeLimits);
    let up_to = |maximum| limited(40, None, (None, Some(maximum)));
    assert_eq!(outcome(&up_to(50), &at(45), &from_limits), narrow);
    assert_eq!(outcome(&up_to(51), &at(45), &from_limits), Ok((40, 45)));
    assert_eq!(by_default(&sink(40, Some(100)), &at(45)), Ok((40, 45)));
}

#[test]
fn the_110_percent_margin_is_of_the_exact_rate_and_none_tests_nothing() {
    let sink = sink(40, None);
    let percent = rules().with_vrr_margin(VrrMargin::Rate110Percent);
    assert_eq!(outcome(&sink, &at(44), &percent), Ok((40, 44)));
    let under = fraction(43_999, 1000);
    assert_eq!(outcome(&sink, &under, &percent), Err(VrrObstacle::Narrow));
    let none = rules().with_vrr_margin(VrrMargin::None);
    assert_eq!(outcome(&sink, &at(41), &none), Ok((40, 41)));
}

/// Where two conditions that follow each other both fail, the first is reported.
#[test]
fn the_first_condition_that_fails_is_reported() {
    let good = sink(40, Some(120));
    let mut dvi = good;
    dvi.interface = SinkInterface::Dvi;
    let without = |sink: &SinkCapabilities<'_>, mode: &VideoMode, rules: &RuleOptions| {
        outcome_from(Support::No, sink, mode, TMDS, rules)
    };
    assert_eq!(without(&dvi, &at(60), &rules()), Err(VrrObstacle::Dvi));
    assert_eq!(
        without(&hdmi_sink(), &at(60), &rules()),
        Err(VrrObstacle::Source)
    );

    let usual = rules().with_vrr_range_values(VrrRangeValues::UsualOnly);
    assert_eq!(
        outcome(&sink(0, Some(50)), &at(60), &usual),
        Err(VrrObstacle::NoRange)
    );

    let frl_only = usual.with_vrr_on_tmds(VrrOnTmds::FrlOnly);
    assert_eq!(
        outcome(&sink(49, Some(120)), &at(60), &frl_only),
        Err(VrrObstacle::RangeValues)
    );

    let mut interlaced = at(60);
    interlaced.scan = VideoMode::new(1920, 1080, 60u16, true).scan;
    assert_eq!(
        outcome(&good, &interlaced, &frl_only),
        Err(VrrObstacle::TmdsLink)
    );

    let mut small = interlaced.clone();
    small.height = 480;
    assert_eq!(by_default(&good, &small), Err(VrrObstacle::Interlaced));

    let few = rules().with_vrr_below_720_lines(VrrBelow720Lines::Refused);
    let mut unrated = at(60);
    unrated.height = 480;
    unrated.refresh_rate = None;
    assert_eq!(outcome(&good, &unrated, &few), Err(VrrObstacle::FewLines));

    let low = few.with_vrr_below_50_hz(VrrBelow50Hz::Refused);
    let mut slow = at(24);
    slow.height = 480;
    assert_eq!(outcome(&good, &slow, &low), Err(VrrObstacle::FewLines));
    assert_eq!(outcome(&good, &at(24), &low), Err(VrrObstacle::LowRate));

    // The maximum is below the minimum, and the rate between them.
    let from_limits = rules()
        .with_vrr_no_maximum(VrrNoMaximum::RangeLimits)
        .with_vrr_above_maximum(VrrAboveMaximum::Refused);
    let crossed = limited(48, None, (None, Some(40)));
    assert_eq!(
        outcome(&crossed, &at(45), &from_limits),
        Err(VrrObstacle::AtMinimum)
    );

    let narrow = limited(48, None, (None, Some(50)));
    assert_eq!(
        outcome(&narrow, &at(60), &from_limits),
        Err(VrrObstacle::AboveMaximum)
    );
}

#[test]
fn the_sources_longest_frame_raises_the_minimum() {
    let (sink, mode) = (sink(40, Some(120)), at(60));
    // 1125 lines at 60 Hz.
    for (lines, lowest) in [
        (2250, 40),
        (1688, 40),
        (1687, 41),
        (1501, 45),
        (1500, 45),
        // Above the rate, which the minimum does not pass.
        (1000, 60),
        // No limit.
        (0, 40),
    ] {
        let found = stretching_to(lines, &sink, &mode, &rules());
        assert_eq!(found, Ok((lowest, 60)), "{lines}");
    }
    let mut untimed = mode;
    untimed.v_blank = None;
    assert_eq!(stretching_to(1500, &sink, &untimed, &rules()), Ok((40, 60)));
    // 59.94 Hz over 1500 lines is 44.96 Hz.
    let found = stretching_to(1500, &sink, &fraction(60_000, 1001), &rules());
    assert_eq!(found, Ok((45, 60)));
}

#[test]
fn the_largest_values_are_held_at_what_a_range_holds() {
    let mut mode = at(u32::MAX);
    mode.height = u16::MAX;
    mode.v_blank = Some(u16::MAX);
    mode.v_border = u8::MAX;
    mode.scan = Scan::Interlaced(display_types::FieldRule::SecondFieldLonger);
    let rules = rules().with_vrr_interlaced(VrrInterlaced::Permitted);
    let sink = sink(40, None);
    let found = stretching_to(1, &sink, &mode, &rules);
    assert_eq!(found, Ok((u16::MAX, u16::MAX)));
    // The most lines a source can state raise nothing at 60 Hz.
    let found = stretching_to(u32::MAX, &sink, &at(60), &rules);
    assert_eq!(found, Ok((40, 60)));
}

#[test]
fn halving_at_double_gives_the_blocks_minimum_past_the_sources_limit() {
    let halved = rules().with_vrr_minimum(VrrMinimum::HalvedAtDouble);
    let sink60 = sink(60, Some(120));
    // At 120 Hz a frame of 1500 lines gives 90 Hz.
    assert_eq!(
        stretching_to(1500, &sink60, &at(120), &rules()),
        Ok((90, 120))
    );
    assert_eq!(
        stretching_to(1500, &sink60, &at(120), &halved),
        Ok((60, 120))
    );
    assert_eq!(by_default(&sink60, &at(120)), Ok((60, 120)));
    assert_eq!(outcome(&sink60, &at(120), &halved), Ok((60, 120)));
    // To 0.1 Hz: 119.95 rounds to 120.0, 119.949 and 119.88 do not.
    for (mode, lowest) in [
        (fraction(11995, 100), 60),
        (fraction(119_949, 1000), 90),
        (fraction(120_000, 1001), 90),
    ] {
        let found = stretching_to(1500, &sink60, &mode, &halved);
        assert_eq!(found, Ok((lowest, 120)), "{:?}", mode.refresh_rate);
    }
    // A rate that is not the maximum, and a maximum that is not double the minimum.
    assert_eq!(
        stretching_to(1500, &sink60, &at(100), &halved),
        Ok((75, 100))
    );
    assert_eq!(
        stretching_to(1500, &sink(60, Some(121)), &at(121), &halved),
        Ok((91, 121))
    );
    // The maximum of the range limits doubles too.
    let from_limits = halved.with_vrr_no_maximum(VrrNoMaximum::RangeLimits);
    let limits = limited(60, None, (None, Some(120)));
    assert_eq!(
        stretching_to(1500, &limits, &at(120), &from_limits),
        Ok((60, 120))
    );
}

#[test]
fn dividing_by_the_ratio_can_fall_below_the_minimum_and_the_sources_limit() {
    let divided = rules().with_vrr_minimum(VrrMinimum::DividedByRatio);
    // 144 / 48 and 144 / 40 both go 3 times; 100 / 48 twice.
    for (minimum, maximum, mode, lowest, rate) in [
        (48, 144, at(144), 48, 144),
        (48, 144, at(120), 40, 120),
        (40, 144, at(144), 48, 144),
        (40, 144, at(120), 40, 120),
        (48, 144, fraction(120_000, 1001), 40, 120),
        (48, 144, at(100), 33, 100),
        (48, 100, at(99), 50, 99),
    ] {
        let found = stretching_to(1200, &sink(minimum, Some(maximum)), &mode, &divided);
        assert_eq!(found, Ok((lowest, rate)), "{minimum} {maximum} {rate}");
    }
    // Without a usable maximum, the declared minimum and the source's limit stand.
    let from_limits = divided.with_vrr_no_maximum(VrrNoMaximum::RangeLimits);
    for maximum in [None, Some(99)] {
        let sink = limited(40, maximum, (None, Some(144)));
        for rules in [divided, from_limits] {
            let found = stretching_to(1500, &sink, &at(120), &rules);
            assert_eq!(found, Ok((90, 120)), "{maximum:?}");
        }
    }
    // A maximum equal to the minimum goes once; one below it divides nothing.
    let any = divided
        .with_vrr_above_maximum(VrrAboveMaximum::Permitted)
        .with_vrr_margin(VrrMargin::None);
    assert_eq!(
        outcome(&sink(100, Some(100)), &at(240), &any),
        Ok((240, 240))
    );
    assert_eq!(
        outcome(&sink(120, Some(100)), &at(240), &any),
        Ok((120, 240))
    );
}

#[test]
fn a_block_without_a_usable_maximum_takes_the_range_limits_by_the_setting() {
    let from_limits = rules()
        .with_vrr_no_maximum(VrrNoMaximum::RangeLimits)
        .with_vrr_above_maximum(VrrAboveMaximum::Refused);
    let above = Err(VrrObstacle::AboveMaximum);
    let ok = Ok((40, 90));
    // Range limits, then the outcome at 90 Hz.
    for (limits, expected) in [
        ((Some(50), Some(75)), above),
        ((None, Some(75)), above),
        ((Some(75), Some(75)), above),
        ((Some(76), Some(75)), ok),
        ((Some(50), None), ok),
        ((None, Some(0)), ok),
        ((Some(50), Some(90)), ok),
    ] {
        for maximum in [None, Some(0), Some(99)] {
            let sink = limited(40, maximum, limits);
            let found = outcome(&sink, &at(90), &from_limits);
            assert_eq!(found, expected, "{limits:?} {maximum:?}");
            assert_eq!(by_default(&sink, &at(90)), ok);
        }
    }
    // A usable maximum of the block stands.
    let stated = limited(40, Some(100), (None, Some(75)));
    assert_eq!(outcome(&stated, &at(90), &from_limits), ok);
}

#[test]
fn the_default_resolver_permits_the_range() {
    let mut record = Recorded::default();
    let mode = at(60);
    let config = resolved(
        &sink(40, Some(120)),
        &mode,
        ColorFormat::Rgb444,
        &mut record,
    );
    assert_eq!(config.vrr, Vrr::Permitted(VrrRange::new(40, 60)));
    let config = resolved(&hdmi_sink(), &mode, ColorFormat::Rgb444, &mut record);
    assert_eq!(config.vrr, Vrr::No);
    assert!(record.warnings.is_empty());
}

/// What `derive` gives for a sink at `mode`, asked or not, with what it records.
fn derived(sink: &SinkCapabilities<'_>, mode: &VideoMode, asked: bool) -> (Vrr, Recorded) {
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let request = SignalRequest::new().with_vrr(asked);
    let inputs = Inputs::new(sink, &source, &cable).with_request(&request);
    let mut record = Recorded::default();
    let value = derive::<Warning>(inputs, mode, TMDS, &mut record);
    (value, record)
}

#[test]
fn a_range_is_enabled_where_asked_for_and_permitted_where_not() {
    let sink = sink(40, Some(120));
    let range = VrrRange::new(40, 60);
    for (asked, value, reason) in [
        (true, Vrr::Enabled(range), VrrReason::Requested),
        (false, Vrr::Permitted(range), VrrReason::NotRequested),
    ] {
        let (found, record) = derived(&sink, &at(60), asked);
        assert_eq!(found, value);
        assert!(record.warnings.is_empty());
        assert_eq!(record.derived, [Derived::Vrr { value, reason }]);
    }
}

#[test]
fn a_refusal_is_warned_of_where_asked_for_and_traced_where_there_is_a_range() {
    let value = Vrr::No;
    let step = |why| Derived::Vrr {
        value,
        reason: VrrReason::Refused(why),
    };
    // A sink with a range: a step either way, a warning where asked for.
    let below = sink(63, Some(120));
    for asked in [true, false] {
        let (found, record) = derived(&below, &at(60), asked);
        assert_eq!(found, value);
        assert_eq!(record.derived, [step(VrrObstacle::AtMinimum)]);
        match record.warnings[..] {
            [Warning::VrrNotPossible { why }] if asked => {
                assert_eq!(why, VrrObstacle::AtMinimum);
            }
            [] if !asked => {}
            _ => panic!("{asked}: {:?}", record.warnings),
        }
    }
    // A sink without one: nothing unless asked for.
    for sink in [hdmi_sink(), sink(0, Some(120))] {
        let (_, record) = derived(&sink, &at(60), false);
        assert!(record.warnings.is_empty() && record.derived.is_empty());
        let (_, record) = derived(&sink, &at(60), true);
        assert_eq!(record.derived, [step(VrrObstacle::NoRange)]);
        assert!(matches!(
            record.warnings[..],
            [Warning::VrrNotPossible {
                why: VrrObstacle::NoRange
            }]
        ));
    }
}

use super::*;
use display_types::cea861::vic_to_mode;
use display_types::{ModeMatchExt, RefreshRate, StereoMode, TypeIxStereoMode};

/// The mode of `vic`.
fn vic(vic: u8) -> VideoMode {
    vic_to_mode(vic).expect("a VIC with a timing")
}

/// VIC 2's timing with its exact rate, as a detailed timing states it: 59.94 Hz beside the
/// table's 60.
fn exact_vic_2() -> VideoMode {
    let mut mode = vic(2);
    mode.refresh_rate = Some(RefreshRate::fractional(27_000_000, 858 * 525));
    mode
}

/// `mode` with `change` made to it.
fn changed(mode: &VideoMode, change: impl FnOnce(&mut VideoMode)) -> VideoMode {
    let mut mode = mode.clone();
    change(&mut mode);
    mode
}

/// The differences of `a` and `b`, the same in both orders.
fn differences(a: &VideoMode, b: &VideoMode) -> Option<TimingFields> {
    let apart = SameTiming.differences(a, b);
    assert_eq!(SameTiming.differences(b, a), apart);
    apart
}

#[test]
fn a_clock_and_blanking_that_agree_fix_the_rate() {
    assert_eq!(
        ExactTiming.differences(&vic(2), &exact_vic_2()),
        Some(TimingFields::REFRESH_RATE)
    );
    assert_eq!(differences(&vic(2), &exact_vic_2()), None);
}

/// Without the blanking, the clock alone fixes no rate.
#[test]
fn a_rate_is_compared_where_a_blanking_is_not_stated() {
    let strips: [fn(&mut VideoMode); 2] = [|m| m.h_blank = None, |m| m.v_blank = None];
    for strip in strips {
        for (a, b) in [
            (changed(&vic(2), strip), exact_vic_2()),
            (vic(2), changed(&exact_vic_2(), strip)),
        ] {
            assert_eq!(differences(&a, &b), Some(TimingFields::REFRESH_RATE));
        }
    }
}

/// 59.94 and 60 Hz at their own clocks are two modes.
#[test]
fn two_clocks_are_two_modes() {
    let slower = changed(&vic(16), |m| {
        m.pixel_clock_khz = Some(148_350);
        m.refresh_rate = Some(RefreshRate::fractional(148_350_000, 2200 * 1125));
    });
    assert_eq!(
        differences(&vic(16), &slower),
        Some(TimingFields::REFRESH_RATE | TimingFields::PIXEL_CLOCK)
    );
}

/// The rate stays a difference where anything else differs too.
#[test]
fn another_porch_keeps_the_rate_apart() {
    let other = changed(&exact_vic_2(), |m| m.h_front_porch += 1);
    assert_eq!(
        differences(&vic(2), &other),
        Some(TimingFields::REFRESH_RATE | TimingFields::H_FRONT_PORCH)
    );
}

/// Without a clock on one side the rate is compared to the hertz, as `ExactTiming` does.
#[test]
fn a_mode_without_a_timing_matches_by_the_whole_hertz() {
    let sized = VideoMode::new(1920, 1080, 60u32, false);
    assert!(SameTiming.same(&sized, &vic(16)));
    let other = VideoMode::new(1920, 1080, 50u32, false);
    assert_eq!(
        differences(&other, &vic(16)),
        Some(TimingFields::REFRESH_RATE)
    );
    assert_eq!(
        differences(&other, &sized),
        Some(TimingFields::REFRESH_RATE)
    );
}

/// 480i listed 720 wide at 13.5 MHz is the 1440-wide VIC 6.
#[test]
fn the_two_forms_of_a_repeated_mode_are_one() {
    let repeated = vic(6);
    let unrepeated = changed(&repeated, |m| {
        m.width = 720;
        m.h_front_porch /= 2;
        m.h_sync_width /= 2;
        m.h_blank = m.h_blank.map(|blank| blank / 2);
        m.pixel_clock_khz = m.pixel_clock_khz.map(|clock| clock / 2);
    });
    assert!(ExactTiming.differences(&repeated, &unrepeated).is_some());
    assert_eq!(differences(&repeated, &unrepeated), None);
}

#[test]
fn the_rule_names_itself() {
    assert_eq!(
        SameTiming.kind(),
        MatchKind::Custom(PolicyName::try_new("same-timing"))
    );
}

/// A stereo timing and one that is not are two modes, under the flag of the field that makes
/// the one stereo, also where `ExactTiming` compares neither.
#[test]
fn a_stereo_timing_and_a_plain_one_are_two_modes() {
    let plain = vic(16);
    let type_ix = plain.clone().with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let fields = changed(&plain, |mode| {
        mode.stereo = StereoMode::FieldSequentialRightFirst;
    });
    let untimed = VideoMode::new(1920, 1080, 60u32, false);
    for other in [&plain, &untimed] {
        assert_eq!(
            differences(other, &type_ix),
            Some(TimingFields::TYPE_IX_STEREO)
        );
        assert_eq!(differences(other, &fields), Some(TimingFields::STEREO));
    }
    // Two stereo timings are not told apart by being stereo.
    let both = untimed
        .clone()
        .with_type_ix_stereo(TypeIxStereoMode::Stereo);
    assert_eq!(differences(&type_ix, &both), None);
    // With another difference, both are named.
    let wider = changed(&type_ix, |mode| mode.h_front_porch += 1);
    assert_eq!(
        differences(&plain, &wider),
        Some(TimingFields::H_FRONT_PORCH | TimingFields::TYPE_IX_STEREO)
    );
}

/// A mode that is not stereo, though it says something of stereo, is one with a plain one.
#[test]
fn a_mode_that_can_be_used_as_mono_is_not_stereo() {
    for stated in [TypeIxStereoMode::MonoOrStereoByUser, TypeIxStereoMode::Mono] {
        let mode = vic(16).with_type_ix_stereo(stated);
        assert_eq!(differences(&vic(16), &mode), None, "{stated:?}");
    }
}

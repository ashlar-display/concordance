use super::*;
use crate::enumerator::SameTiming;
use display_types::cea861::vic_to_mode;
use display_types::{
    DtdArea, ModeMatchExt, ModeSource, PictureAspect, RefreshRate, TypeIxStereoMode, Vic,
};

/// The mode of `vic`.
fn vic(vic: u8) -> VideoMode {
    vic_to_mode(vic).expect("a VIC with a timing")
}

/// 1920x1080 at `rate` with no timing: what the preferences are asked for.
fn untimed(rate: u32) -> VideoMode {
    VideoMode::new(1920, 1080, rate, false)
}

/// A declaration with a timing, told apart by its clock.
fn declared(rate: impl Into<RefreshRate>, clock: u32) -> VideoMode {
    let mut mode = VideoMode::new(1920, 1080, rate, false);
    mode.pixel_clock_khz = Some(clock);
    mode
}

fn svd(vic: u8) -> Option<ModeSource> {
    Some(ModeSource::Svd {
        block: 1,
        index: 0,
        vic: Vic::new(vic.into()),
    })
}

fn dtd() -> Option<ModeSource> {
    Some(ModeSource::Dtd {
        block: 0,
        area: DtdArea::Descriptors,
        index: 0,
    })
}

/// The clock `mode` takes from `listed`.
fn taken(mode: &VideoMode, listed: &[VideoMode]) -> Option<u32> {
    declared_timing(mode, listed.iter()).and_then(|mode| mode.pixel_clock_khz)
}

/// Asserts that `mode` takes the timing of `first` whichever of the two is listed first.
fn assert_preferred(mode: &VideoMode, first: VideoMode, second: VideoMode) {
    let wanted = first.pixel_clock_khz;
    assert_ne!(wanted, second.pixel_clock_khz);
    assert_eq!(taken(mode, &[first.clone(), second.clone()]), wanted);
    assert_eq!(taken(mode, &[second, first]), wanted);
}

#[test]
fn a_timing_at_the_exact_rate_comes_first() {
    let slower = RefreshRate::fractional(60_000, 1001);
    let mode = VideoMode::new(1920, 1080, slower, false);
    // The other is not stereo, of the VIC carried, and a DTD.
    let mut other = declared(60u32, 148_500);
    other.source = dtd();
    let exact = declared(slower, 148_352).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    assert_preferred(&mode, exact, other);
}

#[test]
fn then_a_2d_one_for_a_2d_mode() {
    let mut mode = untimed(60);
    mode.source = svd(16);
    let mut stereo = declared(60u32, 148_500).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    stereo.source = svd(16);
    assert_preferred(&mode, declared(60u32, 100_000), stereo);
}

/// A stereo mode has no such preference: the VIC it carries decides next.
#[test]
fn a_stereo_mode_prefers_neither() {
    let mut mode = untimed(60).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    mode.source = svd(16);
    let mut stereo = declared(60u32, 148_500).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    stereo.source = svd(16);
    assert_preferred(&mode, stereo, declared(60u32, 100_000));
    let mut plain = declared(60u32, 100_000);
    plain.source = svd(16);
    let mut stereo = declared(60u32, 148_500).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    stereo.source = dtd();
    assert_preferred(&mode, plain, stereo);
}

#[test]
fn then_one_of_the_vic_carried() {
    let mut mode = untimed(60);
    mode.source = svd(16);
    let mut carried = declared(60u32, 148_500);
    carried.source = svd(16);
    let mut detailed = declared(60u32, 100_000);
    detailed.source = dtd();
    assert_preferred(&mode, carried, detailed.clone());

    // A mode that carries no VIC prefers none.
    let mut other = declared(60u32, 148_500);
    other.source = svd(16);
    assert_preferred(&untimed(60), detailed, other);
}

#[test]
fn then_the_first_by_detail_order() {
    let mut detailed = declared(60u32, 100_000);
    detailed.source = dtd();
    let mut listed = declared(60u32, 148_500);
    listed.source = svd(16);
    assert_preferred(&untimed(60), detailed, listed);
    // Ranked alike, the list's order.
    let two = [declared(60u32, 1), declared(60u32, 2)];
    assert_eq!(taken(&untimed(60), &two), Some(1));
}

#[test]
fn a_declaration_without_a_timing_gives_none() {
    assert_eq!(declared_timing(&untimed(60), [untimed(60)].iter()), None);
}

/// The timing is the declaration's; what the mode says of itself is kept.
#[test]
fn a_mode_keeps_what_it_says_of_itself() {
    let mut mode = untimed(60);
    mode.source = svd(16);
    mode.y420 = true;
    mode.picture_aspect = Some(PictureAspect::R4_3);
    let mode = mode.with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let listed = vic(16);
    let timed = declared_timing(&mode, [listed.clone()].iter()).expect("a timing");
    let mut wanted = listed.clone();
    wanted.source = mode.source;
    wanted.y420 = true;
    wanted.picture_aspect = Some(PictureAspect::R4_3);
    wanted.type_ix_stereo = mode.type_ix_stereo;
    assert_eq!(timed, wanted);

    // A mode that states no aspect takes the declaration's.
    let timed = declared_timing(&untimed(60), [listed.clone()].iter()).expect("a timing");
    assert_eq!(timed.picture_aspect, listed.picture_aspect);
}

fn never(_: &VideoMode, _: &VideoMode) -> bool {
    false
}

fn checked(listed: &[VideoMode], mode: &VideoMode) -> Option<VideoMode> {
    checked_mode(SinkModes::listed(listed), None, mode, &never)
}

#[test]
fn a_mode_with_a_timing_is_checked_as_it_is() {
    assert_eq!(checked(&[vic(16)], &vic(16)), None);
}

/// 480i as listed 720 wide.
fn narrow_480i() -> VideoMode {
    let mut mode = vic(6);
    mode.width = 720;
    mode.h_front_porch /= 2;
    mode.h_sync_width /= 2;
    mode.h_blank = mode.h_blank.map(|blank| blank / 2);
    mode.pixel_clock_khz = Some(13_500);
    mode
}

/// It is checked 1440 wide, its clock doubled.
#[test]
fn an_unrepeated_form_is_checked_repeated() {
    let form = checked(&[], &narrow_480i()).expect("widened");
    assert_eq!((form.width, form.pixel_clock_khz), (1440, Some(27_000)));
}

/// A mode that takes its timing from a declaration is widened after. One with no timing has
/// no repeated form and no VIC to be listed by, so only the rule can find it a declaration.
#[test]
fn a_timing_taken_from_a_declaration_is_repeated_too() {
    let listed = [narrow_480i()];
    let rate = listed[0].refresh_rate.expect("a rate");
    let bare = VideoMode::new(720, 480, rate, true);
    assert_eq!(checked(&listed, &bare), None);
    let one = |_: &VideoMode, _: &VideoMode| true;
    let form = checked_mode(SinkModes::listed(&listed), None, &bare, &one).expect("a timing");
    assert_eq!((form.width, form.pixel_clock_khz), (1440, Some(27_000)));
}

/// The timing is taken from the declarations that match, and no other.
#[test]
fn a_mode_without_a_timing_takes_a_matching_declarations() {
    let same = |a: &VideoMode, b: &VideoMode| SameTiming.same(a, b);
    let taken = |listed: &[VideoMode]| {
        checked_mode(SinkModes::listed(listed), None, &untimed(60), &same)
            .and_then(|mode| mode.pixel_clock_khz)
    };
    assert_eq!(taken(&[vic(16)]), Some(148_500));
    assert_eq!(taken(&[vic(4)]), None);
    assert_eq!(taken(&[]), None);
}

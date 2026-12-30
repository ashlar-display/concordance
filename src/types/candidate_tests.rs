use super::*;
use display_types::VideoMode;

#[test]
fn new_matches_struct_literal() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let via_new = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        display_types::LinkMode::Tmds,
    );
    let via_literal = CandidateConfig {
        mode: &mode,
        declarations: crate::Declarations::of(&mode),
        color_encoding: ColorFormat::Rgb444,
        bit_depth: ColorBitDepth::Depth8,
        link: display_types::LinkMode::Tmds,
        widened_repetition: None,
    };
    assert_eq!(via_new, via_literal);
}

/// A serialized candidate lists its declarations as modes.
#[cfg(feature = "serde")]
#[test]
fn declarations_serialize_as_a_list_of_modes() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        display_types::LinkMode::Tmds,
    );
    let json = serde_json::to_value(&candidate).unwrap();
    assert_eq!(json["declarations"], serde_json::json!([json["mode"]]));
}

// ── which entries speak for a mode ────────────────────────────────────────────

use crate::enumerator::SameTiming;
use crate::types::slot::fill;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};
use display_types::cea861::vic_to_mode;
use display_types::{ModeMatchExt, PictureAspect, RefreshRate, TypeIxStereoMode};

/// The mode of `vic`.
fn vic(vic: u8) -> VideoMode {
    vic_to_mode(vic).expect("a VIC with a timing")
}

/// A mode no VIC carries, `width` pixels wide.
fn own(width: u16) -> VideoMode {
    VideoMode::new(width, 700, 60u32, false)
}

/// A rule that never matches, so that only equality and the VIC are left.
fn never(_: &VideoMode, _: &VideoMode) -> bool {
    false
}

/// Asserts that of `listed` the entries at `expected` speak for `mode` under `one_mode`,
/// the same with filled slots as without.
fn assert_matching(
    listed: &[VideoMode],
    mode: &VideoMode,
    one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    expected: &[usize],
) {
    let modes = SinkModes::listed(listed);
    let mut slots = alloc::vec![ModeSlot::EMPTY; listed.len()];
    fill(modes, &mut slots, &|_: &VideoMode, _: &VideoMode| Some(())).expect("a slot each");
    for slots in [None, Some(&slots[..])] {
        let found = Declarations::matching(modes, slots, mode, one_mode);
        assert_eq!(found.is_listed(), !expected.is_empty());
        let entries: Vec<&VideoMode> = found.iter().collect();
        if expected.is_empty() {
            assert_eq!(entries, [mode]);
        } else {
            let wanted: Vec<&VideoMode> = expected.iter().map(|&at| &listed[at]).collect();
            assert_eq!(entries, wanted);
        }
    }
}

#[test]
fn an_entry_equal_to_the_mode_speaks_for_it_under_any_rule() {
    let listed = [own(100), own(200), own(100)];
    assert_matching(&listed, &own(100), &never, &[0, 2]);
    assert_matching(&listed, &own(300), &never, &[]);
    assert_matching(&[], &own(100), &never, &[]);
}

#[test]
fn an_entry_the_rule_calls_one_mode_speaks_for_it() {
    let listed = [own(100), own(200), own(300)];
    let wider = |entry: &VideoMode, mode: &VideoMode| entry.width > mode.width;
    assert_matching(&listed, &own(150), &wider, &[1, 2]);
}

/// 59.94 Hz is listed by its VIC's 60 Hz entry, though the two are not one mode.
#[test]
fn an_entry_of_the_same_vic_speaks_for_it() {
    let mut slower = vic(16);
    slower.pixel_clock_khz = Some(148_350);
    slower.refresh_rate = Some(RefreshRate::fractional(148_350_000, 2200 * 1125));
    assert!(!SameTiming.same(&slower, &vic(16)));
    assert_matching(&[vic(4), vic(16)], &slower, &never, &[1]);
}

/// A mode that states no aspect is listed by the 16:9 entries too.
#[test]
fn an_entry_of_the_other_aspect_speaks_for_a_mode_that_states_none() {
    let mut unstated = vic(3);
    unstated.picture_aspect = None;
    let listed = [vic(3), vic(2)];
    assert_eq!(listed[0].picture_aspect, Some(PictureAspect::R16_9));
    assert_matching(&listed, &unstated, &never, &[0, 1]);
}

/// Stereo and plain entries of one VIC do not speak for each other.
#[test]
fn a_vic_lists_a_mode_of_the_same_stereo_signalling_only() {
    let plain = vic(16);
    let mut stereo = vic(16).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    // Another entry than the driven one.
    stereo.refresh_rate = Some(RefreshRate::integral(60));
    let mut driven_stereo = stereo.clone();
    driven_stereo.pixel_clock_khz = Some(148_350);
    let mut driven_plain = plain.clone();
    driven_plain.pixel_clock_khz = Some(148_350);
    let listed = [plain, stereo];
    assert_matching(&listed, &driven_plain, &never, &[0]);
    assert_matching(&listed, &driven_stereo, &never, &[1]);
}

/// The places of eight entries are held; with more, the list is scanned again. Both give the
/// entries in the list's order.
#[test]
fn the_held_places_and_the_scan_give_the_same_entries() {
    for matching in 1..=HELD + 4 {
        for gap in [0, 3] {
            // `matching` entries of width 100, each with `gap` others before it, and one
            // other after the last.
            let listed: Vec<VideoMode> = (0..matching * (gap + 1) + 1)
                .map(|at| {
                    own(if at % (gap + 1) == gap && at < matching * (gap + 1) {
                        100
                    } else {
                        200
                    })
                })
                .collect();
            let expected: Vec<usize> = (0..matching).map(|i| i * (gap + 1) + gap).collect();
            assert_matching(&listed, &own(100), &never, &expected);

            // Held places are read without asking the rule again; a longer set asks it of
            // every entry that is not equal to the mode.
            let asked = AtomicUsize::new(0);
            let counting = |_: &VideoMode, _: &VideoMode| {
                asked.fetch_add(1, Ordering::Relaxed);
                false
            };
            let modes = SinkModes::listed(&listed);
            let driven = own(100);
            let found = Declarations::matching(modes, None, &driven, &counting);
            asked.store(0, Ordering::Relaxed);
            assert_eq!(found.iter().count(), matching);
            let again = if matching <= HELD {
                0
            } else {
                listed.len() - matching
            };
            assert_eq!(asked.load(Ordering::Relaxed), again, "{matching} {gap}");
        }
    }
}

#[test]
fn equality_is_of_the_entries_and_of_being_listed() {
    let mode = own(100);
    let listed = [own(100)];
    let twice = [own(100), own(100)];
    let one = Declarations::matching(SinkModes::listed(&listed), None, &mode, &never);
    let two = Declarations::matching(SinkModes::listed(&twice), None, &mode, &never);
    let none = Declarations::matching(SinkModes::listed(&[]), None, &mode, &never);
    assert_eq!(one, Declarations::of(&mode));
    assert_ne!(one, two);
    assert_ne!(none, one);
    assert!(one.is_listed() && !none.is_listed());
    let shown = alloc::format!("{mode:?}");
    assert_eq!(alloc::format!("{one:?}"), alloc::format!("[{shown}]"));
    assert_eq!(
        alloc::format!("{none:?}"),
        alloc::format!("unlisted [{shown}]")
    );
}

/// Slots of another list give wrong entries and never a panic.
#[test]
fn stale_slots_do_not_panic() {
    let filled = [vic(16), vic(4), vic(16)];
    let mut slots = [ModeSlot::EMPTY; 3];
    fill(
        SinkModes::listed(&filled),
        &mut slots,
        &|_: &VideoMode, _: &VideoMode| Some(()),
    )
    .expect("a slot each");
    let listed: Vec<VideoMode> = (0..12).map(|i| own(100 + i)).collect();
    let driven = vic(16);
    for length in 0..=slots.len() {
        let found = Declarations::matching(
            SinkModes::listed(&listed),
            Some(&slots[..length]),
            &driven,
            &never,
        );
        // The slots say the first and third entries are VIC 16.
        let expected = usize::from(length > 0) + usize::from(length > 2);
        assert_eq!(found.iter().count(), expected.max(1));
        assert_eq!(found.is_listed(), expected > 0);
    }
}

/// The permitting form holds the entries whose bit is set, by their order among the matching
/// ones, with held places and with the scan.
#[test]
fn the_permitting_form_holds_the_entries_the_mask_names() {
    for matching in [3, HELD + 3] {
        // Every other entry matches.
        let listed: Vec<VideoMode> = (0..matching * 2)
            .map(|at| {
                let mut mode = own(if at % 2 == 1 { 100 } else { 200 });
                mode.h_front_porch = u16::try_from(at).unwrap();
                mode
            })
            .collect();
        let driven = own(100);
        let wide = |entry: &VideoMode, mode: &VideoMode| entry.width == mode.width;
        let all = Declarations::matching(SinkModes::listed(&listed), None, &driven, &wide);
        let entries: Vec<&VideoMode> = all.iter().collect();
        assert_eq!(entries.len(), matching);

        let last = matching - 1;
        let some = all.restricted((1 << 1) + (1 << last));
        assert_eq!(some.iter().collect::<Vec<_>>(), [entries[1], entries[last]]);
        assert!(some.is_listed());
        let none = all.restricted(0);
        assert_eq!(none.iter().count(), 0);
        assert!(none.is_listed());
        assert_ne!(some, all);
        assert_eq!(all.restricted(u128::MAX), all);
    }
}

#[test]
fn a_mode_by_itself_has_a_permitting_form() {
    let mode = own(100);
    assert_eq!(Declarations::of(&mode).restricted(1).iter().count(), 1);
    assert_eq!(Declarations::of(&mode).restricted(2).iter().count(), 0);
}

/// The mask has a bit for each of the first 128 entries, and none past them.
#[test]
fn entries_past_the_128th_are_not_permitting() {
    assert_eq!(Declarations::mask_bit(0), Some(1));
    assert_eq!(Declarations::mask_bit(127), Some(1 << 127));
    assert_eq!(Declarations::mask_bit(128), None);
    assert_eq!(Declarations::mask_bit(usize::MAX), None);
    let listed: Vec<VideoMode> = (0..130).map(|_| own(100)).collect();
    let driven = own(100);
    let all = Declarations::matching(SinkModes::listed(&listed), None, &driven, &never);
    assert_eq!(all.iter().count(), 130);
    assert_eq!(all.restricted(u128::MAX).iter().count(), 128);
}

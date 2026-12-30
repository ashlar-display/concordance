//! Grouping into the caller's slots, through the public API alone. Every test here runs in
//! every build, with and without `alloc`, against the same expected values.

use concordance::enumerator::{
    CandidateEnumerator, DefaultEnumerator, EnumeratorIter, SameTiming, SliceEnumerator,
};
use concordance::types::source::QuirkFlags;
use concordance::{
    CableCapabilities, CandidateConfig, Declarations, Inputs, Limit, ModeSlot, SinkCapabilities,
    SinkModes, SlotsTooSmall, SourceCapabilities, is_config_viable,
};
use display_types::cea861::{HdmiForumFrl, vic_to_mode};
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, DetailOrder, DtdArea,
    ExactTiming, LinkMode, ModeMatchExt, ModeSource, SinkInterface, TypeIxStereoMode, VideoMode,
};

/// The mode of `vic`.
fn vic(vic: u8) -> VideoMode {
    vic_to_mode(vic).expect("a VIC with a timing")
}

/// `mode` as the base block's detailed timing at `index` declares it.
fn dtd(index: u8, mut mode: VideoMode) -> VideoMode {
    mode.source = Some(ModeSource::Dtd {
        block: 0,
        area: DtdArea::Descriptors,
        index,
    });
    mode
}

/// A source over TMDS only, that signals 3D where `stereo` says so.
fn source(stereo: bool) -> SourceCapabilities {
    SourceCapabilities::new(600_000, HdmiForumFrl::NotSupported)
        .with_formats(Limit::Known(rgb8()))
        .with_stereo(stereo)
}

fn rgb8() -> ColorCapabilities {
    let mut colors = ColorCapabilities::new();
    colors.rgb444 = ColorBitDepths::BPC_8;
    colors
}

/// An HDMI sink taking RGB at 8 bits, so that each mode is one candidate on TMDS.
fn sink(modes: SinkModes<'_>) -> SinkCapabilities<'_> {
    SinkCapabilities::new(SinkInterface::Hdmi, modes).with_color_capabilities(rgb8())
}

/// The modes `enumerator` drives for `sink`, with `slots` as they are.
fn driven<'a, E: CandidateEnumerator>(
    enumerator: &'a E,
    sink: &'a SinkCapabilities<'a>,
    source: &'a SourceCapabilities,
    cable: &'a CableCapabilities,
    slots: &'a [ModeSlot],
) -> impl Iterator<Item = &'a VideoMode> {
    enumerator
        .enumerate(Inputs::new(sink, source, cable), slots)
        .map(|candidate| candidate.mode)
}

/// Asserts that `enumerator` over `listed`, grouped into as many slots, drives `expected`.
fn assert_drives<E: CandidateEnumerator>(
    enumerator: &E,
    listed: &[VideoMode],
    stereo: bool,
    expected: &[&VideoMode],
) {
    let sink = sink(SinkModes::listed(listed));
    let source = source(stereo);
    let cable = CableCapabilities::unconstrained();
    let mut slots = [ModeSlot::EMPTY; 8];
    enumerator
        .group(sink.modes, &mut slots[..listed.len()])
        .expect("a slot each");
    let modes = driven(enumerator, &sink, &source, &cable, &slots[..listed.len()]);
    assert!(modes.eq(expected.iter().copied()), "expected {expected:#?}");
}

#[test]
fn one_timing_declared_twice_is_one_candidate_driven_by_its_detailed_timing() {
    let listed = [vic(16), vic(4), dtd(0, vic(16))];
    assert_drives(
        &DefaultEnumerator::default(),
        &listed,
        false,
        &[&listed[2], &listed[1]],
    );
}

#[test]
fn a_list_in_slots_with_gaps_is_grouped_as_the_list() {
    let listed = [
        None,
        Some(vic(16)),
        None,
        Some(vic(4)),
        Some(dtd(0, vic(16))),
    ];
    let sink = sink(SinkModes::slots(&listed));
    let (source, cable) = (source(false), CableCapabilities::unconstrained());
    let enumerator = DefaultEnumerator::default();
    let mut slots = [ModeSlot::EMPTY; 3];
    // Three modes, so three slots, whatever the holes.
    enumerator.group(sink.modes, &mut slots).expect("enough");
    let modes = driven(&enumerator, &sink, &source, &cable, &slots);
    assert!(
        modes.eq([listed[4].as_ref(), listed[3].as_ref()]
            .into_iter()
            .flatten())
    );
}

#[test]
fn too_few_slots_are_an_error_and_nothing_is_written() {
    let listed = [vic(16), vic(16), vic(4)];
    let modes = SinkModes::listed(&listed);
    let enumerator = DefaultEnumerator::default();
    for short in 0..listed.len() {
        let mut slots = [ModeSlot::EMPTY; 3];
        assert_eq!(
            enumerator.group(modes, &mut slots[..short]),
            Err(SlotsTooSmall::new(3))
        );
        assert_eq!(slots, [ModeSlot::EMPTY; 3]);
    }
    assert_eq!(SlotsTooSmall::new(3).needed, 3);
    assert_eq!(SlotsTooSmall::new(3).to_string(), "3 mode slots needed");
}

/// Slots that were never filled group nothing: each entry is a candidate.
#[test]
fn slots_never_filled_leave_each_entry_by_itself() {
    let listed = [vic(16), vic(16), vic(4)];
    let sink = sink(SinkModes::listed(&listed));
    let (source, cable) = (source(false), CableCapabilities::unconstrained());
    let enumerator = DefaultEnumerator::default();
    for slots in [&[ModeSlot::EMPTY; 3][..], &[]] {
        let modes = driven(&enumerator, &sink, &source, &cable, slots);
        assert!(modes.eq(&listed));
    }
}

/// Slots filled for a shorter list group its entries; the rest are each their own.
#[test]
fn entries_past_the_slots_are_each_a_candidate() {
    let listed = [vic(16), vic(16), vic(4), vic(4)];
    let sink = sink(SinkModes::listed(&listed));
    let (source, cable) = (source(false), CableCapabilities::unconstrained());
    let enumerator = DefaultEnumerator::default();
    let mut slots = [ModeSlot::EMPTY; 2];
    enumerator
        .group(SinkModes::listed(&listed[..2]), &mut slots)
        .expect("enough");
    let modes = driven(&enumerator, &sink, &source, &cable, &slots);
    assert!(modes.eq([&listed[0], &listed[2], &listed[3]]));
}

/// Slots of another list give wrong groups or none, and nothing panics.
#[test]
fn slots_of_another_list_do_not_panic() {
    let lists = [
        vec![],
        vec![vic(16)],
        vec![vic(16), vic(16), vic(16), vic(16)],
        vec![vic(16), vic(4), vic(16), vic(4), vic(2), vic(2)],
        vec![vic(2), vic(16), vic(4), vic(4), vic(16)],
    ];
    let enumerator = DefaultEnumerator::default();
    let (source, cable) = (source(false), CableCapabilities::unconstrained());
    for filled in &lists {
        let mut slots = [ModeSlot::EMPTY; 6];
        enumerator
            .group(SinkModes::listed(filled), &mut slots)
            .expect("enough");
        for read in &lists {
            let sink = sink(SinkModes::listed(read));
            for length in [0, 1, 3, 6] {
                let inputs = Inputs::new(&sink, &source, &cable);
                let candidates = enumerator.enumerate(inputs, &slots[..length]);
                let (promised, _) = candidates.size_hint();
                assert_eq!(candidates.count(), promised);
                assert!(promised <= read.len());
            }
        }
    }
}

/// The default `group` leaves every entry by itself, as `SliceEnumerator` does.
#[test]
fn an_enumerator_that_does_not_group_leaves_each_entry() {
    let listed = [vic(16), dtd(0, vic(16))];
    let slice = SliceEnumerator::new(&listed);
    assert_eq!(slice.grouping(), None);
    assert!(slice.one_mode(&listed[0], &listed[1]));
    assert!(!slice.one_mode(&listed[0], &vic(4)));
    assert_eq!(
        slice.group(SinkModes::listed(&listed), &mut [ModeSlot::EMPTY]),
        Err(SlotsTooSmall::new(2))
    );

    // Its slots, read as groups, are one for each entry.
    let mut slots = [ModeSlot::EMPTY; 2];
    slice
        .group(SinkModes::listed(&listed), &mut slots)
        .expect("enough");
    let sink = sink(SinkModes::listed(&listed));
    let (source, cable) = (source(false), CableCapabilities::unconstrained());
    let enumerator = DefaultEnumerator::default();
    let modes = driven(&enumerator, &sink, &source, &cable, &slots);
    assert!(modes.eq(&listed));
    assert_ne!(slots, [ModeSlot::EMPTY; 2]);
}

#[test]
fn a_rule_of_the_callers_own_decides_what_is_one_mode() {
    let listed = [vic(16), vic(4), dtd(0, vic(16))];
    let by_scan = DefaultEnumerator::new(
        |a: &VideoMode, b: &VideoMode| (a.is_interlaced() != b.is_interlaced()).then_some(()),
        DetailOrder,
    );
    assert!(by_scan.one_mode(&listed[0], &listed[1]));
    assert_drives(&by_scan, &listed, false, &[&listed[2]]);
}

/// The order picks the driven entry, the first of those it ranks alike.
#[test]
fn the_order_picks_the_driven_entry() {
    let listed = [dtd(0, vic(16)), dtd(1, vic(16))];
    assert_drives(&DefaultEnumerator::default(), &listed, false, &[&listed[0]]);

    let last_first = |a: &VideoMode, b: &VideoMode| {
        let index = |mode: &VideoMode| match mode.source {
            Some(ModeSource::Dtd { index, .. }) => index,
            _ => 0,
        };
        index(b).cmp(&index(a))
    };
    let enumerator = DefaultEnumerator::new(concordance::enumerator::SameTiming, last_first);
    assert_drives(&enumerator, &listed, false, &[&listed[1]]);
}

/// A source that does not signal 3D is driven by an entry that is not stereo, where the group
/// has one, whichever comes first. `ExactTiming` groups a Type IX stereo entry with a plain
/// one; the default rule does not.
#[test]
fn a_plain_entry_drives_for_a_source_without_stereo() {
    let plain = dtd(1, vic(16));
    let stereo = dtd(0, vic(16)).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let enumerator = DefaultEnumerator::new(ExactTiming, DetailOrder);
    for listed in [
        [stereo.clone(), plain.clone()],
        [plain.clone(), stereo.clone()],
    ] {
        assert_drives(&enumerator, &listed, false, &[&plain]);
        // With 3D signalled, the order alone decides.
        assert_drives(&enumerator, &listed, true, &[&listed[0]]);
        assert_drives(
            &DefaultEnumerator::default(),
            &listed,
            false,
            &[&listed[0], &listed[1]],
        );
    }
    // The order still ranks the plain entries among themselves.
    let svd = vic(16);
    let listed = [stereo.clone(), svd, plain.clone()];
    assert_drives(&enumerator, &listed, false, &[&plain]);
    // Where every entry is stereo, one of them is driven.
    let listed = [stereo.clone()];
    assert_drives(&enumerator, &listed, false, &[&stereo]);
}

/// A stereo entry and a plain one of one timing are two modes: the plain one is viable for a
/// source without stereo and the stereo one is refused, whichever is listed first. A 2D mode
/// is not listed by a 3D entry, nor the reverse.
#[test]
fn a_stereo_and_a_plain_entry_are_two_modes() {
    let plain = dtd(1, vic(16));
    let marked = dtd(0, vic(16)).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let mono_or_stereo = dtd(2, vic(16)).with_type_ix_stereo(TypeIxStereoMode::MonoOrStereoByUser);
    let same = |a: &VideoMode, b: &VideoMode| SameTiming.same(a, b);
    for listed in [
        [marked.clone(), plain.clone()],
        [plain.clone(), marked.clone()],
    ] {
        for mode in &listed {
            let found = Declarations::matching(SinkModes::listed(&listed), None, mode, &same);
            assert!(found.iter().eq([mode]), "{mode:?}");
        }
        assert_eq!(broken(&listed, &plain, &source(false)), NONE);
        assert_eq!(broken(&listed, &marked, &source(false)), ["stereo"]);
        assert_eq!(broken(&listed, &plain, &source(true)), NONE);
        assert_eq!(broken(&listed, &marked, &source(true)), NONE);
    }
    for (listed, mode) in [(&plain, &marked), (&marked, &plain)] {
        let listed = core::slice::from_ref(listed);
        let found = Declarations::matching(SinkModes::listed(listed), None, mode, &same);
        assert!(!found.is_listed());
        assert_eq!(broken(listed, mode, &source(true)), ["mode_listed"]);
    }
    // Mono or stereo by the user's choice is not stereo.
    let listed = [mono_or_stereo, plain.clone()];
    assert_drives(&DefaultEnumerator::default(), &listed, false, &[&listed[0]]);
}

/// An async caller holds these across an await in a future that is `Send`.
#[test]
fn candidates_and_their_iterator_are_send_and_sync() {
    fn send_and_sync<T: Send + Sync>() {}
    send_and_sync::<CandidateConfig<'_>>();
    send_and_sync::<Declarations<'_>>();
    send_and_sync::<EnumeratorIter<'_>>();
}

#[test]
fn an_unused_slot_is_the_default() {
    assert_eq!(ModeSlot::default(), ModeSlot::EMPTY);
}

// ── verdicts ──────────────────────────────────────────────────────────────────

/// No rule.
const NONE: [&str; 0] = [];

/// The names of the rules `mode` breaks on `listed`'s sink, over RGB at 8 bits on TMDS.
fn broken(
    listed: &[VideoMode],
    mode: &VideoMode,
    source: &SourceCapabilities,
) -> Vec<&'static str> {
    let sink = sink(SinkModes::listed(listed));
    let cable = CableCapabilities::unconstrained();
    let config = CandidateConfig::new(
        mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    match is_config_viable(Inputs::new(&sink, source, &cable), &config) {
        Ok(_) => Vec::new(),
        Err(violations) => violations.iter().map(|tagged| tagged.rule).collect(),
    }
}

/// 480i at 60 Hz as a detailed timing lists it, 720 wide.
fn narrow_480i() -> VideoMode {
    let mut mode = vic(6);
    mode.width = 720;
    mode.h_front_porch /= 2;
    mode.h_sync_width /= 2;
    mode.h_blank = mode.h_blank.map(|blank| blank / 2);
    mode.pixel_clock_khz = Some(13_500);
    dtd(0, mode)
}

#[test]
fn a_mode_the_sink_does_not_list_is_refused_unless_accepted() {
    let listed = [dtd(0, vic(4))];
    let refusing = source(false);
    let mut accepting = source(false);
    accepting.quirks = QuirkFlags::ACCEPT_UNLISTED_MODES;
    assert_eq!(broken(&listed, &vic(4), &refusing), NONE);
    assert_eq!(broken(&listed, &vic(16), &refusing), ["mode_listed"]);
    assert_eq!(broken(&listed, &vic(16), &accepting), NONE);
    assert_eq!(broken(&[], &vic(4), &refusing), ["mode_listed"]);
}

/// Every mode the enumerator yields is listed: the entry it drives speaks for itself, in
/// whatever form it is then checked.
#[test]
fn no_enumerated_mode_is_refused_as_unlisted() {
    let mut untimed = VideoMode::new(1024, 768, 60u32, false);
    untimed.source = Some(ModeSource::Standard {
        place: None,
        index: 0,
        dmt_id: None,
    });
    let stereo = vic(16).with_type_ix_stereo(TypeIxStereoMode::Stereo);
    let listed = [
        narrow_480i(),
        untimed,
        dtd(1, vic(16)),
        stereo,
        vic(4),
        dtd(2, vic(4)),
    ];
    let sink = sink(SinkModes::listed(&listed));
    let source = source(true);
    let cable = CableCapabilities::unconstrained();
    let enumerator = DefaultEnumerator::default();
    let mut slots = [ModeSlot::EMPTY; 6];
    enumerator
        .group(sink.modes, &mut slots)
        .expect("a slot each");
    let mut checked = 0;
    for mode in driven(&enumerator, &sink, &source, &cable, &slots) {
        assert_eq!(broken(&listed, mode, &source), NONE, "{mode:?}");
        checked += 1;
    }
    // 480i, the untimed mode, VIC 4, and VIC 16 plain and stereo.
    assert_eq!(checked, 5);
}

use super::*;
use display_types::cea861::vic_to_mode;
use display_types::{InterlaceDecoding, InterlaceReading, PictureAspect};

/// The pair of `vic`'s timing as the table states it.
fn of_vic(vic: u8) -> VicPair {
    VicPair::of(&vic_to_mode(vic).expect("a VIC with a timing"))
}

/// `meets` asks for one side's VIC among the other's two, which holds because a VIC's pair
/// names it back.
#[test]
fn every_pair_names_each_other() {
    let mut paired = 0;
    for vic in 0..=u8::MAX {
        let Some(mode) = vic_to_mode(vic) else {
            continue;
        };
        let found = mode_to_vic(&mode).expect("its own timing");
        let Some(other) = found.pair else {
            continue;
        };
        let other = vic_to_mode(other).expect("a VIC with a timing");
        let back = mode_to_vic(&other).expect("its own timing");
        assert_eq!(back.pair, Some(found.vic), "VIC {vic}");
        paired += 1;
    }
    assert!(paired > 50);
}

#[test]
fn two_pairs_meet_where_they_share_a_vic() {
    assert!(of_vic(2).meets(of_vic(2)));
    // VICs 2 and 3 are one timing in two aspects.
    assert!(of_vic(2).meets(of_vic(3)) && of_vic(3).meets(of_vic(2)));
    assert!(!of_vic(2).meets(of_vic(4)));
    assert!(!of_vic(2).meets(VicPair::NONE) && !VicPair::NONE.meets(of_vic(2)));
    assert!(!VicPair::NONE.meets(VicPair::NONE));
}

/// A mode that states no aspect looks up as the lower member, and still meets the other.
#[test]
fn a_mode_without_an_aspect_meets_the_other_members_entries() {
    let mut unstated = vic_to_mode(3).expect("VIC 3");
    unstated.picture_aspect = None;
    let mut wide = unstated.clone();
    wide.picture_aspect = Some(PictureAspect::R16_9);
    assert!(VicPair::of(&unstated).meets(VicPair::of(&wide)));
}

/// An interlace reading a decoder assumed does not hide the VIC.
#[test]
fn an_assumed_interlace_reading_is_taken_as_read() {
    let mut mode = vic_to_mode(5).expect("VIC 5");
    mode.interlace_reading = Some(InterlaceReading::Assumed(InterlaceDecoding::Dtd(
        display_types::DtdInterlaceReading::FieldLines,
    )));
    assert!(
        mode_to_vic(&mode).is_err(),
        "the lookup refuses it as it is"
    );
    assert_eq!(VicPair::of(&mode), of_vic(5));
}

/// A slot that was never filled has its declaration's pair looked up; a filled one is read.
#[test]
fn a_filled_slot_holds_the_pair() {
    let listed = [vic_to_mode(16).expect("VIC 16")];
    let other = vic_to_mode(4).expect("VIC 4");
    let mut slots = [ModeSlot::EMPTY];
    assert_eq!(VicPair::of_slot(slots.first(), &listed[0]), of_vic(16));
    assert_eq!(VicPair::of_slot(None, &listed[0]), of_vic(16));
    fill(
        SinkModes::listed(&listed),
        &mut slots,
        &|_: &VideoMode, _: &VideoMode| Some(()),
    )
    .expect("a slot");
    // Read, and not looked up again for the declaration named with it.
    assert_eq!(VicPair::of_slot(slots.first(), &other), of_vic(16));
}

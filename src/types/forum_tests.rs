use super::*;

/// A block with these four facts and nothing else; `dsc` is the DSC section's 1.2 flag and
/// its FRL rate, `None` for no section.
fn block(
    tmds_mhz: u16,
    frl: HdmiForumFrl,
    scdc: bool,
    dsc: Option<(bool, HdmiForumFrl)>,
) -> HdmiForumSinkCap {
    let mut block = HdmiForumSinkCap::new(
        1, tmds_mhz, scdc, false, false, false, false, false, false, false, frl, false, false,
        false, false, false, false, false, false, false, false, false, None, None, None,
    );
    block.dsc = dsc.map(|(dsc_1p2, rate)| {
        HdmiForumDsc::new(
            dsc_1p2,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            rate,
            display_types::cea861::HdmiDscMaxSlices::NotSupported,
            0,
        )
    });
    block
}

const LOW: HdmiForumFrl = HdmiForumFrl::Rate3Gbps3Lanes;
const HIGH: HdmiForumFrl = HdmiForumFrl::Rate12Gbps4Lanes;

fn merged(a: &HdmiForumSinkCap, b: &HdmiForumSinkCap) -> ForumFacts {
    ForumFacts::from_blocks(Some(a), Some(b), ForumBlocks::Merge).unwrap()
}

#[test]
fn no_block_gives_no_facts() {
    for rule in [
        ForumBlocks::Merge,
        ForumBlocks::PreferScdb,
        ForumBlocks::PreferVsdb,
    ] {
        assert_eq!(ForumFacts::from_blocks(None, None, rule), None);
    }
}

#[test]
fn one_block_counts_under_every_rule() {
    let only = block(600, LOW, true, Some((false, HIGH)));
    for rule in [
        ForumBlocks::Merge,
        ForumBlocks::PreferScdb,
        ForumBlocks::PreferVsdb,
    ] {
        let mut expected = ForumFacts::new();
        expected.max_tmds_mhz = Some(600);
        expected.max_frl_rate = LOW;
        expected.scdc_present = true;
        expected.dsc.clone_from(&only.dsc);
        assert_eq!(
            ForumFacts::from_blocks(None, Some(&only), rule),
            Some(expected)
        );
        expected.scdb_tmds_mhz = Some(600);
        assert_eq!(
            ForumFacts::from_blocks(Some(&only), None, rule),
            Some(expected)
        );
    }
}

#[test]
fn merged_blocks_take_scdc_from_either() {
    let with = block(0, LOW, true, None);
    let without = block(0, LOW, false, None);
    assert!(merged(&with, &without).scdc_present);
    assert!(merged(&without, &with).scdc_present);
    assert!(!merged(&without, &without).scdc_present);
}

#[test]
fn merged_blocks_take_the_larger_rates() {
    let low = block(340, LOW, false, None);
    let high = block(600, HIGH, false, None);
    let none = block(0, HdmiForumFrl::NotSupported, false, None);
    for (a, b) in [(&low, &high), (&high, &low), (&high, &none), (&none, &high)] {
        let facts = merged(a, b);
        assert_eq!(facts.max_tmds_mhz, Some(600));
        assert_eq!(facts.max_frl_rate, HIGH);
    }
    assert_eq!(merged(&none, &none).max_tmds_mhz, None);
}

#[test]
fn merged_blocks_take_a_dsc_section_that_declares_dsc_the_scdbs_first() {
    let declares = block(0, LOW, false, Some((true, LOW)));
    let other = block(0, LOW, false, Some((true, HIGH)));
    let undeclared = block(0, LOW, false, Some((false, HIGH)));
    let undeclared_too = block(0, LOW, false, Some((false, LOW)));
    let none = block(0, LOW, false, None);
    // (HF-SCDB, HF-VSDB, whose section)
    for (scdb, vsdb, expected) in [
        (&declares, &other, &declares),
        (&other, &declares, &other),
        (&declares, &none, &declares),
        (&declares, &undeclared, &declares),
        (&undeclared, &declares, &declares),
        (&none, &declares, &declares),
        (&undeclared, &undeclared_too, &undeclared),
        (&undeclared_too, &undeclared, &undeclared_too),
        (&undeclared, &none, &undeclared),
        (&none, &undeclared, &undeclared),
        (&none, &none, &none),
    ] {
        assert_eq!(merged(scdb, vsdb).dsc, expected.dsc);
    }
}

#[test]
fn the_rule_says_which_block_counts_and_the_scdbs_rate_stays() {
    let scdb = block(0, LOW, false, None);
    let vsdb = block(600, HIGH, true, Some((true, HIGH)));
    let facts = |rule| ForumFacts::from_blocks(Some(&scdb), Some(&vsdb), rule).unwrap();

    let prefer_scdb = facts(ForumBlocks::PreferScdb);
    let mut expected = ForumFacts::new();
    expected.scdb_tmds_mhz = Some(0);
    expected.max_frl_rate = LOW;
    assert_eq!(prefer_scdb, expected);

    let prefer_vsdb = facts(ForumBlocks::PreferVsdb);
    let mut expected = ForumFacts::new();
    expected.max_tmds_mhz = Some(600);
    expected.scdb_tmds_mhz = Some(0);
    expected.max_frl_rate = HIGH;
    expected.scdc_present = true;
    expected.dsc.clone_from(&vsdb.dsc);
    assert_eq!(prefer_vsdb, expected);
    assert_eq!(facts(ForumBlocks::Merge), expected);
}

#[cfg(feature = "serde")]
#[test]
fn facts_round_trip_and_take_their_defaults() {
    let only = block(600, HIGH, true, Some((true, HIGH)));
    let facts = ForumFacts::from_blocks(Some(&only), None, ForumBlocks::Merge).unwrap();
    let json = serde_json::to_string(&facts).unwrap();
    assert_eq!(serde_json::from_str::<ForumFacts>(&json).unwrap(), facts);
    assert_eq!(
        serde_json::from_str::<ForumFacts>("{}").unwrap(),
        ForumFacts::default()
    );
}

#[test]
fn the_vrr_range_is_both_ends_of_one_block() {
    let with = |minimum, maximum| {
        let mut block = block(0, LOW, false, None);
        block.vrr_min_hz = minimum;
        block.vrr_max_hz = maximum;
        block
    };
    let scdb = with(Some(40), Some(100));
    let vsdb = with(Some(48), Some(120));
    let zero = with(Some(0), Some(144));
    let unstated = with(None, None);
    // HF-SCDB, HF-VSDB, then what Merge, PreferScdb and PreferVsdb give.
    let from_scdb = (Some(40), Some(100));
    let from_vsdb = (Some(48), Some(120));
    let zeroed = (Some(0), Some(144));
    let none = (None, None);
    for (scdb, vsdb, expected) in [
        (Some(&scdb), None, [from_scdb; 3]),
        (None, Some(&vsdb), [from_vsdb; 3]),
        (Some(&scdb), Some(&vsdb), [from_scdb, from_scdb, from_vsdb]),
        (Some(&zero), Some(&vsdb), [from_vsdb, zeroed, from_vsdb]),
        (Some(&unstated), Some(&vsdb), [from_vsdb, none, from_vsdb]),
        (Some(&scdb), Some(&zero), [from_scdb, from_scdb, zeroed]),
        (Some(&zero), Some(&unstated), [zeroed, zeroed, none]),
        (Some(&unstated), Some(&zero), [none, none, zeroed]),
    ] {
        let rules = [
            ForumBlocks::Merge,
            ForumBlocks::PreferScdb,
            ForumBlocks::PreferVsdb,
        ];
        for (rule, expected) in rules.into_iter().zip(expected) {
            let facts = ForumFacts::from_blocks(scdb, vsdb, rule).unwrap();
            let found = (facts.vrr_min_hz, facts.vrr_max_hz);
            assert_eq!(found, expected, "{scdb:?} {vsdb:?} {rule:?}");
        }
    }
}

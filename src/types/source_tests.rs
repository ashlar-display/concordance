use super::*;

#[test]
fn new_states_the_link_rates_and_nothing_else() {
    let src = SourceCapabilities::new(600_000, HdmiForumFrl::Rate12Gbps4Lanes);
    assert_eq!(src.max_tmds_clock_khz, Limit::Known(600_000));
    assert_eq!(
        src.max_frl_rate,
        Limit::Known(HdmiForumFrl::Rate12Gbps4Lanes)
    );
    assert_eq!(src.formats, Limit::Unknown);
    assert_eq!(src.dsc, Support::Unknown);
    assert_eq!(src.vrr, Support::Unknown);
    assert!(src.scrambling);
    assert!(!src.stereo);
    assert!(src.interlace);
    assert_eq!(src.quirks, QuirkFlags::empty());
}

#[test]
fn unknown_is_the_default_and_states_nothing() {
    let src = SourceCapabilities::unknown();
    assert_eq!(src, SourceCapabilities::default());
    assert_eq!(src.max_tmds_clock_khz, Limit::Unknown);
    assert_eq!(src.max_frl_rate, Limit::Unknown);
    assert_eq!(src.formats, Limit::Unknown);
    assert_eq!(src.dsc, Support::Unknown);
    assert_eq!(src.vrr, Support::Unknown);
    assert!(src.scrambling);
    assert!(!src.stereo);
    assert!(src.interlace);
    assert_eq!(src.quirks, QuirkFlags::empty());
}

#[test]
fn each_with_method_sets_its_own_field() {
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = display_types::ColorBitDepths::BPC_8;
    let dsc = DscCapabilities::new(true, 4, 128);
    assert_eq!(
        dsc,
        DscCapabilities {
            dsc_1p2: true,
            max_slices: 4,
            max_bpp_x16: 128,
        }
    );

    let base = SourceCapabilities::unknown();
    let expected = |change: fn(&mut SourceCapabilities)| {
        let mut source = SourceCapabilities::unknown();
        change(&mut source);
        source
    };
    let with_formats = base.with_formats(Limit::Known(formats));
    assert_eq!(with_formats.formats, Limit::Known(formats));
    assert_eq!(
        SourceCapabilities {
            formats: Limit::Unknown,
            ..with_formats
        },
        base
    );
    let with_dsc = base.with_dsc(Support::Yes(dsc));
    assert_eq!(with_dsc.dsc, Support::Yes(dsc));
    assert_eq!(
        SourceCapabilities {
            dsc: Support::Unknown,
            ..with_dsc
        },
        base
    );
    let stretching = Support::Yes(SourceVrr::new(Some(2250)));
    assert_eq!(
        SourceVrr::new(Some(2250)),
        SourceVrr {
            max_v_total: Some(2250)
        }
    );
    assert_eq!(
        base.with_vrr(stretching),
        expected(|s| s.vrr = Support::Yes(SourceVrr::new(Some(2250))))
    );
    assert_eq!(
        base.with_scrambling(false),
        expected(|s| s.scrambling = false)
    );
    assert_eq!(base.with_stereo(true), expected(|s| s.stereo = true));
    assert_eq!(
        base.with_interlace(false),
        expected(|s| s.interlace = false)
    );
    assert_eq!(
        base.with_quirks(QuirkFlags::IGNORE_REFRESH_RATE_RANGE),
        expected(|s| s.quirks = QuirkFlags::IGNORE_REFRESH_RATE_RANGE)
    );
}

#[test]
fn a_limit_is_known_or_not() {
    assert_eq!(Limit::Known(7).known(), Some(7));
    assert_eq!(Limit::<u32>::Unknown.known(), None);
}

#[test]
fn a_source_may_compress_unless_it_says_it_cannot() {
    let with = |dsc| SourceCapabilities::unknown().with_dsc(dsc).may_compress();
    assert!(with(Support::Unknown));
    assert!(with(Support::Yes(DscCapabilities::new(true, 4, 128))));
    assert!(!with(Support::Yes(DscCapabilities::new(false, 4, 128))));
    assert!(!with(Support::No));
}

#[cfg(feature = "serde")]
#[test]
fn a_source_round_trips_through_serde() {
    for source in [SourceCapabilities::unknown(), tmds_only_source()] {
        let json = serde_json::to_string(&source).unwrap();
        let read: SourceCapabilities = serde_json::from_str(&json).unwrap();
        assert_eq!(read, source);
    }
}

#[cfg(feature = "serde")]
#[test]
fn a_field_absent_from_serialized_data_takes_its_default() {
    let src: SourceCapabilities = serde_json::from_str("{}").unwrap();
    assert_eq!(src, SourceCapabilities::unknown());

    let src: SourceCapabilities = serde_json::from_str(r#"{"interlace":false}"#).unwrap();
    assert_eq!(src, SourceCapabilities::unknown().with_interlace(false));
}

#[cfg(feature = "serde")]
#[test]
fn every_field_survives_a_round_trip() {
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = display_types::ColorBitDepths::BPC_8;
    let src = SourceCapabilities::new(600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        .with_formats(Limit::Known(formats))
        .with_dsc(Support::Yes(DscCapabilities::new(true, 4, 128)))
        .with_vrr(Support::Yes(SourceVrr::new(Some(32_767))))
        .with_scrambling(false)
        .with_stereo(true)
        .with_interlace(false)
        .with_quirks(QuirkFlags::IGNORE_REFRESH_RATE_RANGE);

    let written = serde_json::to_string(&src).unwrap();
    assert_eq!(
        serde_json::from_str::<SourceCapabilities>(&written).unwrap(),
        src
    );
}

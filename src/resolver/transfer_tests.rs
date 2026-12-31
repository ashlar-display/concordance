use display_types::cea861::vic_to_mode;
use display_types::cea861::{ColorimetryBlock, ColorimetryFlags, HdrEotf, HdrStaticMetadata};
use display_types::{ColorBitDepth, ColorFormat, Eotf, LinkMode, SinkInterface};

use super::*;
use crate::resolver::tests::Recorded;
use crate::resolver::{ConfigResolver, DefaultResolver};
use crate::types::sink::hdmi_sink;
use crate::types::{
    CableCapabilities, CandidateConfig, RuleOptions, SignalRequest, SourceCapabilities,
};

const HDR: Eotf = Eotf::TraditionalGammaHdr;
const PQ: Eotf = Eotf::Pq;
const HLG: Eotf = Eotf::Hlg;

/// The HDR transfer functions.
const ASKED: [Eotf; 3] = [HDR, PQ, HLG];

/// What a sink declares of HDR and colorimetry.
#[derive(Clone, Copy)]
struct Declared {
    interface: SinkInterface,
    /// The EOTFs and the descriptor byte of the HDR static metadata block; `None`: no block.
    hdr: Option<(HdrEotf, u8)>,
    colorimetry: Option<ColorimetryFlags>,
}

/// An HDMI sink that declares every transfer function, metadata type 1 and BT.2020 in both
/// forms, so that nothing fails.
fn everything() -> Declared {
    Declared {
        interface: SinkInterface::Hdmi,
        hdr: Some((HdrEotf::all(), 1)),
        colorimetry: Some(ColorimetryFlags::BT2020RGB.union(ColorimetryFlags::BT2020YCC)),
    }
}

/// Sinks that lack one thing or both: no HDR block, no Colorimetry block, neither.
fn without_blocks() -> [Declared; 3] {
    let full = everything();
    let no_hdr = Declared { hdr: None, ..full };
    let no_colorimetry = Declared {
        colorimetry: None,
        ..full
    };
    let neither = Declared {
        hdr: None,
        colorimetry: None,
        ..full
    };
    [no_hdr, no_colorimetry, neither]
}

/// The conditions a configuration asked to be `asked` fails, none where it is kept; checks
/// that the value, the warning and the step say the same.
fn missing_of(
    declared: Declared,
    encoding: ColorFormat,
    depth: ColorBitDepth,
    asked: Eotf,
    rules: &RuleOptions,
) -> HdrMissing {
    let metadata = declared
        .hdr
        .map(|(eotf, byte)| HdrStaticMetadata::new(eotf, byte, None, None, None));
    let mut sink = hdmi_sink()
        .with_hdr_static(metadata.as_ref())
        .with_colorimetry(
            declared
                .colorimetry
                .map(|flags| ColorimetryBlock::new(flags, 0)),
        );
    sink.interface = declared.interface;
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    // VIC 1 is full range on every sink, so no other step is recorded.
    let mode = vic_to_mode(1).unwrap();
    let candidate = CandidateConfig::new(&mode, encoding, depth, LinkMode::Tmds);
    let request = SignalRequest::new().with_transfer(asked);
    let inputs = Inputs::new(&sink, &source, &cable)
        .with_request(&request)
        .with_rules(rules);
    let mut record = Recorded::default();
    let config = DefaultResolver::<Warning>::new().resolve(
        inputs,
        &candidate,
        candidate.declarations,
        &mut record,
    );
    let missing = match record.warnings[..] {
        [] => HdrMissing::empty(),
        [Warning::HdrNotPermitted { missing }] => {
            assert!(!missing.is_empty());
            missing
        }
        _ => panic!("{:?}", record.warnings),
    };
    let (value, reason) = if missing.is_empty() {
        (asked, TransferReason::Requested)
    } else {
        (Eotf::TraditionalGammaSdr, TransferReason::Refused)
    };
    assert_eq!(config.transfer, value);
    assert_eq!(record.derived, [Derived::Transfer { value, reason }]);
    missing
}

/// [`missing_of`] in RGB at 10 bits.
fn missing_rgb(declared: Declared, asked: Eotf, rules: &RuleOptions) -> HdrMissing {
    let depth = ColorBitDepth::Depth10;
    missing_of(declared, ColorFormat::Rgb444, depth, asked, rules)
}

/// The strictest value of every setting.
fn strict() -> RuleOptions {
    RuleOptions::new()
        .with_hdr_bt2020(HdrBt2020::ForEveryHdr)
        .with_hdr_metadata_type1(HdrMetadataType1::Required)
        .with_hdr_at_8_bits(HdrAt8Bits::Refused)
}

#[test]
fn a_sink_that_declares_everything_keeps_each_hdr_transfer() {
    for asked in ASKED {
        for rules in [RuleOptions::new(), strict()] {
            assert_eq!(
                missing_rgb(everything(), asked, &rules),
                HdrMissing::empty()
            );
        }
    }
}

#[test]
fn sdr_is_sent_unless_hdr_is_asked_for() {
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let mut sink = hdmi_sink();
    sink.interface = SinkInterface::Dvi;
    let mode = vic_to_mode(1).unwrap();
    let candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    let rules = strict();
    let mut record = Recorded::default();
    let config = DefaultResolver::<Warning>::new().resolve(
        Inputs::new(&sink, &source, &cable).with_rules(&rules),
        &candidate,
        candidate.declarations,
        &mut record,
    );
    assert_eq!(config.transfer, Eotf::TraditionalGammaSdr);
    assert!(record.warnings.is_empty() && record.derived.is_empty());
}

/// Each condition failing alone, under the settings that read it.
#[test]
fn each_condition_fails_alone() {
    let full = everything();
    let rules = strict();
    for asked in ASKED {
        let eotf = match asked {
            HDR => HdrEotf::HDR,
            PQ => HdrEotf::ST2084,
            _ => HdrEotf::HLG,
        };
        let others = Declared {
            hdr: Some((HdrEotf::all().difference(eotf), 1)),
            ..full
        };
        assert_eq!(missing_rgb(others, asked, &rules), HdrMissing::EOTF);
        let only = Declared {
            hdr: Some((eotf, 1)),
            ..full
        };
        assert_eq!(missing_rgb(only, asked, &rules), HdrMissing::empty());

        let no_bt2020 = Declared {
            colorimetry: Some(
                ColorimetryFlags::all()
                    .difference(ColorimetryFlags::BT2020RGB.union(ColorimetryFlags::BT2020YCC)),
            ),
            ..full
        };
        assert_eq!(missing_rgb(no_bt2020, asked, &rules), HdrMissing::BT2020);

        // Every bit of the descriptor byte but type 1's.
        let no_type_1 = Declared {
            hdr: Some((HdrEotf::all(), 0xfe)),
            ..full
        };
        assert_eq!(
            missing_rgb(no_type_1, asked, &rules),
            HdrMissing::METADATA_TYPE_1
        );

        for (depth, expected) in [
            (ColorBitDepth::Depth6, HdrMissing::DEPTH),
            (ColorBitDepth::Depth8, HdrMissing::DEPTH),
            (ColorBitDepth::Depth10, HdrMissing::empty()),
            (ColorBitDepth::Depth12, HdrMissing::empty()),
        ] {
            let found = missing_of(full, ColorFormat::Rgb444, depth, asked, &rules);
            assert_eq!(found, expected, "{depth:?}");
        }

        let dvi = Declared {
            interface: SinkInterface::Dvi,
            ..full
        };
        for rules in [RuleOptions::new(), rules] {
            assert_eq!(missing_rgb(dvi, asked, &rules), HdrMissing::HDMI);
        }
    }
}

#[test]
fn every_failing_condition_is_named() {
    let two = Declared {
        hdr: Some((HdrEotf::all(), 0)),
        colorimetry: None,
        ..everything()
    };
    assert_eq!(
        missing_rgb(two, PQ, &strict()),
        HdrMissing::BT2020.union(HdrMissing::METADATA_TYPE_1)
    );
    let nothing = Declared {
        interface: SinkInterface::Dvi,
        hdr: None,
        colorimetry: None,
    };
    let depth = ColorBitDepth::Depth8;
    assert_eq!(
        missing_of(nothing, ColorFormat::Rgb444, depth, PQ, &strict()),
        HdrMissing::all()
    );
}

/// The Colorimetry block's bit is the one of the encoding.
#[test]
fn bt2020_is_read_for_the_encoding() {
    let rules = RuleOptions::new();
    for (flags, rgb, ycc) in [
        (ColorimetryFlags::BT2020RGB, true, false),
        (ColorimetryFlags::BT2020YCC, false, true),
        (ColorimetryFlags::BT2020CYCC, false, false),
    ] {
        let declared = Declared {
            colorimetry: Some(flags),
            ..everything()
        };
        for (encoding, kept) in [
            (ColorFormat::Rgb444, rgb),
            (ColorFormat::YCbCr444, ycc),
            (ColorFormat::YCbCr422, ycc),
            (ColorFormat::YCbCr420, ycc),
        ] {
            let expected = if kept {
                HdrMissing::empty()
            } else {
                HdrMissing::BT2020
            };
            let depth = ColorBitDepth::Depth10;
            let found = missing_of(declared, encoding, depth, PQ, &rules);
            assert_eq!(found, expected, "{flags:?} {encoding:?}");
        }
    }
}

/// What fails for traditional HDR, PQ and HLG, in that order.
fn across(declared: Declared, rules: &RuleOptions) -> [HdrMissing; 3] {
    ASKED.map(|asked| missing_rgb(declared, asked, rules))
}

#[test]
fn every_value_of_the_eotf_gate() {
    let none = HdrMissing::empty();
    let eotf = HdrMissing::EOTF;
    let declaring = |functions| Declared {
        hdr: Some((functions, 1)),
        ..everything()
    };
    // Neither BT.2020 nor the metadata type is asked for by these rules, so that a sink
    // without a block shows this condition alone.
    let rules = |gate| {
        RuleOptions::new()
            .with_hdr_eotf_gate(gate)
            .with_hdr_bt2020(HdrBt2020::NotRequired)
            .with_hdr_metadata_type1(HdrMetadataType1::NotRequired)
    };
    let [no_hdr, no_colorimetry, neither] = without_blocks();
    for (declared, expected_declared, expected_any) in [
        (no_hdr, [eotf; 3], [eotf; 3]),
        (no_colorimetry, [none; 3], [none; 3]),
        (neither, [eotf; 3], [eotf; 3]),
        (declaring(HdrEotf::SDR), [eotf; 3], [eotf; 3]),
        (declaring(HdrEotf::HDR), [none, eotf, eotf], [none; 3]),
        (declaring(HdrEotf::ST2084), [eotf, none, eotf], [none; 3]),
        (declaring(HdrEotf::HLG), [eotf, eotf, none], [none; 3]),
    ] {
        assert_eq!(
            across(declared, &rules(HdrEotfGate::Declared)),
            expected_declared
        );
        assert_eq!(
            across(declared, &rules(HdrEotfGate::AnyHdrEotf)),
            expected_any
        );
        assert_eq!(
            across(declared, &rules(HdrEotfGate::NotRequired)),
            [none; 3]
        );
    }
}

#[test]
fn every_value_of_the_bt2020_setting() {
    let none = HdrMissing::empty();
    let bt = HdrMissing::BT2020;
    // Neither the EOTF nor the metadata type is asked for, so that a sink without the HDR
    // block shows this condition alone.
    let rules = |setting| {
        RuleOptions::new()
            .with_hdr_eotf_gate(HdrEotfGate::NotRequired)
            .with_hdr_bt2020(setting)
            .with_hdr_metadata_type1(HdrMetadataType1::NotRequired)
    };
    let [no_hdr, no_colorimetry, neither] = without_blocks();
    for (declared, declares) in [(no_hdr, true), (no_colorimetry, false), (neither, false)] {
        let failing = if declares { none } else { bt };
        for (setting, expected) in [
            (HdrBt2020::ForPq, [none, failing, none]),
            (HdrBt2020::ForEveryHdr, [failing; 3]),
            (HdrBt2020::NotRequired, [none; 3]),
        ] {
            assert_eq!(across(declared, &rules(setting)), expected, "{setting:?}");
        }
    }
}

#[test]
fn every_value_of_the_metadata_and_depth_settings() {
    let none = HdrMissing::empty();
    let type_1 = HdrMissing::METADATA_TYPE_1;
    let base = RuleOptions::new()
        .with_hdr_eotf_gate(HdrEotfGate::NotRequired)
        .with_hdr_bt2020(HdrBt2020::NotRequired)
        .with_hdr_metadata_type1(HdrMetadataType1::NotRequired);
    let [no_hdr, no_colorimetry, neither] = without_blocks();
    for (declared, has_type_1) in [(no_hdr, false), (no_colorimetry, true), (neither, false)] {
        let failing = if has_type_1 { none } else { type_1 };
        // The type is asked for by default.
        let by_default = RuleOptions::new()
            .with_hdr_eotf_gate(HdrEotfGate::NotRequired)
            .with_hdr_bt2020(HdrBt2020::NotRequired);
        assert_eq!(across(declared, &by_default), [failing; 3]);
        let required = base.with_hdr_metadata_type1(HdrMetadataType1::Required);
        assert_eq!(across(declared, &required), [failing; 3]);
        let ignored = base.with_hdr_metadata_type1(HdrMetadataType1::NotRequired);
        assert_eq!(across(declared, &ignored), [none; 3]);
        for (setting, expected) in [
            (HdrAt8Bits::Permitted, none),
            (HdrAt8Bits::Refused, HdrMissing::DEPTH),
        ] {
            let rules = base.with_hdr_at_8_bits(setting);
            for asked in ASKED {
                let depth = ColorBitDepth::Depth8;
                let found = missing_of(declared, ColorFormat::Rgb444, depth, asked, &rules);
                assert_eq!(found, expected);
            }
        }
    }
}

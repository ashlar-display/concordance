use alloc::vec::Vec;

use display_types::cea861::vic_to_mode;
use display_types::cea861::{ColorimetryBlock, ColorimetryFlags, HdrEotf, HdrStaticMetadata};
use display_types::{ColorBitDepth, ColorFormat, Eotf, LinkMode, SignalColorimetry, SinkInterface};

use super::*;
use crate::resolver::tests::Recorded;
use crate::resolver::{ConfigResolver, DefaultResolver, HdrBt2020};
use crate::types::sink::hdmi_sink;
use crate::types::{
    CableCapabilities, CandidateConfig, RuleOptions, SignalRequest, SourceCapabilities,
};

use ColorFormat::{Rgb444, YCbCr420, YCbCr422, YCbCr444};
use SignalColorimetry::{Bt2020, Bt2020ConstantLuminance, Standard};

const ENCODINGS: [ColorFormat; 4] = [Rgb444, YCbCr444, YCbCr422, YCbCr420];

const GATES: [Bt2020Gate; 6] = [
    Bt2020Gate::Declared,
    Bt2020Gate::RgbBit,
    Bt2020Gate::AnyBit,
    Bt2020Gate::HdrBlock,
    Bt2020Gate::HdrDeclared,
    Bt2020Gate::Ungated,
];

/// What a sink declares.
#[derive(Clone, Copy)]
struct Declared {
    interface: SinkInterface,
    hdr: Option<(HdrEotf, u8)>,
    colorimetry: Option<ColorimetryFlags>,
}

/// An HDMI sink that declares these colorimetry bits and no HDR block.
fn with_bits(flags: ColorimetryFlags) -> Declared {
    Declared {
        interface: SinkInterface::Hdmi,
        hdr: None,
        colorimetry: Some(flags),
    }
}

/// What a configuration says.
struct Sent {
    colorimetry: SignalColorimetry,
    transfer: Eotf,
    warnings: Vec<Warning>,
    /// The colorimetry step.
    reason: Option<ColorimetryReason>,
}

fn sent(
    declared: Declared,
    encoding: ColorFormat,
    request: SignalRequest,
    rules: &RuleOptions,
) -> Sent {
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
    let mode = vic_to_mode(1).unwrap();
    let candidate = CandidateConfig::new(&mode, encoding, ColorBitDepth::Depth10, LinkMode::Tmds);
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
    let mut reason = None;
    for step in &record.derived {
        match *step {
            Derived::Colorimetry { value, reason: why } => {
                assert_eq!(value, config.colorimetry);
                assert_eq!(reason.replace(why), None);
            }
            Derived::Transfer { .. } | Derived::Range { .. } => {}
            _ => panic!("{step:?}"),
        }
    }
    Sent {
        colorimetry: config.colorimetry,
        transfer: config.transfer,
        warnings: record.warnings,
        reason,
    }
}

/// Whether `asked` is kept, or refused with its warning and step, checked for consistency.
fn kept(
    declared: Declared,
    encoding: ColorFormat,
    asked: SignalColorimetry,
    gate: Bt2020Gate,
) -> bool {
    let request = SignalRequest::new().with_colorimetry(asked);
    let rules = RuleOptions::new().with_bt2020_gate(gate);
    let sent = sent(declared, encoding, request, &rules);
    if sent.colorimetry == asked {
        assert_eq!(sent.reason, Some(ColorimetryReason::Requested));
        true
    } else {
        assert_eq!(sent.colorimetry, Standard);
        assert_eq!(sent.reason, Some(ColorimetryReason::Refused));
        assert!(matches!(sent.warnings[..], [Warning::ColorimetryRefused]));
        false
    }
}

/// Each gate against sinks that differ in one bit of the Colorimetry block.
#[test]
fn every_gate_against_each_colorimetry_bit() {
    let rgb = ColorimetryFlags::BT2020RGB;
    let ycc = ColorimetryFlags::BT2020YCC;
    let cycc = ColorimetryFlags::BT2020CYCC;
    let others = ColorimetryFlags::all().difference(rgb.union(ycc).union(cycc));
    for flags in [rgb, ycc, cycc, others, ColorimetryFlags::empty()] {
        let declared = with_bits(flags);
        for encoding in ENCODINGS {
            let is_rgb = encoding == Rgb444;
            for asked in [Bt2020, Bt2020ConstantLuminance] {
                let constant = asked == Bt2020ConstantLuminance;
                let for_encoding = match (constant, is_rgb) {
                    (false, true) => flags == rgb,
                    (false, false) => flags == ycc,
                    (true, false) => flags == cycc,
                    (true, true) => false,
                };
                for (gate, expected) in [
                    (Bt2020Gate::Declared, for_encoding),
                    (Bt2020Gate::RgbBit, flags == rgb),
                    (
                        Bt2020Gate::AnyBit,
                        flags == rgb || flags == ycc || flags == cycc,
                    ),
                    // No HDR block.
                    (Bt2020Gate::HdrBlock, false),
                    (Bt2020Gate::HdrDeclared, false),
                    (Bt2020Gate::Ungated, true),
                ] {
                    assert_eq!(
                        kept(declared, encoding, asked, gate),
                        expected,
                        "{flags:?} {encoding:?} {asked:?} {gate:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_gates_of_the_hdr_block_read_it() {
    // EOTFs, descriptor byte, then whether HdrBlock and HdrDeclared permit.
    for (hdr, block, any) in [
        (None, false, false),
        (Some((HdrEotf::empty(), 1)), false, false),
        (Some((HdrEotf::SDR, 1)), false, true),
        (Some((HdrEotf::HDR, 1)), false, true),
        (Some((HdrEotf::ST2084, 1)), true, true),
        (Some((HdrEotf::HLG, 1)), true, true),
        (Some((HdrEotf::ST2084, 0xfe)), false, true),
        (Some((HdrEotf::all(), 0)), false, true),
    ] {
        let declared = Declared {
            hdr,
            colorimetry: None,
            ..with_bits(ColorimetryFlags::empty())
        };
        for encoding in ENCODINGS {
            for asked in [Bt2020, Bt2020ConstantLuminance] {
                let found = kept(declared, encoding, asked, Bt2020Gate::HdrBlock);
                assert_eq!(found, block, "{hdr:?}");
                let found = kept(declared, encoding, asked, Bt2020Gate::HdrDeclared);
                assert_eq!(found, any, "{hdr:?}");
            }
        }
    }
}

#[test]
fn a_dvi_sink_never_permits_bt2020() {
    let declared = Declared {
        interface: SinkInterface::Dvi,
        hdr: Some((HdrEotf::all(), 1)),
        colorimetry: Some(ColorimetryFlags::all()),
    };
    for encoding in ENCODINGS {
        for asked in [Bt2020, Bt2020ConstantLuminance] {
            for gate in GATES {
                assert!(!kept(declared, encoding, asked, gate), "{gate:?}");
            }
        }
    }
}

/// The warnings of a named colorimetry other than BT.2020, or a kept BT.2020, as letters:
/// `u` undeclared, `f` not of the format, `d` not signallable.
fn warned(declared: Declared, encoding: ColorFormat, asked: SignalColorimetry) -> &'static str {
    let request = SignalRequest::new().with_colorimetry(asked);
    let rules = RuleOptions::new().with_bt2020_gate(Bt2020Gate::Ungated);
    let sent = sent(declared, encoding, request, &rules);
    assert_eq!(sent.colorimetry, asked);
    assert_eq!(sent.reason, Some(ColorimetryReason::Requested));
    match sent.warnings[..] {
        [] => "",
        [Warning::ColorimetryUndeclared] => "u",
        [Warning::ColorimetryNotOfFormat] => "f",
        [
            Warning::ColorimetryUndeclared,
            Warning::ColorimetryNotOfFormat,
        ] => "uf",
        [Warning::ColorimetryNotSignallable] => "d",
        _ => panic!("{:?}", sent.warnings),
    }
}

/// Each colorimetry with its bit and the encodings it fits.
#[test]
fn every_colorimetry_declared_and_not() {
    use ColorimetryFlags as F;
    use SignalColorimetry as C;
    const ANY: (bool, bool) = (true, true);
    const RGB: (bool, bool) = (true, false);
    const YCC: (bool, bool) = (false, true);
    for (asked, bit, (rgb, ycc)) in [
        (C::Bt601, None, ANY),
        (C::Bt709, None, ANY),
        (C::XvYcc601, Some(F::XVYCC601), YCC),
        (C::XvYcc709, Some(F::XVYCC709), YCC),
        (C::SYcc601, Some(F::SYCC601), YCC),
        (C::OpYcc601, Some(F::OPYCC601), YCC),
        (C::OpRgb, Some(F::OPRGB), RGB),
        (C::Bt2020, None, ANY),
        (C::Bt2020ConstantLuminance, None, YCC),
        (C::DciP3D65, None, RGB),
        (C::DciP3Theater, None, RGB),
    ] {
        let only = with_bits(bit.unwrap_or(F::empty()));
        let all_but = with_bits(F::all().difference(bit.unwrap_or(F::empty())));
        let none = Declared {
            colorimetry: None,
            ..only
        };
        for encoding in ENCODINGS {
            let fits = if encoding == Rgb444 { rgb } else { ycc };
            let declared = if fits { "" } else { "f" };
            let undeclared = match (bit.is_some(), fits) {
                (true, true) => "u",
                (true, false) => "uf",
                (false, _) => declared,
            };
            assert_eq!(warned(only, encoding, asked), declared, "{asked:?}");
            for sink in [all_but, none] {
                assert_eq!(warned(sink, encoding, asked), undeclared, "{asked:?}");
            }
            // A DVI sink: only that no frame says it, whatever it declares. BT.2020 is
            // refused there.
            if !matches!(asked, C::Bt2020 | C::Bt2020ConstantLuminance) {
                for sink in [only, all_but, none] {
                    let dvi = Declared {
                        interface: SinkInterface::Dvi,
                        ..sink
                    };
                    assert_eq!(warned(dvi, encoding, asked), "d", "{asked:?}");
                }
            }
        }
    }
}

#[test]
fn a_standard_colorimetry_asks_for_nothing() {
    let dvi = Declared {
        interface: SinkInterface::Dvi,
        ..with_bits(ColorimetryFlags::empty())
    };
    for declared in [with_bits(ColorimetryFlags::empty()), dvi] {
        for encoding in ENCODINGS {
            let request = SignalRequest::new();
            let sent = sent(declared, encoding, request, &RuleOptions::new());
            assert_eq!(sent.colorimetry, Standard);
            assert!(sent.warnings.is_empty() && sent.reason.is_none());
        }
    }
}

#[test]
fn an_hdr_transfer_asks_for_bt2020_where_the_setting_says_so() {
    let pq = SignalRequest::new().with_transfer(Eotf::Pq);
    let follow = RuleOptions::new().with_hdr_colorimetry(HdrColorimetry::Bt2020);
    let declaring = |flags| Declared {
        hdr: Some((HdrEotf::all(), 1)),
        ..with_bits(flags)
    };
    let both = declaring(ColorimetryFlags::all());
    for encoding in ENCODINGS {
        // Kept, with BT.2020.
        let found = sent(both, encoding, pq, &follow);
        assert_eq!(found.transfer, Eotf::Pq);
        assert_eq!(found.colorimetry, Bt2020);
        assert_eq!(found.reason, Some(ColorimetryReason::FollowsTransfer));
        assert!(found.warnings.is_empty());

        // As asked without the setting.
        let found = sent(both, encoding, pq, &RuleOptions::new());
        assert_eq!(found.colorimetry, Standard);
        assert_eq!(found.reason, None);

        // HDR refused: nothing follows.
        let no_hdr = with_bits(ColorimetryFlags::all());
        let found = sent(no_hdr, encoding, pq, &follow);
        assert_eq!(found.transfer, Eotf::TraditionalGammaSdr);
        assert_eq!(found.colorimetry, Standard);
        assert_eq!(found.reason, None);

        // HDR kept, BT.2020 refused by the gate.
        let rules = follow.with_hdr_bt2020(HdrBt2020::NotRequired);
        let found = sent(declaring(ColorimetryFlags::empty()), encoding, pq, &rules);
        assert_eq!(found.transfer, Eotf::Pq);
        assert_eq!(found.colorimetry, Standard);
        assert_eq!(found.reason, Some(ColorimetryReason::Refused));
        assert!(matches!(found.warnings[..], [Warning::ColorimetryRefused]));

        // A named one is left as asked.
        let asked = pq.with_colorimetry(SignalColorimetry::Bt709);
        let found = sent(both, encoding, asked, &follow);
        assert_eq!(found.colorimetry, SignalColorimetry::Bt709);
        assert_eq!(found.reason, Some(ColorimetryReason::Requested));
    }
}

/// A refused transfer function leaves the BT.2020 that was asked for, and one that would
/// have followed it is not asked for.
#[test]
fn a_refused_hdr_transfer_leaves_the_bt2020_asked_for() {
    // No PQ.
    let declared = Declared {
        hdr: Some((HdrEotf::HDR, 1)),
        ..with_bits(ColorimetryFlags::all())
    };
    let pq = SignalRequest::new().with_transfer(Eotf::Pq);
    for encoding in ENCODINGS {
        let found = sent(
            declared,
            encoding,
            pq.with_colorimetry(Bt2020),
            &RuleOptions::new(),
        );
        assert_eq!(found.transfer, Eotf::TraditionalGammaSdr);
        assert_eq!(found.colorimetry, Bt2020);
        assert_eq!(found.reason, Some(ColorimetryReason::Requested));
        assert!(matches!(
            found.warnings[..],
            [Warning::HdrNotPermitted { .. }]
        ));

        let follow = RuleOptions::new().with_hdr_colorimetry(HdrColorimetry::Bt2020);
        let found = sent(declared, encoding, pq, &follow);
        assert_eq!(found.colorimetry, Standard);
        assert_eq!(found.reason, None);
    }
}

/// The HDR condition reads the Colorimetry block as the gate does.
#[test]
fn the_gate_says_how_hdr_reads_the_block() {
    let pq = SignalRequest::new().with_transfer(Eotf::Pq);
    let declaring = |flags| Declared {
        hdr: Some((HdrEotf::all(), 1)),
        ..with_bits(flags)
    };
    let rgb = ColorimetryFlags::BT2020RGB;
    let ycc = ColorimetryFlags::BT2020YCC;
    let cycc = ColorimetryFlags::BT2020CYCC;
    for flags in [rgb, ycc, cycc, ColorimetryFlags::empty()] {
        for encoding in ENCODINGS {
            let for_encoding = flags == if encoding == Rgb444 { rgb } else { ycc };
            for gate in GATES {
                let expected = match gate {
                    Bt2020Gate::RgbBit => flags == rgb,
                    Bt2020Gate::AnyBit => !flags.is_empty(),
                    _ => for_encoding,
                };
                let rules = RuleOptions::new().with_bt2020_gate(gate);
                let found = sent(declaring(flags), encoding, pq, &rules);
                assert_eq!(
                    found.transfer == Eotf::Pq,
                    expected,
                    "{flags:?} {encoding:?} {gate:?}"
                );
            }
            // With constant luminance asked for, its bit is the one of a YCbCr encoding.
            let asked = pq.with_colorimetry(Bt2020ConstantLuminance);
            let wanted = if encoding == Rgb444 { rgb } else { cycc };
            let found = sent(declaring(flags), encoding, asked, &RuleOptions::new());
            assert_eq!(found.transfer == Eotf::Pq, flags == wanted, "{flags:?}");
        }
    }
}

use super::*;
extern crate alloc;
use alloc::format;

#[test]
fn limit_source_display() {
    assert_eq!(format!("{}", LimitSource::Sink), "sink");
    assert_eq!(format!("{}", LimitSource::Source), "source");
    assert_eq!(format!("{}", LimitSource::Cable), "cable");
}

/// A rate a fraction of a megahertz above its limit does not read as equal to it.
#[test]
fn a_tmds_rate_is_shown_with_the_decimals_it_needs() {
    for (required_khz, limit_khz, text) in [
        (594_000, 340_000, "594 MHz exceeds sink limit of 340 MHz"),
        (
            340_001,
            340_000,
            "340.001 MHz exceeds sink limit of 340 MHz",
        ),
        (
            148_520,
            148_500,
            "148.52 MHz exceeds sink limit of 148.5 MHz",
        ),
        (25_020, 25_002, "25.02 MHz exceeds sink limit of 25.002 MHz"),
    ] {
        let violation = Violation::TmdsClockExceeded {
            required_khz,
            limit_khz,
            limit_source: LimitSource::Sink,
        };
        assert_eq!(format!("{violation}"), format!("TMDS rate {text}"));
    }
}

#[test]
fn no_tmds_rate_message() {
    use display_types::{ColorBitDepth, ColorFormat};

    let violation = Violation::NoTmdsRate {
        color_encoding: ColorFormat::YCbCr422,
        bit_depth: ColorBitDepth::Depth16,
    };
    assert_eq!(
        format!("{violation}"),
        "no TMDS rate, or none a u32 of kHz holds, for YCbCr422 at 16 bits"
    );
}

#[test]
fn frl_capacity_messages() {
    use crate::frl::{Assumptions, FrlShortfall, FrlUnverified, UnmodelledAudio};
    use display_types::cea861::AudioFormat;

    let rate = display_types::FrlRate::Rate6Gbps4Lanes;
    for (reason, text) in [
        (
            FrlUnverified::NoBlanking,
            "the mode has no horizontal blanking",
        ),
        (
            FrlUnverified::NoPixelClock,
            "the mode has no exact pixel clock",
        ),
        (
            FrlUnverified::UnknownRate,
            "the FRL rate is unknown to the computation",
        ),
        (
            FrlUnverified::UnsupportedEncoding,
            "the colour format is unknown to the computation",
        ),
        (FrlUnverified::Dsc, "DSC capacity is not computed yet"),
        (
            FrlUnverified::UnmodelledAudio(UnmodelledAudio::Format(AudioFormat::OneBitAudio)),
            "audio Format(OneBitAudio) has no packet model and is not counted",
        ),
        (FrlUnverified::AudioUnknown, "the sink's audio is unknown"),
    ] {
        assert_eq!(
            format!("{}", Warning::FrlCapacityUnverified { rate, reason }),
            format!("FRL capacity at Rate6Gbps4Lanes not verified: {text}")
        );
    }

    for (shortfall, text) in [
        (
            FrlShortfall::AudioBlanking {
                needed: 96,
                available: 95,
            },
            "blanking holds 95 tribytes, the audio needs 96",
        ),
        (
            FrlShortfall::Borrow,
            "the blanking is too short to lend the active video time",
        ),
        (
            FrlShortfall::BorrowLimit {
                borrowed: 401,
                limit: 400,
            },
            "the active video would borrow 401 tribytes, over the limit of 400",
        ),
        (
            FrlShortfall::Utilisation { margin_ppm: -1800 },
            "the line's characters exceed its capacity (margin -1800 ppm)",
        ),
    ] {
        let violation = Violation::FrlCapacityExceeded {
            rate,
            shortfall,
            audio: None,
        };
        assert_eq!(
            format!("{violation}"),
            format!("FRL rate Rate6Gbps4Lanes cannot carry the timing: {text}")
        );
    }

    assert_eq!(
        format!(
            "{}",
            Warning::FrlCapacityMarginal {
                rate,
                deciding: Assumptions::MARGIN_TOLERANCE,
                shortfall: FrlShortfall::Utilisation { margin_ppm: -1800 },
            }
        ),
        "FRL rate Rate6Gbps4Lanes is marginal for this timing: the line's characters exceed \
         its capacity (margin -1800 ppm) under the strict reading (deciding: \
         Assumptions(MARGIN_TOLERANCE))"
    );
}

#[test]
fn tagged_violation_display_includes_rule_and_message() {
    let tv = TaggedViolation {
        rule: "my_rule",
        violation: Violation::ColorEncodingUnsupported,
    };
    assert_eq!(
        format!("{tv}"),
        "[my_rule] color encoding not supported by sink"
    );
}

/// The rule's name read back from a violation tagged `name`.
#[cfg(feature = "serde")]
fn read_back(name: &str) -> &'static str {
    let json = serde_json::json!({ "rule": name, "violation": "ColorEncodingUnsupported" });
    let read: TaggedViolation<Violation> = serde_json::from_value(json).unwrap();
    assert!(matches!(
        read.violation,
        Violation::ColorEncodingUnsupported
    ));
    read.rule
}

/// Every rule the default engine runs, so that a new one cannot be left out.
#[cfg(feature = "serde")]
#[test]
fn a_built_in_rule_name_reads_back() {
    for rule in crate::engine::checks::DEFAULT_CHECKS {
        assert_eq!(read_back(rule.display_name()), rule.display_name());
    }
    assert_eq!(read_back("tmds_clock_ceiling"), "tmds_clock_ceiling");
}

#[cfg(feature = "serde")]
#[test]
fn another_rule_name_reads_back_as_unknown() {
    for name in ["my_rule", "", "dsc ", "DSC", "layered"] {
        assert_eq!(read_back(name), "unknown", "{name:?}");
    }
}

#[cfg(feature = "serde")]
#[test]
fn a_rule_name_that_is_no_text_is_refused() {
    let json = serde_json::json!({ "rule": 7, "violation": "ColorEncodingUnsupported" });
    let error = serde_json::from_value::<TaggedViolation<Violation>>(json).unwrap_err();
    assert!(format!("{error}").contains("a rule name"), "{error}");
}

/// Deserializing needs no `'static` input: a configuration or a rejection read from a
/// local string or a reader compiles.
#[cfg(all(feature = "serde", any(feature = "alloc", feature = "std")))]
#[test]
fn types_with_a_tagged_violation_deserialize_from_borrowed_input() {
    let owned = alloc::string::String::from(
        r#"{"rule":"color_encoding","violation":"ColorEncodingUnsupported"}"#,
    );
    let tagged: TaggedViolation<Violation> = serde_json::from_str(&owned).unwrap();
    assert!(matches!(
        tagged.violation,
        Violation::ColorEncodingUnsupported
    ));

    let empty = alloc::string::String::from("{}");
    assert!(serde_json::from_str::<crate::NegotiatedConfig>(&empty).is_err());
    assert!(serde_json::from_str::<crate::output::trace::ReasoningTrace>(&empty).is_err());
    assert!(
        serde_json::from_str::<crate::output::rejection::RejectedConfig<TaggedViolation>>(&empty)
            .is_err()
    );
}

#[test]
fn unknown_limits_are_named_in_words() {
    let message = |limits| format!("{}", Warning::SourceUnknown { limits });
    let prefix = "not checked against the source, which does not state: ";
    for (limits, names) in [
        (UnknownLimits::TMDS_RATE, "maximum TMDS rate"),
        (UnknownLimits::FRL_RATE, "maximum FRL rate"),
        (UnknownLimits::DSC, "DSC support"),
        (UnknownLimits::FORMATS, "output formats"),
        (UnknownLimits::VRR, "VRR support"),
        (
            UnknownLimits::all(),
            "maximum TMDS rate, maximum FRL rate, DSC support, output formats, VRR support",
        ),
        (
            UnknownLimits::TMDS_RATE | UnknownLimits::FORMATS,
            "maximum TMDS rate, output formats",
        ),
    ] {
        assert_eq!(message(limits), format!("{prefix}{names}"));
    }
}

#[test]
fn each_signalling_warning_says_what_is_wrong() {
    for (warning, message) in [
        (
            Warning::ColorimetryRefused,
            "BT.2020 not permitted, sent with standard colorimetry",
        ),
        (
            Warning::ColorimetryUndeclared,
            "colorimetry asked for is not declared by the sink",
        ),
        (
            Warning::ColorimetryNotOfFormat,
            "colorimetry asked for is not one of the encoding's",
        ),
        (
            Warning::ColorimetryNotSignallable,
            "colorimetry asked of a DVI sink, which no frame tells of it",
        ),
        (
            Warning::AllmNotDeclared,
            "ALLM asked for and not declared by the sink; off",
        ),
    ] {
        assert_eq!(format!("{warning}"), message);
    }
}

#[test]
fn the_conditions_hdr_fails_are_named() {
    let message = |missing| format!("{}", Warning::HdrNotPermitted { missing });
    let prefix = "HDR not permitted, sent SDR; missing: ";
    for (missing, names) in [
        (HdrMissing::EOTF, "a declared EOTF"),
        (HdrMissing::BT2020, "BT.2020"),
        (HdrMissing::METADATA_TYPE_1, "static metadata type 1"),
        (HdrMissing::DEPTH, "a depth above 8 bits"),
        (HdrMissing::HDMI, "an HDMI sink"),
        (
            HdrMissing::all(),
            "a declared EOTF, BT.2020, static metadata type 1, a depth above 8 bits, \
             an HDMI sink",
        ),
        (
            HdrMissing::BT2020.union(HdrMissing::HDMI),
            "BT.2020, an HDMI sink",
        ),
    ] {
        assert_eq!(message(missing), format!("{prefix}{names}"));
    }
}

#[test]
fn a_rate_that_needs_scrambling_is_shown_in_mhz() {
    assert_eq!(
        format!(
            "{}",
            Violation::ScramblingUnsupported {
                required_khz: 340_001
            }
        ),
        "TMDS rate 340.001 MHz needs scrambling, which the source lacks"
    );
}

#[test]
fn what_a_source_cannot_do_is_said_in_words() {
    for (violation, message) in [
        (
            Violation::InterlaceUnsupported,
            "interlaced mode; the source outputs none",
        ),
        (
            Violation::StereoUnsupported,
            "stereo timing; the source does not signal 3D",
        ),
        (
            Violation::SourceFormatUnsupported {
                color_encoding: display_types::ColorFormat::YCbCr420,
                bit_depth: display_types::ColorBitDepth::Depth10,
            },
            "source does not output YCbCr420 at 10 bits",
        ),
        (
            Violation::DscUnsupported,
            "DSC needs sink and source support",
        ),
    ] {
        assert_eq!(format!("{violation}"), message);
    }
}

#[test]
fn an_assumed_sink_limit_is_said_to_be_one() {
    assert_eq!(format!("{}", LimitSource::SinkAssumed), "assumed sink");
}

#[test]
fn a_refused_vrr_says_why() {
    let warning = Warning::VrrNotPossible {
        why: VrrObstacle::Narrow,
    };
    assert_eq!(
        alloc::format!("{warning}"),
        "VRR not possible: the sink's range is too narrow"
    );
}

#[test]
fn each_vrr_obstacle_is_named() {
    for (obstacle, text) in [
        (VrrObstacle::Dvi, "a DVI sink"),
        (VrrObstacle::Source, "the source has no VRR"),
        (VrrObstacle::NoRange, "the sink states no minimum rate"),
        (
            VrrObstacle::RangeValues,
            "the sink's range has a value out of the usual range",
        ),
        (VrrObstacle::TmdsLink, "a TMDS link"),
        (VrrObstacle::Interlaced, "an interlaced mode"),
        (VrrObstacle::FewLines, "fewer than 720 lines"),
        (VrrObstacle::NoRate, "the mode states no refresh rate"),
        (VrrObstacle::LowRate, "a rate below 50 Hz"),
        (
            VrrObstacle::AtMinimum,
            "a rate not above the sink's minimum",
        ),
        (VrrObstacle::AboveMaximum, "a rate above the sink's maximum"),
        (VrrObstacle::Narrow, "the sink's range is too narrow"),
    ] {
        assert_eq!(alloc::format!("{obstacle}"), text);
    }
}

#[test]
fn dsc_flag_messages() {
    for (flag, text) in [
        (DscSinkFlag::Native420, "native 4:2:0"),
        (DscSinkFlag::Bpc10, "10-bit"),
        (DscSinkFlag::Bpc12, "12-bit"),
        (DscSinkFlag::Bpc16, "16-bit"),
    ] {
        assert_eq!(
            format!("{}", Violation::DscFlagMissing { flag }),
            format!("the sink's DSC declaration lacks the {text} flag")
        );
    }
}

#[test]
fn audio_that_does_not_fit_messages() {
    use crate::frl::{AudioLoad, AudioPacketType, FrlShortfall};
    use display_types::AudioStream;
    use display_types::cea861::AudioFormat;

    let rate = display_types::FrlRate::Rate6Gbps4Lanes;
    let violation = Violation::FrlCapacityExceeded {
        rate,
        shortfall: FrlShortfall::Borrow,
        audio: Some(AudioLoad::new(AudioPacketType::HighBitRate, 192_000, 8)),
    };
    assert_eq!(
        format!("{violation}"),
        "FRL rate Rate6Gbps4Lanes cannot carry the timing with 8 channels at 192000 Hz in \
         high bit rate packets: the blanking is too short to lend the active video time"
    );
    let head = "FRL rate Rate6Gbps4Lanes carries the video and not the audio counted; ";
    for (fits, tail) in [
        (
            Some(AudioStream::new(AudioFormat::Lpcm, 2, 48_000)),
            "PCM with 2 channels at 48000 Hz fits",
        ),
        (None, "no PCM stream fits"),
    ] {
        assert_eq!(
            format!("{}", Warning::AudioExceedsLink { rate, fits }),
            format!("{head}{tail}")
        );
    }
    let load = AudioLoad::BASIC;
    let reduced = "FRL audio reduced to 2 channels at 48000 Hz in sample packets";
    for (unmet, tail) in [(false, ""), (true, ", less than asked for")] {
        assert_eq!(
            format!("{}", Warning::AudioReduced { load, unmet }),
            format!("{reduced}{tail}")
        );
    }
}

/// The results derive `Clone` and `PartialEq` for parameters that have them, as the built-in
/// warning and violation do.
#[test]
fn the_results_with_the_default_types_can_be_cloned_and_compared() {
    fn compared<T: Clone + PartialEq + Eq>() {}
    fn cloned<T: Clone>() {}
    compared::<Warning>();
    compared::<Violation>();
    compared::<TaggedViolation<Violation>>();
    compared::<crate::Summary>();
    compared::<crate::output::summary::PreferredMode>();
    cloned::<crate::NegotiatedConfig>();
    cloned::<crate::BestAfter>();
    #[cfg(any(feature = "alloc", feature = "std"))]
    cloned::<crate::Negotiation>();
}

use super::*;
use crate::engine::{ConstraintEngine, DefaultConstraintEngine};
use crate::frl::{Assumptions, AudioPacketType, FrlShortfall, UnmodelledAudio};
use crate::output::warning::TaggedViolation;
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, Inputs, RuleOptions, SignalRequest};
use alloc::vec::Vec;
use display_types::cea861::vic_to_mode;
use display_types::cea861::{AudioFormat, AudioFormatInfo, AudioSampleRates, ShortAudioDescriptor};
use display_types::{AudioStream, ColorBitDepth, ColorFormat, VideoMode};
use display_types::{DscConfig, FrlRate, LinkMode};

fn rule_check(sink: &SinkCapabilities<'_>, config: &CandidateConfig<'_>) -> Option<Violation> {
    <FrlCapacityCheck as ConstraintRule<Violation>>::check(
        &FrlCapacityCheck,
        Inputs::new(
            sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ),
        config,
    )
}

fn rule_warnings(sink: &SinkCapabilities<'_>, config: &CandidateConfig<'_>) -> Vec<Warning> {
    let mut out = Vec::new();
    <FrlCapacityCheck as ConstraintRule<Violation>>::warnings(
        &FrlCapacityCheck,
        Inputs::new(
            sink,
            &tmds_only_source(),
            &CableCapabilities::unconstrained(),
        ),
        config,
        &mut |w| out.push(w),
    );
    out
}

fn sad(format: AudioFormat, channels: u8, rates: AudioSampleRates) -> ShortAudioDescriptor {
    ShortAudioDescriptor::new(format, channels, rates, AudioFormatInfo::Raw(0))
}

/// A sink known to declare no audio (`audio: Some(empty)`).
fn no_audio_sink() -> SinkCapabilities<'static> {
    SinkCapabilities {
        audio: Some(&[]),
        ..hdmi_sink()
    }
}

/// The link at `rate`, TMDS for [`HdmiForumFrl::NotSupported`], which is never compressed.
fn link(rate: HdmiForumFrl, dsc: bool) -> LinkMode {
    FrlRate::try_from(rate).map_or(LinkMode::Tmds, |rate| LinkMode::Frl {
        rate,
        dsc: dsc.then(DscConfig::new),
    })
}

fn rgb(mode: &VideoMode, depth: ColorBitDepth, rate: HdmiForumFrl) -> CandidateConfig<'_> {
    CandidateConfig::new(mode, ColorFormat::Rgb444, depth, link(rate, false))
}

#[test]
fn rejects_a_rate_too_slow_for_the_timing() {
    // 3840×2160 @ 60 Hz RGB 12-bit at 3 Gbps × 3: the walkthrough's old top config.
    let mode = vic_to_mode(97).unwrap();
    let sink = no_audio_sink();
    let v = rule_check(
        &sink,
        &rgb(&mode, ColorBitDepth::Depth12, HdmiForumFrl::Rate3Gbps3Lanes),
    );
    assert!(matches!(
        v,
        Some(Violation::FrlCapacityExceeded {
            rate: FrlRate::Rate3Gbps3Lanes,
            shortfall: FrlShortfall::Borrow,
            ..
        })
    ));
    // 6 Gbps × 4 carries it: no violation, no warning.
    let config = rgb(&mode, ColorBitDepth::Depth12, HdmiForumFrl::Rate6Gbps4Lanes);
    assert!(rule_check(&sink, &config).is_none());
    assert!(rule_warnings(&sink, &config).is_empty());
}

#[test]
fn marginal_rate_is_accepted_with_a_warning() {
    // 1920 + 280 at 289.109 MHz, 10-bit, 3 Gbps × 3: only the margin tolerance decides
    // (see frl::tests::margin_tolerance_alone_decides).
    let mode = VideoMode::new(1920, 1080, 120u32, false)
        .with_pixel_clock(289_109)
        .with_h_blank(280);
    let sink = no_audio_sink();
    let config = rgb(&mode, ColorBitDepth::Depth10, HdmiForumFrl::Rate3Gbps3Lanes);
    assert!(rule_check(&sink, &config).is_none());
    let w = rule_warnings(&sink, &config);
    assert_eq!(w.len(), 1);
    assert!(matches!(
        w[0],
        Warning::FrlCapacityMarginal {
            deciding: Assumptions::MARGIN_TOLERANCE,
            ..
        }
    ));
}

#[test]
fn sink_audio_that_does_not_fit_is_rejected() {
    // Blanking 95 at 8 bpc holds the ACR packets, not 8-channel 192 kHz audio
    // (see frl::tests::audio_blanking_boundary).
    let mode = VideoMode::new(3840, 2160, 120u32, false)
        .with_pixel_clock(533_250)
        .with_h_blank(95);
    let eight_at_192k = [sad(AudioFormat::Lpcm, 8, AudioSampleRates::HZ_192000)];
    let mut sink = no_audio_sink();
    let config = rgb(&mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes);
    assert!(rule_check(&sink, &config).is_none());
    sink.audio = Some(&eight_at_192k);
    assert!(matches!(
        rule_check(&sink, &config),
        Some(Violation::FrlCapacityExceeded {
            shortfall: FrlShortfall::AudioBlanking {
                needed: 96,
                available: 95
            },
            ..
        })
    ));
}

#[test]
fn unverifiable_candidates_are_accepted_with_a_warning() {
    let sink = hdmi_sink();
    let rate = HdmiForumFrl::Rate12Gbps4Lanes;
    let unverified = |w: &[Warning]| match w {
        [Warning::FrlCapacityUnverified { reason, .. }] => Some(*reason),
        _ => None,
    };
    // No blanking (a mode known by resolution and refresh rate only).
    let bare = VideoMode::new(3840, 2160, 60u32, false).with_pixel_clock(594_000);
    let config = rgb(&bare, ColorBitDepth::Depth8, rate);
    assert!(rule_check(&sink, &config).is_none());
    assert_eq!(
        unverified(&rule_warnings(&sink, &config)),
        Some(FrlUnverified::NoBlanking)
    );
    // DSC.
    let mode = vic_to_mode(97).unwrap();
    let dsc = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        link(rate, true),
    );
    assert!(rule_check(&sink, &dsc).is_none());
    assert_eq!(
        unverified(&rule_warnings(&sink, &dsc)),
        Some(FrlUnverified::Dsc)
    );
    // TMDS: not this rule's concern.
    let tmds = rgb(&mode, ColorBitDepth::Depth8, HdmiForumFrl::NotSupported);
    assert!(rule_check(&sink, &tmds).is_none());
    assert!(rule_warnings(&sink, &tmds).is_empty());
}

#[test]
fn unmodelled_audio_is_reported() {
    let mode = vic_to_mode(97).unwrap();
    let dst = sad(AudioFormat::Dst, 6, AudioSampleRates::HZ_44100);
    let one_bit = sad(AudioFormat::OneBitAudio, 2, AudioSampleRates::HZ_44100);
    // Each kind once, though DST is declared twice; L-PCM has a model.
    let descriptors = [
        dst.clone(),
        sad(AudioFormat::Lpcm, 2, AudioSampleRates::HZ_48000),
        one_bit,
        dst,
    ];
    let sink = SinkCapabilities {
        audio: Some(&descriptors),
        multi_streams: 2,
        audio_3d_descriptors: 1,
        ..no_audio_sink()
    };
    let config = rgb(&mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes);
    let kinds = |sink: &SinkCapabilities<'_>| {
        rule_warnings(sink, &config)
            .into_iter()
            .map(|warning| match warning {
                Warning::FrlCapacityUnverified {
                    reason: FrlUnverified::UnmodelledAudio(audio),
                    ..
                } => audio,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        kinds(&sink),
        [
            UnmodelledAudio::Format(AudioFormat::Dst),
            UnmodelledAudio::Format(AudioFormat::OneBitAudio),
            UnmodelledAudio::MultiStream { max_streams: 2 },
            UnmodelledAudio::Audio3d { descriptors: 1 },
        ]
    );
    // One stream is no multi-stream audio.
    let single = SinkCapabilities {
        audio: Some(&[]),
        multi_streams: 1,
        audio_3d_descriptors: 0,
        ..sink
    };
    assert!(kinds(&single).is_empty());
}

#[test]
fn unknown_sink_audio_is_reported_and_the_video_still_checked() {
    // A hand-built sink (audio None): no silent "no audio".
    let mode = vic_to_mode(97).unwrap();
    let sink = hdmi_sink();
    let ok = rgb(&mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes);
    assert!(matches!(
        rule_warnings(&sink, &ok)[..],
        [Warning::FrlCapacityUnverified {
            reason: FrlUnverified::AudioUnknown,
            ..
        }]
    ));
    // The video is still checked: a rate too slow is still rejected.
    let slow = rgb(&mode, ColorBitDepth::Depth12, HdmiForumFrl::Rate3Gbps3Lanes);
    assert!(rule_check(&sink, &slow).is_some());
}

#[test]
fn default_engine_collects_warnings_of_accepted_candidates() {
    let mode = VideoMode::new(1920, 1080, 120u32, false)
        .with_pixel_clock(289_109)
        .with_h_blank(280);
    // No HDMI Forum block: the FRL ceiling check rejects, and no warnings come.
    let sink = no_audio_sink();
    let config = rgb(&mode, ColorBitDepth::Depth10, HdmiForumFrl::Rate3Gbps3Lanes);
    let engine = DefaultConstraintEngine::default();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let rejected: crate::engine::CheckResult<Warning, TaggedViolation<Violation>> =
        engine.check(Inputs::new(&sink, &source, &cable), &config);
    assert!(rejected.is_err());

    // A rule list with only the capacity check accepts it, with the warning.
    static ONLY_CAPACITY: crate::engine::CheckList<Violation> = &[&FrlCapacityCheck];
    let engine = DefaultConstraintEngine::with_checks(ONLY_CAPACITY);
    let accepted = engine
        .check(Inputs::new(&sink, &source, &cable), &config)
        .unwrap();
    let warnings = accepted.iter().collect::<Vec<_>>();
    assert!(matches!(
        warnings[..],
        [Warning::FrlCapacityMarginal { .. }]
    ));
}

const fn load(packet_type: AudioPacketType, sample_rate_hz: u32, channels: u8) -> AudioLoad {
    AudioLoad::new(packet_type, sample_rate_hz, channels)
}

/// What `setting` counts for `sink`, with `stream` asked for.
fn loads_under(
    sink: &SinkCapabilities<'_>,
    stream: Option<AudioStream>,
    setting: FrlAudioLoad,
) -> Vec<AudioLoad> {
    let request = SignalRequest::new().with_audio(stream);
    let rules = RuleOptions::new().with_frl_audio_load(setting);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(sink, &source, &cable)
        .with_request(&request)
        .with_rules(&rules);
    counted(inputs).0.loads().collect()
}

const EVERY_LOAD_SETTING: [FrlAudioLoad; 5] = [
    FrlAudioLoad::Stated,
    FrlAudioLoad::SinkMaxima,
    FrlAudioLoad::SinkMaximaSample,
    FrlAudioLoad::PerDescriptor,
    FrlAudioLoad::None,
];

/// The highest rate and the highest channel count on different descriptors.
#[test]
fn each_load_of_a_sink() {
    use AudioPacketType::{HighBitRate, Sample};
    use FrlAudioLoad::{None, PerDescriptor, SinkMaxima, SinkMaximaSample, Stated};

    let lpcm = [
        sad(AudioFormat::Lpcm, 2, AudioSampleRates::HZ_192000),
        sad(AudioFormat::Lpcm, 8, AudioSampleRates::HZ_48000),
    ];
    let with_dts_hd = [
        lpcm[0].clone(),
        lpcm[1].clone(),
        sad(AudioFormat::DtsHd, 6, AudioSampleRates::HZ_48000),
    ];
    let sink = SinkCapabilities {
        audio: Some(&lpcm),
        ..no_audio_sink()
    };
    let hd = SinkCapabilities {
        audio: Some(&with_dts_hd),
        ..no_audio_sink()
    };
    let stream = AudioStream::new(AudioFormat::Ac3, 2, 44_100);
    let asked = [load(Sample, 44_100, 2)];
    let each = [load(Sample, 192_000, 2), load(Sample, 48_000, 8)];
    let maxima = [load(Sample, 192_000, 8)];
    let hbr_maxima = [load(HighBitRate, 192_000, 8)];
    let hd_each = [each[0], each[1], load(HighBitRate, 192_000, 6)];

    // (setting, without a stream, with DTS-HD listed)
    let cases: [(_, &[AudioLoad], &[AudioLoad]); 5] = [
        (Stated, &maxima, &hbr_maxima),
        (SinkMaxima, &maxima, &hbr_maxima),
        (SinkMaximaSample, &maxima, &maxima),
        (PerDescriptor, &each, &hd_each),
        (None, &[], &[]),
    ];
    for (setting, plain, listed) in cases {
        assert_eq!(
            loads_under(&sink, Option::None, setting),
            plain,
            "{setting:?}"
        );
        assert_eq!(
            loads_under(&hd, Option::None, setting),
            listed,
            "{setting:?}"
        );
        // Only `Stated` reads the stream.
        let (plain, listed) = if setting == Stated {
            (&asked[..], &asked[..])
        } else {
            (plain, listed)
        };
        assert_eq!(
            loads_under(&sink, Some(stream), setting),
            plain,
            "{setting:?}"
        );
        assert_eq!(
            loads_under(&hd, Some(stream), setting),
            listed,
            "{setting:?}"
        );
    }
}

/// MLP listed makes High Bit Rate packets as DTS-HD does; a compressed format's values
/// count as they stand; extended and reserved codes are left out.
#[test]
fn what_the_maxima_take() {
    use AudioPacketType::{HighBitRate, Sample};
    use FrlAudioLoad::{SinkMaxima, SinkMaximaSample};

    let mlp = [sad(AudioFormat::MlpTrueHd, 6, AudioSampleRates::HZ_96000)];
    let ac3 = [
        sad(AudioFormat::Lpcm, 2, AudioSampleRates::HZ_48000),
        sad(AudioFormat::Ac3, 6, AudioSampleRates::HZ_96000),
        sad(AudioFormat::Extended(13), 32, AudioSampleRates::HZ_192000),
        sad(AudioFormat::Reserved(0), 16, AudioSampleRates::HZ_176400),
    ];
    let sink = |audio| SinkCapabilities {
        audio: Some(audio),
        ..no_audio_sink()
    };
    for (setting, packets) in [(SinkMaxima, HighBitRate), (SinkMaximaSample, Sample)] {
        assert_eq!(
            loads_under(&sink(&mlp), None, setting),
            [load(packets, 96_000, 6)]
        );
        assert_eq!(
            loads_under(&sink(&ac3), None, setting),
            [load(Sample, 96_000, 6)]
        );
        // Extended and reserved codes only: nothing.
        assert!(loads_under(&sink(&ac3[2..]), None, setting).is_empty());
    }
}

/// The basic format is part of the maxima of a sink that declares basic audio, on each of
/// the two values by itself; no descriptors leave it alone.
#[test]
fn basic_audio_and_no_descriptors() {
    use AudioPacketType::Sample;
    use FrlAudioLoad::{PerDescriptor, SinkMaxima, SinkMaximaSample, Stated};

    let low = [sad(AudioFormat::Lpcm, 1, AudioSampleRates::HZ_96000)];
    let slow = [sad(AudioFormat::Lpcm, 6, AudioSampleRates::HZ_32000)];
    let basic = |audio| SinkCapabilities {
        audio: Some(audio),
        basic_audio: true,
        ..no_audio_sink()
    };
    for setting in [Stated, SinkMaxima, SinkMaximaSample] {
        assert_eq!(
            loads_under(&basic(&low), None, setting),
            [load(Sample, 96_000, 2)]
        );
        assert_eq!(
            loads_under(&basic(&slow), None, setting),
            [load(Sample, 48_000, 6)]
        );
        assert_eq!(loads_under(&basic(&[]), None, setting), [AudioLoad::BASIC]);
        assert!(loads_under(&no_audio_sink(), None, setting).is_empty());
    }
    assert_eq!(
        loads_under(&basic(&[]), None, PerDescriptor),
        [AudioLoad::BASIC]
    );
}

/// Unknown audio counts nothing from the sink, and the stream asked for under `Stated`.
#[test]
fn unknown_audio_counts_only_a_stream() {
    let sink = SinkCapabilities {
        basic_audio: true,
        ..hdmi_sink()
    };
    let stream = AudioStream::new(AudioFormat::Lpcm, 8, 192_000);
    for setting in EVERY_LOAD_SETTING {
        assert!(loads_under(&sink, None, setting).is_empty(), "{setting:?}");
        let expected: &[AudioLoad] = if setting == FrlAudioLoad::Stated {
            &[AudioLoad::new(AudioPacketType::Sample, 192_000, 8)]
        } else {
            &[]
        };
        assert_eq!(loads_under(&sink, Some(stream), setting), expected);
    }
}

/// What is reported unverified: a counted stream's own format only, the sink's audio where
/// the sink is counted, nothing under `None`.
#[test]
fn what_is_unverified_follows_what_is_counted() {
    let mode = vic_to_mode(97).unwrap();
    let config = rgb(&mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes);
    let dst = [sad(AudioFormat::Dst, 6, AudioSampleRates::HZ_44100)];
    let unmodelled = SinkCapabilities {
        audio: Some(&dst),
        multi_streams: 2,
        ..no_audio_sink()
    };
    let unknown = hdmi_sink();
    let pcm = AudioStream::new(AudioFormat::Lpcm, 2, 48_000);
    let one_bit = AudioStream::new(AudioFormat::OneBitAudio, 2, 44_100);
    let reasons = |sink: &SinkCapabilities<'_>, stream, setting| {
        let request = SignalRequest::new().with_audio(stream);
        let rules = RuleOptions::new().with_frl_audio_load(setting);
        let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
        let mut out = Vec::new();
        <FrlCapacityCheck as ConstraintRule<Violation>>::warnings(
            &FrlCapacityCheck,
            Inputs::new(sink, &source, &cable)
                .with_request(&request)
                .with_rules(&rules),
            &config,
            &mut |warning| match warning {
                Warning::FrlCapacityUnverified { reason, .. } => out.push(reason),
                other => panic!("{other:?}"),
            },
        );
        out
    };
    let of_sink = [
        FrlUnverified::UnmodelledAudio(UnmodelledAudio::Format(AudioFormat::Dst)),
        FrlUnverified::UnmodelledAudio(UnmodelledAudio::MultiStream { max_streams: 2 }),
    ];
    let of_stream = [FrlUnverified::UnmodelledAudio(UnmodelledAudio::Format(
        AudioFormat::OneBitAudio,
    ))];
    for setting in EVERY_LOAD_SETTING {
        let stated = setting == FrlAudioLoad::Stated;
        let none = setting == FrlAudioLoad::None;
        let sinks: (&[FrlUnverified], &[FrlUnverified]) = if none {
            (&[], &[])
        } else {
            (&of_sink, &[FrlUnverified::AudioUnknown])
        };
        assert_eq!(reasons(&unmodelled, None, setting), sinks.0, "{setting:?}");
        assert_eq!(reasons(&unknown, None, setting), sinks.1, "{setting:?}");
        for sink in [&unmodelled, &unknown] {
            let of_sink: &[FrlUnverified] = if core::ptr::eq(sink, &unknown) {
                sinks.1
            } else {
                sinks.0
            };
            let expected_pcm = if stated { &[][..] } else { of_sink };
            assert_eq!(
                reasons(sink, Some(pcm), setting),
                expected_pcm,
                "{setting:?}"
            );
            let expected = if stated { &of_stream[..] } else { of_sink };
            assert_eq!(
                reasons(sink, Some(one_bit), setting),
                expected,
                "{setting:?}"
            );
        }
    }
}

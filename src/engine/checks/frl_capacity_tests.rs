use super::*;
use crate::engine::checks::DscSinkFlags;
use crate::engine::{ConstraintEngine, DefaultConstraintEngine};
use crate::frl::{Assumptions, AudioPacketType, FrlShortfall, UnmodelledAudio};
use crate::output::warning::TaggedViolation;
use crate::types::sink::hdmi_sink;
use crate::types::source::{DscCapabilities, tmds_only_source};
use crate::types::{
    CableCapabilities, ForumFacts, Inputs, RuleOptions, SignalRequest, SourceCapabilities, Support,
};
use alloc::vec::Vec;
use display_types::cea861::vic_to_mode;
use display_types::cea861::{AudioFormat, AudioFormatInfo, AudioSampleRates, ShortAudioDescriptor};
use display_types::cea861::{HdmiDscMaxSlices, HdmiForumDsc};
use display_types::{AudioStream, ColorBitDepth, ColorFormat, SinkInterface, VideoMode};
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
fn a_sinks_audio_that_does_not_fit_is_warned_of() {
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
    // The load is the sink's, not a stated stream's: it warns, and names what fits of
    // the one rate declared.
    assert!(rule_check(&sink, &config).is_none());
    assert!(matches!(
        rule_warnings(&sink, &config)[..],
        [Warning::AudioExceedsLink {
            rate: FrlRate::Rate12Gbps4Lanes,
            fits: Some(AudioStream {
                channels: 2,
                sample_rate_hz: 192_000,
                ..
            }),
        }]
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
/// count as they stand; extended and reserved codes count only as sample packets.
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
    }
    // Extended and reserved codes are left out of one and count in the other.
    assert_eq!(
        loads_under(&sink(&ac3), None, SinkMaxima),
        [load(Sample, 96_000, 6)]
    );
    assert!(loads_under(&sink(&ac3[2..]), None, SinkMaxima).is_empty());
    for audio in [&ac3[..], &ac3[2..]] {
        assert_eq!(
            loads_under(&sink(audio), None, SinkMaximaSample),
            [load(Sample, 192_000, 32)]
        );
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

// Timings for audio that does not fit. 8-channel sample packets at 192 kHz take 2 packets
// a line of each of the first two.

/// The video fits under every reading, and 95 blanking tribytes hold 1 packet, not 2.
fn video_fits() -> (VideoMode, ColorBitDepth, HdmiForumFrl) {
    let mode = VideoMode::new(3840, 2160, 120u32, false)
        .with_pixel_clock(533_250)
        .with_h_blank(95);
    (mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes)
}

/// The video is marginal (a margin of about -0.6%), and a second packet takes it past
/// -1%.
fn video_marginal() -> (VideoMode, ColorBitDepth, HdmiForumFrl) {
    let mode = VideoMode::new(1920, 1080, 120u32, false)
        .with_pixel_clock(290_350)
        .with_h_blank(280);
    (mode, ColorBitDepth::Depth10, HdmiForumFrl::Rate3Gbps3Lanes)
}

/// 3840x2160 at 60 Hz in 12 bits does not fit 3 Gbps on 3 lanes.
fn video_exceeded() -> (VideoMode, ColorBitDepth, HdmiForumFrl) {
    let mode = vic_to_mode(97).unwrap();
    (mode, ColorBitDepth::Depth12, HdmiForumFrl::Rate3Gbps3Lanes)
}

const EIGHT_AT_192K: AudioLoad = AudioLoad::new(AudioPacketType::Sample, 192_000, 8);
const PCM_8_192K: AudioStream = AudioStream::new(AudioFormat::Lpcm, 8, 192_000);

fn lpcm(channels: u8, rates: AudioSampleRates) -> ShortAudioDescriptor {
    sad(AudioFormat::Lpcm, channels, rates)
}

/// A sink that can take any format compressed, with `audio`.
fn compressing_sink(audio: &[ShortAudioDescriptor]) -> SinkCapabilities<'_> {
    let dsc = HdmiForumDsc::new(
        true,
        true,
        false,
        false,
        false,
        true,
        true,
        true,
        HdmiForumFrl::Rate12Gbps4Lanes,
        HdmiDscMaxSlices::Slices4,
        0,
    );
    SinkCapabilities {
        audio: Some(audio),
        forum: Some(ForumFacts {
            dsc: Some(dsc),
            ..ForumFacts::new()
        }),
        ..hdmi_sink()
    }
}

fn source_with_dsc(dsc: Support<DscCapabilities>) -> SourceCapabilities {
    tmds_only_source().with_dsc(dsc)
}

const fn compresses() -> Support<DscCapabilities> {
    Support::Yes(DscCapabilities::new(true, 8, 192))
}

/// The violation and the warnings of the capacity rule.
fn judged(
    sink: &SinkCapabilities<'_>,
    source: &SourceCapabilities,
    stream: Option<AudioStream>,
    rules: RuleOptions,
    timing: &(VideoMode, ColorBitDepth, HdmiForumFrl),
) -> (Option<Violation>, Vec<Warning>) {
    let (mode, depth, rate) = timing;
    let config = rgb(mode, *depth, *rate);
    let request = SignalRequest::new().with_audio(stream);
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(sink, source, &cable)
        .with_request(&request)
        .with_rules(&rules);
    let violation =
        <FrlCapacityCheck as ConstraintRule<Violation>>::check(&FrlCapacityCheck, inputs, &config);
    let mut warnings = Vec::new();
    <FrlCapacityCheck as ConstraintRule<Violation>>::warnings(
        &FrlCapacityCheck,
        inputs,
        &config,
        &mut |w| warnings.push(w),
    );
    (violation, warnings)
}

/// What became of a candidate, in short.
#[derive(Debug, PartialEq)]
enum Outcome {
    /// Refused, naming this load.
    Refused(Option<AudioLoad>),
    ExceedsLink {
        marginal: bool,
    },
    Reduced {
        unmet: bool,
        marginal: bool,
    },
}

fn outcome((violation, warnings): (Option<Violation>, Vec<Warning>)) -> Outcome {
    match violation {
        Some(Violation::FrlCapacityExceeded { audio, .. }) => Outcome::Refused(audio),
        Some(other) => panic!("{other:?}"),
        None => {
            let marginal = |rest: &[Warning]| match rest {
                [] => false,
                [Warning::FrlCapacityMarginal { .. }] => true,
                other => panic!("{other:?}"),
            };
            match &warnings[..] {
                [Warning::AudioExceedsLink { .. }, rest @ ..] => Outcome::ExceedsLink {
                    marginal: marginal(rest),
                },
                [Warning::AudioReduced { load, unmet }, rest @ ..] => {
                    assert_eq!(*load, AudioLoad::BASIC);
                    Outcome::Reduced {
                        unmet: *unmet,
                        marginal: marginal(rest),
                    }
                }
                other => panic!("{other:?}"),
            }
        }
    }
}

#[test]
fn the_timings_are_as_said() {
    for (timing, video) in [
        (video_fits(), FrlVerdict::Fits),
        (video_marginal(), FrlVerdict::Marginal),
        (video_exceeded(), FrlVerdict::Exceeded),
    ] {
        let (mode, depth, rate) = timing;
        let verdict = |audio| {
            let input = FrlCapacityInput::from_mode(
                &mode,
                FrlRate::try_from(rate).unwrap(),
                ColorFormat::Rgb444,
                depth,
                audio,
            )
            .unwrap();
            frl_capacity(&input).verdict()
        };
        assert_eq!(verdict(FrlAudio::None), video);
        assert_eq!(verdict(FrlAudio::Load(EIGHT_AT_192K)), FrlVerdict::Exceeded);
        assert_eq!(verdict(FrlAudio::Load(AudioLoad::BASIC)), video);
    }
}

#[test]
fn each_overflow_of_a_stream_and_of_a_sinks_load() {
    use FrlAudioOverflow::{ReduceThenReject, Reject, RejectStated, Warn};

    let audio = [lpcm(8, AudioSampleRates::HZ_192000)];
    let sink = compressing_sink(&audio);
    let refused = || Outcome::Refused(Some(EIGHT_AT_192K));
    // Compression available, unavailable and unknown.
    let sources = [
        (source_with_dsc(compresses()), true),
        (source_with_dsc(Support::No), false),
        (source_with_dsc(Support::Unknown), false),
    ];
    for (source, compressible) in &sources {
        for stream in [Some(PCM_8_192K), None] {
            let stated = stream.is_some();
            for overflow in [RejectStated, Reject, ReduceThenReject, Warn] {
                let rules = RuleOptions::new().with_frl_audio_overflow(overflow);
                for (timing, marginal) in [(video_fits(), false), (video_marginal(), true)] {
                    let expected = match overflow {
                        Reject => refused(),
                        RejectStated if stated => refused(),
                        RejectStated | Warn => Outcome::ExceedsLink { marginal },
                        ReduceThenReject if *compressible => refused(),
                        ReduceThenReject => Outcome::Reduced {
                            unmet: stated,
                            marginal,
                        },
                    };
                    let found = outcome(judged(&sink, source, stream, rules, &timing));
                    assert_eq!(found, expected, "{overflow:?} {stated} {marginal}");
                }
                // The video alone does not fit: refused whatever is set, naming no audio.
                let found = outcome(judged(&sink, source, stream, rules, &video_exceeded()));
                assert_eq!(found, Outcome::Refused(None), "{overflow:?}");
            }
        }
    }
}

/// A warned marginal state is that of what the candidate is accepted with: the video alone
/// under `AudioExceedsLink`.
#[test]
fn the_marginal_warning_beside_exceeds_link_is_the_videos() {
    let audio = [lpcm(8, AudioSampleRates::HZ_192000)];
    let sink = compressing_sink(&audio);
    let source = source_with_dsc(Support::No);
    let timing = video_marginal();
    let none = RuleOptions::new().with_frl_audio_load(FrlAudioLoad::None);
    let (_, video) = judged(&sink, &source, None, none, &timing);
    let (_, found) = judged(&sink, &source, None, RuleOptions::new(), &timing);
    let parts = |warning: &Warning| match warning {
        Warning::FrlCapacityMarginal {
            deciding,
            shortfall,
            ..
        } => (*deciding, *shortfall),
        other => panic!("{other:?}"),
    };
    assert_eq!(found.len(), 2);
    assert_eq!(parts(&found[1]), parts(&video[0]));
}

/// The formats that cannot be compressed: a sink without the flag or without a DSC rate, a
/// source without DSC 1.2.
#[test]
fn what_cannot_be_compressed_is_reduced() {
    let audio = [lpcm(8, AudioSampleRates::HZ_192000)];
    let rules = RuleOptions::new().with_frl_audio_overflow(FrlAudioOverflow::ReduceThenReject);
    let source = source_with_dsc(compresses());
    let timing = video_marginal();
    let reduced = |sink: &SinkCapabilities<'_>, source: &SourceCapabilities, rules| match outcome(
        judged(sink, source, None, rules, &timing),
    ) {
        Outcome::Refused(_) => false,
        Outcome::Reduced { .. } => true,
        other => panic!("{other:?}"),
    };
    let all = compressing_sink(&audio);
    assert!(!reduced(&all, &source, rules));
    let old = source_with_dsc(Support::Yes(DscCapabilities::new(false, 8, 192)));
    assert!(reduced(&all, &old, rules));

    let with = |change: fn(&mut HdmiForumDsc)| {
        let mut sink = all;
        change(sink.forum.as_mut().unwrap().dsc.as_mut().unwrap());
        sink
    };
    // The timing is 10-bit.
    let no_flag = with(|dsc| dsc.bpc10 = false);
    assert!(reduced(&no_flag, &source, rules));
    let ignored = rules.with_dsc_sink_flags(DscSinkFlags::Ignored);
    assert!(!reduced(&no_flag, &source, ignored));
    assert!(reduced(
        &with(|dsc| dsc.max_frl_rate = HdmiForumFrl::NotSupported),
        &source,
        rules
    ));
    assert!(reduced(&with(|dsc| dsc.dsc_1p2 = false), &source, rules));
    let none = SinkCapabilities { forum: None, ..all };
    assert!(reduced(&none, &source, rules));
}

/// The stream asked for is unmet where it has more channels or a higher rate than what is
/// counted in its place.
#[test]
fn when_the_stream_asked_for_is_unmet() {
    let audio = [lpcm(8, AudioSampleRates::HZ_192000)];
    let sink = compressing_sink(&audio);
    let source = source_with_dsc(Support::No);
    let rules = RuleOptions::new()
        .with_frl_audio_load(FrlAudioLoad::SinkMaxima)
        .with_frl_audio_overflow(FrlAudioOverflow::ReduceThenReject);
    for (channels, rate, unmet) in [
        (2, 48_000, false),
        (1, 44_100, false),
        (3, 48_000, true),
        (2, 96_000, true),
    ] {
        let stream = AudioStream::new(AudioFormat::Lpcm, channels, rate);
        let found = outcome(judged(&sink, &source, Some(stream), rules, &video_fits()));
        assert_eq!(
            found,
            Outcome::Reduced {
                unmet,
                marginal: false
            },
            "{channels} {rate}"
        );
    }
}

/// A line of 90 us: 80 blanking tribytes hold the clock regeneration packet and not the two
/// packets of two channels at 48 kHz.
fn long_line() -> (VideoMode, ColorBitDepth, HdmiForumFrl) {
    let mode = VideoMode::new(820, 600, 18u32, false)
        .with_pixel_clock(10_000)
        .with_h_blank(80);
    (mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate3Gbps3Lanes)
}

#[test]
fn a_reduced_load_that_does_not_fit_either_refuses() {
    let audio = [lpcm(8, AudioSampleRates::HZ_192000)];
    let sink = compressing_sink(&audio);
    let source = source_with_dsc(Support::No);
    let rules = RuleOptions::new().with_frl_audio_overflow(FrlAudioOverflow::ReduceThenReject);
    let (violation, warnings) = judged(&sink, &source, None, rules, &long_line());
    assert!(matches!(
        violation,
        Some(Violation::FrlCapacityExceeded {
            audio: Some(AudioLoad::BASIC),
            shortfall: FrlShortfall::AudioBlanking {
                needed: 96,
                available: 80
            },
            ..
        })
    ));
    assert!(warnings.is_empty());

    // 32 kHz is one packet there, 44.1 kHz two.
    let warn = RuleOptions::new().with_frl_audio_overflow(FrlAudioOverflow::Warn);
    let (_, warnings) = judged(&sink, &source, None, warn, &long_line());
    assert!(matches!(
        warnings[..],
        [Warning::AudioExceedsLink {
            fits: Some(AudioStream {
                channels: 2,
                sample_rate_hz: 32_000,
                ..
            }),
            ..
        }]
    ));
}

/// Under `PerDescriptor` the violation names the heaviest descriptor, the first of equals.
#[test]
fn the_load_named_is_the_heaviest() {
    use AudioSampleRates as Rates;

    let rules = RuleOptions::new()
        .with_frl_audio_load(FrlAudioLoad::PerDescriptor)
        .with_frl_audio_overflow(FrlAudioOverflow::Reject);
    let light = lpcm(2, Rates::HZ_48000);
    let heavy = lpcm(8, Rates::HZ_192000);
    let as_heavy = lpcm(6, Rates::HZ_192000);
    let six = AudioLoad::new(AudioPacketType::Sample, 192_000, 6);
    for (audio, named) in [
        ([light.clone(), heavy.clone()], EIGHT_AT_192K),
        ([heavy.clone(), light], EIGHT_AT_192K),
        ([heavy.clone(), as_heavy.clone()], EIGHT_AT_192K),
        ([as_heavy, heavy], six),
    ] {
        let sink = compressing_sink(&audio);
        let source = source_with_dsc(Support::No);
        let found = outcome(judged(&sink, &source, None, rules, &video_fits()));
        assert_eq!(found, Outcome::Refused(Some(named)));
    }
}

/// The stream that fits: the most channels, then the highest rate, of the L-PCM
/// descriptors and the basic format, no worse than the video alone.
#[test]
fn the_stream_that_fits() {
    use AudioSampleRates as Rates;

    let fitting = |sink: &SinkCapabilities<'_>, timing: (VideoMode, _, _), video| {
        let (mode, depth, rate) = timing;
        let input = FrlCapacityInput::from_mode(
            &mode,
            FrlRate::try_from(rate).unwrap(),
            ColorFormat::Rgb444,
            depth,
            FrlAudio::None,
        )
        .unwrap();
        fitting_stream(sink, &input, video).map(|stream| {
            assert_eq!(stream.format, AudioFormat::Lpcm);
            (stream.channels, stream.sample_rate_hz)
        })
    };
    let hdmi = |audio| SinkCapabilities {
        audio: Some(audio),
        ..hdmi_sink()
    };
    let dvi = |audio| SinkCapabilities {
        interface: SinkInterface::Dvi,
        ..hdmi(audio)
    };
    let eight = [lpcm(8, Rates::HZ_192000 | Rates::HZ_48000)];
    // 8 channels fit at 48 kHz and not at 192 kHz: the channels come before the rate.
    assert_eq!(
        fitting(&hdmi(&eight), video_fits(), FrlVerdict::Fits),
        Some((8, 48_000))
    );
    // At 192 kHz alone, only 2 channels do.
    let fast = [lpcm(8, Rates::HZ_192000)];
    assert_eq!(
        fitting(&hdmi(&fast), video_fits(), FrlVerdict::Fits),
        Some((2, 192_000))
    );
    // Where all fits, the most channels, then the highest rate.
    let roomy = || {
        let mode = vic_to_mode(97).unwrap();
        (mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes)
    };
    let many_slow_or_few_fast = [
        lpcm(2, Rates::HZ_192000),
        lpcm(6, Rates::HZ_44100 | Rates::HZ_96000),
    ];
    let mut reversed = many_slow_or_few_fast.clone();
    reversed.reverse();
    for audio in [&many_slow_or_few_fast, &reversed] {
        assert_eq!(
            fitting(&hdmi(audio), roomy(), FrlVerdict::Fits),
            Some((6, 96_000))
        );
    }
    // The basic format, with no descriptor, unknown audio, or only compressed ones.
    let compressed = [sad(AudioFormat::Ac3, 8, Rates::HZ_192000)];
    for sink in [hdmi(&[]), hdmi_sink(), hdmi(&compressed)] {
        assert_eq!(fitting(&sink, roomy(), FrlVerdict::Fits), Some((2, 48_000)));
    }
    // A DVI sink has no basic format.
    assert_eq!(fitting(&dvi(&[]), roomy(), FrlVerdict::Fits), None);
    assert_eq!(
        fitting(&dvi(&eight), roomy(), FrlVerdict::Fits),
        Some((8, 192_000))
    );
    // 576 lines with 100 blanking tribytes: 8 channels at 192 kHz fit under one reading of
    // the layout only, which is no worse than a marginal video and worse than one that
    // fits.
    let sd = || {
        let mode = VideoMode::new(720, 576, 50u32, false)
            .with_pixel_clock(27_000)
            .with_h_blank(100);
        (mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate3Gbps3Lanes)
    };
    assert_eq!(
        fitting(&hdmi(&fast), sd(), FrlVerdict::Fits),
        Some((2, 192_000))
    );
    assert_eq!(
        fitting(&hdmi(&fast), sd(), FrlVerdict::Marginal),
        Some((8, 192_000))
    );
    // Nothing fits a line without room for any audio packet but the clock's.
    let full = || {
        let mode = VideoMode::new(3840, 2160, 120u32, false)
            .with_pixel_clock(533_250)
            .with_h_blank(63);
        (mode, ColorBitDepth::Depth8, HdmiForumFrl::Rate12Gbps4Lanes)
    };
    assert_eq!(fitting(&hdmi(&eight), full(), FrlVerdict::Fits), None);
}

/// `report` is that of the video with the audio counted.
#[test]
fn the_report_counts_what_the_rule_counts() {
    let audio = [lpcm(8, AudioSampleRates::HZ_192000)];
    let sink = compressing_sink(&audio);
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let (mode, depth, rate) = video_fits();
    let config = rgb(&mode, depth, rate);
    for (load, verdict) in [
        (FrlAudioLoad::SinkMaximaSample, FrlVerdict::Exceeded),
        (FrlAudioLoad::None, FrlVerdict::Fits),
    ] {
        let rules = RuleOptions::new().with_frl_audio_load(load);
        let inputs = Inputs::new(&sink, &source, &cable).with_rules(&rules);
        let report = FrlCapacityCheck::report(inputs, &config).unwrap().unwrap();
        assert_eq!(report.verdict(), verdict, "{load:?}");
    }
}

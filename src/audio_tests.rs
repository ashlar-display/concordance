use super::*;
use crate::engine::checks::AudioDeclaredCheck;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{Violation, Warning};
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, CandidateConfig, Inputs, SignalRequest};
use alloc::format;
use alloc::vec::Vec;
use display_types::cea861::AudioFormatInfo;
use display_types::{ColorBitDepth, ColorFormat, LinkMode, SinkInterface, VideoMode};

use AudioSampleRates as Rates;

fn sad(format: AudioFormat, channels: u8, rates: Rates) -> ShortAudioDescriptor {
    ShortAudioDescriptor::new(format, channels, rates, AudioFormatInfo::Raw(0))
}

fn lpcm(channels: u8, rates: Rates) -> ShortAudioDescriptor {
    sad(AudioFormat::Lpcm, channels, rates)
}

fn declaring(audio: &[ShortAudioDescriptor]) -> SinkCapabilities<'_> {
    SinkCapabilities {
        audio: Some(audio),
        ..hdmi_sink()
    }
}

fn dvi<'a>(sink: SinkCapabilities<'a>) -> SinkCapabilities<'a> {
    SinkCapabilities {
        interface: SinkInterface::Dvi,
        ..sink
    }
}

const fn cap(max_channels: u8, sample_rates: Rates) -> PcmCapability {
    PcmCapability {
        max_channels,
        sample_rates,
    }
}

fn basic_rates() -> Rates {
    Rates::HZ_32000 | Rates::HZ_44100 | Rates::HZ_48000
}

fn listed(sink: &SinkCapabilities<'_>, rules: RuleOptions) -> Vec<PcmCapability> {
    pcm_capabilities(sink, &rules).collect()
}

fn stream(format: AudioFormat, channels: u8, hz: u32) -> AudioStream {
    AudioStream::new(format, channels, hz)
}

fn pcm(channels: u8, hz: u32) -> AudioStream {
    stream(AudioFormat::Lpcm, channels, hz)
}

#[test]
fn every_hdmi_sink_takes_the_basic_format() {
    let basic = [cap(2, basic_rates())];
    let rules = RuleOptions::new();
    let flagged = SinkCapabilities {
        basic_audio: true,
        ..declaring(&[])
    };
    for sink in [hdmi_sink(), declaring(&[]), flagged] {
        for limits in [AudioLimits::PerDescriptor, AudioLimits::Unions] {
            assert_eq!(listed(&sink, rules.with_audio_limits(limits)), basic);
        }
        for hz in [32_000, 44_100, 48_000] {
            assert_eq!(check_audio(&sink, &pcm(2, hz), &rules), Ok(()));
            assert_eq!(check_audio(&sink, &pcm(1, hz), &rules), Ok(()));
        }
    }
    let eight = [lpcm(8, Rates::HZ_192000)];
    for sink in [dvi(hdmi_sink()), dvi(declaring(&eight))] {
        assert_eq!(listed(&sink, rules), []);
        assert_eq!(
            check_audio(&sink, &pcm(2, 48_000), &rules),
            Err(AudioUnsupported::Dvi)
        );
    }
}

#[test]
fn a_descriptor_is_read_as_its_carrier() {
    let all = Rates::all();
    let fast = Rates::HZ_176400 | Rates::HZ_192000;
    let row = |format, rates| listed(&declaring(&[sad(format, 6, rates)]), RuleOptions::new());
    let basic = cap(2, basic_rates());
    for (format, expected) in [
        (AudioFormat::Lpcm, cap(6, all)),
        (AudioFormat::Mpeg1, cap(6, all)),
        (AudioFormat::Extended(13), cap(6, all)),
        (AudioFormat::Ac3, cap(2, basic_rates())),
        (AudioFormat::Dts, cap(2, basic_rates())),
        (AudioFormat::EnhancedAc3, cap(2, fast)),
        (AudioFormat::DtsHd, cap(8, fast)),
        (AudioFormat::MlpTrueHd, cap(8, fast)),
    ] {
        assert_eq!(row(format, all), [basic, expected], "{format:?}");
    }
    // Each rate on its own: what it gives an AC-3 or DTS carrier, and a fast one.
    for (rate, slow, fast) in [
        (Rates::HZ_32000, Rates::HZ_32000, None),
        (Rates::HZ_44100, Rates::HZ_44100, Some(Rates::HZ_176400)),
        (Rates::HZ_88200, Rates::HZ_44100, Some(Rates::HZ_176400)),
        (Rates::HZ_176400, Rates::HZ_44100, Some(Rates::HZ_176400)),
        (Rates::HZ_48000, Rates::HZ_48000, Some(Rates::HZ_192000)),
        (Rates::HZ_96000, Rates::HZ_48000, Some(Rates::HZ_192000)),
        (Rates::HZ_192000, Rates::HZ_48000, Some(Rates::HZ_192000)),
    ] {
        assert_eq!(row(AudioFormat::Ac3, rate), [basic, cap(2, slow)]);
        for (format, channels) in [(AudioFormat::EnhancedAc3, 2), (AudioFormat::DtsHd, 8)] {
            let mut expected = Vec::from([basic]);
            expected.extend(fast.map(|rate| cap(channels, rate)));
            assert_eq!(row(format, rate), expected, "{format:?} {rate:?}");
        }
    }
}

#[test]
fn an_e_ac_3_descriptor_admits_two_channels_at_four_times_its_rate() {
    let rules = RuleOptions::new();
    let at = |rates, hz| {
        let audio = [sad(AudioFormat::EnhancedAc3, 8, rates)];
        check_audio(&declaring(&audio), &pcm(2, hz), &rules)
    };
    assert_eq!(at(Rates::HZ_48000, 192_000), Ok(()));
    let refused = Err(AudioUnsupported::NotDeclared);
    assert_eq!(at(Rates::HZ_48000, 96_000), refused);
    assert_eq!(at(Rates::HZ_32000, 192_000), refused);
    assert_eq!(at(Rates::HZ_32000, 176_400), refused);
}

#[test]
fn a_rate_and_a_channel_count_come_from_one_descriptor_or_from_two() {
    let audio = [lpcm(8, Rates::HZ_48000), lpcm(2, Rates::HZ_192000)];
    let sink = declaring(&audio);
    let rules = RuleOptions::new();
    assert_eq!(
        check_audio(&sink, &pcm(8, 192_000), &rules),
        Err(AudioUnsupported::NotDeclared)
    );
    let unions = rules.with_audio_limits(AudioLimits::Unions);
    assert_eq!(check_audio(&sink, &pcm(8, 192_000), &unions), Ok(()));
    assert_eq!(
        listed(&sink, unions),
        [cap(8, basic_rates() | Rates::HZ_192000)]
    );
    // Nothing is mapped to a carrier.
    let audio = [sad(AudioFormat::EnhancedAc3, 6, Rates::HZ_48000)];
    assert_eq!(listed(&declaring(&audio), unions), [cap(6, basic_rates())]);
}

#[test]
fn lpcm_descriptors_alone_bound_the_channels_where_set() {
    let rules = RuleOptions::new().with_pcm_channels(PcmChannels::LpcmOnly);
    let dts_hd = sad(AudioFormat::DtsHd, 8, Rates::HZ_192000);
    let six = lpcm(6, Rates::HZ_48000);
    let audio = [dts_hd.clone(), six];
    let sink = declaring(&audio);
    assert_eq!(
        check_audio(&sink, &pcm(8, 192_000), &RuleOptions::new()),
        Ok(())
    );
    assert_eq!(check_audio(&sink, &pcm(6, 192_000), &rules), Ok(()));
    assert_eq!(
        check_audio(&sink, &pcm(7, 192_000), &rules),
        Err(AudioUnsupported::NotDeclared)
    );
    // Two without an L-PCM descriptor, and with one of a single channel.
    for audio in [
        Vec::from([dts_hd.clone()]),
        Vec::from([dts_hd.clone(), lpcm(1, Rates::HZ_48000)]),
    ] {
        let sink = declaring(&audio);
        let most = listed(&sink, rules).iter().map(|c| c.max_channels).max();
        assert_eq!(most, Some(2));
    }
    // A compressed stream is not bound by it.
    let sink = declaring(core::slice::from_ref(&dts_hd));
    let master = stream(AudioFormat::DtsHd, 8, 192_000);
    assert_eq!(check_audio(&sink, &master, &rules), Ok(()));
}

#[test]
fn compressed_streams_need_a_carrier_and_where_set_a_descriptor() {
    let gated = RuleOptions::new().with_compressed_formats(CompressedFormats::Listed);
    let open = RuleOptions::new();
    let ac3 = stream(AudioFormat::Ac3, 2, 48_000);
    let plus = stream(AudioFormat::EnhancedAc3, 2, 192_000);
    let audio = [sad(AudioFormat::EnhancedAc3, 6, Rates::HZ_48000)];
    let sink = declaring(&audio);
    assert_eq!(check_audio(&sink, &ac3, &open), Ok(()));
    assert_eq!(check_audio(&sink, &plus, &open), Ok(()));
    assert_eq!(
        check_audio(&sink, &ac3, &gated),
        Err(AudioUnsupported::FormatNotListed)
    );
    assert_eq!(check_audio(&sink, &plus, &gated), Ok(()));
    // Listed, and the carrier is not there.
    let audio = [sad(AudioFormat::EnhancedAc3, 6, Rates::HZ_32000)];
    for rules in [open, gated] {
        assert_eq!(
            check_audio(&declaring(&audio), &plus, &rules),
            Err(AudioUnsupported::NotDeclared)
        );
    }
    // PCM needs no descriptor of its own under either.
    assert_eq!(
        check_audio(&declaring(&[]), &pcm(2, 48_000), &gated),
        Ok(())
    );
    // 3D Audio is PCM.
    let three_d = stream(AudioFormat::Extended(13), 2, 48_000);
    assert_eq!(check_audio(&declaring(&[]), &three_d, &gated), Ok(()));
    let extended = stream(AudioFormat::Extended(12), 2, 48_000);
    assert_eq!(
        check_audio(&declaring(&[]), &extended, &gated),
        Err(AudioUnsupported::FormatNotListed)
    );
}

#[test]
fn a_sink_whose_audio_is_unknown_takes_the_basic_format_only() {
    let sink = hdmi_sink();
    let rules = RuleOptions::new();
    let unknown = Err(AudioUnsupported::Unknown);
    assert_eq!(check_audio(&sink, &pcm(3, 48_000), &rules), unknown);
    assert_eq!(check_audio(&sink, &pcm(2, 96_000), &rules), unknown);
    let ac3 = stream(AudioFormat::Ac3, 2, 48_000);
    assert_eq!(check_audio(&sink, &ac3, &rules), Ok(()));
    let gated = rules.with_compressed_formats(CompressedFormats::Listed);
    assert_eq!(check_audio(&sink, &ac3, &gated), unknown);
}

#[test]
fn no_channels_and_unstated_rates_are_not_declared() {
    let audio = [lpcm(8, Rates::all())];
    let sink = declaring(&audio);
    let rules = RuleOptions::new();
    let refused = Err(AudioUnsupported::NotDeclared);
    assert_eq!(check_audio(&sink, &pcm(0, 48_000), &rules), refused);
    assert_eq!(check_audio(&sink, &pcm(9, 48_000), &rules), refused);
    assert_eq!(check_audio(&sink, &pcm(2, 22_050), &rules), refused);
    assert_eq!(check_audio(&sink, &pcm(8, 192_000), &rules), Ok(()));
}

/// `pcm_capabilities` and `check_audio` agree on every PCM stream, whatever is set.
#[test]
fn the_list_and_the_check_agree() {
    let mixed = [
        lpcm(6, Rates::HZ_48000 | Rates::HZ_96000),
        sad(AudioFormat::DtsHd, 8, Rates::HZ_44100),
        sad(AudioFormat::Ac3, 6, Rates::HZ_32000),
        sad(AudioFormat::Extended(13), 4, Rates::HZ_88200),
    ];
    let compressed = [sad(AudioFormat::EnhancedAc3, 8, Rates::HZ_48000)];
    let sinks = [
        hdmi_sink(),
        declaring(&[]),
        declaring(&mixed),
        declaring(&compressed),
        dvi(declaring(&mixed)),
    ];
    let hz = [
        22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000,
    ];
    for sink in &sinks {
        for limits in [AudioLimits::PerDescriptor, AudioLimits::Unions] {
            for channels_from in [PcmChannels::AnyDescriptor, PcmChannels::LpcmOnly] {
                for formats in [CompressedFormats::NotGated, CompressedFormats::Listed] {
                    let rules = RuleOptions::new()
                        .with_audio_limits(limits)
                        .with_pcm_channels(channels_from)
                        .with_compressed_formats(formats);
                    for channels in 0..=9 {
                        for hz in hz {
                            let asked = pcm(channels, hz);
                            let covered = pcm_capabilities(sink, &rules).any(|c| c.covers(&asked));
                            assert_eq!(
                                check_audio(sink, &asked, &rules).is_ok(),
                                covered,
                                "{channels} {hz} {rules:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_messages_of_each_reason() {
    for (why, text) in [
        (AudioUnsupported::Dvi, "a DVI sink takes no audio"),
        (AudioUnsupported::Unknown, "the sink's audio is unknown"),
        (
            AudioUnsupported::NotDeclared,
            "no declaration covers its rate and channels",
        ),
        (
            AudioUnsupported::FormatNotListed,
            "no descriptor is of its format",
        ),
    ] {
        assert_eq!(
            format!("{}", Warning::AudioNotDeclared { why }),
            format!("the sink does not take the audio stream: {text}")
        );
    }
}

/// The rule warns where the stream asked for does not pass, on a TMDS configuration too, and
/// rejects nothing.
#[test]
fn the_rule_warns_and_rejects_nothing() {
    let mut rgb8 = display_types::ColorCapabilities::default();
    rgb8.rgb444 = display_types::ColorBitDepths::BPC_8;
    let sink = SinkCapabilities {
        color_capabilities: rgb8,
        ..declaring(&[])
    };
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let mode = VideoMode::new(1920, 1080, 60u32, false).with_pixel_clock(148_500);
    let config = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    assert_eq!(
        <AudioDeclaredCheck as ConstraintRule<Violation>>::display_name(&AudioDeclaredCheck),
        "audio_declared"
    );
    let found = |asked| {
        let request = SignalRequest::new().with_audio(asked);
        let inputs = Inputs::new(&sink, &source, &cable).with_request(&request);
        assert!(
            <AudioDeclaredCheck as ConstraintRule<Violation>>::check(
                &AudioDeclaredCheck,
                inputs,
                &config
            )
            .is_none()
        );
        let mut warnings = Vec::new();
        <AudioDeclaredCheck as ConstraintRule<Violation>>::warnings(
            &AudioDeclaredCheck,
            inputs,
            &config,
            &mut |w| warnings.push(w),
        );
        warnings
    };
    assert!(found(None).is_empty());
    assert!(found(Some(pcm(2, 48_000))).is_empty());
    assert!(matches!(
        found(Some(pcm(8, 48_000)))[..],
        [Warning::AudioNotDeclared {
            why: AudioUnsupported::NotDeclared
        }]
    ));
    // The default rule list has it.
    let request = SignalRequest::new().with_audio(Some(pcm(8, 48_000)));
    let inputs = Inputs::new(&sink, &source, &cable).with_request(&request);
    let warnings = crate::is_config_viable(inputs, &config).unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| matches!(w, Warning::AudioNotDeclared { .. }))
    );
}

use display_types::cea861::{AudioFormat, HdmiForumFrl};
use display_types::{AudioStream, LinkMode};

use crate::audio::PcmCapability;
use crate::diagnostic::Diagnostic;
use crate::engine::checks::dsc::can_compress;
use crate::engine::rule::ConstraintRule;
use crate::frl::{
    Assumptions, AudioLoad, AudioMapping, AudioPacketType, FrlAudio, FrlCapacityInput,
    FrlCapacityReport, FrlShortfall, FrlUnverified, FrlVerdict, SAMPLE_RATES, UnmodelledAudio,
    frl_capacity, highest_rate,
};
use crate::output::warning::{Violation, Warning};
use crate::types::{CandidateConfig, Inputs, SinkCapabilities};

/// Maps an `HdmiForumFrl` rate to a comparable tier index.
///
/// Higher values represent higher bandwidth tiers. Unknown future values
/// (from `#[non_exhaustive]` additions) map to `0` — treated conservatively
/// as unsupported rather than panicking.
pub(in crate::engine) fn frl_tier(rate: HdmiForumFrl) -> u8 {
    match rate {
        HdmiForumFrl::NotSupported => 0,
        HdmiForumFrl::Rate3Gbps3Lanes => 1,
        HdmiForumFrl::Rate6Gbps3Lanes => 2,
        HdmiForumFrl::Rate6Gbps4Lanes => 3,
        HdmiForumFrl::Rate8Gbps4Lanes => 4,
        HdmiForumFrl::Rate10Gbps4Lanes => 5,
        HdmiForumFrl::Rate12Gbps4Lanes => 6,
        _ => 0,
    }
}

/// Whether [`FrlCeilingCheck`] lets a [DVI sink][SinkCapabilities::interface] that has an
/// HDMI Forum block use FRL. Such a sink has no HDMI VSDB, which an HDMI sink has.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DviFrl {
    /// No FRL: NVIDIA's driver takes a sink that is not HDMI as without FRL
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/nvidia-modeset/src/nvkms-hdmi.c:2366`–`:2368`), and AMD's marks a
    /// sink without HDMI as DVI and checks FRL only on HDMI (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/dc/link/link_detection.c:907`–`:912` and
    /// `:1447`–`:1449`).
    #[default]
    Refused,
    /// The rates the Forum block states: Amlogic's driver limits a DVI sink's encoding and
    /// depth, not its link (`CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_check_valid.c:314`–`:321` and `:382`–`:391`).
    AsStated,
}

/// Checks that the requested FRL rate does not exceed the ceiling imposed by
/// the sink, source, and cable.
///
/// TMDS candidates are not subject to this check.
/// A compressed candidate is held to the lower of the sink's DSC maximum and its link maximum:
/// NVIDIA's driver (open-gpu-kernel-modules `a4b95f6a2db0`,
/// `src/common/modeset/hdmipacket/nvhdmipkt_C671.c:455`–`:459`), Amlogic's
/// (`CoreELEC/common_drivers` `44c281f03228`,
/// `drivers/media/vout/hdmitx_common/hdmitx_check_valid.c:188`–`:195`) and i915 on a
/// protocol converter (Linux `4dce97c6c265`,
/// `drivers/gpu/drm/i915/display/intel_dp.c:4146`–`:4163`) do so.
/// A sink without an HF-SCDB declares no FRL support and imposes a ceiling of 0, as does a
/// [DVI sink][SinkCapabilities::interface] unless
/// [`RuleOptions::dvi_frl`][crate::RuleOptions::dvi_frl] says otherwise.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrlCeilingCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for FrlCeilingCheck {
    fn display_name(&self) -> &'static str {
        "frl_ceiling"
    }

    fn warnings(
        &self,
        _: Inputs<'_>,
        _: &crate::types::CandidateConfig<'_>,
        _: &mut dyn FnMut(crate::output::warning::Warning),
    ) {
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let Inputs {
            sink,
            source,
            cable,
            rules,
            ..
        } = inputs;
        let LinkMode::Frl { rate, dsc } = config.link else {
            return None;
        };

        let requested = frl_tier(rate.into());

        let sink_rate = sink
            .forum
            .as_ref()
            .filter(|_| !sink.is_dvi() || rules.dvi_frl == DviFrl::AsStated)
            .map_or(HdmiForumFrl::NotSupported, |hf| {
                if dsc.is_some() {
                    // Compressed transport is held to the sink's DSC maximum and to its link
                    // maximum. If the sink has no DSC section, DscCheck will reject the
                    // candidate; treat the ceiling as 0 here for a consistent safe result.
                    let dsc_max = hf
                        .dsc
                        .as_ref()
                        .map_or(HdmiForumFrl::NotSupported, |d| d.max_frl_rate);
                    core::cmp::min_by_key(dsc_max, hf.max_frl_rate, |&rate| frl_tier(rate))
                } else {
                    hf.max_frl_rate
                }
            });
        // An unknown source rate limits nothing.
        let source_rate = source.max_frl_rate.known();
        let cable_rate = cable.max_frl_rate;

        let sink_max = frl_tier(sink_rate);
        let source_max = source_rate.map(frl_tier);
        let cable_max = frl_tier(cable_rate);

        let other_max = sink_max.min(cable_max);
        let effective_max = source_max.map_or(other_max, |max| max.min(other_max));

        if requested > effective_max {
            use crate::output::warning::LimitSource;
            // Cable takes priority over source over sink when multiple parties share
            // the binding limit — cable replacement is the most actionable fix.
            let binding_source = source_rate.filter(|_| source_max == Some(effective_max));
            let (limit, limit_source) = if cable_max == effective_max {
                (cable_rate, LimitSource::Cable)
            } else if let Some(source_rate) = binding_source {
                (source_rate, LimitSource::Source)
            } else {
                (sink_rate, LimitSource::Sink)
            };
            Some(
                Violation::FrlRateExceeded {
                    requested: rate,
                    limit,
                    limit_source,
                }
                .into(),
            )
        } else {
            None
        }
    }
}
/// The audio [`FrlCapacityCheck`] counts against an FRL rate:
/// [`RuleOptions::frl_audio_load`][crate::RuleOptions::frl_audio_load].
///
/// The *sink's maxima* are the highest sample rate and the highest channel count over its
/// Short Audio Descriptors, each on its own, so that they need not be of one descriptor. A
/// compressed format's values count as they stand. Extended and reserved format codes are
/// left out of [`SinkMaxima`][Self::SinkMaxima] and count in
/// [`SinkMaximaSample`][Self::SinkMaximaSample]. Where the sink declares basic audio, two
/// channels at 48 kHz are part of them. NVIDIA's and AMD's drivers take the descriptors
/// alone, which differs only for a sink that states basic audio and no descriptor as high.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FrlAudioLoad {
    /// The stream asked for ([`SignalRequest::audio`][crate::SignalRequest::audio]), as
    /// HiSilicon's driver (`1ee91262fff0`, `drv_hdmi_frl.c:219`–`:220` and `:393`) and
    /// Xilinx's (embeddedsw `5aebf0defbcc`,
    /// `XilinxProcessorIPLib/drivers/v_hdmitxss1/src/xv_hdmitxss1_frl.c:713`–`:715`) count
    /// it; where none is asked for, as [`SinkMaxima`][Self::SinkMaxima].
    #[default]
    Stated,
    /// The sink's maxima, in High Bit Rate packets where DTS-HD or MLP is listed, else in
    /// Audio Sample Packets, whatever is asked for: NVIDIA's driver
    /// (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/hdmipacket/nvhdmipkt_C671.c:126`–`:172` and `:475`–`:478`).
    SinkMaxima,
    /// The sink's maxima over every descriptor, in Audio Sample Packets: AMD's driver, which
    /// copies each descriptor and leaves out no format code (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/amdgpu_dm/amdgpu_dm_helpers.c:251`–`:259` and
    /// `drivers/gpu/drm/amd/display/dc/core/dc_resource.c:5872`–`:5897`).
    SinkMaximaSample,
    /// The heaviest single descriptor, each as [`AudioLoad::from_descriptor`] maps it.
    PerDescriptor,
    /// No audio: Amlogic's driver chooses the rate without it (`CoreELEC/common_drivers`
    /// `44c281f03228`, `drivers/media/vout/hdmitx_common/hdmitx_common.c:1031`–`:1032`).
    None,
}

/// What [`FrlCapacityCheck`] does where an FRL rate carries the video and not the video
/// with the audio counted: [`RuleOptions::frl_audio_overflow`][crate::RuleOptions::frl_audio_overflow].
///
/// Where the rate does not carry the video alone, the candidate is rejected whatever is
/// set here.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FrlAudioOverflow {
    /// A stream asked for that was counted ([`FrlAudioLoad::Stated`]) rejects the candidate
    /// ([`Violation::FrlCapacityExceeded`]). A load taken from the sink's declarations
    /// accepts it with [`Warning::AudioExceedsLink`]: the source may send less than the sink
    /// declares. With no stream asked for, this departs from AMD's and NVIDIA's drivers,
    /// which reject on the sink's maxima.
    #[default]
    RejectStated,
    /// The candidate is rejected, whatever was counted: AMD's driver (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/dc/link/link_validation.c:411`–`:413` and
    /// `:560`–`:575`), HiSilicon's (`1ee91262fff0`, `drv_hdmi_dfm.c:225` and `:274`) and
    /// Xilinx's (embeddedsw `5aebf0defbcc`,
    /// `XilinxProcessorIPLib/drivers/v_hdmitxss1/src/xv_hdmitxss1_frl.c:729`–`:757`).
    Reject,
    /// NVIDIA's driver (open-gpu-kernel-modules `a4b95f6a2db0`,
    /// `src/common/modeset/hdmipacket/nvhdmipkt_C671.c:1137`–`:1149`): where the format
    /// cannot be compressed between these ends, two channels at 48 kHz in Audio Sample
    /// Packets are counted instead, accepting the candidate with [`Warning::AudioReduced`]
    /// or, where that does not fit either, rejecting it. Where it can, the candidate is
    /// rejected. A source whose DSC is unknown counts as not compressing.
    ReduceThenReject,
    /// The candidate is accepted with [`Warning::AudioExceedsLink`], whatever was counted.
    Warn,
}

/// What an FRL rate does with a candidate's video and the audio counted against it.
#[derive(Debug, Clone, Copy)]
enum Judged {
    /// It does not carry it.
    Refused {
        shortfall: FrlShortfall,
        /// The load that makes it fail, `None` where the video alone does.
        audio: Option<AudioLoad>,
    },
    /// The candidate is accepted.
    Accepted {
        /// What decides, where the load it is accepted with fits under some readings only.
        marginal: Option<(Assumptions, FrlShortfall)>,
        /// What happens to audio that does not fit.
        overflow: Option<Overflow>,
    },
}

/// Audio that does not fit, on an accepted candidate.
#[derive(Debug, Clone, Copy)]
enum Overflow {
    /// It is not carried; `video` is the verdict on the video alone.
    ExceedsLink { video: FrlVerdict },
    /// Two channels at 48 kHz are counted in its place.
    Reduced { unmet: bool },
}

/// The shortfall of a timing that fits under no reading.
fn exceeded(report: &FrlCapacityReport) -> Option<FrlShortfall> {
    match (report.verdict(), report.strict.result) {
        (FrlVerdict::Exceeded, Err(shortfall)) => Some(shortfall),
        _ => None,
    }
}

/// An accepted candidate whose marginal state is that of `report`.
fn accepted(report: &FrlCapacityReport, overflow: Option<Overflow>) -> Judged {
    let marginal = match (report.verdict(), report.strict.result) {
        (FrlVerdict::Marginal, Err(shortfall)) => Some((report.deciding, shortfall)),
        _ => None,
    };
    Judged::Accepted { marginal, overflow }
}

/// The load of `audio` that takes the most packets under the strict reading, the first of
/// equals.
fn heaviest_load(input: &FrlCapacityInput<'_>) -> Option<AudioLoad> {
    let packets = |load| {
        frl_capacity(&input.with_audio(FrlAudio::Load(load)))
            .strict
            .audio_packets_per_line
    };
    input
        .audio
        .loads()
        .map(|load| (load, packets(load)))
        .reduce(|heaviest, next| if next.1 > heaviest.1 { next } else { heaviest })
        .map(|(load, _)| load)
}

/// Judges `input`, the candidate's with the audio counted.
fn judge(inputs: Inputs<'_>, config: &CandidateConfig<'_>, input: &FrlCapacityInput<'_>) -> Judged {
    let report = frl_capacity(input);
    let Some(shortfall) = exceeded(&report) else {
        return accepted(&report, None);
    };
    let video = frl_capacity(&input.with_audio(FrlAudio::None));
    if let Some(shortfall) = exceeded(&video) {
        return Judged::Refused {
            shortfall,
            audio: None,
        };
    }
    let refused = Judged::Refused {
        shortfall,
        audio: heaviest_load(input),
    };
    let exceeds_link = accepted(
        &video,
        Some(Overflow::ExceedsLink {
            video: video.verdict(),
        }),
    );
    match inputs.rules.frl_audio_overflow {
        FrlAudioOverflow::RejectStated => match counted(inputs).1 {
            Counted::Stream(_) => refused,
            Counted::Sink | Counted::Nothing => exceeds_link,
        },
        FrlAudioOverflow::Reject => refused,
        FrlAudioOverflow::ReduceThenReject => {
            if can_compress(inputs, config.color_encoding, config.bit_depth) {
                return refused;
            }
            // Two channels at 48 kHz in Audio Sample Packets.
            let load = AudioLoad::BASIC;
            let reduced = frl_capacity(&input.with_audio(FrlAudio::Load(load)));
            if let Some(shortfall) = exceeded(&reduced) {
                return Judged::Refused {
                    shortfall,
                    audio: Some(load),
                };
            }
            // A stream in High Bit Rate packets has 8 channels, so the channels tell it.
            let unmet = inputs.request.audio.is_some_and(|stream| {
                stream.channels > load.channels || stream.sample_rate_hz > load.sample_rate_hz
            });
            accepted(&reduced, Some(Overflow::Reduced { unmet }))
        }
        FrlAudioOverflow::Warn => exceeds_link,
    }
}

/// Of the PCM streams the sink's L-PCM descriptors declare, and the basic format for an HDMI
/// sink, the one with the most channels, then the highest rate, that `input`'s rate carries
/// no worse than the video alone, whose verdict is `video`.
fn fitting_stream(
    sink: &SinkCapabilities<'_>,
    input: &FrlCapacityInput<'_>,
    video: FrlVerdict,
) -> Option<AudioStream> {
    // L-PCM travels in Audio Sample Packets.
    let fits = |channels, hz| {
        let load = AudioLoad::new(AudioPacketType::Sample, hz, channels);
        let verdict = frl_capacity(&input.with_audio(FrlAudio::Load(load))).verdict();
        verdict == FrlVerdict::Fits || verdict == video
    };
    // The basic format: every HDMI sink's.
    let basic = (!sink.is_dvi()).then_some((
        PcmCapability::BASIC.max_channels,
        PcmCapability::BASIC.sample_rates,
    ));
    let lpcm = sink
        .audio
        .unwrap_or_default()
        .iter()
        .filter(|sad| sad.format == AudioFormat::Lpcm)
        .map(|sad| (sad.max_channels, sad.sample_rates));
    basic
        .into_iter()
        .chain(lpcm)
        // Each declaration's best: most channels first, and SAMPLE_RATES highest first.
        .filter_map(|(max_channels, rates)| {
            (1..=max_channels)
                .rev()
                .flat_map(|channels| {
                    SAMPLE_RATES
                        .into_iter()
                        .filter(move |(flag, _)| rates.contains(*flag))
                        .map(move |(_, hz)| (channels, hz))
                })
                .find(|&(channels, hz)| fits(channels, hz))
        })
        .max()
        .map(|(channels, hz)| AudioStream::new(AudioFormat::Lpcm, channels, hz))
}

/// Whose audio is counted, which says what of it can be unverified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counted {
    /// The stream asked for; its format where that has no packet model and nothing is
    /// counted.
    Stream(Option<UnmodelledAudio>),
    /// A load taken from the sink's declarations.
    Sink,
    /// No audio, by the setting.
    Nothing,
}

/// The sink's maxima (see [`FrlAudioLoad`]): [`FrlAudioLoad::SinkMaxima`]'s if `as_nvidia`,
/// which leaves extended and reserved format codes out and takes High Bit Rate packets where
/// DTS-HD or MLP is listed, else [`FrlAudioLoad::SinkMaximaSample`]'s. `None` where the
/// sink's audio is unknown or gives no rate.
fn sink_maxima(sink: &SinkCapabilities<'_>, as_nvidia: bool) -> Option<AudioLoad> {
    let descriptors = sink.audio?;
    let mut packet_type = AudioPacketType::Sample;
    let (mut rate, mut channels) = if sink.basic_audio {
        (AudioLoad::BASIC.sample_rate_hz, AudioLoad::BASIC.channels)
    } else {
        (0, 0)
    };
    for sad in descriptors {
        match sad.format {
            AudioFormat::Extended(_) | AudioFormat::Reserved(_) if as_nvidia => continue,
            AudioFormat::DtsHd | AudioFormat::MlpTrueHd if as_nvidia => {
                packet_type = AudioPacketType::HighBitRate;
            }
            _ => {}
        }
        rate = rate.max(highest_rate(sad.sample_rates).unwrap_or(0));
        channels = channels.max(sad.max_channels);
    }
    (rate > 0).then_some(AudioLoad::new(packet_type, rate, channels))
}

/// The audio counted against an FRL rate, and whose it is.
fn counted<'a>(inputs: Inputs<'a>) -> (FrlAudio<'a>, Counted) {
    let Inputs {
        sink,
        request,
        rules,
        ..
    } = inputs;
    let maxima = |as_nvidia| {
        let audio = sink_maxima(sink, as_nvidia).map_or(FrlAudio::None, FrlAudio::Load);
        (audio, Counted::Sink)
    };
    match rules.frl_audio_load {
        FrlAudioLoad::Stated => match &request.audio {
            Some(stream) => match AudioLoad::from_stream(stream) {
                AudioMapping::Load(load) => (FrlAudio::Load(load), Counted::Stream(None)),
                AudioMapping::Unmodelled(audio) => (FrlAudio::None, Counted::Stream(Some(audio))),
                AudioMapping::NoSampleRate => (FrlAudio::None, Counted::Stream(None)),
            },
            None => maxima(true),
        },
        FrlAudioLoad::SinkMaxima => maxima(true),
        FrlAudioLoad::SinkMaximaSample => maxima(false),
        FrlAudioLoad::PerDescriptor => {
            let audio = sink
                .audio
                .map_or(FrlAudio::None, |descriptors| FrlAudio::Descriptors {
                    descriptors,
                    basic_audio: sink.basic_audio,
                });
            (audio, Counted::Sink)
        }
        FrlAudioLoad::None => (FrlAudio::None, Counted::Nothing),
    }
}

/// Checks that the candidate's FRL rate can carry its timing ([`frl_capacity`]).
///
/// Rejects a candidate only when the timing fits under no reading of the public capacity
/// computation ([`Violation::FrlCapacityExceeded`]). Where the video alone fits and the
/// video with the audio counted does not,
/// [`RuleOptions::frl_audio_overflow`][crate::RuleOptions::frl_audio_overflow] says whether
/// that rejects the candidate, warns of it or counts less audio. A timing that fits under some
/// readings is accepted with [`Warning::FrlCapacityMarginal`]; whether to keep it is the
/// caller's policy. When the capacity cannot be checked (no blanking or pixel clock, DSC)
/// or not fully (an unmodelled audio format, or unknown audio), the
/// candidate is accepted with [`Warning::FrlCapacityUnverified`]. TMDS candidates are
/// not its concern.
///
/// Which audio is counted, [`RuleOptions::frl_audio_load`][crate::RuleOptions::frl_audio_load]
/// says. Where a stream asked for is counted and its format has no packet model, the video is
/// checked without audio and each FRL candidate is reported unverified for it. Where the sink's
/// declarations are counted, audio with no packet model (some descriptor formats, multi-stream
/// and 3D audio) is reported once for each kind, and where its [`audio`][SinkCapabilities::audio]
/// is `None` each FRL candidate is reported unverified for audio.
pub struct FrlCapacityCheck;

impl FrlCapacityCheck {
    /// Calls `found` with each kind of audio the sink accepts that has no packet model, once:
    /// the descriptors' formats in their order, then multi-stream, then 3D audio.
    fn unmodelled_audio(sink: &SinkCapabilities<'_>, mut found: impl FnMut(UnmodelledAudio)) {
        let unmodelled = |sad| match AudioLoad::from_descriptor(sad) {
            AudioMapping::Unmodelled(audio) => Some(audio),
            AudioMapping::Load(_) | AudioMapping::NoSampleRate => None,
        };
        let descriptors = sink.audio.unwrap_or_default();
        for (i, sad) in descriptors.iter().enumerate() {
            let Some(audio) = unmodelled(sad) else {
                continue;
            };
            let earlier = descriptors[..i].iter().filter_map(unmodelled);
            if !earlier.into_iter().any(|other| other == audio) {
                found(audio);
            }
        }
        if sink.multi_streams > 1 {
            found(UnmodelledAudio::MultiStream {
                max_streams: sink.multi_streams,
            });
        }
        if sink.audio_3d_descriptors > 0 {
            found(UnmodelledAudio::Audio3d {
                descriptors: sink.audio_3d_descriptors,
            });
        }
    }

    /// The capacity report for the video with the audio counted
    /// ([`RuleOptions::frl_audio_load`][crate::RuleOptions::frl_audio_load]), with every
    /// intermediate value: `None` for TMDS candidates, `Err` when the capacity cannot be
    /// checked. Under [`FrlAudioLoad::None`] it is that of the video alone.
    ///
    /// The rule's violation and warnings carry only what explains the outcome (the
    /// shortfall, the deciding assumptions), to keep them small; this gives the rest, and
    /// is deterministic. Where the audio counted does not fit and the candidate is accepted,
    /// its marginal state is that of the video alone, or of the reduced load
    /// ([`FrlAudioOverflow`]), not of this report.
    pub fn report(
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
    ) -> Option<Result<FrlCapacityReport, FrlUnverified>> {
        Self::input(inputs, config).map(|input| input.map(|input| frl_capacity(&input)))
    }

    /// The input of [`report`][Self::report].
    fn input<'a>(
        inputs: Inputs<'a>,
        config: &CandidateConfig<'_>,
    ) -> Option<Result<FrlCapacityInput<'a>, FrlUnverified>> {
        let LinkMode::Frl { rate, dsc } = config.link else {
            return None;
        };
        if dsc.is_some() {
            return Some(Err(FrlUnverified::Dsc));
        }
        // Audio that cannot be counted is left out, and `warnings` reports it.
        let (audio, _) = counted(inputs);
        Some(FrlCapacityInput::from_mode(
            config.mode,
            rate,
            config.color_encoding,
            config.bit_depth,
            audio,
        ))
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for FrlCapacityCheck {
    fn display_name(&self) -> &'static str {
        "frl_capacity"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let LinkMode::Frl { rate, .. } = config.link else {
            return None;
        };
        let input = Self::input(inputs, config)?.ok()?;
        match judge(inputs, config, &input) {
            Judged::Refused { shortfall, audio } => Some(
                Violation::FrlCapacityExceeded {
                    rate,
                    shortfall,
                    audio,
                }
                .into(),
            ),
            Judged::Accepted { .. } => None,
        }
    }

    fn warnings(
        &self,
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
        warn: &mut dyn FnMut(Warning),
    ) {
        let Inputs { sink, .. } = inputs;
        let LinkMode::Frl { rate, .. } = config.link else {
            return;
        };
        let input = match Self::input(inputs, config) {
            None => return,
            Some(Err(reason)) => {
                warn(Warning::FrlCapacityUnverified { rate, reason });
                return;
            }
            Some(Ok(input)) => input,
        };
        let mut unverified = |reason| warn(Warning::FrlCapacityUnverified { rate, reason });
        match counted(inputs).1 {
            Counted::Stream(audio) => {
                if let Some(audio) = audio {
                    unverified(FrlUnverified::UnmodelledAudio(audio));
                }
            }
            Counted::Sink => {
                if sink.audio.is_none() {
                    unverified(FrlUnverified::AudioUnknown);
                }
                Self::unmodelled_audio(sink, |audio| {
                    unverified(FrlUnverified::UnmodelledAudio(audio));
                });
            }
            Counted::Nothing => {}
        }
        let Judged::Accepted { marginal, overflow } = judge(inputs, config, &input) else {
            return;
        };
        match overflow {
            Some(Overflow::ExceedsLink { video }) => warn(Warning::AudioExceedsLink {
                rate,
                fits: fitting_stream(sink, &input, video),
            }),
            Some(Overflow::Reduced { unmet }) => warn(Warning::AudioReduced {
                load: AudioLoad::BASIC,
                unmet,
            }),
            None => {}
        }
        if let Some((deciding, shortfall)) = marginal {
            warn(Warning::FrlCapacityMarginal {
                rate,
                deciding,
                shortfall,
            });
        }
    }
}

#[cfg(test)]
#[path = "frl_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "frl_capacity_tests.rs"]
mod capacity_tests;

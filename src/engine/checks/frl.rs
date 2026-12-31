use display_types::LinkMode;
use display_types::cea861::{AudioFormat, HdmiForumFrl};

use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::frl::{
    AudioLoad, AudioMapping, AudioPacketType, FrlAudio, FrlCapacityInput, FrlCapacityReport,
    FrlUnverified, FrlVerdict, UnmodelledAudio, frl_capacity, highest_rate,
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
/// compressed format's values count as they stand, and extended and reserved format codes
/// are left out. Where the sink declares basic audio, two channels at 48 kHz are part of
/// them. NVIDIA's and AMD's drivers take the descriptors alone, which differs only for a sink
/// that states basic audio and no descriptor as high.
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
    /// The sink's maxima in Audio Sample Packets: AMD's driver (Linux `4dce97c6c265`,
    /// `drivers/gpu/drm/amd/display/dc/core/dc_resource.c:5872`–`:5897`), which leaves
    /// out no format code.
    SinkMaximaSample,
    /// The heaviest single descriptor, each as [`AudioLoad::from_descriptor`] maps it.
    PerDescriptor,
    /// No audio: Amlogic's driver chooses the rate without it (`CoreELEC/common_drivers`
    /// `44c281f03228`, `drivers/media/vout/hdmitx_common/hdmitx_common.c:1031`–`:1032`).
    None,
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

/// The sink's maxima (see [`FrlAudioLoad`]), in High Bit Rate packets where DTS-HD or MLP is
/// listed if `hbr_where_listed`. `None` where the sink's audio is unknown or gives no rate.
fn sink_maxima(sink: &SinkCapabilities<'_>, hbr_where_listed: bool) -> Option<AudioLoad> {
    let descriptors = sink.audio?;
    let mut packet_type = AudioPacketType::Sample;
    let (mut rate, mut channels) = if sink.basic_audio {
        (AudioLoad::BASIC.sample_rate_hz, AudioLoad::BASIC.channels)
    } else {
        (0, 0)
    };
    for sad in descriptors {
        match sad.format {
            AudioFormat::Extended(_) | AudioFormat::Reserved(_) => continue,
            AudioFormat::DtsHd | AudioFormat::MlpTrueHd if hbr_where_listed => {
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
    let maxima = |hbr_where_listed| {
        let audio = sink_maxima(sink, hbr_where_listed).map_or(FrlAudio::None, FrlAudio::Load);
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
/// computation ([`Violation::FrlCapacityExceeded`]). A timing that fits under some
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

    /// The capacity report this rule bases its outcome on, with every intermediate
    /// value: `None` for TMDS candidates, `Err` when the capacity cannot be checked.
    ///
    /// The rule's violation and warnings carry only what explains the outcome (the
    /// shortfall, the deciding assumptions), to keep them small; this gives the rest, and
    /// is deterministic, so it reproduces exactly what the rule saw.
    pub fn report(
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
    ) -> Option<Result<FrlCapacityReport, FrlUnverified>> {
        let LinkMode::Frl { rate, dsc } = config.link else {
            return None;
        };
        if dsc.is_some() {
            return Some(Err(FrlUnverified::Dsc));
        }
        // Audio that cannot be counted is left out, and `warnings` reports it.
        let (audio, _) = counted(inputs);
        Some(
            FrlCapacityInput::from_mode(
                config.mode,
                rate,
                config.color_encoding,
                config.bit_depth,
                audio,
            )
            .map(|input| frl_capacity(&input)),
        )
    }
}

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for FrlCapacityCheck {
    fn display_name(&self) -> &'static str {
        "frl_capacity"
    }

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let report = Self::report(inputs, config)?.ok()?;
        if report.verdict() != FrlVerdict::Exceeded {
            return None;
        }
        let shortfall = report.strict.result.err()?;
        let LinkMode::Frl { rate, .. } = config.link else {
            return None;
        };
        Some(Violation::FrlCapacityExceeded { rate, shortfall }.into())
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
        let report = match Self::report(inputs, config) {
            None => return,
            Some(Err(reason)) => {
                warn(Warning::FrlCapacityUnverified { rate, reason });
                return;
            }
            Some(Ok(report)) => report,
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
        if let (FrlVerdict::Marginal, Err(shortfall)) = (report.verdict(), report.strict.result) {
            warn(Warning::FrlCapacityMarginal {
                rate,
                deciding: report.deciding,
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

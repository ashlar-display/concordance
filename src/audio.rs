//! Which audio streams a sink's declarations take.
//!
//! [`pcm_capabilities`] lists the PCM streams a sink takes and [`check_audio`] judges one
//! stream. Both read the sink alone, not the link: whether a configuration carries the audio
//! is the FRL capacity rule's to say ([`crate::frl`]). A negotiation puts
//! [`Warning::AudioNotDeclared`][crate::Warning::AudioNotDeclared] on its configurations
//! where the stream asked for does not pass.
//!
//! A stream is judged by the channels and the sample rate the link carries
//! ([`AudioStream`]). Sample sizes are not judged.

use crate::frl::{AudioLoad, SAMPLE_RATES};
use crate::types::{RuleOptions, SinkCapabilities};
use display_types::AudioStream;
use display_types::cea861::{AudioFormat, AudioSampleRates, ShortAudioDescriptor};

/// The extended format code of L-PCM 3D Audio, PCM like L-PCM itself.
const LPCM_3D_AUDIO: u8 = 13;

/// How a sink's Short Audio Descriptors bound a stream's channels and sample rate:
/// [`RuleOptions::audio_limits`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AudioLimits {
    /// One descriptor covers both the rate and the channels, each descriptor read as what
    /// its carrier needs: L-PCM, and a format not named here, as it stands; AC-3 and DTS
    /// two channels at 32 kHz, at 44.1 kHz for a rate of that family and at 48 kHz for one
    /// of that family; Enhanced AC-3 two channels, DTS-HD and MLP eight, at 176.4 or
    /// 192 kHz by the family, a 32 kHz rate giving none. The constraint of Linux's ALSA
    /// (`4dce97c6c265`, `sound/core/pcm_drm_eld.c:37`–`:148`). Chosen.
    #[default]
    PerDescriptor,
    /// Any declared rate with the largest declared channel count, nothing mapped to a
    /// carrier: Linux's HD-audio driver (`sound/hda/codecs/hdmi/eld.c:200`–`:231`).
    Unions,
}

/// Which descriptors bound a PCM stream's channels: [`RuleOptions::pcm_channels`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PcmChannels {
    /// Any descriptor, a compressed format's too, as [`AudioLimits`] reads it: Linux's ALSA
    /// and HD-audio constraints (`4dce97c6c265`, `sound/core/pcm_drm_eld.c:95`–`:148`,
    /// `sound/hda/codecs/hdmi/eld.c:208`–`:231`).
    #[default]
    AnyDescriptor,
    /// Besides that, no more channels than the largest L-PCM descriptor declares. The bound
    /// is PipeWire's count (`318141257335`, `spa/plugins/alsa/acp/alsa-util.c:2053` and
    /// `:2062`–`:2066`). Without such a descriptor its count is 0 and it marks every HDMI
    /// profile unsupported, two channels included (`spa/plugins/alsa/acp/alsa-mixer.c:5388`–
    /// `:5393`); this crate keeps two there, since every HDMI sink takes the basic format,
    /// and PipeWire has no such floor. Only descriptors of format code 1 count, so L-PCM 3D
    /// Audio is bounded by them and does not raise the bound.
    LpcmOnly,
}

/// Whether the sink's descriptors say which compressed formats it takes:
/// [`RuleOptions::compressed_formats`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CompressedFormats {
    /// They do not: a compressed stream needs only a carrier the sink takes. Kodi
    /// (`c633fcce2394`, `xbmc/cores/AudioEngine/Sinks/AESinkALSA.cpp:1597`) and PulseAudio
    /// (`5ec2aec56abe`, `src/modules/alsa/alsa-sink.c:2826`–`:2831`).
    #[default]
    NotGated,
    /// A compressed stream also needs a descriptor of its format: PipeWire's encoder
    /// profiles (`318141257335`, `spa/plugins/alsa/acp/acp.c:1052`–`:1056`).
    Listed,
}

/// PCM streams a sink takes: every channel count from 1 to
/// [`max_channels`][Self::max_channels] at each of the
/// [`sample_rates`][Self::sample_rates].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PcmCapability {
    /// The most channels.
    pub max_channels: u8,
    /// The sample rates.
    pub sample_rates: AudioSampleRates,
}

impl PcmCapability {
    /// The basic format: two channels at 32, 44.1 and 48 kHz, which every HDMI sink takes,
    /// whether or not it sets the basic audio flag (Linux `4dce97c6c265`,
    /// `sound/hda/codecs/hdmi/eld.c:200`–`:207` and `sound/core/pcm_drm_eld.c:100` and
    /// `:128`; `CoreELEC/common_drivers` `44c281f03228`,
    /// `drivers/media/vout/hdmitx_common/hdmitx_edid_parse.c:2101`–`:2109` and `:2810`–`:2811`).
    pub(crate) const BASIC: Self = Self {
        max_channels: AudioLoad::BASIC.channels,
        sample_rates: AudioSampleRates::HZ_32000
            .union(AudioSampleRates::HZ_44100)
            .union(AudioSampleRates::HZ_48000),
    };

    fn covers(&self, stream: &AudioStream) -> bool {
        let rate = SAMPLE_RATES
            .into_iter()
            .find(|&(_, hz)| hz == stream.sample_rate_hz);
        (1..=self.max_channels).contains(&stream.channels)
            && rate.is_some_and(|(flag, _)| self.sample_rates.contains(flag))
    }
}

/// Why [`check_audio`] refuses a stream.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AudioUnsupported {
    /// A DVI sink takes no audio.
    Dvi,
    /// The sink's audio is unknown ([`SinkCapabilities::audio`] is `None`), and the stream
    /// is not one every HDMI sink takes.
    Unknown,
    /// Nothing the sink declares covers both the stream's rate and its channels.
    NotDeclared,
    /// The stream is compressed and no descriptor is of its format
    /// ([`CompressedFormats::Listed`]).
    FormatNotListed,
}

impl core::fmt::Display for AudioUnsupported {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Dvi => "a DVI sink takes no audio",
            Self::Unknown => "the sink's audio is unknown",
            Self::NotDeclared => "no declaration covers its rate and channels",
            Self::FormatNotListed => "no descriptor is of its format",
        })
    }
}

/// What the carrier of the format a descriptor names needs, by the rules of
/// [`AudioLimits::PerDescriptor`]; `None` where that is no rate at all.
fn carrier(sad: &ShortAudioDescriptor) -> Option<PcmCapability> {
    use AudioSampleRates as Rates;

    let has = |family: Rates| sad.sample_rates.intersects(family);
    let family_441 = Rates::HZ_44100
        .union(Rates::HZ_88200)
        .union(Rates::HZ_176400);
    let family_48 = Rates::HZ_48000
        .union(Rates::HZ_96000)
        .union(Rates::HZ_192000);
    let mapped = |at_32, at_441, at_48| {
        let mut rates = Rates::empty();
        rates.set(at_32, has(Rates::HZ_32000));
        rates.set(at_441, has(family_441));
        rates.set(at_48, has(family_48));
        rates
    };
    let fast = || mapped(Rates::empty(), Rates::HZ_176400, Rates::HZ_192000);
    let (max_channels, sample_rates) = match sad.format {
        AudioFormat::Ac3 | AudioFormat::Dts => {
            (2, mapped(Rates::HZ_32000, Rates::HZ_44100, Rates::HZ_48000))
        }
        AudioFormat::EnhancedAc3 => (2, fast()),
        AudioFormat::DtsHd | AudioFormat::MlpTrueHd => (8, fast()),
        _ => (sad.max_channels, sad.sample_rates),
    };
    (!sample_rates.is_empty()).then_some(PcmCapability {
        max_channels,
        sample_rates,
    })
}

/// What the link can carry to `sink`: the carriers its declarations allow under `limits`,
/// the basic format included. Nothing for a DVI sink.
fn carriers<'a>(
    sink: &SinkCapabilities<'a>,
    limits: AudioLimits,
) -> impl Iterator<Item = PcmCapability> + use<'a> {
    let hdmi = !sink.is_dvi();
    let audio = if hdmi {
        sink.audio.unwrap_or_default()
    } else {
        &[]
    };
    let union = (hdmi && limits == AudioLimits::Unions).then(|| {
        audio
            .iter()
            .fold(PcmCapability::BASIC, |all, sad| PcmCapability {
                max_channels: all.max_channels.max(sad.max_channels),
                sample_rates: all.sample_rates | sad.sample_rates,
            })
    });
    let each = if limits == AudioLimits::PerDescriptor {
        audio
    } else {
        &[]
    };
    let basic = (hdmi && limits == AudioLimits::PerDescriptor).then_some(PcmCapability::BASIC);
    union
        .into_iter()
        .chain(basic)
        .chain(each.iter().filter_map(carrier))
}

/// The PCM streams `sink` takes, as `rules` read its declarations
/// ([`audio_limits`][RuleOptions::audio_limits], [`pcm_channels`][RuleOptions::pcm_channels]).
/// PCM is L-PCM and L-PCM 3D Audio. A PCM stream passes [`check_audio`] exactly when one of
/// these covers it.
///
/// The basic format comes with every HDMI sink, one whose audio is unknown too; a DVI sink
/// gives nothing.
///
/// Under [`AudioLimits::PerDescriptor`] the basic format comes first, then one entry for
/// each descriptor that gives a rate, so entries can repeat or cover one another. Under
/// [`AudioLimits::Unions`] there is one entry.
///
/// ```
/// use concordance::{RuleOptions, SinkCapabilities, SinkModes, pcm_capabilities};
/// use display_types::SinkInterface;
///
/// let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&[]));
/// let rules = RuleOptions::new();
/// let most = pcm_capabilities(&sink, &rules).map(|c| c.max_channels).max();
/// assert_eq!(most, Some(2));
/// ```
pub fn pcm_capabilities<'a>(
    sink: &SinkCapabilities<'a>,
    rules: &RuleOptions,
) -> impl Iterator<Item = PcmCapability> + use<'a> {
    let most = match rules.pcm_channels {
        PcmChannels::AnyDescriptor => u8::MAX,
        PcmChannels::LpcmOnly => sink
            .audio
            .unwrap_or_default()
            .iter()
            .filter(|sad| sad.format == AudioFormat::Lpcm)
            .map(|sad| sad.max_channels)
            .fold(PcmCapability::BASIC.max_channels, u8::max),
    };
    carriers(sink, rules.audio_limits).map(move |capability| PcmCapability {
        max_channels: capability.max_channels.min(most),
        ..capability
    })
}

/// Whether `sink` takes `stream`, as `rules` read its declarations. A PCM stream passes
/// exactly when one of [`pcm_capabilities`] covers it; a compressed one needs its carrier's
/// rate and channels the same way, without the bound of
/// [`pcm_channels`][RuleOptions::pcm_channels], and, under
/// [`CompressedFormats::Listed`], a descriptor of its format.
///
/// # Errors
///
/// Why the stream is not taken.
pub fn check_audio(
    sink: &SinkCapabilities<'_>,
    stream: &AudioStream,
    rules: &RuleOptions,
) -> Result<(), AudioUnsupported> {
    if sink.is_dvi() {
        return Err(AudioUnsupported::Dvi);
    }
    let pcm = matches!(
        stream.format,
        AudioFormat::Lpcm | AudioFormat::Extended(LPCM_3D_AUDIO)
    );
    let covers = |capability: PcmCapability| capability.covers(stream);
    let taken = if pcm {
        pcm_capabilities(sink, rules).any(covers)
    } else {
        if rules.compressed_formats == CompressedFormats::Listed {
            let audio = sink.audio.ok_or(AudioUnsupported::Unknown)?;
            if !audio.iter().any(|sad| sad.format == stream.format) {
                return Err(AudioUnsupported::FormatNotListed);
            }
        }
        carriers(sink, rules.audio_limits).any(covers)
    };
    if taken {
        Ok(())
    } else if sink.audio.is_none() {
        Err(AudioUnsupported::Unknown)
    } else {
        Err(AudioUnsupported::NotDeclared)
    }
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;

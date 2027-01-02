//! Built-in warning and violation types.

use display_types::RefreshRate;

use crate::diagnostic::{ConfigWarning, RankFacts};

/// An end of a sink's refresh range as a message shows it: `none` where undeclared.
struct RangeEnd(Option<u16>);

impl core::fmt::Display for RangeEnd {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(hz) => write!(f, "{hz}"),
            None => f.write_str("none"),
        }
    }
}

/// A rate in kHz as a message shows it: in MHz, with the decimals it needs and no more.
struct Mhz(u32);

impl core::fmt::Display for Mhz {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (mhz, khz) = (self.0 / 1000, self.0 % 1000);
        match khz {
            0 => write!(f, "{mhz}"),
            _ if khz % 100 == 0 => write!(f, "{mhz}.{}", khz / 100),
            _ if khz % 10 == 0 => write!(f, "{mhz}.{:02}", khz / 10),
            _ => write!(f, "{mhz}.{khz:03}"),
        }
    }
}

/// An audio load as a message shows it.
struct Load(crate::frl::AudioLoad);

impl core::fmt::Display for Load {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let packets = match self.0.packet_type {
            crate::frl::AudioPacketType::Sample => "sample",
            crate::frl::AudioPacketType::HighBitRate => "high bit rate",
        };
        write!(
            f,
            "{} channels at {} Hz in {packets} packets",
            self.0.channels, self.0.sample_rate_hz
        )
    }
}

/// What a message about a capacity shortfall adds for the audio that causes it.
struct WithAudio(Option<crate::frl::AudioLoad>);

impl core::fmt::Display for WithAudio {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(load) => write!(f, " with {}", Load(load)),
            None => Ok(()),
        }
    }
}

/// The stream a message says fits, if any.
struct Fits(Option<display_types::AudioStream>);

impl core::fmt::Display for Fits {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(stream) => write!(
                f,
                "PCM with {} channels at {} Hz fits",
                stream.channels, stream.sample_rate_hz
            ),
            None => f.write_str("no PCM stream fits"),
        }
    }
}

/// What a message about reduced audio adds where the stream asked for is not carried.
struct Unmet(bool);

impl core::fmt::Display for Unmet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 {
            f.write_str(", less than asked for")
        } else {
            Ok(())
        }
    }
}

/// Identifies which party imposed the binding limit in a bandwidth violation.
///
/// When a bandwidth check fails, this value tells the caller *which* end of the
/// link is the bottleneck so they can suggest the right remediation:
/// - [`Sink`][LimitSource::Sink] — the display's declared ceiling is too low.
/// - [`SinkAssumed`][LimitSource::SinkAssumed] — the display's side binds, by a ceiling its
///   EDID does not state.
/// - [`Source`][LimitSource::Source] — the GPU or transmitter cannot drive the required rate.
/// - [`Cable`][LimitSource::Cable] — the cable cannot carry the required bandwidth;
///   replacing it with a higher-rated cable may resolve the violation.
///
/// When multiple parties share the same binding limit, `Cable` takes priority over
/// `Source`, which takes priority over `Sink`, and that over `SinkAssumed`, because cable
/// replacement is the most actionable remediation.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitSource {
    /// The sink is the binding constraint, by a limit it declares. A sink that takes no FRL,
    /// because it has no HDMI Forum block or is a DVI sink refused FRL, is named so too,
    /// with a limit of `NotSupported`.
    Sink,
    /// The sink is the binding constraint, by a TMDS rate its EDID does not state: the ceiling
    /// of an HDMI sink that states no TMDS rate
    /// ([`RuleOptions::unstated_hdmi_tmds_mhz`][crate::RuleOptions::unstated_hdmi_tmds_mhz]),
    /// DVI's 165 MHz, the 340 MHz of
    /// [`TmdsRateChoice::Nvidia`][crate::engine::checks::TmdsRateChoice::Nvidia] where
    /// neither block states that number, and that of
    /// [`ScdcRequirement::Above340Mhz`][crate::engine::checks::ScdcRequirement::Above340Mhz].
    SinkAssumed,
    /// The source's declared capability is the binding constraint.
    Source,
    /// The cable's declared capability is the binding constraint.
    Cable,
}

impl core::fmt::Display for LimitSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LimitSource::Sink => f.write_str("sink"),
            LimitSource::SinkAssumed => f.write_str("assumed sink"),
            LimitSource::Source => f.write_str("source"),
            LimitSource::Cable => f.write_str("cable"),
        }
    }
}

bitflags::bitflags! {
    /// The limits of the source that a candidate depends on and the source does not state.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct UnknownLimits: u8 {
        /// The maximum TMDS character rate, for a candidate on TMDS.
        const TMDS_RATE = 1 << 0;
        /// The maximum FRL rate, for a candidate on FRL.
        const FRL_RATE = 1 << 1;
        /// Whether the source compresses, for a compressed candidate.
        const DSC = 1 << 2;
        /// The encodings and depths the source outputs, for anything but RGB at 8 bits.
        const FORMATS = 1 << 3;
        /// Whether the source has VRR, where it is asked for and possible.
        const VRR = 1 << 4;
    }
}

/// The limits in words, separated by commas.
impl core::fmt::Display for UnknownLimits {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        const NAMES: [(UnknownLimits, &str); 5] = [
            (UnknownLimits::TMDS_RATE, "maximum TMDS rate"),
            (UnknownLimits::FRL_RATE, "maximum FRL rate"),
            (UnknownLimits::DSC, "DSC support"),
            (UnknownLimits::FORMATS, "output formats"),
            (UnknownLimits::VRR, "VRR support"),
        ];
        let mut separator = "";
        for (limit, name) in NAMES {
            if self.contains(limit) {
                write!(f, "{separator}{name}")?;
                separator = ", ";
            }
        }
        Ok(())
    }
}

bitflags::bitflags! {
    /// The conditions of an HDR transfer function that a configuration fails.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct HdrMissing: u8 {
        /// The sink's HDR static metadata block declares the transfer function, as
        /// [`RuleOptions::hdr_eotf_gate`][crate::RuleOptions::hdr_eotf_gate] asks.
        const EOTF = 1 << 0;
        /// The sink declares BT.2020, where
        /// [`RuleOptions::hdr_bt2020`][crate::RuleOptions::hdr_bt2020] asks for it.
        const BT2020 = 1 << 1;
        /// The sink declares static metadata type 1, where
        /// [`RuleOptions::hdr_metadata_type1`][crate::RuleOptions::hdr_metadata_type1] asks
        /// for it.
        const METADATA_TYPE_1 = 1 << 2;
        /// The configuration has more than 8 bits per component, where
        /// [`RuleOptions::hdr_at_8_bits`][crate::RuleOptions::hdr_at_8_bits] asks for it.
        const DEPTH = 1 << 3;
        /// The sink is an HDMI one: a DVI sink gets no frame that could say it.
        const HDMI = 1 << 4;
    }
}

/// The conditions in words, separated by commas.
impl core::fmt::Display for HdrMissing {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        const NAMES: [(HdrMissing, &str); 5] = [
            (HdrMissing::EOTF, "a declared EOTF"),
            (HdrMissing::BT2020, "BT.2020"),
            (HdrMissing::METADATA_TYPE_1, "static metadata type 1"),
            (HdrMissing::DEPTH, "a depth above 8 bits"),
            (HdrMissing::HDMI, "an HDMI sink"),
        ];
        let mut separator = "";
        for (condition, name) in NAMES {
            if self.contains(condition) {
                write!(f, "{separator}{name}")?;
                separator = ", ";
            }
        }
        Ok(())
    }
}

/// Why a configuration cannot run with a variable refresh rate: the first condition that
/// fails, in the order of the variants.
///
/// The settings named are those of [`RuleOptions`][crate::RuleOptions].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VrrObstacle {
    /// The sink is a DVI one.
    Dvi,
    /// The source states that it has no VRR
    /// ([`SourceCapabilities::vrr`][crate::SourceCapabilities::vrr]).
    Source,
    /// The sink's HDMI Forum block states no minimum rate, or 0, or the sink has no such
    /// block.
    NoRange,
    /// A value of the block's range is one `vrr_range_values` refuses.
    RangeValues,
    /// The link is TMDS, and `vrr_on_tmds` gives VRR to FRL only.
    TmdsLink,
    /// The mode is interlaced (`vrr_interlaced`).
    Interlaced,
    /// The mode has fewer than 720 active lines, and `vrr_below_720_lines` refuses that.
    FewLines,
    /// The mode states no refresh rate.
    NoRate,
    /// The mode's rate is below 50 Hz (`vrr_below_50_hz`).
    LowRate,
    /// The mode's rate is below the sink's minimum, or is the minimum and `vrr_at_minimum`
    /// refuses that.
    AtMinimum,
    /// The mode's rate is above the sink's maximum, and `vrr_above_maximum` refuses that.
    AboveMaximum,
    /// The sink's range is too narrow (`vrr_margin`).
    Narrow,
}

/// The condition in words.
impl core::fmt::Display for VrrObstacle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Dvi => "a DVI sink",
            Self::Source => "the source has no VRR",
            Self::NoRange => "the sink states no minimum rate",
            Self::RangeValues => "the sink's range has a value out of the usual range",
            Self::TmdsLink => "a TMDS link",
            Self::Interlaced => "an interlaced mode",
            Self::FewLines => "fewer than 720 lines",
            Self::NoRate => "the mode states no refresh rate",
            Self::LowRate => "a rate below 50 Hz",
            Self::AtMinimum => "a rate not above the sink's minimum",
            Self::AboveMaximum => "a rate above the sink's maximum",
            Self::Narrow => "the sink's range is too narrow",
        })
    }
}

/// A flag of the sink's DSC declaration that a compressed format needs
/// ([`DscSinkFlags`][crate::engine::checks::DscSinkFlags]).
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DscSinkFlag {
    /// Native YCbCr 4:2:0.
    Native420,
    /// 10 bits per component.
    Bpc10,
    /// 12 bits per component.
    Bpc12,
    /// 16 bits per component.
    Bpc16,
}

/// The flag in words.
impl core::fmt::Display for DscSinkFlag {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Native420 => "native 4:2:0",
            Self::Bpc10 => "10-bit",
            Self::Bpc12 => "12-bit",
            Self::Bpc16 => "16-bit",
        })
    }
}

/// The type of [`TaggedViolation::rule`], behind an alias because serde's derive takes a
/// field written `&'static str` to borrow from its input, and would then deserialize it,
/// and every type holding it, from `'static` input only.
type RuleName = &'static str;

/// A violation paired with the name of the rule that produced it.
///
/// [`DefaultConstraintEngine`][crate::engine::DefaultConstraintEngine] wraps every
/// violation in a `TaggedViolation` at collection time, so callers can tell which
/// rule rejected a candidate without knowing the violation-to-rule mapping by convention.
///
/// Access the rule name via the `rule` field and the violation via `violation`.
///
/// **Serde round-trip note:** the `rule` field serializes to its string value. On
/// deserialization it is the built-in rule's own name where the text is one, and
/// `"unknown"` otherwise, as for the name of a rule of the caller's own: a `&'static str`
/// cannot be made from data. The `violation` field round-trips faithfully.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedViolation<V = Violation> {
    /// The [`display_name`][crate::engine::rule::ConstraintRule::display_name] of the
    /// rule that produced this violation.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "deserialize_rule_name"))]
    pub rule: RuleName,

    /// The violation that was emitted.
    pub violation: V,
}

impl<V: core::fmt::Display> core::fmt::Display for TaggedViolation<V> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "[{}] {}", self.rule, self.violation)
    }
}

/// Reads a rule's name back: the [`display_name`][crate::engine::ConstraintRule::display_name]
/// of the built-in rule that has the text, else `"unknown"`.
#[cfg(feature = "serde")]
fn deserialize_rule_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<RuleName, D::Error> {
    struct Name;

    impl serde::de::Visitor<'_> for Name {
        type Value = RuleName;

        fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.write_str("a rule name")
        }

        fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<RuleName, E> {
            Ok(crate::engine::checks::DEFAULT_CHECKS
                .iter()
                .map(|rule| rule.display_name())
                .find(|name| *name == text)
                .unwrap_or("unknown"))
        }
    }

    d.deserialize_str(Name)
}

/// Non-fatal warning attached to an accepted configuration.
///
/// Warnings do not prevent a mode from being offered; they give the caller enough
/// information to surface concerns to the user or log them. Custom constraint
/// engines and resolvers can define their own warning types by specifying an
/// associated `Warning` type that is a [`ConfigWarning`].
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Warning {
    /// Cable bandwidth is marginal for the selected mode and may degrade under load.
    ///
    /// For a rule of the caller's own: no built-in part reports it.
    #[error("cable bandwidth marginal for selected mode")]
    CableBandwidthMarginal,

    /// The FRL rate carries the timing under some readings of the public capacity
    /// computation and not under others; `deciding` names the assumptions that decide.
    /// The audio counted against the rate is part of the timing judged; beside
    /// [`AudioExceedsLink`][Self::AudioExceedsLink] the warning is about the video alone.
    ///
    /// The full report, with every intermediate value, is
    /// [`FrlCapacityCheck::report`][crate::engine::checks::FrlCapacityCheck::report].
    #[error(
        "FRL rate {rate:?} is marginal for this timing: {shortfall} under the strict reading (deciding: {deciding:?})"
    )]
    FrlCapacityMarginal {
        /// The candidate's FRL rate.
        rate: display_types::FrlRate,
        /// The assumptions that decide whether it fits.
        deciding: crate::frl::Assumptions,
        /// What the strict evaluation fails on.
        shortfall: crate::frl::FrlShortfall,
    },

    /// The FRL rate carries the video and not the video with the audio counted against it,
    /// and the candidate is accepted
    /// ([`RuleOptions::frl_audio_overflow`][crate::RuleOptions::frl_audio_overflow]). A
    /// [`FrlCapacityMarginal`][Self::FrlCapacityMarginal] beside it is about the video
    /// alone.
    #[error(
        "FRL rate {rate:?} carries the video and not the audio counted; {}",
        Fits(*fits)
    )]
    AudioExceedsLink {
        /// The candidate's FRL rate.
        rate: display_types::FrlRate,
        /// Of the PCM streams the sink declares, the one with the most channels, then the
        /// highest rate, that fits no worse than the video alone: asked for, it gives no
        /// violation and no warning the video alone does not have. `None`: not even the
        /// basic format fits.
        fits: Option<display_types::AudioStream>,
    },

    /// The audio counted against the FRL rate does not fit, and the candidate is accepted
    /// with less counted
    /// ([`FrlAudioOverflow::ReduceThenReject`][crate::engine::checks::FrlAudioOverflow::ReduceThenReject]).
    /// The source has to send no more than this. A
    /// [`FrlCapacityMarginal`][Self::FrlCapacityMarginal] beside it is about the video with
    /// this load.
    #[error("FRL audio reduced to {}{}", Load(*load), Unmet(*unmet))]
    AudioReduced {
        /// What fits.
        load: crate::frl::AudioLoad,
        /// The stream asked for has more channels or a higher rate than this.
        unmet: bool,
    },

    /// The sink does not take the audio stream asked for
    /// ([`check_audio`][crate::check_audio]). The video mode is not affected.
    #[error("the sink does not take the audio stream: {why}")]
    AudioNotDeclared {
        /// Why not.
        why: crate::audio::AudioUnsupported,
    },

    /// The FRL capacity could not be checked, or not fully: the candidate is accepted
    /// without that check.
    #[error("FRL capacity at {rate:?} not verified: {reason}")]
    FrlCapacityUnverified {
        /// The candidate's FRL rate.
        rate: display_types::FrlRate,
        /// What is missing.
        reason: crate::frl::FrlUnverified,
    },

    /// The candidate depends on a limit the source does not state, so it was not held to
    /// it: the source may be unable to send this configuration.
    ///
    /// Reported by [`SourceUnknownCheck`][crate::engine::checks::SourceUnknownCheck].
    #[error("not checked against the source, which does not state: {limits}")]
    SourceUnknown {
        /// The unstated limits the candidate depends on; never empty.
        limits: UnknownLimits,
    },

    /// The sink's minimum refresh rate is above its maximum, so the range was not applied.
    ///
    /// Reported by [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck].
    #[error("sink refresh range [{min_hz}, {max_hz}] Hz is inverted; not applied")]
    RefreshRateRangeInverted {
        /// Minimum declared by the sink in Hz.
        min_hz: u16,
        /// Maximum declared by the sink in Hz.
        max_hz: u16,
    },

    /// The mode states no refresh rate, so it was not held to the sink's refresh range, which
    /// would have applied to it.
    ///
    /// Reported by [`RefreshRateCheck`][crate::engine::checks::RefreshRateCheck].
    #[error("the mode states no refresh rate; the sink's refresh range was not checked")]
    RefreshRateUnknown,

    /// A limited range was asked of a DVI sink, which gets no InfoFrame that says so. It is
    /// kept as asked.
    #[error("limited range asked of a DVI sink, which no frame tells of it")]
    RangeNotSignallable,

    /// A pixel repetition was asked for that the mode's VIC does not allow, or one above 0
    /// for a mode without a VIC.
    ///
    /// From [`DefaultResolver`][crate::DefaultResolver] for one mode, the repetition is kept.
    /// In a negotiation, one request stands for every mode, so it is not applied to a mode
    /// that does not allow it: the configuration states the rule's.
    #[error("pixel repetition {} is not allowed for the mode", repetition.get())]
    RepetitionNotAllowed {
        /// The extra copies of each pixel asked for.
        repetition: display_types::PixelRepetition,
    },

    /// A picture aspect was asked for that no member of the mode's VIC pair has. It is
    /// kept as asked. A mode without a VIC gets no such warning.
    #[error("picture aspect {aspect:?} is not one of the mode's VIC")]
    AspectNotListed {
        /// The aspect asked for.
        aspect: display_types::PictureAspect,
    },

    /// The mode states no pixel clock and no declaration of it does, so its rates were
    /// checked at an estimate from its size and refresh rate, which can be too low.
    ///
    /// Reported by [`PixelClockCheck`][crate::engine::checks::PixelClockCheck].
    #[error("the mode states no pixel clock; checked at an estimate")]
    TimingEstimated,

    /// The mode states no pixel clock and no declaration of it does, and no estimate can be
    /// made, as for a mode with no refresh rate either: its rates were not checked. It is
    /// given in place of
    /// [`TimingEstimated`][Self::TimingEstimated].
    ///
    /// Reported by [`PixelClockCheck`][crate::engine::checks::PixelClockCheck].
    #[error("the mode states no pixel clock and none can be estimated; rates not checked")]
    TimingUnknown,

    /// An HDR transfer function was asked for that the sink does not permit, so the
    /// configuration is sent SDR.
    #[error("HDR not permitted, sent SDR; missing: {missing}")]
    HdrNotPermitted {
        /// Each condition that fails; never empty.
        missing: HdrMissing,
    },

    /// BT.2020 was asked for and is not permitted
    /// ([`RuleOptions::bt2020_gate`][crate::RuleOptions::bt2020_gate]), so the configuration's
    /// colorimetry is the standard one.
    #[error("BT.2020 not permitted, sent with standard colorimetry")]
    ColorimetryRefused,

    /// The colorimetry asked for is one the sink's Colorimetry block has a bit for, and that
    /// is not set. It is kept as asked.
    #[error("colorimetry asked for is not declared by the sink")]
    ColorimetryUndeclared,

    /// The colorimetry asked for is not one of the encoding's
    /// ([`SignalColorimetry::fits`][display_types::SignalColorimetry::fits]). It is kept as
    /// asked.
    #[error("colorimetry asked for is not one of the encoding's")]
    ColorimetryNotOfFormat,

    /// A colorimetry was asked of a DVI sink, which gets no InfoFrame that says so. It is kept
    /// as asked.
    #[error("colorimetry asked of a DVI sink, which no frame tells of it")]
    ColorimetryNotSignallable,

    /// ALLM was asked for and the sink does not declare it, or is a DVI sink, so it is off.
    #[error("ALLM asked for and not declared by the sink; off")]
    AllmNotDeclared,

    /// VRR was asked for and the configuration cannot run so.
    #[error("VRR not possible: {why}")]
    VrrNotPossible {
        /// The first condition that fails.
        why: VrrObstacle,
    },
}

impl ConfigWarning for Warning {
    fn facts(&self) -> RankFacts {
        // Every variant by name, so that a new one has to be placed here.
        match self {
            Self::FrlCapacityMarginal { .. } => RankFacts::FRL_MARGINAL,
            Self::FrlCapacityUnverified { .. } => RankFacts::FRL_UNVERIFIED,
            Self::AudioExceedsLink { .. } => RankFacts::AUDIO_EXCEEDS_LINK,
            Self::TimingEstimated | Self::TimingUnknown => RankFacts::TIMING_ESTIMATED,
            Self::ColorimetryRefused | Self::ColorimetryNotOfFormat => {
                RankFacts::COLORIMETRY_NOT_MET
            }
            Self::HdrNotPermitted { .. } => RankFacts::HDR_NOT_MET,
            Self::AllmNotDeclared => RankFacts::ALLM_NOT_MET,
            Self::VrrNotPossible { .. } => RankFacts::VRR_NOT_MET,
            Self::AudioNotDeclared { .. } | Self::AudioReduced { unmet: true, .. } => {
                RankFacts::AUDIO_NOT_MET
            }
            Self::AudioReduced { unmet: false, .. }
            | Self::CableBandwidthMarginal
            | Self::SourceUnknown { .. }
            | Self::RefreshRateRangeInverted { .. }
            | Self::RefreshRateUnknown
            | Self::RangeNotSignallable
            | Self::RepetitionNotAllowed { .. }
            | Self::AspectNotListed { .. }
            | Self::ColorimetryUndeclared
            | Self::ColorimetryNotSignallable => RankFacts::empty(),
        }
    }
}

/// A constraint violation produced when a candidate configuration is rejected.
///
/// Violations are returned by [`is_config_viable`][crate::is_config_viable] and by
/// the constraint engine during pipeline runs. Custom constraint engines can define
/// their own violation types via the `ConstraintEngine::Violation` associated type.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Violation {
    /// The sink does not list the mode
    /// ([`Declarations::is_listed`][crate::Declarations::is_listed]).
    #[error("the sink does not list the mode")]
    ModeNotListed,

    /// The mode is interlaced, and the source outputs no interlaced modes.
    #[error("interlaced mode; the source outputs none")]
    InterlaceUnsupported,

    /// The mode is a stereo timing, and the source does not signal 3D itself
    /// ([`SourceCapabilities::stereo`][crate::SourceCapabilities::stereo]).
    #[error("stereo timing; the source does not signal 3D")]
    StereoUnsupported,

    /// Required pixel clock exceeds the sink's declared maximum.
    #[error(
        "pixel clock {} MHz exceeds {limit_source} limit of {} MHz",
        Mhz(*required_khz),
        Mhz(*limit_khz)
    )]
    PixelClockExceeded {
        /// Required pixel clock in kHz.
        required_khz: u32,
        /// Binding limit in kHz.
        limit_khz: u32,
        /// Which party imposed the binding limit.
        limit_source: LimitSource,
    },

    /// Required TMDS character rate exceeds what the sink, source, or cable supports.
    #[error(
        "TMDS rate {} MHz exceeds {limit_source} limit of {} MHz",
        Mhz(*required_khz),
        Mhz(*limit_khz)
    )]
    TmdsClockExceeded {
        /// The TMDS character rate in kHz that exceeds the limit, rounded up. Under
        /// [`Ycbcr422SinkRate::ByDepth`][crate::engine::checks::Ycbcr422SinkRate::ByDepth] the
        /// sink's stated or unstated ceiling is compared with a 4:2:2 rate multiplied by the
        /// depth, which is not sent, and this is then that rate, or `u32::MAX` where it is larger
        /// than that. The 340 MHz of a sink that cannot be scrambled is compared with the rate
        /// sent.
        required_khz: u32,
        /// Binding limit in kHz.
        limit_khz: u32,
        /// Which party imposed the binding limit.
        limit_source: LimitSource,
    },

    /// The TMDS character rate is above 340 MHz, where the link is scrambled, and the source
    /// cannot scramble.
    #[error("TMDS rate {} MHz needs scrambling, which the source lacks", Mhz(*required_khz))]
    ScramblingUnsupported {
        /// The TMDS character rate in kHz, rounded up.
        required_khz: u32,
    },

    /// The candidate is on TMDS, which has no character rate for its encoding and depth: 6 or
    /// 14 bits, or YCbCr 4:2:2 at 16. A rate too large for a `u32` of kHz is reported so too.
    #[error(
        "no TMDS rate, or none a u32 of kHz holds, for {color_encoding:?} at {} bits",
        bit_depth.bits_per_primary()
    )]
    NoTmdsRate {
        /// The candidate's color encoding.
        color_encoding: display_types::ColorFormat,
        /// The candidate's bit depth.
        bit_depth: display_types::ColorBitDepth,
    },

    /// Required FRL rate exceeds what the sink, source, or cable supports.
    #[error("FRL rate {requested:?} exceeds {limit_source} limit of {limit:?}")]
    FrlRateExceeded {
        /// The FRL rate requested by the candidate configuration.
        requested: display_types::FrlRate,
        /// The effective ceiling imposed by the binding party.
        limit: display_types::cea861::HdmiForumFrl,
        /// Which party imposed the binding limit.
        limit_source: LimitSource,
    },

    /// The selected color encoding is not supported by the sink.
    #[error("color encoding not supported by sink")]
    ColorEncodingUnsupported,

    /// A non-YCbCr 4:2:0 encoding was requested for a mode that only supports YCbCr 4:2:0.
    ///
    /// Every declaration of the mode is a VIC the sink lists in its Y420 Video Data Block,
    /// which declares that VIC 4:2:0-only.
    #[error("VIC {} only supports YCbCr 4:2:0; other encodings are not valid for this mode", vic.get())]
    EncodingRestrictedToYCbCr420 {
        /// The VIC whose restriction applies; the lowest, if the declarations are several.
        vic: display_types::Vic,
    },

    /// The selected bit depth is not supported by the sink, or is 6 or 14 bits, which HDMI
    /// does not send.
    #[error("bit depth not supported by sink")]
    BitDepthUnsupported,

    /// The source does not output this encoding at this depth.
    #[error(
        "source does not output {color_encoding:?} at {} bits",
        bit_depth.bits_per_primary()
    )]
    SourceFormatUnsupported {
        /// The candidate's color encoding.
        color_encoding: display_types::ColorFormat,
        /// The candidate's bit depth.
        bit_depth: display_types::ColorBitDepth,
    },

    /// The candidate is compressed, and the sink does not declare DSC, or the source states
    /// that it lacks it.
    #[error("DSC needs sink and source support")]
    DscUnsupported,

    /// The candidate is compressed, and the sink's DSC declaration does not set a flag the
    /// format needs ([`RuleOptions::dsc_sink_flags`][crate::RuleOptions::dsc_sink_flags]).
    #[error("the sink's DSC declaration lacks the {flag} flag")]
    DscFlagMissing {
        /// The flag; 4:2:0's where a depth's is missing too.
        flag: DscSinkFlag,
    },

    /// The vertical refresh rate is outside the sink's declared range.
    #[error(
        "refresh rate {:.3} Hz outside sink range [{}, {}] Hz",
        rate_hz.as_f64(),
        RangeEnd(*min_hz),
        RangeEnd(*max_hz)
    )]
    RefreshRateOutOfRange {
        /// Refresh rate of the candidate.
        rate_hz: RefreshRate,
        /// The minimum the rate was compared with, in Hz: the sink's, `None` if it declares
        /// none. [`InvertedRange::SixtyHz`][crate::engine::checks::InvertedRange::SixtyHz]
        /// replaces an inverted range.
        min_hz: Option<u16>,
        /// The maximum the rate was compared with, in Hz, likewise.
        max_hz: Option<u16>,
    },

    /// The FRL rate cannot carry the timing under any reading of the public capacity
    /// computation (see [`frl`][crate::frl]): the video alone, or the video with the audio
    /// counted.
    ///
    /// The full report, with every intermediate value, is
    /// [`FrlCapacityCheck::report`][crate::engine::checks::FrlCapacityCheck::report].
    #[error("FRL rate {rate:?} cannot carry the timing{}: {shortfall}", WithAudio(*audio))]
    FrlCapacityExceeded {
        /// The candidate's FRL rate.
        rate: display_types::FrlRate,
        /// The condition the strict evaluation failed.
        shortfall: crate::frl::FrlShortfall,
        /// The audio load that makes it fail; `None` where the video alone does.
        audio: Option<crate::frl::AudioLoad>,
    },
}

#[cfg(test)]
#[path = "warning_tests.rs"]
mod tests;
